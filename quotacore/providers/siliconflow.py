"""SiliconFlow API balance reader."""

from ..schema import iso_now, meter_record, provider_record
from .common import api_key, detect_api_key, failed_record, get_json, http_error_state, number

META = {
    "id": "siliconflow",
    "label": "SiliconFlow",
    "category": "api-balance",
    "auth": "api-key",
    "experimental": True,
    "docs_url": "https://docs.siliconflow.cn/",
}
URL = "https://api.siliconflow.cn/v1/user/info"


def detect():
    return detect_api_key("SILICONFLOW_API_KEY")


def read(prev=None):
    key = api_key("siliconflow", "SILICONFLOW_API_KEY")
    if not key:
        return failed_record(META, prev, "AUTH_REQUIRED", "API key not configured")
    data, state, error, _ = get_json(URL, key)
    if state:
        return failed_record(META, prev, state, error)
    code = data.get("code") if isinstance(data, dict) else None
    if isinstance(code, bool) or code not in (None, 0, 20000):
        if isinstance(code, bool):
            return failed_record(META, prev, "SCHEMA_CHANGED", "Unexpected balance response")
        state = http_error_state(code)
        if state == "SOURCE_UNAVAILABLE":
            # An unrecognized body code is a response-format problem, not an outage.
            state = "SCHEMA_CHANGED"
        return failed_record(META, prev, state, "Provider rejected the request")
    payload = data.get("data") if isinstance(data, dict) else None
    balance = number(payload.get("totalBalance", payload.get("balance"))) if isinstance(payload, dict) else None
    if balance is None:
        return failed_record(META, prev, "SCHEMA_CHANGED", "Unexpected balance response")
    return provider_record(
        "siliconflow",
        META["label"],
        state="OK",
        source="api",
        captured_at=iso_now(),
        last_success_at=iso_now(),
        meters=[meter_record("balance", "Total balance", "CNY", remaining=balance)],
        category=META["category"],
        auth=META["auth"],
        experimental=True,
    )
