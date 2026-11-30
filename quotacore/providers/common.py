"""Shared provider parsing helpers."""
from __future__ import annotations

import json
import os
import re
import urllib.error
import urllib.request
from datetime import datetime, timezone
from http.client import HTTPResponse, IncompleteRead
from typing import Any

from ..numbers import number
from ..schema import window_record
from ..paths import config_dir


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


def get_json(url: str, key: str, *, headers: dict[str, str] | None = None) -> tuple[Any, str | None, str | None, str | None]:
    request_headers = {"Authorization": "Bearer " + key, "Accept": "application/json", "User-Agent": "quotacore/0.2"}
    request_headers.update(headers or {})
    request = urllib.request.Request(url, headers=request_headers)
    try:
        with urllib.request.build_opener(NoRedirect()).open(request, timeout=15) as response:
            payload = json.loads(read_response(response).decode("utf-8"))
        return payload, None, None, None
    except urllib.error.HTTPError as exc:
        with exc:
            if exc.code in (401, 403):
                return None, "AUTH_REQUIRED", "Provider rejected credentials", None
            if exc.code == 429:
                retry = exc.headers.get("Retry-After") if exc.headers else None
                return None, "RATE_LIMITED", "Provider rate limited the request", retry
            return None, "SOURCE_UNAVAILABLE", f"Provider returned HTTP {exc.code}", None
    except (urllib.error.URLError, TimeoutError, OSError):
        return None, "SOURCE_UNAVAILABLE", "Provider request unavailable", None
    except (ValueError, RecursionError):
        return None, "SCHEMA_CHANGED", "Provider returned invalid JSON", None


def timestamp(value: Any) -> str | None:
    try:
        if isinstance(value, bool):
            return None
        if isinstance(value, (int, float)):
            return datetime.fromtimestamp(value, timezone.utc).isoformat()
        if isinstance(value, str) and value:
            parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
            if parsed.tzinfo is None:
                parsed = parsed.replace(tzinfo=timezone.utc)
            return parsed.astimezone(timezone.utc).isoformat()
    except (ValueError, OverflowError, OSError):
        pass
    return None


def history_is_fresh(history: Any) -> bool:
    stamp = history.get("computed_at") if isinstance(history, dict) else None
    if not isinstance(stamp, str):
        return False
    try:
        computed = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
        now = datetime.now(timezone.utc)
        age = (now - computed.astimezone(timezone.utc)).total_seconds()
        # Hourly usage belongs to a single local day.
        return 0 <= age < 1800 and computed.astimezone().date() == now.astimezone().date()
    except (ValueError, OverflowError, OSError):
        return False


def slugify(value: Any, fallback: str = "pool") -> str:
    text = re.sub(r"[^a-z0-9]+", "-", str(value or "").strip().lower()).strip("-")
    return text or fallback


def make_window(key: str, label: str, pct: Any, reset: Any = None, minutes: Any = None,
                kind: str = "other", *, pool: dict[str, str] | None = None) -> dict[str, Any]:
    n = number(pct)
    try:
        mins = int(minutes) if minutes is not None and not isinstance(minutes, bool) else None
        if mins is not None and mins < 0:
            mins = None
    except (TypeError, ValueError, OverflowError):
        mins = None
    return window_record(key, label, max(0.0, min(100.0, n)) if n is not None else None,
                         timestamp(reset), mins, kind, pool=pool)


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


def estimate_expired_windows(record: dict[str, Any], now: datetime | None = None) -> dict[str, Any]:
    """Mark expired cached quota windows as estimated zero on stale records."""
    now = now or datetime.now(timezone.utc)
    result = dict(record)
    windows = []
    result["windows"] = windows
    previous = record.get("windows")
    if not isinstance(previous, (list, tuple)):
        return result
    for window in previous:
        if not isinstance(window, dict):
            continue
        item = dict(window)
        reset = timestamp(item.get("resets_at"))
        if reset:
            parsed = datetime.fromisoformat(reset)
            if parsed < now:
                item["used_percent"] = 0.0
                item["estimated"] = True
        windows.append(item)
    return result
