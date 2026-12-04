"""One-line quota output for editor and terminal status bars."""
from __future__ import annotations

import argparse
import json
import os
import sys
from datetime import datetime, timezone

from .claude_observation import MAX_HOOK_INPUT, parse_claude_limits
from .numbers import number
from .paths import data_path, read_json_store

SUPPORTED = ("claude", "codex", "gemini")
MAX_AGE_SECONDS = 10 * 60  # Same age threshold as the desktop panel reader.


def cli(argv):
    parser = argparse.ArgumentParser(prog="quotacore statusline")
    parser.add_argument("--provider", default=",".join(SUPPORTED), help="comma-separated list of claude, codex, gemini")
    parser.add_argument("--format", choices=("plain", "json", "powerline"), default="plain")
    parser.add_argument("--no-color", action="store_true", help="disable ANSI colors")
    args = parser.parse_args(argv)
    providers = tuple(dict.fromkeys(part.strip() for part in args.provider.split(",")))
    if any(provider not in SUPPORTED for provider in providers):
        parser.error("--provider must be a comma-separated list of claude, codex, gemini")
    return run(providers, args.format, args.no_color)


def _claude_input():
    if sys.stdin is None or sys.stdin.isatty():
        return {}
    try:
        raw = getattr(sys.stdin, "buffer", sys.stdin).read(MAX_HOOK_INPUT + 1)
        if len(raw) <= MAX_HOOK_INPUT:
            return parse_claude_limits(json.loads(raw.decode("utf-8") if isinstance(raw, bytes) else raw)) or {}
    except (OSError, ValueError, RecursionError):
        pass  # The snapshot is the fallback for unusable stdin.
    return {}


def _epoch(value):
    if not isinstance(value, str):
        return None
    try:
        stamp = datetime.fromisoformat(value.replace("Z", "+00:00"))
        return stamp.timestamp() if stamp.tzinfo else None
    except (ValueError, OverflowError, OSError):
        return None


def _window(kind, used, stale, reset, now):
    return {"kind": kind, "used_percent": used,
            "stale": bool(stale or (reset is not None and reset <= now))}


def _snapshot_windows(record, generated, now):
    windows = record.get("windows")
    cached = record.get("stale") or record.get("state") == "STALE"
    if not isinstance(windows, list) or not (cached or record.get("state") in ("OK", "RATE_LIMITED")):
        return {}
    captured = _epoch(record.get("captured_at"))
    old = any(now - stamp > MAX_AGE_SECONDS for stamp in (generated, captured) if stamp is not None)
    result = {}
    for window in windows:
        if not isinstance(window, dict) or window.get("hidden_by_default"):
            continue
        kind = window.get("kind")
        pool = window.get("pool")
        if kind not in ("session", "weekly") or isinstance(pool, dict) and pool.get("id") not in (None, "main"):
            continue
        used = window.get("used_percent")
        if type(used) not in (int, float) or not 0 <= used <= 100:
            continue
        projected = _window(kind, used, old or cached or window.get("stale"), _epoch(window.get("resets_at")), now)
        if window.get("estimated"):
            projected.update(used_percent=None, stale=True)
        if kind not in result or result[kind]["used_percent"] is None:
            result[kind] = projected
    return result


def _rows(snapshot, observation, providers, now):
    records = snapshot.get("providers")
    records = {record["id"]: record for record in records
               if isinstance(record, dict) and record.get("id") in SUPPORTED} if isinstance(records, list) else {}
    generated = _epoch(snapshot.get("generated_at"))
    for provider in providers:
        windows = _snapshot_windows(records.get(provider, {}), generated, now)
        if provider == "claude":
            for kind, field in (("session", "five"), ("weekly", "seven")):
                if field in observation:
                    windows[kind] = _window(kind, observation[field], False, number(observation.get(field + "_reset")), now)
            kinds = ("session", "weekly")
        else:
            kinds = ("session",) if "session" in windows or "weekly" not in windows else ("weekly",)
        yield {"id": provider, "windows": [windows.get(kind) or _window(kind, None, False, None, now) for kind in kinds]}


def run(providers, format, no_color):
    observation = _claude_input() if "claude" in providers else {}
    try:
        snapshot = read_json_store(data_path("snapshot.json"))
    except (OSError, ValueError, RecursionError):
        snapshot = {}
    rows = list(_rows(snapshot, observation, providers, datetime.now(timezone.utc).timestamp()))
    stale = any(window["stale"] for row in rows for window in row["windows"])
    color = format == "powerline" and not no_color and "NO_COLOR" not in os.environ and sys.stdout.isatty()
    parts = []
    for row in rows:
        for window in row["windows"]:
            used = window["used_percent"]
            pct = "?" if used is None else f"{used:.0f}%"
            if color and used is not None and used >= 50:
                pct = f"\x1b[{31 if used >= 80 else 33}m{pct}\x1b[0m"
            label = ("5h" if window["kind"] == "session" else "7d") if row["id"] == "claude" else row["id"]
            parts.append(f"{label} {pct}")
    if stale:
        parts.append("stale")
    separator = " \ue0b0 " if format == "powerline" else " · "
    line = separator.join(parts)
    if format == "json":
        line = json.dumps({"text": line, "stale": stale, "providers": rows}, separators=(",", ":"))
    if hasattr(sys.stdout, "buffer"):
        sys.stdout.buffer.write((line + "\n").encode("utf-8"))
    else:
        print(line)
    return 0
