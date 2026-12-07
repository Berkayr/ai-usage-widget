"""Reduce Codex rollout token events to daily and hourly totals."""
from __future__ import annotations

import json
import os
import time
from collections import defaultdict
from datetime import datetime, timezone
from hashlib import sha256
from itertools import chain
from pathlib import Path
from stat import S_ISREG

from .local_history import _open_usage_log, _window
from .numbers import is_uint64


def local_timezone_key():
    # Hash the rule source rather than saving a potentially private TZ path.
    if hasattr(time, "tzset"):
        if (tz := os.environ.get("TZ")) is not None:
            return sha256(b"TZ\0" + os.fsencode(tz)).hexdigest()
        try:
            return sha256(b"localtime\0" + Path("/etc/localtime").read_bytes()).hexdigest()
        except OSError:
            pass
    rules = (time.tzname, time.timezone, time.altzone, time.daylight)
    return sha256(repr(rules).encode("ascii", "backslashreplace")).hexdigest()


def _session_roots():
    homes = [Path.home() / ".codex"]
    if home := os.environ.get("CODEX_HOME"):
        homes.insert(0, Path(home).expanduser())
    return dict.fromkeys(home / folder for home in homes for folder in ("sessions", "archived_sessions"))


def _session_files(cutoff):
    sessions = defaultdict(list)
    for root in _session_roots():
        try:
            for path in root.rglob("rollout-*.jsonl"):
                try:
                    stat = path.stat()
                except OSError:
                    continue
                if not S_ISREG(stat.st_mode) or stat.st_mtime < cutoff.timestamp():
                    continue
                # The same rollout can be moved to the archive or mirrored across homes.
                rank = (stat.st_size, stat.st_mtime_ns)
                sessions[path.name].append((rank, path))
        except OSError:
            continue
    for copies in sessions.values():
        yield [path for _, path in sorted(copies, key=lambda copy: copy[0], reverse=True)]


def _token_total(info, field):
    usage = info.get(field)
    total = usage.get("total_tokens") if isinstance(usage, dict) else None
    return total if is_uint64(total) else None


def _rollout_events(path, now):
    previous_total = None
    last_only_stamps = set()
    try:
        with _open_usage_log(path) as handle:
            for line in handle:
                if b'"token_count"' not in line:
                    continue
                try:
                    row = json.loads(line)
                    payload = row.get("payload", {})
                    if row.get("type") != "event_msg" or payload.get("type") != "token_count":
                        continue
                    info = payload.get("info")
                    if not isinstance(info, dict):
                        continue
                    stamp = datetime.fromisoformat(row["timestamp"].replace("Z", "+00:00"))
                    if stamp.tzinfo is None:
                        stamp = stamp.replace(tzinfo=timezone.utc)
                    stamp = stamp.astimezone()
                    if stamp > now:
                        continue
                    total = _token_total(info, "total_token_usage")
                    last = _token_total(info, "last_token_usage")
                except (ValueError, TypeError, AttributeError, KeyError, OverflowError, RecursionError, OSError):
                    continue
                if total is not None:
                    # Rate-limit updates can repeat the same counters and last-turn usage.
                    if previous_total is not None and total <= previous_total:
                        continue
                    tokens = total - (previous_total or 0)
                    previous_total = total
                elif last is not None and stamp not in last_only_stamps:
                    last_only_stamps.add(stamp)
                    tokens = last
                    previous_total = (previous_total or 0) + last
                else:
                    continue
                yield stamp, tokens
    except OSError:
        return


def _session_events(copies, cutoff, now):
    for path in copies:
        events = ((stamp, tokens) for stamp, tokens in _rollout_events(path, now) if stamp >= cutoff)
        first = next(events, None)
        if first is not None:
            yield from chain((first,), events)
            return


def codex_local_history(now=None):
    now, cutoff = _window(now)
    daily = defaultdict(int)
    hourly = [0] * 24
    for copies in _session_files(cutoff):
        for stamp, tokens in _session_events(copies, cutoff, now):
            day = stamp.date()
            daily[day.isoformat()] += tokens
            if day == now.date():
                hourly[stamp.hour] += tokens
    today = now.date().isoformat()
    return {
        "computed_at": now.isoformat(),
        "timezone_key": local_timezone_key(),
        "daily": [{"date": day, "tokens": tokens, "source": "local", "partial": True}
                  for day, tokens in sorted(daily.items())],
        "today_hourly": hourly if today in daily else None,
    }
