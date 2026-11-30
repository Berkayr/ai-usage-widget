"""Read a complete USD cost report before publishing a total."""

from math import isfinite

from ..schema import iso_now, meter_record, provider_record
from .common import failed_record


def _page_total(payload, amount):
    if not isinstance(payload, dict) or not isinstance(payload.get("data"), list):
        raise ValueError
    if not isinstance(payload.get("has_more"), bool):
        raise ValueError
    total = 0.0
    for bucket in payload["data"]:
        if not isinstance(bucket, dict) or not isinstance(bucket.get("results"), list):
            raise ValueError
        for row in bucket["results"]:
            value = amount(row) if isinstance(row, dict) else None
            if value is None:
                raise ValueError
            total += value
    return total


def read_cost_report(meta, prev, fetch_page, amount):
    total = 0.0
    cursor = None
    seen = set()
    for _ in range(5):
        payload, state, error, _ = fetch_page(cursor)
        if state:
            return failed_record(meta, prev, state, error)
        try:
            total += _page_total(payload, amount)
            if not isfinite(total):
                raise ValueError
        except ValueError:
            return failed_record(meta, prev, "SCHEMA_CHANGED", "Unexpected cost report response")
        if not payload["has_more"]:
            captured = iso_now()
            return provider_record(meta["id"], meta["label"], state="OK", source="api",
                                   captured_at=captured, last_success_at=captured, experimental=True,
                                   meters=[meter_record("month-spend", "This month", "USD", used=total)])
        cursor = payload.get("next_page")
        if not isinstance(cursor, str) or not cursor.strip() or cursor in seen:
            return failed_record(meta, prev, "SCHEMA_CHANGED", "Invalid cost report page cursor")
        seen.add(cursor)
    return failed_record(meta, prev, "SOURCE_UNAVAILABLE", "Cost report exceeds the page limit")
