"""Runs the Python and Rust cores in identical isolated homes and compares everything they produce."""
from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
NOW = 1893448800.25  # 2029-12-31 22:00 UTC, shortly before the resets in the provider fixtures.
STATE = ".local/state/quotacore/"
CONFIG = ".config/quotacore/"
MTIME = 1893440000
PROGRAMS = {
    "claude": "echo '2.1.99 (Claude Code)'",
    "gh": "echo fixture-token",
    "codex": 'read -r a; read -r b; read -r c; read -r d; cat "$HOME/fixture/codex.jsonl"; exec sleep 5',
    "agy": 'cat "$HOME/fixture/agy.json"',
}
IGNORED_HEADERS = {"host", "connection", "accept-encoding", "content-length", "transfer-encoding"}


TRACEBACKS: list[str] = []


@dataclass
class Case:
    name: str
    steps: list                                      # arguments, or (arguments, stdin)
    files: dict = field(default_factory=dict)        # path below HOME -> str, bytes or JSON value
    http: dict = field(default_factory=dict)         # "host/path" -> (status, headers, body), or a function of the path
    env: dict = field(default_factory=dict)
    programs: tuple = ("claude", "gh", "codex", "agy")
    wait: str | None = None                          # file a background worker writes last
    ids: bool = False                                # replace random identifiers
    known: str | None = None                         # documented difference: only exit codes are compared


class Server(ThreadingHTTPServer):
    daemon_threads = True
    replies: dict = {}
    requests: list = []


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def answer(self):
        size = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(size).decode("utf-8", "replace")
        headers = sorted((k.lower(), v) for k, v in self.headers.items() if k.lower() not in IGNORED_HEADERS)
        self.server.requests.append((self.command, self.path, headers, body))
        path = self.path[1:]
        reply = self.server.replies.get(path) or self.server.replies.get(path.split("?")[0]) or (404, {}, b"{}")
        status, headers, payload = reply(self.path) if callable(reply) else reply
        payload = payload if isinstance(payload, bytes) else json.dumps(payload).encode()
        self.send_response(status)
        for name, value in {"Content-Length": str(len(payload)), **headers}.items():
            self.send_header(name, value)
        self.end_headers()
        try:
            self.wfile.write(payload)
        except OSError:
            pass

    do_GET = do_POST = answer


def write(path: Path, content, mode=0o600):
    path.parent.mkdir(parents=True, exist_ok=True)
    if not isinstance(content, (bytes, str)):
        content = json.dumps(content)
    path.write_bytes(content.encode() if isinstance(content, str) else content)
    path.chmod(mode)
    os.utime(path, (MTIME, MTIME))


def snapshot(home: Path) -> dict:
    result = {}
    for path in sorted(home.rglob("*")):
        name = str(path.relative_to(home))
        if name.startswith(("fixture", "bin", "run/")) or path.is_dir():
            continue
        # Lock files are created on demand; only their presence differs in timing.
        if name.endswith("lock"):
            continue
        result[name] = (oct(path.lstat().st_mode & 0o777), path.read_bytes())
    return result


def run(case: Case, command: list[str], home: Path, server: Server, extra: dict) -> dict:
    shutil.rmtree(home, ignore_errors=True)
    home.mkdir(mode=0o700)
    (home / "run").mkdir(mode=0o700)
    for name in case.programs:
        write(home / "bin" / name, f"#!/bin/sh\n{PROGRAMS[name]}\n", 0o755)
    for name, content in case.files.items():
        write(home / name, content)
    server.replies, server.requests = case.http, []
    env = {"HOME": str(home), "PATH": f"{home}/bin:/usr/bin:/bin", "LANG": "C.UTF-8", "TZ": "Europe/Paris",
           "XDG_RUNTIME_DIR": str(home / "run"), "PYTHONUTF8": "1", "PYTHONDONTWRITEBYTECODE": "1",
           "QUOTACORE_TEST_NOW": repr(NOW), "QUOTACORE_TEST_HTTP": f"http://127.0.0.1:{server.server_port}",
           **extra, **case.env}
    outputs = []
    for step in case.steps:
        arguments, stdin = step if isinstance(step, tuple) else (step, "")
        try:
            done = subprocess.run([*command, *arguments], input=stdin.encode(), capture_output=True, env=env, cwd=home, timeout=60)
            outputs.append((done.returncode, done.stdout.decode("utf-8", "replace"), done.stderr.decode("utf-8", "replace")))
        except subprocess.TimeoutExpired:
            outputs.append(("timeout", "", ""))
    deadline = time.monotonic() + 8
    while case.wait and not (home / case.wait).exists() and time.monotonic() < deadline:
        time.sleep(0.05)
    if case.wait:
        time.sleep(0.3)
    return {"outputs": outputs, "files": snapshot(home), "requests": sorted(server.requests)}


def differences(case: Case, python: dict, rust: dict) -> list[str]:
    clean = (lambda text: re.sub(r"[0-9a-f]{32}", "ID", text)) if case.ids else (lambda text: text)
    found = []
    for step, old, new in zip(case.steps, python["outputs"], rust["outputs"]):
        if new[0] == 101:
            found.append(f"{step}: rust panicked\n  {new[2][-600:]}")
        timed_out = [side for side, result in (("python", old), ("rust", new)) if result[0] == "timeout"]
        if timed_out:
            found.append(f"{step}: timeout ({', '.join(timed_out)})")
            continue
        # A traceback is a Python defect, not a contract. It is counted, and only the outputs are ignored.
        if "Traceback (most recent call last)" in old[2]:
            TRACEBACKS.append(case.name)
            continue
        if old[0] != new[0]:
            found.append(f"{step}: exit code {old[0]} -> {new[0]}\n  python stderr: {old[2][-600:]}\n  rust stderr:   {new[2][-600:]}")
        # Error texts may differ, but not the line that has to be repaired by hand.
        broken = [re.findall(r"quota history at line \d+", result[2]) for result in (old, new)]
        if broken[0] != broken[1]:
            found.append(f"{step}: broken history line {broken[0]} -> {broken[1]}")
        if not case.known and clean(old[1]) != clean(new[1]):
            found.append(f"{step}: stdout\n{first_difference(clean(old[1]), clean(new[1]))}")
    if case.known:
        return found
    for name in sorted(python["files"].keys() | rust["files"].keys()):
        old, new = python["files"].get(name), rust["files"].get(name)
        if old is None or new is None:
            found.append(f"{name}: only written by {'rust' if old is None else 'python'}")
            continue
        if old[0] != new[0]:
            found.append(f"{name}: mode {old[0]} -> {new[0]}")
        texts = [clean(value[1].decode("utf-8", "replace")) for value in (old, new)]
        if texts[0] != texts[1]:
            found.append(f"{name}:\n{first_difference(*texts)}")
    # Counted per request, so a missing call cannot hide behind a repeated one.
    old, new = (Counter(map(repr, side["requests"])) for side in (python, rust))
    for side, extra in (("python", old - new), ("rust", new - old)):
        found.extend(f"request only from {side}, {count}x: {request}" for request, count in extra.items())
    return found


def first_difference(old: str, new: str) -> str:
    at = next((i for i, (a, b) in enumerate(zip(old, new)) if a != b), min(len(old), len(new)))
    start = max(0, at - 120)
    return f"  python: {old[start:at + 160]!r}\n  rust:   {new[start:at + 160]!r}"


def main(cases: list[Case], binary: str, jobs: int = 4) -> int:
    if not cases:
        print("No parity cases selected", file=sys.stderr)
        return 1
    root = Path(tempfile.mkdtemp(prefix="quotacore-parity-"))
    local = threading.local()
    counter = iter(range(1000))
    lock = threading.Lock()

    def compare(case):
        if not hasattr(local, "server"):
            with lock:
                local.home = root / f"w{next(counter)}"
            local.server = Server(("127.0.0.1", 0), Handler)
            threading.Thread(target=local.server.serve_forever, daemon=True).start()
        shim = f"{REPO / 'tests/parity/shim'}:{REPO}"
        python = run(case, [sys.executable, "-m", "quotacore"], local.home, local.server, {"PYTHONPATH": shim})
        rust = run(case, [binary], local.home, local.server, {})
        return case, differences(case, python, rust)

    failed = 0
    try:
        with ThreadPoolExecutor(jobs) as pool:
            for case, found in pool.map(compare, cases):
                if found:
                    failed += 1
                    if failed <= int(os.environ.get("PARITY_SHOW", "12")):
                        print(f"DIFF {case.name}")
                        print("\n".join("  " + line for line in "\n".join(found[:4]).splitlines()))
                    else:
                        print(f"DIFF {case.name}: {found[0][:90]!r}")
    finally:
        shutil.rmtree(root, ignore_errors=True)
    if TRACEBACKS:
        print(f"{len(TRACEBACKS)} commands ended with a Python traceback in: {', '.join(sorted(set(TRACEBACKS))[:20])}")
    print(f"{len(cases) - failed} of {len(cases)} cases match")
    return 1 if failed else 0
