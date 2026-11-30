"""OpenAI organization monthly spend; requires an administrator API key."""

from datetime import datetime, timezone
from urllib.parse import urlencode

from .common import api_key, detect_api_key, failed_record, get_json, number, usd_amount
from .costs import previous_month_spend, read_cost_report

META = {
    "id": "openai_admin",
    "label": "OpenAI API spend",
    "category": "api-balance",
    "auth": "api-key",
    "experimental": True,
    "docs_url": "https://platform.openai.com/docs/api-reference/organization/costs",
}
BASE = "https://api.openai.com/v1/organization/costs"


def detect():
    return detect_api_key("OPENAI_ADMIN_KEY")


def _amount(row):
    amount = row.get("amount")
    if isinstance(amount, dict):
        return usd_amount(amount.get("value"), amount.get("currency", "USD"))
    return None


def read(prev=None):
    key = api_key("openai_admin", "OPENAI_ADMIN_KEY")
    requested_at = datetime.now(timezone.utc)
    prev = previous_month_spend(prev, requested_at)
    if not key:
        return failed_record(META, prev, "AUTH_REQUIRED", "API key not configured")
    start = requested_at.replace(day=1, hour=0, minute=0, second=0, microsecond=0)

    def fetch_page(cursor):
        query = {"start_time": int(start.timestamp()), "bucket_width": "1d", "limit": 31}
        if cursor:
            query["page"] = cursor
        return get_json(BASE + "?" + urlencode(query), key)

    return read_cost_report(META, prev, fetch_page, _amount, requested_at=requested_at)
