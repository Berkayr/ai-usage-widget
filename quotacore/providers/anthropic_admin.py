"""Anthropic organization monthly spend; requires an administrator API key."""

from datetime import datetime, timezone
from urllib.parse import urlencode

from ..schema import iso_now, meter_record, provider_record
from .common import api_key, detect_api_key, get_json, number, usd_amount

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


def read(prev=None):
    key = api_key("anthropic_admin", "ANTHROPIC_ADMIN_KEY")
    if not key:
        return provider_record(
            "anthropic_admin",
            META["label"],
            state="AUTH_REQUIRED",
            error="API key not configured",
            category=META["category"],
            auth=META["auth"],
            experimental=True,
        )
    start = (
        datetime.now(timezone.utc)
        .replace(day=1, hour=0, minute=0, second=0, microsecond=0)
        .isoformat()
        .replace("+00:00", "Z")
    )
    total = 0.0
    page = None
    seen_pages = set()
    max_pages = 5
    for page_number in range(1, max_pages + 1):
        q = {"starting_at": start, "bucket_width": "1d", "limit": 31}
        if page:
            q["page"] = page
        d, s, e, _ = get_json(
            BASE + "?" + urlencode(q),
            key,
            headers={"x-api-key": key, "anthropic-version": "2023-06-01"},
        )
        if not s and isinstance(d, dict):
            has_more = d.get("has_more", False)
            if not isinstance(has_more, bool) or ("has_more" not in d and d.get("next_page") is not None):
                s, e = "SCHEMA_CHANGED", "Unexpected cost report response"
            elif has_more:
                cursor = d.get("next_page")
                try:
                    page = cursor.encode("utf-8") if isinstance(cursor, str) and cursor.strip() else None
                except UnicodeEncodeError:
                    page = None
                if not page:
                    s, e = "SCHEMA_CHANGED", "Missing cost report page cursor"
                elif page in seen_pages:
                    s, e = "SOURCE_UNAVAILABLE", "Unexpected cost report response"
                elif page_number == max_pages:
                    s, e = "SOURCE_UNAVAILABLE", "Cost report exceeds the page limit"
                else:
                    seen_pages.add(page)
        if s:
            if prev and prev.get("meters"):
                o = dict(prev)
                o.update(state=s, stale=True, error=e)
                return o
            return provider_record(
                "anthropic_admin",
                META["label"],
                state=s,
                error=e,
                category=META["category"],
                auth=META["auth"],
                experimental=True,
            )
        buckets = d.get("data") if isinstance(d, dict) else None
        if not isinstance(buckets, list):
            return provider_record(
                "anthropic_admin",
                META["label"],
                state="SCHEMA_CHANGED",
                error="Unexpected cost report response",
                category=META["category"],
                auth=META["auth"],
                experimental=True,
            )
        try:
            amounts = []
            for bucket in buckets:
                results = bucket.get("results")
                if not isinstance(results, list):
                    raise ValueError
                for row in results:
                    amount = usd_amount(row.get("amount"), row.get("currency", "USD"))
                    if amount is None:
                        raise ValueError
                    amounts.append(amount)
            total += sum(amounts) / 100
            if number(total) is None:
                raise ValueError
        except (AttributeError, OverflowError, ValueError):
            return provider_record(
                "anthropic_admin",
                META["label"],
                state="SCHEMA_CHANGED",
                error="Unexpected cost report response",
                category=META["category"],
                auth=META["auth"],
                experimental=True,
            )
        if d.get("has_more") is not True:
            break
    return provider_record(
        "anthropic_admin",
        META["label"],
        state="OK",
        source="api",
        captured_at=iso_now(),
        last_success_at=iso_now(),
        meters=[meter_record("month-spend", "This month", "USD", used=total)],
        category=META["category"],
        auth=META["auth"],
        experimental=True,
    )
