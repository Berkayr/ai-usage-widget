"""Local quota-gated command queue."""
from __future__ import annotations

import argparse
import json
import os
import re
import stat
import subprocess
import sys
from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
from pathlib import Path
from uuid import uuid4

from .paths import atomic_json, data_path

PROVIDERS = ("claude", "codex")
STATES = ("pending", "running", "finished")
MAX_AGE = timedelta(minutes=10)


def condition(value):
    if value == "reset":
        return value
    if re.fullmatch(r"percent<(?:100|[1-9][0-9]?)", value):
        return value
    raise argparse.ArgumentTypeError("expected reset or percent<N with N from 1 to 100")


def register(subparsers):
    parser = subparsers.add_parser("queue", help="schedule local commands from cached quota data (Linux)")
    commands = parser.add_subparsers(dest="queue_command", required=True)
    add = commands.add_parser("add", help="add a command after --")
    add.add_argument("--provider", choices=PROVIDERS, default="codex")
    add.add_argument("--when", type=condition, default="reset")
    add.add_argument("argv", nargs=argparse.REMAINDER, metavar="-- COMMAND [ARG ...]")
    listing = commands.add_parser("list", help="show jobs and estimated eligibility")
    listing.add_argument("--summary", action="store_true", help="omit command arguments and directories")
    commands.add_parser("remove", help="remove a pending or finished job").add_argument("id")
    commands.add_parser("run-due", help="run eligible jobs using the saved snapshot")
    return parser


def directory(path, *, create, private=False):
    if create:
        path.mkdir(mode=0o700, parents=True, exist_ok=True)
    info = path.lstat()
    forbidden = 0o077 if private else 0o022
    if (not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid()
            or info.st_mode & forbidden):
        raise PermissionError(f"Unsafe queue directory: {path.name}")
    return path


def queue_dir(*, create=False):
    path = data_path("queue").absolute()
    trusted_owners = {0, os.getuid(), Path(path.anchor).stat().st_uid}
    for ancestor in reversed(path.parent.parents):
        if create:
            ancestor.mkdir(mode=0o700, exist_ok=True)
        info = ancestor.lstat()
        if (not stat.S_ISDIR(info.st_mode) or info.st_uid not in trusted_owners
                or (info.st_mode & 0o022 and not info.st_mode & stat.S_ISVTX)):
            raise PermissionError(f"Unsafe queue ancestor: {ancestor.name or ancestor.anchor}")
    directory(path.parent, create=create)
    return directory(path, create=create, private=True)


@contextmanager
def private_file(path, flags):
    fd = os.open(path, flags | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
    try:
        info = os.fstat(fd)
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid()
                or stat.S_IMODE(info.st_mode) != 0o600 or info.st_nlink != 1):
            raise PermissionError(f"Unsafe queue file: {path.name}")
        yield fd
    finally:
        os.close(fd)


@contextmanager
def lock(path, *, blocking=True):
    import fcntl

    with private_file(path, os.O_RDWR | os.O_CREAT) as fd:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | (0 if blocking else fcntl.LOCK_NB))
        except BlockingIOError:
            yield None
        else:
            yield fd


def parse_time(value):
    from .providers.common import timestamp

    normalized = timestamp(value) if isinstance(value, str) else None
    return datetime.fromisoformat(normalized) if normalized else None


def valid_argv(argv):
    return (isinstance(argv, list) and bool(argv) and isinstance(argv[0], str)
            and bool(argv[0].strip())
            and all(isinstance(arg, str) and "\0" not in arg for arg in argv))


def validate_jobs(jobs):
    if not isinstance(jobs, list):
        raise ValueError("Invalid queue state")
    ids = set()
    for job in jobs:
        try:
            job_id = job["id"]
            condition(job["when"])
            if (not re.fullmatch(r"[0-9a-f]{32}", job_id) or job_id in ids
                    or job["provider"] not in PROVIDERS or job["state"] not in STATES
                    or not valid_argv(job["argv"]) or not os.path.isabs(job["cwd"])
                    or "\0" in job["cwd"]
                    or job["result"] not in (None, "succeeded", "failed", "launch-error", "interrupted")
                    or (job["exit_code"] is not None and type(job["exit_code"]) is not int)
                    or (job["reset_at"] is not None and parse_time(job["reset_at"]) is None)):
                raise ValueError
            ids.add(job_id)
        except (argparse.ArgumentTypeError, KeyError, TypeError, ValueError) as exc:
            raise ValueError("Invalid queue entry") from exc
    return jobs


def read_jobs(root):
    try:
        with private_file(root / "jobs.json", os.O_RDONLY) as fd:
            with os.fdopen(fd, encoding="utf-8", closefd=False) as handle:
                return validate_jobs(json.load(handle))
    except FileNotFoundError:
        return []


def save_jobs(root, jobs):
    atomic_json(root / "jobs.json", jobs)
    # Persist the rename before dispatch so a crash cannot restore a pending job.
    fd = os.open(root, os.O_DIRECTORY | os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def read_snapshot():
    try:
        with private_file(data_path("snapshot.json"), os.O_RDONLY) as fd:
            with os.fdopen(fd, encoding="utf-8", closefd=False) as handle:
                value = json.load(handle)
    except (OSError, ValueError, RecursionError):
        return []
    if isinstance(value, dict) and value.get("schema") == 1 and isinstance(value.get("providers"), list):
        return value["providers"]
    return []


def observation(providers, provider, now):
    for record in providers:
        if isinstance(record, dict) and record.get("id") == provider:
            break
    else:
        return None
    captured = parse_time(record.get("captured_at"))
    if (record.get("state") != "OK" or record.get("stale") or captured is None
            or not timedelta(0) <= now - captured <= MAX_AGE):
        return None
    windows = []
    raw_windows = record.get("windows")
    if not isinstance(raw_windows, list):
        return None
    for item in raw_windows:
        if not isinstance(item, dict):
            return None
        if item.get("kind") not in ("session", "weekly"):
            continue
        pool = item.get("pool", {"id": "main"})
        if not isinstance(pool, dict) or pool.get("id") != "main":
            continue
        if item.get("hidden_by_default") and item.get("raw_label"):
            continue
        used = item.get("used_percent")
        raw_reset = item.get("resets_at")
        reset = parse_time(raw_reset)
        if (type(used) not in (int, float) or not 0 <= used <= 100
                or item.get("estimated") or item.get("stale")
                or (raw_reset is not None and (reset is None or reset <= captured))):
            return None
        windows.append((used, reset))
    return (captured, windows) if windows else None


def reset_target(windows):
    full = [reset for used, reset in windows if used == 100]
    if full:
        return None if None in full else max(full)
    return min((reset for _, reset in windows if reset is not None), default=None)


def eligibility(job, current, now):
    """Return whether the job can run and the next estimated eligibility time."""
    if current is None:
        return False, None
    captured, windows = current
    target = parse_time(job["reset_at"])
    threshold = 100 if job["when"] == "reset" else int(job["when"][8:])
    blockers = [reset for used, reset in windows
                if used >= threshold or (reset is not None and reset <= now)]
    if job["when"] == "reset":
        target = target or reset_target(windows)
        if target is None or captured < target:
            blockers.append(target)
    if not blockers:
        return True, now.isoformat()
    if None in blockers:
        return False, None
    latest = max(blockers)
    return False, latest.isoformat() if latest > now else None


def make_job(args):
    argv = args.argv[1:]
    now = datetime.now(timezone.utc)
    current = observation(read_snapshot(), args.provider, now) if args.when == "reset" else None
    target = reset_target(current[1]) if current else None
    return {"id": uuid4().hex, "argv": argv, "cwd": os.getcwd(), "provider": args.provider,
            "when": args.when, "reset_at": target.isoformat() if target else None,
            "state": "pending", "result": None, "exit_code": None}


def list_jobs(summary):
    try:
        jobs = read_jobs(queue_dir())
    except FileNotFoundError:
        jobs = []
    counts = dict.fromkeys(STATES, 0)
    now = datetime.now(timezone.utc)
    providers = read_snapshot() if any(job["state"] == "pending" for job in jobs) else []
    estimates = []
    for job in jobs:
        counts[job["state"]] += 1
        job["next_at"] = None
        if job["state"] == "pending":
            current = observation(providers, job["provider"], now)
            _, job["next_at"] = eligibility(job, current, now)
            if job["next_at"]:
                estimates.append(job["next_at"])
    if summary:
        fields = ("id", "provider", "state", "result", "exit_code", "next_at")
        jobs = [{key: job[key] for key in fields} for job in jobs]
    print(json.dumps({"counts": counts, "next_at": min(estimates, default=None), "jobs": jobs}))
    return 0


def recover_jobs(root):
    with lock(root / "state.lock"):
        jobs = read_jobs(root)
        interrupted = [job for job in jobs if job["state"] == "running"]
        for job in interrupted:
            job.update(state="finished", result="interrupted", exit_code=None)
        if interrupted:
            save_jobs(root, jobs)
        return [job["id"] for job in jobs if job["state"] == "pending"]


def claim(root, job_id):
    with lock(root / "state.lock"):
        jobs = read_jobs(root)
        job = next((job for job in jobs if job["id"] == job_id and job["state"] == "pending"), None)
        if job is None:
            return None
        now = datetime.now(timezone.utc)
        current = observation(read_snapshot(), job["provider"], now)
        ready, _ = eligibility(job, current, now)
        target = (reset_target(current[1])
                  if current and job["when"] == "reset" and job["reset_at"] is None else None)
        if target:
            job["reset_at"] = target.isoformat()
        if ready:
            job["state"] = "running"
        if ready or target:
            save_jobs(root, jobs)
        return job if ready else None


def finish(root, job, result, exit_code):
    with lock(root / "state.lock"):
        jobs = read_jobs(root)
        active = next(item for item in jobs if item["id"] == job["id"])
        active.update(state="finished", result=result, exit_code=exit_code)
        save_jobs(root, jobs)


def working_directory_error(cwd):
    try:
        info = os.lstat(Path(cwd))
    except OSError as exc:
        return f"working directory unavailable (errno {exc.errno})"
    if not stat.S_ISDIR(info.st_mode):
        return "working directory is not a directory or is a symbolic link"
    if info.st_uid != os.getuid():
        return "working directory belongs to another user"
    if info.st_mode & 0o022:
        return "working directory is writable by group or others"
    return None


def execute(root, job, worker_fd):
    reason = working_directory_error(job["cwd"])
    if reason:
        print(f"Queue job {job['id']} could not start: {reason}.", file=sys.stderr)
        finish(root, job, "launch-error", None)
        return
    try:
        # The child keeps the worker locked if the dispatching Python process dies.
        completed = subprocess.run(job["argv"], cwd=job["cwd"], stdin=subprocess.DEVNULL,
                                   shell=False, pass_fds=(worker_fd,), check=False)
    except OSError as exc:
        print(f"Queue job {job['id']} could not start (errno {exc.errno}).", file=sys.stderr)
        finish(root, job, "launch-error", None)
    else:
        code = completed.returncode
        finish(root, job, "succeeded" if code == 0 else "failed", code)


def run_due(root):
    with lock(root / "worker.lock", blocking=False) as worker_fd:
        if worker_fd is None:
            return 0
        for job_id in recover_jobs(root):
            job = claim(root, job_id)
            if job is not None:
                execute(root, job, worker_fd)
    return 0


def dispatch(args, parser):
    if not sys.platform.startswith("linux"):
        parser.exit(1, "The command queue is available on Linux.\n")
    action = args.queue_command
    try:
        if action == "list":
            return list_jobs(args.summary)
        if action == "add" and (args.argv[:1] != ["--"] or not valid_argv(args.argv[1:])):
            parser.error("queue add requires -- followed by an executable and its arguments")
        root = queue_dir(create=True)
        if action == "run-due":
            return run_due(root)
        with lock(root / "state.lock"):
            jobs = read_jobs(root)
            if action == "add":
                job = make_job(args)
                jobs.append(job)
            else:
                job = next((job for job in jobs if job["id"] == args.id), None)
                if job is None or job["state"] == "running":
                    raise ValueError("Only an existing pending or finished job can be removed")
                jobs.remove(job)
            save_jobs(root, jobs)
        print(job["id"])
        return 0
    except (OSError, ValueError, RecursionError) as exc:
        parser.exit(1, f"Queue: {exc}\n")
    except KeyboardInterrupt:
        return 130
