"""Anthropic organization monthly spend; requires an administrator API key."""

from datetime import datetime, timezone
from urllib.parse import urlencode

from .common import api_key, detect_api_key, failed_record, get_json, number, usd_amount
from .costs import previous_month_spend, read_cost_report

META = {
    "id": "anthropic_admin",
    "label": "Anthropic API spend",
    "category": "api-balance",
    "auth": "api-key",
    "experimental": True,
    "docs_url": "https://docs.anthropic.com/en/api/admin/cost_report",
}
BASE = "https://api.anthropic.com/v1/organizations/cost_report"


def detect():
    return detect_api_key("ANTHROPIC_ADMIN_KEY")


def _amount(row):
    # Cents; the report divides the finite total once, so a sum cannot overflow after scaling.
    return usd_amount(row.get("amount"), row.get("currency", "USD"))


def read(prev=None):
    key = api_key("anthropic_admin", "ANTHROPIC_ADMIN_KEY")
    requested_at = datetime.now(timezone.utc)
    prev = previous_month_spend(prev, requested_at)
    if not key:
        return failed_record(META, prev, "AUTH_REQUIRED", "API key not configured")
    start = requested_at.replace(day=1, hour=0, minute=0, second=0, microsecond=0)

    def fetch_page(cursor):
        query = {"starting_at": start.isoformat().replace("+00:00", "Z"), "bucket_width": "1d", "limit": 31}
        if cursor:
            query["page"] = cursor
        return get_json(
            BASE + "?" + urlencode(query),
            key,
            headers={"x-api-key": key, "anthropic-version": "2023-06-01"},
        )

    return read_cost_report(META, prev, fetch_page, _amount, requested_at=requested_at, divisor=100)
