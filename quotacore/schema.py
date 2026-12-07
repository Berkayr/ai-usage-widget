"""Schema v1 for normalized quota snapshots.

Snapshots contain a generation timestamp and ordered provider records. A
provider describes where and when its quota was measured, its freshness and
availability state, and every quota window returned by that provider. Unknown
usage percentages stay null; they are never represented as zero. The collector
may attach a provider-level ``limit_meters`` projection alongside the legacy
windows and meters. Providers can have an optional display-only ``account``
object (name, email and organization) and a ``service_status`` object
(``indicator``, ``checked_at`` as epoch seconds) for a recent public incident.
Service status is independent of the provider quota state.

Quota windows may include ``hidden_by_default: true`` when the value is not
useful by default (for example, empty credits, provider-specific extra windows,
or non-primary Gemini model groups). ``raw_label`` preserves a provider's
original label when its display label is normalized to "Extra window".

Each quota window carries ``pool: {"id": str, "label": str}`` identifying the
quota pool it belongs to (additive, schema v1). The primary pool uses id
``"main"`` with the provider's short label (or primary group name for Gemini);
secondary model or group pools use a stable slug id and display label.

Eligible windows may carry an optional ``forecast`` with ``method`` (recent or
window_avg), ``rate_per_hour``, ``minutes_to_limit``, ``exhausts_at``,
``will_last``, ``projected_at_reset``, ``pace_expected``, ``pace_delta``, and
``computed_at``. When usage is projected to last until reset, exhaustion time
and minutes are null. Rates and pace deltas are in percentage points.

Reset-credit rows in ``limit_meters`` (``id: "meter/main/reset-credits"``) may
carry optional ``credit_expiries`` (sorted future UTC ISO 8601 dates),
``expires_at`` (earliest upcoming expiry), and an additive ``grants`` list of
``{"label": str, "left": int, "total": int, "ends_at": str, "usable_now": bool}``
entries when reported by opt-in provider endpoints such as Claude reset grants.
Claude entries also carry ``paused`` (boolean, absent in older snapshots); a
paused grant is excluded from the available count and summary expiries.
"""
from __future__ import annotations

import hashlib
import json
from datetime import datetime, timezone
from typing import Any

from .numbers import number

SCHEMA_VERSION = 1

CLAUDE_WINDOW_ALIASES = {"fiveHour": "five", "five_hour": "five",
                         "sevenDay": "seven", "seven_day": "seven"}


def canonical_window_id(provider, window):
    return CLAUDE_WINDOW_ALIASES.get(window, window) if provider == "claude" and isinstance(window, str) else window


def identity_digest(*parts):
    encoded = json.dumps(parts, ensure_ascii=True, separators=(",", ":")).encode("ascii")
    return hashlib.sha256(encoded).hexdigest()


def account_key(provider):
    account = provider.get("account")
    if isinstance(account, dict):
        for field in ("id", "account_id", "email", "organization", "organisation", "name", "label"):
            value = account.get(field)
            if isinstance(value, str) and value.strip():
                account = value
                break
    if isinstance(account, str) and account.strip():
        return identity_digest(provider.get("id"), account.strip())
    return None


def iso_now() -> str:
    return datetime.now(timezone.utc).isoformat()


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


def provider_record(provider_id: str, label: str, *, plan: str | None = None,
                    state: str = "SOURCE_UNAVAILABLE", source: str | None = None,
                    captured_at: str | None = None, last_success_at: str | None = None,
                    stale: bool = False, error: str | None = None,
                    windows: list[dict[str, Any]] | None = None,
                    category: str | None = None, meters: list[dict[str, Any]] | None = None,
                    experimental: bool = False, auth: str | None = None) -> dict[str, Any]:
    defaults = {"claude": ("subscription", "local-file"), "codex": ("subscription", "cli-login"),
                "gemini": ("subscription", "cli-login"), "copilot": ("credits", "cli-login"),
                "openrouter": ("api-balance", "api-key"), "deepseek": ("api-balance", "api-key"),
                "jetbrains": ("credits", "local-file"), "zai": ("subscription", "api-key"),
                "moonshot": ("api-balance", "api-key"), "siliconflow": ("api-balance", "api-key"),
                "openai_admin": ("api-balance", "api-key"), "anthropic_admin": ("api-balance", "api-key")}
    default_category, default_auth = defaults.get(provider_id, ("subscription", "none"))
    return {"id": provider_id, "label": label, "plan": plan, "state": state,
            "source": source, "captured_at": captured_at, "last_success_at": last_success_at,
            "stale": stale, "error": error, "windows": windows or [], "category": category or default_category,
            "meters": meters or [], "experimental": experimental, "auth": auth or default_auth}


def meter_record(meter_id: str, label: str, unit: str, *, used: float | None = None,
                 limit: float | None = None, remaining: float | None = None,
                 resets_at: str | None = None) -> dict[str, Any]:
    return {"id": str(meter_id), "label": label, "unit": unit,
            "used": used if number(used) is not None else None,
            "limit": limit if number(limit) is not None else None,
            "remaining": remaining if number(remaining) is not None else None,
            "resets_at": resets_at}


def window_record(window_id: str, label: str, used_percent: float | None,
                  resets_at: str | None = None, window_minutes: int | None = None,
                  kind: str = "other", *, hidden_by_default: bool = False,
                  raw_label: str | None = None,
                  pool: dict[str, str] | None = None) -> dict[str, Any]:
    used_percent = number(used_percent)
    if used_percent is not None:
        used_percent = max(0.0, min(100.0, used_percent))
    result: dict[str, Any] = {"id": str(window_id), "label": label, "used_percent": used_percent,
                              "resets_at": resets_at, "window_minutes": window_minutes, "kind": kind}
    if isinstance(pool, dict) and pool.get("id") and pool.get("label"):
        result["pool"] = {"id": str(pool["id"]), "label": str(pool["label"])}
    if hidden_by_default or used_percent is None and resets_at is None:
        result["hidden_by_default"] = True
    if raw_label is not None:
        result["raw_label"] = raw_label
    return result


def snapshot(providers: list[dict[str, Any]]) -> dict[str, Any]:
    return {"schema": SCHEMA_VERSION, "generated_at": iso_now(), "providers": providers}
