"""All-limits projection of normalized provider quota measurements."""
import re
from urllib.parse import quote

from .providers.common import number, timestamp
from .schema import iso_now, meter_record


def single_line(value):
    return " ".join(re.sub(r"[\x00-\x1f\x7f-\x9f]", " ", value).split()) if isinstance(value, str) else ""


def _items(value):
    return (row for row in value if isinstance(row, dict)) if isinstance(value, list) else ()


def _pool(provider, row):
    raw = row.get("pool")
    raw = raw if isinstance(raw, dict) else {}
    pool_id = raw.get("id")
    pool_id = pool_id.strip() if isinstance(pool_id, str) else ""
    return {"id": pool_id or "main", "label": single_line(raw.get("label"))
            or pool_id or single_line(provider.get("label")) or "Main"}


def _id(namespace, pool, source):
    return f"{namespace}/{quote(pool['id'], safe='', errors='replace')}/{quote(source, safe='', errors='replace')}"


def _freshness(provider, source):
    return {
        "stale": bool(source.get("stale", provider.get("stale") or provider.get("state") == "STALE")),
        "captured_at": source.get("captured_at") or provider.get("captured_at"),
    }


def project_limit_meters(provider, *, now=None):
    now = timestamp(now) or iso_now()
    meters = list(_items(provider.get("meters")))
    credits = {m.get("id"): m for m in meters if isinstance(m.get("id"), str)} if provider.get("id") == "copilot" else {}
    rows = {}
    matched = set()
    for window in _items(provider.get("windows")):
        source = str(window.get("id") or window.get("label") or "quota")
        if provider.get("id") == "codex" and source == "credits":
            continue
        pool = _pool(provider, window)
        used, reset = number(window.get("used_percent")), timestamp(window.get("resets_at"))
        if used is None and reset is None:
            continue
        extra = bool(window.get("limit_extra") or window.get("hidden_by_default") or pool["id"] != "main")
        identity = source
        if provider.get("id") == "claude" and pool["id"] == "main":
            identity = {"fiveHour": "five_hour", "sevenDay": "seven_day"}.get(source, source)
        source_identity = window.get("limit_identity")
        if isinstance(source_identity, str) and source_identity:
            identity = source_identity
        key = _id("window", pool, identity)
        label = single_line(window.get("limit_label") or window.get("raw_label") or window.get("label")) or source
        row = meter_record(key, label, "%", used=used, limit=100,
                           remaining=100 - used if used is not None else None, resets_at=reset)
        row.update(primary=not extra, pool=pool, window_minutes=window.get("window_minutes"),
                   kind=window.get("kind"), source_window_id=source, **_freshness(provider, window))
        if window.get("estimated"):
            row["estimated"] = True
        credit_id = source + "-credits"
        if pool["id"] == "main" and credit_id in credits:
            credit = credits[credit_id]
            row["credits"] = {field: number(credit.get(field)) for field in ("used", "limit", "remaining")}
            row["source_meter_id"] = credit_id
            row["resets_at"] = reset or timestamp(credit.get("resets_at"))
            matched.add(credit_id)
        if key not in rows or rows[key]["used"] is None or (source == identity and used is not None):
            rows[key] = row

    for meter in meters:
        source = str(meter.get("id") or meter.get("label") or "balance")
        if source in matched and _pool(provider, meter)["id"] == "main":
            continue
        amounts = {field: number(meter.get(field)) for field in ("used", "limit", "remaining")}
        if all(value is None for value in amounts.values()):
            continue
        pool = _pool(provider, meter)
        key = _id("meter", pool, source)
        row = meter_record(key, single_line(meter.get("label")) or source,
                           single_line(meter.get("unit")), resets_at=timestamp(meter.get("resets_at")), **amounts)
        row.update(primary=pool["id"] == "main" and not meter.get("hidden_by_default"), pool=pool,
                   source_meter_id=source, **_freshness(provider, meter))
        rows[key] = row

    for meter in _items(provider.get("limit_meters")):
        if "source_window_id" in meter or "source_meter_id" in meter or not _valid(meter):
            continue
        row = dict(meter, **_freshness(provider, meter))
        expiry = timestamp(row.get("expires_at"))
        dates = row.pop("credit_expiries", None)
        if isinstance(dates, list):
            future = sorted(stamp for date in dates if isinstance(date, str)
                            and (stamp := timestamp(date)) and stamp > now)
            if future:
                row["credit_expiries"] = future
                expiry = future[0]
        if not expiry or expiry <= now:
            row.pop("expires_at", None)
        else:
            row["expires_at"] = expiry
        rows.setdefault(row["id"], row)
    return list(rows.values())


def _valid(row):
    if not isinstance(row, dict) or not isinstance(row.get("primary"), bool):
        return False
    if not all(isinstance(row.get(key), str) and row[key].strip() for key in ("id", "label", "unit")):
        return False
    pool = row.get("pool")
    if pool is not None and (not isinstance(pool, dict) or
                             not all(isinstance(pool.get(key), str) and pool[key].strip() for key in ("id", "label"))):
        return False
    if any(row.get(key) is not None and
           (not isinstance(row[key], (int, float)) or number(row[key]) is None)
           for key in ("used", "limit", "remaining")):
        return False
    return any(row.get(key) is not None for key in ("used", "limit", "remaining")) or bool(timestamp(row.get("resets_at")))


def read_limit_meters(provider, *, now=None):
    rows = provider.get("limit_meters")
    if isinstance(rows, list) and rows and all(map(_valid, rows)):
        if len({row["id"] for row in rows}) == len(rows):
            return rows
    return project_limit_meters({**provider, "limit_meters": []}, now=now)
