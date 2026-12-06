"""Shared provider parsing helpers."""
from __future__ import annotations

import json
import os
import re
import urllib.error
import urllib.request
from datetime import datetime, timezone
from email.utils import parsedate_to_datetime
from http.client import HTTPException, HTTPResponse, IncompleteRead
from math import ceil
from typing import Any

from ..numbers import MAX_WINDOW_MINUTES, number
from ..schema import provider_record, timestamp as timestamp, window_record
from ..paths import config_dir
from ..privacy import is_private_model_label


def detect_api_key(env_name: str) -> bool:
    return bool(os.environ.get(env_name, "").strip()) or (config_dir() / "secrets.json").is_file()


def api_key(provider_id: str, env_name: str) -> str | None:
    value = os.environ.get(env_name, "").strip()
    if value:
        return value
    try:
        data = json.loads((config_dir() / "secrets.json").read_text(encoding="utf-8-sig"))
        value = data.get(provider_id) if isinstance(data, dict) else None
        return value.strip() if isinstance(value, str) and value.strip() else None
    except (OSError, ValueError, RecursionError):
        return None


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


MAX_HTTP_BYTES = 1024 * 1024


def failed_record(meta, prev, state, error, *, source=None):
    if prev and (prev.get("windows") or prev.get("meters")):
        return dict(prev, state=state, stale=True, error=error)
    return provider_record(meta["id"], meta["label"], state=state, error=error, source=source,
                           category=meta["category"], auth=meta["auth"], experimental=meta["experimental"])


def close_error(exc):
    # Release the error response's socket; a fixture response may already be closed.
    try:
        exc.close()
    except (OSError, ValueError):
        pass


def http_error_state(code):
    if code in (401, 403):
        return "AUTH_REQUIRED"
    if code == 429:
        return "RATE_LIMITED"
    return "SOURCE_UNAVAILABLE"


def retry_after_seconds(value, now=None):
    if not isinstance(value, str) or not value.isascii() or not value.isprintable():
        return None
    value = value.strip()
    if value.isdecimal():
        return int(value) if len(value) <= 10 else None
    try:
        retry = parsedate_to_datetime(value)
        if retry.tzinfo is not None:
            current = datetime.now(timezone.utc).timestamp() if now is None else now
            return max(0, ceil(retry.timestamp() - current))
    except (ValueError, OverflowError, OSError):
        pass
    return None


def rate_limit_detail(error, retry):
    seconds = retry_after_seconds(retry)
    return f"{error}; Retry-After: {seconds}" if seconds is not None else error


def read_response(response) -> bytes:
    try:
        value = response.read(MAX_HTTP_BYTES + 1)
    except IncompleteRead as exc:
        raise OSError("Provider response ended prematurely") from exc
    if len(value) > MAX_HTTP_BYTES:
        raise ValueError("Provider response exceeds 1 MiB")
    # A bounded read can hit EOF without raising IncompleteRead.
    if isinstance(response, HTTPResponse) and response.length:
        raise OSError("Provider response ended prematurely")
    return value


def valid_token(value: Any) -> bool:
    return isinstance(value, str) and re.fullmatch(r"[!-~]+", value) is not None


def get_json(url: str, key: str, *, headers: dict[str, str] | None = None) -> tuple[Any, str | None, str | None, str | None]:
    if not valid_token(key):
        return None, "AUTH_REQUIRED", "Provider rejected credentials", None
    request_headers = {"Authorization": "Bearer " + key, "Accept": "application/json", "User-Agent": "quotacore/0.2"}
    request_headers.update(headers or {})
    request = urllib.request.Request(url, headers=request_headers)
    try:
        with urllib.request.build_opener(NoRedirect()).open(request, timeout=15) as response:
            payload = json.loads(read_response(response).decode("utf-8"))
        return payload, None, None, None
    except urllib.error.HTTPError as exc:
        try:
            state = http_error_state(exc.code)
            if state == "AUTH_REQUIRED":
                return None, "AUTH_REQUIRED", "Provider rejected credentials", None
            if state == "RATE_LIMITED":
                retry = exc.headers.get("Retry-After") if exc.headers else None
                return None, "RATE_LIMITED", "Provider rate limited the request", retry
            return None, "SOURCE_UNAVAILABLE", f"Provider returned HTTP {exc.code}", None
        finally:
            close_error(exc)
    except (HTTPException, OSError):
        return None, "SOURCE_UNAVAILABLE", "Provider request unavailable", None
    except (ValueError, RecursionError):
        return None, "SCHEMA_CHANGED", "Provider returned invalid JSON", None


def history_is_fresh(history: Any) -> bool:
    stamp = history.get("computed_at") if isinstance(history, dict) else None
    if not isinstance(stamp, str):
        return False
    models = history.get("models")
    if isinstance(models, list) and any(isinstance(row, dict) and is_private_model_label(row.get("model"))
                                        for row in models):
        return False
    try:
        computed = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
        now = datetime.now(timezone.utc)
        age = (now - computed.astimezone(timezone.utc)).total_seconds()
        # Hourly usage belongs to a single local day.
        return (0 <= age < 1800 and computed.astimezone().date() == now.astimezone().date()
                and can_write_snapshot_value(history))
    except (ValueError, OverflowError, OSError):
        return False


def slugify(value: Any, fallback: str = "pool") -> str:
    text = re.sub(r"[^a-z0-9]+", "-", str(value or "").strip().lower()).strip("-")
    return text or fallback


def quota_minutes(value: Any) -> int | None:
    if value is None or isinstance(value, bool):
        return None
    try:
        minutes = int(value)
    except (TypeError, ValueError, OverflowError):
        return None
    return minutes if 0 <= minutes <= MAX_WINDOW_MINUTES else None


def make_window(key: str, label: str, pct: Any, reset: Any = None, minutes: Any = None,
                kind: str = "other", *, pool: dict[str, str] | None = None) -> dict[str, Any]:
    percent = number(pct)
    return window_record(key, label, percent if percent is not None and percent >= 0 else None,
                         timestamp(reset), quota_minutes(minutes), kind, pool=pool)


def kind_for(label: str, minutes: int | None = None) -> str:
    text = label.lower()
    if minutes and minutes >= 10080 or "week" in text or "7-day" in text or "weekly" in text:
        return "weekly"
    if "session" in text or minutes and minutes <= 360:
        return "session"
    if "model" in text:
        return "model"
    return "other"


def safe_error(message: str | None) -> str | None:
    if not message:
        return None
    return " ".join(str(message).replace("\n", " ").split())[:180]


def usd_amount(value: Any, currency: Any) -> float | None:
    if not isinstance(currency, str) or currency.upper() != "USD":
        return None
    return number(value)


def can_write_snapshot_value(value: Any) -> bool:
    try:
        json.dumps(value, ensure_ascii=False, allow_nan=False).encode("utf-8")
    except (ValueError, TypeError, RecursionError):
        return False
    # The desktop JSON reader also requires integers to fit in a finite float.
    pending = [value]
    while pending:
        item = pending.pop()
        if isinstance(item, dict):
            pending.extend(item.values())
        elif isinstance(item, (list, tuple)):
            pending.extend(item)
        elif type(item) is int and number(item) is None:
            return False
    return True


def estimate_expired_windows(record: dict[str, Any], now: datetime | None = None) -> dict[str, Any]:
    """Keep writable stale data and mark expired quota windows as estimated zero."""
    now = now or datetime.now(timezone.utc)
    result = {key: value for key, value in record.items()
              if key not in ("meters", "windows") and can_write_snapshot_value({key: value})}
    if "meters" in record:
        meters = record["meters"]
        if not isinstance(meters, (list, tuple)):
            meters = []
        result["meters"] = [meter for meter in meters
                            if isinstance(meter, dict) and can_write_snapshot_value(meter)]
    windows = []
    result["windows"] = windows
    previous = record.get("windows")
    if not isinstance(previous, (list, tuple)):
        return result
    for window in previous:
        if not isinstance(window, dict) or not can_write_snapshot_value(window):
            continue
        item = dict(window)
        reset = timestamp(item.get("resets_at"))
        if reset and number(item.get("used_percent")) is not None:
            parsed = datetime.fromisoformat(reset)
            if parsed < now:
                item["used_percent"] = 0.0
                item["estimated"] = True
        windows.append(item)
    return result
