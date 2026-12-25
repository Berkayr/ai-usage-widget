"""Quota pacing calculations and compact persistence helpers."""
from __future__ import annotations

from datetime import datetime, timedelta, timezone
from math import isfinite
from typing import Any

from .numbers import MAX_WINDOW_MINUTES, number

# Providers report the same reset a little differently each time.
RESET_JITTER = timedelta(seconds=60)
DEFAULT_CEILINGS = {"codex": 90.0, "gemini": 100.0, "claude": 90.0}


def _date(value: str | None) -> datetime | None:
    if not isinstance(value, str) or not value:
        return None
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
        return parsed.replace(tzinfo=timezone.utc) if parsed.tzinfo is None else parsed
    except (ValueError, TypeError):
        return None


def window_length(window: dict[str, Any]) -> int | None:
    length = window.get("window_minutes")
    if type(length) in (int, float) and 1 <= length <= MAX_WINDOW_MINUTES:
        return int(length)
    hint = " ".join(str(window.get(k, "")) for k in ("kind", "id", "label")).lower()
    if "session" in hint or "5h" in hint or "five_hour" in hint:
        return 300
    if "weekly" in hint or "week" in hint or "7d" in hint or "seven_day" in hint:
        return 10080
    return None


def _age_minutes(provider: dict[str, Any], now: datetime) -> float | None:
    for field in ("captured_at", "last_success_at"):
        stamp = _date(provider.get(field))
        if stamp is not None and stamp <= now:
            return (now - stamp).total_seconds() / 60
    return None


def calculate_pace(snapshot: dict[str, Any], *, now: datetime | None = None,
                   ceilings: dict[str, float] | None = None,
                   previous_profiles: dict[str, str] | None = None,
                   max_age_minutes: float = 30, forecast_samples=None) -> dict[str, Any]:
    """Build a pacing report. Pure apart from the supplied snapshot and clock."""
    now = now or datetime.now(timezone.utc)
    if now.tzinfo is None:
        now = now.replace(tzinfo=timezone.utc)
    ceilings = ceilings or {}
    if not isinstance(previous_profiles, dict):
        previous_profiles = {}
    if forecast_samples is not None:
        from .forecast import calculate_forecast

    output = []
    providers = snapshot.get("providers")
    for provider in providers if isinstance(providers, list) else []:
        if not isinstance(provider, dict):
            continue
        sources = provider.get("windows")
        if not isinstance(sources, list):
            continue
        pid = str(provider.get("id", "unknown"))
        age = _age_minutes(provider, now)
        state = provider.get("state")
        stale = bool(provider.get("stale") or provider.get("error") or state != "OK")
        hard_unknown = not isinstance(state, str) or state in {
            "AUTH_REQUIRED", "NO_SUBSCRIPTION", "DISABLED", "NOT_INSTALLED",
        }
        stale_usable = stale and not hard_unknown and age is not None and age <= max_age_minutes
        windows = []
        for source in sources:
            if not isinstance(source, dict) or source.get("hidden_by_default"):
                continue
            used = number(source.get("used_percent"))
            reset = _date(source.get("resets_at"))
            if used is None or reset is None:
                continue
            used = max(0.0, min(100.0, used))
            length = window_length(source)
            rolled = reset <= now
            if rolled and length is not None:
                period = timedelta(minutes=length)
                try:
                    reset += ((now - reset) // period + 1) * period
                except OverflowError:
                    length = None
                else:
                    used = 0.0
            common = {"id": source.get("id"), "label": source.get("label"), "kind": source.get("kind"),
                      "used": used, "resets_at": reset.isoformat()}
            if forecast_samples is not None:
                forecast = calculate_forecast(provider, source, now=now, samples=forecast_samples)
                if forecast is not None:
                    common["forecast"] = forecast
            if length is None:
                windows.append({**common, "status": "unknown"})
                continue
            elapsed = max(0.0, min(1.0, 1 - max(0.0, (reset - now).total_seconds() / 60) / length))
            ceiling = number(ceilings.get(pid))
            if ceiling is None:
                ceiling = DEFAULT_CEILINGS.get(pid, 90.0)
            expected = ceiling * elapsed
            projected = min(100.0, used / max(elapsed, 0.05))
            windows.append({**common, "status": "known", "window_minutes": length, **({"rolled": True} if rolled else {}),
                            "used": round(used, 2), "elapsed": round(elapsed, 4),
                            "gap": round(expected - used, 2), "hours_left": round(max(0, (reset-now).total_seconds()) / 3600, 2),
                            "projected_unused": round(max(0.0, ceiling - projected), 2), "ceiling": ceiling})
        if not windows:
            continue
        bad_state = hard_unknown or (stale and not stale_usable)
        valid = [w for w in windows if w["status"] == "known"]
        if bad_state:
            profile = "UNKNOWN"
        elif not valid:
            profile = "UNKNOWN"
        else:
            short = [w for w in valid if w["window_minutes"] <= 300]
            weekly = [w for w in valid if w["window_minutes"] >= 10000]
            if any(w["used"] >= 85 for w in short) or any(w["gap"] <= -10 for w in weekly):
                profile = "SAVE"
            elif any(w["elapsed"] >= .85 and w["ceiling"] - w["used"] >= 10 for w in weekly) and not any(w["used"] >= 85 for w in short):
                profile = "LAST_CALL"
            elif any(w["gap"] >= 15 for w in weekly):
                profile = "SPARE"
            elif previous_profiles.get(pid) == "SPARE" and any(w["gap"] >= 5 for w in weekly):
                profile = "SPARE"
            else:
                profile = "NORMAL"
        item = {"id": pid, "label": provider.get("label", pid), "profile": profile, "windows": windows}
        if stale_usable:
            item.update(stale=True, age_minutes=round(age, 2))
        output.append(item)
    return {"generated_at": now.astimezone(timezone.utc).isoformat(), "providers": output}


def _reset_windows(report):
    if not isinstance(report, dict) or not isinstance(report.get("providers"), list):
        return
    for provider in report["providers"]:
        if not isinstance(provider, dict) or not isinstance(provider.get("windows"), list):
            continue
        provider_id = provider.get("id")
        if not isinstance(provider_id, str):
            continue
        for window in provider["windows"]:
            if isinstance(window, dict) and isinstance(window.get("id"), str):
                yield (provider_id, window["id"]), window


def reset_events(current: dict[str, Any], previous: dict[str, Any] | None) -> list[dict[str, Any]]:
    """Detect reset timestamps moving forward since the prior run."""
    old = dict(_reset_windows(previous))
    events = []
    for key, window in _reset_windows(current):
        prior = old.get(key, {})
        old_reset, new_reset = _date(prior.get("resets_at")), _date(window.get("resets_at"))
        if old_reset and new_reset and new_reset - old_reset > RESET_JITTER:
            ceiling, used = number(prior.get("ceiling", 90)), number(prior.get("used", 0))
            if ceiling is None or used is None or not isfinite(ceiling - used):
                continue
            events.append({"event": "reset", "provider": key[0], "window": key[1],
                           "last_used_percent": prior.get("used"), "unused": round(ceiling - used, 2),
                           "resets_at": prior.get("resets_at")})
    return events
