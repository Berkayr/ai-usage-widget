"""Read a complete USD cost report before publishing a total."""

import time
from math import isfinite

from ..schema import iso_now, meter_record, provider_record
from .common import failed_record


def _has_more(payload, first):
    if "has_more" in payload:
        value = payload["has_more"]
    elif first and payload.get("next_page") is None:
        # A single-page report may omit the pagination flag; a later page never may.
        value = False
    else:
        raise ValueError
    if not isinstance(value, bool):
        raise ValueError
    return value


def _page_total(payload, amount, first):
    if not isinstance(payload, dict) or not isinstance(payload.get("data"), list):
        raise ValueError
    has_more = _has_more(payload, first)
    total = 0.0
    for bucket in payload["data"]:
        if not isinstance(bucket, dict) or not isinstance(bucket.get("results"), list):
            raise ValueError
        for row in bucket["results"]:
            value = amount(row) if isinstance(row, dict) else None
            if value is None:
                raise ValueError
            total += value
    return total, has_more


def read_cost_report(meta, prev, fetch_page, amount, divisor=1):
    total = 0.0
    cursor = None
    seen = set()
    started = time.monotonic()
    for page_index in range(5):
        # The desktop app stops a collection after 120 seconds and would lose every provider's update.
        if time.monotonic() - started > 20:
            return failed_record(meta, prev, "SOURCE_UNAVAILABLE", "Cost report took too long")
        payload, state, error, _ = fetch_page(cursor)
        if state:
            return failed_record(meta, prev, state, error)
        try:
            page_total, has_more = _page_total(payload, amount, page_index == 0)
            total += page_total
            if not isfinite(total):
                raise ValueError
        except ValueError:
            return failed_record(meta, prev, "SCHEMA_CHANGED", "Unexpected cost report response")
        if not has_more:
            captured = iso_now()
            return provider_record(meta["id"], meta["label"], state="OK", source="api",
                                   captured_at=captured, last_success_at=captured, experimental=True,
                                   meters=[meter_record("month-spend", "This month", "USD", used=total / divisor)])
        cursor = payload.get("next_page")
        try:
            if not isinstance(cursor, str) or not cursor.strip():
                raise ValueError
            cursor.encode("utf-8")
        except ValueError:
            return failed_record(meta, prev, "SCHEMA_CHANGED", "Invalid cost report page cursor")
        if cursor in seen:
            return failed_record(meta, prev, "SCHEMA_CHANGED", "Invalid cost report page cursor")
        seen.add(cursor)
    return failed_record(meta, prev, "SOURCE_UNAVAILABLE", "Cost report exceeds the page limit")
