"""Best-effort statusline hooks that write atomic observation snapshots."""
from __future__ import annotations

import json
import os
import sys
import threading
import time
from datetime import datetime, timezone
from typing import Any

from .paths import atomic_json, data_path, file_lock, read_json_store
from .numbers import number
from .schema import timestamp


def _claude(payload: Any) -> dict[str, Any] | None:
    if not isinstance(payload, dict):
        return None
    limits = payload.get("rate_limits")
    if not isinstance(limits, dict):
        return None
    output: dict[str, Any] = {"epoch": datetime.now(timezone.utc).timestamp()}
    for source, target in (("five_hour", "five"), ("seven_day", "seven")):
        value = limits.get(source)
        if not isinstance(value, dict):
            continue
        pct = value.get("used_percentage")
        if isinstance(pct, (int, float)) and not isinstance(pct, bool) and 0 <= pct <= 100:
            output[target] = float(pct)
            reset = value.get("resets_at")
            if isinstance(reset, (int, float)) and timestamp(reset) is not None:
                output[target + "_reset"] = float(reset)
    return output if "five" in output or "seven" in output else None


def _agy(payload: Any) -> dict[str, Any] | None:
    from .providers.gemini import windows_from_usage

    if not isinstance(payload, dict):
        return None
    checked_at = datetime.now(timezone.utc).isoformat()
    windows, plan = windows_from_usage(payload)
    if not windows:
        quota = payload.get("quota")
        if isinstance(quota, dict):
            buckets = {key: {"id": key, **(value if isinstance(value, dict) else {})} for key, value in quota.items()}
            groups = []
            for prefix, name in (("gemini", "Gemini Models"), ("3p", "Claude and GPT models")):
                group = []
                for duration in ("weekly", "5h"):
                    key = f"{prefix}-{duration}"
                    if key in buckets and "window" not in buckets[key]:
                        group.append({**buckets.pop(key), "window": duration})
                if group:
                    groups.append({"name": name, "buckets": group})
            legacy = {"buckets": list(buckets.values())}
            if buckets and (not groups or groups[0]["name"] != "Gemini Models"):
                groups.insert(0, legacy)
                buckets.clear()
            windows, plan = windows_from_usage({"command": {"data": {"groups": groups, "plan_tier": payload.get("plan_tier")}}})
            if buckets:
                # Preserve legacy labels and duration inference alongside the named pools.
                legacy_windows, _ = windows_from_usage({"command": {"data": {"groups": [legacy]}}})
                windows.extend(legacy_windows)
    if not windows:
        return None
    return {"checked_at": checked_at, "plan": plan, "windows": windows}


def claude_windows(observation: dict[str, Any]):
    return [
        {"id": key, "kind": kind, "used_percent": observation[key],
         "resets_at": timestamp(observation.get(key + "_reset"))}
        for key, kind in (("five", "session"), ("seven", "weekly")) if key in observation
    ]


def _write_claude_observation(result: dict[str, Any]):
    from .forecast import append_samples

    path = data_path("claude-observation.json")
    with file_lock(path):
        try:
            previous_epoch = number(read_json_store(path).get("epoch"))
        except (ValueError, RecursionError):
            previous_epoch = None
        if previous_epoch is not None and result["epoch"] < previous_epoch <= time.time():
            return
        atomic_json(path, result)
        provider = {"id": "claude", "state": "OK", "captured_at": timestamp(result["epoch"]),
                    "windows": claude_windows(result)}
        return append_samples([provider], datetime.fromtimestamp(result["epoch"], timezone.utc))


MAX_HOOK_INPUT = 1024 * 1024
MAX_CHAIN_OUTPUT = 64 * 1024
CHAIN_TIMEOUT = 5


def _chain(command, raw: bytes | str, *, shell: bool = False) -> tuple[int, bytes]:
    """Drain output with a strict cap; bound input writes and runtime too."""
    import signal
    import subprocess

    process = subprocess.Popen(command, shell=shell, stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                               start_new_session=os.name != "nt",
                               creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    output = bytearray()
    overflow = threading.Event()
    def stop():
        try:
            if os.name != "nt": os.killpg(process.pid, signal.SIGKILL)
            else: process.kill()
        except OSError: pass
    def read():
        try:
            while True:
                chunk = process.stdout.read(4096)
                if not chunk: break
                if len(output) + len(chunk) > MAX_CHAIN_OUTPUT:
                    overflow.set()
                    stop()
                    break
                output.extend(chunk)
        except (OSError, ValueError): pass
    def write():
        try:
            try:
                process.stdin.write(raw.encode("utf-8") if isinstance(raw, str) else raw)
            finally:
                process.stdin.close()
        except (OSError, ValueError): pass
    reader = threading.Thread(target=read, daemon=True)
    writer = threading.Thread(target=write, daemon=True)
    try:
        reader.start()
        writer.start()
        code = process.wait(timeout=CHAIN_TIMEOUT)
        reader.join(timeout=max(0.1, CHAIN_TIMEOUT / 10))
        writer.join(timeout=max(0.1, CHAIN_TIMEOUT / 10))
        if reader.is_alive() or writer.is_alive():
            stop()
            return 124, b""
        return (125, b"") if overflow.is_set() else (code, bytes(output))
    except subprocess.TimeoutExpired:
        stop()
        process.wait(timeout=2)
        return 124, b""
    finally:
        stop()  # also clean up children left behind by a successful Unix command
        if reader.ident is not None:
            reader.join(timeout=0.5)
        if writer.ident is not None:
            writer.join(timeout=0.5)
        if not reader.is_alive(): process.stdout.close()
        if writer.ident is None:
            process.stdin.close()
            process.wait(timeout=2)


def run_hook(provider: str, chain: list[str] | None = None, *, chain_shell: str | None = None) -> int:
    raw = b""
    try:
        data = getattr(sys.stdin, "buffer", sys.stdin).read(MAX_HOOK_INPUT + 1)
        raw = data.encode("utf-8", errors="surrogateescape") if isinstance(data, str) else data
        if len(raw) > MAX_HOOK_INPUT:
            return 125
        payload = json.loads(raw.decode("utf-8"))
        result = _claude(payload) if provider == "claude" else _agy(payload)
        if result:
            if provider == "claude":
                _write_claude_observation(result)
            else:
                from .providers.gemini import snapshot_path, write_snapshot
                write_snapshot(snapshot_path(), result)
    except Exception:
        pass
    if chain or chain_shell:
        if chain is not None and (not isinstance(chain, list) or not chain or not all(isinstance(x, str) for x in chain)):
            return 2
        try:
            code, output = _chain(chain_shell if chain_shell else chain, raw, shell=bool(chain_shell))
            if hasattr(sys.stdout, "buffer"):
                sys.stdout.buffer.write(output)
                sys.stdout.buffer.flush()
            else:
                sys.stdout.write(output.decode("utf-8", errors="replace"))
                sys.stdout.flush()
            return code
        except Exception:
            return 0
    return 0
