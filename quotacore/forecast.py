"""Private rolling quota samples and time-to-limit projections."""
from __future__ import annotations

import json
from datetime import date, datetime, timedelta, timezone
from math import isfinite

from .numbers import number
from .pace import _date, window_length
from .paths import atomic_file, data_path, file_lock
from .quota_history import HISTORY_DAYS, MAX_DAILY_BYTES, daily_key, daily_row, fold_samples, local_day, window_key
from .schema import account_key, canonical_window_id, identity_digest

SAMPLE_FILE = "usage-samples.jsonl"
MAX_BYTES = 512 * 1024
MAX_AGE = 8 * 86400
RECENT_AGE = 90 * 60
MAX_MINUTES = 30 * 1440


def _objects(value):
    return (item for item in value if isinstance(item, dict)) if isinstance(value, list) else ()


def _key(provider, window, pool=None, identity=None, account=None):
    return provider, pool or "main", identity or canonical_window_id(provider, window), account


def _window_key(provider, window):
    pool = window.get("pool")
    pool_id = pool.get("id") if isinstance(pool, dict) else None
    wid, identity = window.get("id"), window.get("limit_identity")
    return _key(provider.get("id"), wid if isinstance(wid, str) else None,
                pool_id if isinstance(pool_id, str) else None,
                identity_digest(identity) if isinstance(identity, str) and identity else None,
                account_key(provider))


def _series_key(row):
    return _key(row.get("p"), row.get("w"), row.get("pool"), row.get("limit"), row.get("account_key"))


def _sample_number(value):
    return number(value) if type(value) in (int, float) else None


def _usable(provider, window):
    return provider.get("state") == "OK" and not provider.get("stale") and not window.get("hidden_by_default")


def _sample_lines(path, cutoff, today=None, *, include_future_days=False, strict=False):
    start = today - timedelta(days=HISTORY_DAYS - 1) if today is not None else None
    try:
        with path.open("rb") as handle:
            for line_number, raw in enumerate(handle, 1):
                try:
                    row = json.loads(raw.decode("utf-8"))
                except (ValueError, RecursionError):
                    row = None
                if not isinstance(row, dict):
                    if strict and raw.strip(b" \t\r\n"):
                        raise OSError(f"Malformed quota history at line {line_number}")
                    continue
                if "date" in row:
                    if today is not None and (daily := daily_row(row, start, date.max if include_future_days else today)):
                        yield daily, raw.rstrip(b"\r\n") + b"\n"
                    elif strict and daily_row(row, date.min, date.max) is None:
                        raise OSError(f"Malformed quota history at line {line_number}")
                    continue
                stamp = _sample_number(row.get("t"))
                if (stamp is None or not isinstance(row.get("p"), str) or not isinstance(row.get("w"), str)
                        or _sample_number(row.get("u")) is None
                        or any(row.get(key) is not None and not isinstance(row[key], str)
                               for key in ("pool", "limit", "account_key"))
                        or not (_date(row.get("r")) or (row.get("history_only") is True and row.get("r") is None))):
                    if strict:
                        raise OSError(f"Malformed quota history at line {line_number}")
                    continue
                if stamp >= cutoff:
                    yield row, raw.rstrip(b"\r\n") + b"\n"
    except FileNotFoundError:
        return


def read_samples(now):
    """Return recent samples, or None when the store cannot be read."""
    try:
        return [row for row, _ in _sample_lines(data_path(SAMPLE_FILE), now.timestamp() - RECENT_AGE)
                if not row.get("history_only")]
    except OSError:
        return None


def _retained(lines, limit):
    size = 0
    for row, raw in reversed(lines):
        size += len(raw)
        if size > limit:
            break
        yield row, raw


def _encode(row):
    return json.dumps(row, separators=(",", ":"), ensure_ascii=True).encode() + b"\n"


def _sample_key(row):
    return _series_key(row), row["u"], row.get("r")


def _capture(provider, window, now):
    if "captured_at" in window:
        return _date(window["captured_at"])
    stamp = provider.get("captured_at") or provider.get("last_success_at")
    # Legacy observations may carry their capture time only in the caller's clock.
    return _date(stamp) if stamp is not None else now


def _observations(providers, now):
    for provider in _objects(providers):
        pid = provider.get("id")
        if provider.get("state") != "OK" or provider.get("stale") or not isinstance(pid, str):
            continue
        account = account_key(provider)
        for window in _objects(provider.get("windows")):
            wid, reset = window.get("id"), window.get("resets_at")
            used = _sample_number(window.get("used_percent"))
            captured = _capture(provider, window, now)
            if (not isinstance(wid, str) or used is None or window.get("stale") or window.get("estimated")
                    or captured is None or not now - timedelta(days=HISTORY_DAYS) <= captured <= now):
                continue
            pool = window.get("pool")
            pool_id = pool.get("id") if isinstance(pool, dict) else None
            row = {"t": captured.timestamp(), "p": pid, "w": wid, "u": used,
                   "r": reset if _date(reset) else None}
            if account is not None:
                row["account_key"] = account
            identity = window.get("limit_identity")
            if isinstance(identity, str) and identity:
                row["limit"] = identity_digest(identity)
            if "captured_at" in window or provider.get("captured_at") or provider.get("last_success_at"):
                row["captured"] = True
            if pool_id and pool_id != "main" and window_key(wid, pool_id):
                row["pool"] = pool_id
            if window.get("hidden_by_default") or not row["r"]:
                if not window_key(wid, pool_id) or not 0 <= used <= 100:
                    continue
                row["history_only"] = True
            yield row


def read_daily_quota(now, *, strict=False):
    """Read daily data; strict exports reject malformed source lines."""
    stamp = now.timestamp()
    today = local_day(stamp)
    lines = _sample_lines(data_path(SAMPLE_FILE), stamp - MAX_AGE, today, strict=strict)
    daily, samples = [], []
    for row, _ in lines:
        if "date" in row:
            daily.append(row)
        elif row["t"] <= stamp:
            samples.append(row)
    return daily or fold_samples([], sorted(samples, key=lambda row: row["t"]), today)


def append_samples(providers, now):
    samples, _ = append_observations(providers, now)
    return samples


def append_observations(providers, now):
    """Prune and append under one lock; publish raw samples and daily totals together."""
    try:
        stamp = now.timestamp()
        today = local_day(stamp)
        incoming = list(_observations(providers, now))
        path = data_path(SAMPLE_FILE)
        if not incoming and not path.exists():
            return [], []
        with file_lock(path):
            previous = list(_sample_lines(path, stamp - MAX_AGE, today, include_future_days=True))
            old_samples = [(row, raw) for row, raw in previous if "date" not in row]
            old_daily = [row for row, _ in previous if "date" in row]
            keys = {_sample_key(row) for row, _ in old_samples if
                    0 <= stamp - row["t"] < 60 and local_day(row["t"]) == today}
            captured_through = {(row["date"], row["provider"], row["window"]): row["last_capture"]
                                for row in old_daily if "last_capture" in row}
            captures = {(_series_key(row), row["t"]) for row, _ in old_samples}
            added = []
            daily_added = []
            for row in incoming:
                key = _sample_key(row)
                capture = row["t"]
                if row.get("captured"):
                    series = daily_key(row)
                    capture_key = _series_key(row), capture
                    if capture_key in captures:
                        continue
                    if capture <= captured_through.get(series, float("-inf")):
                        # The daily rollup can prove recent novelty even when the raw row is gone.
                        if stamp - RECENT_AGE <= capture:
                            daily_added.append(row)
                        continue
                    captures.add(capture_key)
                    if series[2] is not None:
                        captured_through[series] = capture
                elif key in keys:
                    continue
                if len(raw := _encode(row)) <= MAX_BYTES:
                    added.append((row, raw))
                    daily_added.append(row)
                    keys.add(key)
            samples = sorted(
                (item for item in old_samples + added
                 if stamp - MAX_AGE <= item[0]["t"] and
                 (not item[0].get("history_only") or stamp - item[0]["t"] < 60)),
                key=lambda item: item[0]["t"],
            )
            raw_rows = list(reversed(list(_retained(samples, MAX_BYTES))))
            backfill = [] if old_daily else sorted(
                (row for row, _ in old_samples if row["t"] <= stamp), key=lambda row: row["t"])
            daily = fold_samples(old_daily, backfill + daily_added, today)
            for row in daily:
                if row.get("last_capture", stamp) < stamp - RECENT_AGE:
                    row.pop("capture_tail", None)
            daily_rows = list(_retained([(row, _encode(row)) for row in reversed(daily)], MAX_DAILY_BYTES))
            retained = raw_rows + daily_rows
            if retained != previous or path.stat().st_size != sum(len(raw) for _, raw in retained):
                with atomic_file(path, "wb") as handle:
                    handle.writelines(raw for _, raw in retained)
            recent = [row for row, _ in raw_rows if stamp - RECENT_AGE <= row["t"] <= stamp
                      and not row.get("history_only")]
            return recent, [row for row, _ in daily_rows]
    except Exception:
        # Sampling must not interrupt a snapshot or observation write.
        return None, []


def _recent_rate(key, used, reset, now, samples):
    cutoff = now - RECENT_AGE
    earliest = None
    for row in samples:
        if not isinstance(row, dict) or _series_key(row) != key:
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
    captured = _capture(provider, window, now)
    if (captured is None or not timedelta(0) <= now - captured <= timedelta(minutes=10)
            or reset <= now or window.get("stale") or window.get("estimated")):
        return None
    now = captured
    remaining = (reset - now).total_seconds()
    if remaining <= 0:
        return None
    length *= 60
    elapsed = max(0, length - remaining)
    expected = 100 * elapsed / length
    rate = _recent_rate(_window_key(provider, window), used, reset, now.timestamp(), samples)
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
    forecast = {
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
    if not will_last and seconds / 60 >= MAX_MINUTES:
        forecast["uncapped_minutes_to_limit"] = seconds / 60
    return forecast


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
