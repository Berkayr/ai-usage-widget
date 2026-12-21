"""Daily peaks from local quota observations, with no account or log fields."""
from __future__ import annotations

import csv
import io
import hmac
import secrets
import json
import re
from collections import defaultdict
from datetime import date, datetime, timedelta
from statistics import mean
from typing import Any

from .numbers import number
from .paths import atomic_file, data_path, desktop_settings, file_lock, setting_enabled
from .providers import PROVIDERS
from .schema import canonical_window_id, identity_digest

HISTORY_DAYS = 180
FIELDS = ("date", "provider", "window", "peak_used_percent", "samples_count", "source")
SOURCE = "quota-samples"
MAX_DAILY_BYTES = 512 * 1024
CAPTURE_TAIL_SIZE = 16


def window_key(window, pool=None):
    if not isinstance(window, str):
        return None
    key = f"{pool}/{window}" if isinstance(pool, str) and pool != "main" else window
    # Adapter-supplied identifiers may be dynamic. Exclude free text and account identifiers.
    return key if re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_.:/+-]{0,127}", key) else None


def local_day(stamp):
    try:
        return datetime.fromtimestamp(stamp).date()
    except (ValueError, OverflowError, OSError):
        return None


def _valid_series(window):
    if not isinstance(window, str):
        return False
    base, separator, suffix = window.partition("~")
    return window_key(base) is not None and (not separator or re.fullmatch(r"[a-f0-9]{64}", suffix))


def _read_capture_tail(value, last_capture):
    # The first item is an inclusive replay floor, not necessarily a known sample.
    if not isinstance(value, list) or not 2 <= len(value) <= CAPTURE_TAIL_SIZE + 1:
        return None
    floor, *captures = value
    ordered = captures if floor is None else value
    if (all(type(stamp) in (int, float) and number(stamp) is not None for stamp in ordered)
            and all(a < b for a, b in zip(ordered, ordered[1:])) and captures[-1] == last_capture):
        return value
    return None


def daily_row(row, start, today):
    """Read only the fields used for history from a stored daily record."""
    try:
        day = date.fromisoformat(row["date"])
        provider, window = row["provider"], row["window"]
        peak, count = number(row["peak_used_percent"]), row["samples_count"]
    except (KeyError, TypeError, ValueError):
        return None
    if (start <= day <= today and isinstance(provider, str) and provider in PROVIDERS
            and _valid_series(window) and peak is not None and 0 <= peak <= 100
            and type(count) is int and count > 0):
        result: dict[str, Any] = dict(zip(FIELDS, (day.isoformat(), provider, window, peak, count, SOURCE)))
        if (stamp := number(row.get("last_capture"))) is not None:
            result["last_capture"] = stamp
            if (tail := _read_capture_tail(row.get("capture_tail"), stamp)) is not None:
                result["capture_tail"] = tail
        return result
    return None


def daily_key(sample):
    day = local_day(sample["t"])
    provider = sample["p"]
    pool, identity, account = (sample.get(key) for key in ("pool", "limit", "account_key"))
    window = canonical_window_id(provider, sample["w"])
    base = window_key(window, pool)
    if base and (identity or account or sample.get("captured") and ("/" in window or "/" in (pool or ""))):
        base += "~" + identity_digest(pool, window, identity, account)
    return day.isoformat() if day else None, provider, base


def fold_samples(daily, samples, today):
    """Index daily peaks by local date, provider and window/pool."""
    rows = {(row["date"], row["provider"], row["window"]): row for row in daily}
    cutoff = today - timedelta(days=HISTORY_DAYS - 1)
    for sample in samples:
        day = local_day(sample["t"])
        key = daily_key(sample)
        _, provider, window = key
        if day is None or not cutoff <= day <= today or provider not in PROVIDERS or not window:
            continue
        peak = sample["u"]
        if not 0 <= peak <= 100:
            continue
        previous = rows.get(key)
        tail = None
        if sample.get("captured"):
            stamp = sample["t"]
            # Old rollups have only a high-water mark, so their earlier coverage is unknown.
            prior = previous or {}
            floor, *captures = prior.get("capture_tail", [prior.get("last_capture")])
            if (floor is not None and stamp <= floor) or stamp in captures:
                continue
            # A time zone change can move an already stored reading to the next or previous date.
            beside = [rows.get(((day + timedelta(days=step)).isoformat(), provider, window), {}) for step in (-1, 1)]
            if any(stamp in row.get("capture_tail", [row.get("last_capture")]) for row in beside):
                continue
            captures = sorted([*captures, stamp])
            tail = [floor, *captures][-CAPTURE_TAIL_SIZE - 1:]
        rows[key] = dict(zip(FIELDS, (*key, max(peak, previous["peak_used_percent"]) if previous else peak,
                                     previous["samples_count"] + 1 if previous else 1, SOURCE)))
        if tail is not None:
            rows[key]["last_capture"] = tail[-1]
            rows[key]["capture_tail"] = tail
        elif previous and "last_capture" in previous:
            rows[key]["last_capture"] = previous["last_capture"]
            if "capture_tail" in previous:
                rows[key]["capture_tail"] = previous["capture_tail"]
    return sorted(rows.values(), key=lambda row: (row["date"], row["provider"], row["window"]), reverse=True)


def summarize(rows, today):
    """Summarize one provider using its highest sampled percentage on each day."""
    peaks = {}
    for row in rows:
        day = date.fromisoformat(row["date"])
        if day <= today:
            percent = row["peak_used_percent"]
            peaks[day] = max(peaks.get(day, percent), percent)
    if len(peaks) < 2:
        return None

    daily = [today - timedelta(days=i) for i in range(14)]
    measured = [day for day in daily if day in peaks]
    peak_day = max(measured, key=peaks.__getitem__, default=None)
    start = today - timedelta(days=today.weekday())
    previous_start = start - timedelta(days=7)
    this_week = [value for day, value in peaks.items() if day >= start]
    last_week = [value for day, value in peaks.items() if previous_start <= day < start]

    current = best = run = 0
    previous = None
    for day in sorted(day for day, peak in peaks.items() if peak > 0):
        run = run + 1 if previous is not None and (day - previous).days == 1 else 1
        best = max(best, run)
        if (today - day).days <= 1:
            current = run
        previous = day

    return {
        "as_of": today.isoformat(),
        "average": mean(peaks[day] for day in measured) if measured else None,
        "peak": {"date": peak_day.isoformat(), "used_percent": peaks[peak_day]} if peak_day else None,
        "today": peaks.get(today),
        "current_streak": current, "best_streak": best,
        "this_week": mean(this_week) if this_week else None,
        "last_week": mean(last_week) if last_week else None,
        "this_week_days": len(this_week), "last_week_days": len(last_week),
        "daily_peaks": [{"date": day.isoformat(), "used_percent": peaks.get(day)} for day in daily],
    }


def summaries(rows, today):
    by_provider = defaultdict(list)
    for row in rows:
        by_provider[row["provider"]].append(row)
    result = {}
    for provider, daily in by_provider.items():
        summary = summarize(daily, today)
        if summary is not None:
            result[provider] = summary
    return result


def _csv_cell(value):
    return "'" + value if isinstance(value, str) and value.startswith(("=", "+", "-", "@")) else value


def _private_rows(rows):
    if not rows:
        return rows
    path = data_path("history-export.key")
    with file_lock(path):
        try:
            key = path.read_bytes()
        except FileNotFoundError:
            key = secrets.token_bytes(32)
            with atomic_file(path, "wb") as handle:
                handle.write(key)
        if len(key) != 32:
            raise OSError("Invalid quota history export key")
    return [dict(row, window="quota-" + hmac.digest(
        key, f'{row["provider"]}/{row["window"]}'.encode(), "sha256").hex()) for row in rows]


def export_history(rows, format_, out=None):
    if setting_enabled(desktop_settings(), "privacy", "hide_account"):
        rows = _private_rows(rows)
    if format_ == "json":
        data = json.dumps([{key: row[key] for key in FIELDS} for row in rows], indent=2) + "\n"
    else:
        stream = io.StringIO(newline="")
        writer = csv.writer(stream, dialect="excel")
        writer.writerow(FIELDS)
        writer.writerows([_csv_cell(row[key]) for key in FIELDS] for row in rows)
        data = stream.getvalue()
    payload = data.encode("utf-8")
    if out is None:
        return payload
    with atomic_file(out, "wb") as handle:
        handle.write(payload)
    return None
