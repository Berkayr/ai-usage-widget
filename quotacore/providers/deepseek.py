"""DeepSeek API balance reader."""
from ..schema import iso_now, meter_record, provider_record
from .common import api_key, detect_api_key, get_json, number

META = {"id": "deepseek", "label": "DeepSeek API", "category": "api-balance", "auth": "api-key", "experimental": False, "docs_url": "https://api-docs.deepseek.com/api/get-user-balance/"}
URL = "https://api.deepseek.com/user/balance"

def detect() -> bool: return detect_api_key("DEEPSEEK_API_KEY")

def read(prev=None):
    key = api_key("deepseek", "DEEPSEEK_API_KEY")
    if not key: return provider_record("deepseek", META["label"], state="AUTH_REQUIRED", error="API key not configured", category=META["category"], auth=META["auth"])
    data, state, error, retry = get_json(URL, key)
    if state == "RATE_LIMITED" and retry:
        error = error + "; Retry-After: " + str(retry)[:40]
    if state:
        if prev and prev.get("meters"):
            out = dict(prev); out.update(state=state, stale=True, error=error); return out
        return provider_record("deepseek", META["label"], state=state, error=error, category=META["category"], auth=META["auth"])
    entries = data.get("balance_infos") if isinstance(data, dict) else None
    if not isinstance(entries, list) or not entries:
        return provider_record("deepseek", META["label"], state="SCHEMA_CHANGED", error="Unexpected balance response", category=META["category"], auth=META["auth"])
    meters = []
    for index, item in enumerate(entries):
        currency = item.get("currency") if isinstance(item, dict) else None
        remaining = number(item.get("total_balance")) if isinstance(item, dict) else None
        try:
            if not isinstance(currency, str) or not currency.strip() or remaining is None:
                raise ValueError
            currency.encode("utf-8")
        except ValueError:
            return provider_record("deepseek", META["label"], state="SCHEMA_CHANGED", error="Unexpected currency balance response", category=META["category"], auth=META["auth"])
        meters.append(meter_record(
            "balance-" + currency.lower() + "-" + str(index), currency + " balance", currency, remaining=remaining,
        ))
    return provider_record("deepseek", META["label"], state="OK", source="api", captured_at=iso_now(), last_success_at=iso_now(), meters=meters, category=META["category"], auth=META["auth"])
