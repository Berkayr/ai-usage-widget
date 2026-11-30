"""Z.ai GLM Coding Plan quota reader."""

from ..schema import iso_now, provider_record
from .common import api_key, detect_api_key, failed_record, get_json, http_error_state, kind_for, make_window, number

META = {
    "id": "zai",
    "label": "Z.ai GLM Coding Plan",
    "category": "subscription",
    "auth": "api-key",
    "experimental": True,
    "docs_url": "https://api.z.ai/",
}
MAIN_POOL = {"id": "main", "label": "Z.ai"}
URL = "https://api.z.ai/api/monitor/usage/quota/limit"


def detect():
    return detect_api_key("ZAI_API_KEY")


def read(prev=None):
    key = api_key("zai", "ZAI_API_KEY")
    if not key:
        return failed_record(META, prev, "AUTH_REQUIRED", "API key not configured")
    data, state, error, _ = get_json(URL, key)
    if state:
        return failed_record(META, prev, state, error)
    if isinstance(data, dict) and data.get("success") is False:
        state = http_error_state(data.get("code"))
        return failed_record(META, prev, state, "Provider rejected the request")
    d = data.get("data") if isinstance(data, dict) else None
    limits = d.get("limits") if isinstance(d, dict) else None
    if not isinstance(limits, list):
        return failed_record(META, prev, "SCHEMA_CHANGED", "Unexpected quota response")
    windows = []
    for item in limits:
        if not isinstance(item, dict):
            continue
        kind = item.get("type", "limit")
        if not isinstance(kind, str) or not kind.strip():
            continue
        try:
            kind.encode("utf-8")
        except UnicodeEncodeError:
            continue
        pct = number(item.get("percentage"))
        if pct is None or pct < 0:
            pct = None
            total, used = number(item.get("usage")), number(item.get("currentValue"))
            if total is not None and total > 0 and used is not None and used >= 0:
                pct = max(0.0, min(1.0, used / total)) * 100
        if pct is None or pct < 0:
            continue
        label = (
            "5-hour session"
            if kind == "TOKENS_LIMIT"
            else "Tool calls (monthly)"
            if kind == "TIME_LIMIT"
            else kind
        )
        minutes = 300 if kind == "TOKENS_LIMIT" else None
        reset_raw = item.get("nextResetTime")
        reset_seconds = number(reset_raw) if isinstance(reset_raw, (int, float)) else None
        reset = reset_seconds / 1000 if reset_seconds is not None and reset_seconds > 100000000000 else reset_raw
        quota_window = make_window(
            "session" if minutes else str(kind).lower(),
            label,
            pct,
            reset,
            minutes,
            kind_for(label, minutes),
            pool=MAIN_POOL,
        )
        if kind not in ("TOKENS_LIMIT", "TIME_LIMIT"):
            quota_window["limit_extra"] = True
        windows.append(quota_window)
    if not windows:
        return failed_record(META, prev, "SCHEMA_CHANGED", "No recognized quota windows")
    return provider_record(
        "zai",
        META["label"],
        state="OK",
        source="api",
        captured_at=iso_now(),
        last_success_at=iso_now(),
        windows=windows,
        experimental=True,
        category=META["category"],
        auth=META["auth"],
    )
