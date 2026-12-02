"""Private rolling quota samples and time-to-limit projections."""
from __future__ import annotations

import json
from datetime import datetime, timedelta, timezone
from math import isfinite

from .numbers import number
from .pace import _date, window_length
from .paths import atomic_file, data_path, file_lock

SAMPLE_FILE = "usage-samples.jsonl"
MAX_BYTES = 512 * 1024
MAX_AGE = 8 * 86400
RECENT_AGE = 90 * 60
MAX_MINUTES = 30 * 1440
CLAUDE_ALIASES = {"fiveHour": "five", "five_hour": "five",
                  "sevenDay": "seven", "seven_day": "seven"}


def _objects(value):
    return (item for item in value if isinstance(item, dict)) if isinstance(value, list) else ()


def _key(provider, window):
    if provider == "claude" and isinstance(window, str):
        window = CLAUDE_ALIASES.get(window, window)
    return provider, window


def _sample_number(value):
    return number(value) if type(value) in (int, float) else None


def _usable(provider, window):
    return provider.get("state") == "OK" and not provider.get("stale") and not window.get("hidden_by_default")


def _sample_lines(path, cutoff):
    try:
        with path.open("rb") as handle:
            for raw in handle:
                try:
                    row = json.loads(raw.decode("utf-8"))
                except (ValueError, RecursionError):
                    continue
                if not isinstance(row, dict):
                    continue
                stamp = _sample_number(row.get("t"))
                if (stamp is not None and stamp >= cutoff
                        and isinstance(row.get("p"), str) and isinstance(row.get("w"), str)
                        and _sample_number(row.get("u")) is not None and _date(row.get("r"))):
                    yield row, raw.rstrip(b"\r\n") + b"\n"
    except FileNotFoundError:
        return


def read_samples(now):
    """Return recent samples, or None when the store cannot be read."""
    try:
        return [row for row, _ in _sample_lines(data_path(SAMPLE_FILE), now.timestamp() - RECENT_AGE)]
    except OSError:
        return None


def _retained(lines):
    size = 0
    for row, raw in reversed(lines):
        size += len(raw)
        if size > MAX_BYTES:
            break
        yield row, raw


def append_samples(providers, now):
    """Prune and append under one lock; return the retained recent samples."""
    try:
        stamp = now.timestamp()
        incoming = []
        for provider in _objects(providers):
            pid = provider.get("id")
            for window in _objects(provider.get("windows")):
                wid, reset = window.get("id"), window.get("resets_at")
                used = _sample_number(window.get("used_percent"))
                if (_usable(provider, window) and isinstance(pid, str) and isinstance(wid, str)
                        and used is not None and _date(reset)):
                    incoming.append({"t": stamp, "p": pid, "w": wid, "u": used, "r": reset})
        path = data_path(SAMPLE_FILE)
        if not incoming and not path.exists():
            return []
        with file_lock(path):
            previous = list(_sample_lines(path, stamp - MAX_AGE))
            keys = {(row["p"], row["w"], row["u"], row["r"]) for row, _ in previous
                    if 0 <= stamp - row["t"] < 60}
            lines = previous.copy()
            for row in incoming:
                key = (row["p"], row["w"], row["u"], row["r"])
                if key not in keys:
                    raw = json.dumps(row, separators=(",", ":"), ensure_ascii=True).encode() + b"\n"
                    if len(raw) <= MAX_BYTES:
                        lines.append((row, raw))
                        keys.add(key)
            lines.sort(key=lambda item: item[0]["t"])
            retained = list(reversed(list(_retained(lines))))
            if retained != previous or path.stat().st_size != sum(len(raw) for _, raw in retained):
                with atomic_file(path, "wb") as handle:
                    handle.writelines(raw for _, raw in retained)
            return [row for row, _ in retained if stamp - RECENT_AGE <= row["t"] <= stamp]
    except Exception:
        # Sampling must not interrupt a snapshot or observation write.
        return None


def _recent_rate(key, used, reset, now, samples):
    cutoff = now - RECENT_AGE
    earliest = None
    for row in samples:
        if not isinstance(row, dict) or _key(row.get("p"), row.get("w")) != key:
            continue
        stamp = _sample_number(row.get("t"))
        if stamp is None or not cutoff <= stamp <= now or (earliest and stamp >= earliest[0]):
            continue
        prior_reset = _date(row.get("r"))
        prior_used = _sample_number(row.get("u"))
        if prior_reset and prior_used is not None and 0 <= prior_used <= 100 and abs((prior_reset - reset).total_seconds()) <= 60:
            earliest = stamp, prior_used
    if earliest:
        span, delta = now - earliest[0], used - earliest[1]
        if span >= 600 and delta >= 1:
            return delta / span
    return None


def calculate_forecast(provider, window, *, now, samples=()):
    """Project one window from its current usage and optional sample records."""
    if samples is None or not _usable(provider, window):
        return None
    used = _sample_number(window.get("used_percent"))
    reset = _date(window.get("resets_at"))
    length = window_length(window)
    if used is None or not 0 < used < 100 or reset is None or not length:
        return None
    now = now.astimezone(timezone.utc) if now.tzinfo else now.replace(tzinfo=timezone.utc)
    remaining = (reset - now).total_seconds()
    if remaining <= 0:
        return None
    length *= 60
    elapsed = max(0, length - remaining)
    expected = 100 * elapsed / length
    rate = _recent_rate(_key(provider.get("id"), window.get("id")), used, reset, now.timestamp(), samples)
    method = "recent"
    if rate is None:
        if elapsed < max(600, length * .05, 86400 if length >= 86400 else 0):
            return None
        rate, method = used / elapsed, "window_avg"
    if rate <= 0 or not isfinite(rate):
        return None
    seconds = (100 - used) / rate
    will_last = seconds >= remaining
    minutes = min(MAX_MINUTES, seconds / 60)
    return {
        "method": method,
        "rate_per_hour": rate * 3600,
        "minutes_to_limit": round(minutes) if not will_last else None,
        "exhausts_at": (now + timedelta(minutes=minutes)).isoformat() if not will_last else None,
        "will_last": will_last,
        "projected_at_reset": round(min(999, used + rate * remaining)),
        "pace_expected": expected,
        "pace_delta": round(used - expected, 1),
        "computed_at": now.isoformat(),
    }


def _snapshot_windows(snapshot, transform):
    """Copy the snapshot's window records before updating optional fields."""
    providers = snapshot.get("providers")
    if not isinstance(providers, list):
        return snapshot
    result = []
    for provider in providers:
        if isinstance(provider, dict) and isinstance(provider.get("windows"), list):
            provider = {**provider, "windows": [
                transform(provider, window.copy()) if isinstance(window, dict) else window
                for window in provider["windows"]
            ]}
        result.append(provider)
    return {**snapshot, "providers": result}


def attach_forecasts(snapshot, now, samples):
    def attach(provider, window):
        window.pop("forecast", None)
        value = calculate_forecast(provider, window, now=now, samples=samples)
        if value is not None:
            window["forecast"] = value
        return window

    return _snapshot_windows(snapshot, attach)


def snapshot_content(snapshot):
    def strip_clock(provider, window):
        forecast = window.get("forecast")
        if isinstance(forecast, dict):
            window["forecast"] = {k: v for k, v in forecast.items() if k != "computed_at"}
        return window

    return _snapshot_windows({k: v for k, v in snapshot.items() if k != "generated_at"}, strip_clock)
