"""Read-only panel output from the shared snapshot; never contacts providers."""
from __future__ import annotations

import json
import math
import os
import re
from datetime import datetime, timezone
from pathlib import Path
from .limit_meters import read_limit_meters, single_line
from .paths import data_path
from .numbers import number
from .pace import _date
from .schema import timestamp

SHORT = {"claude": "CL", "codex": "CX", "gemini": "GM", "copilot": "CP"}
LABELS = {"claude": "Claude", "codex": "Codex", "gemini": "Gemini", "copilot": "Copilot"}
RESET_DUE = "Reset due"


def _text(value):
    return value if isinstance(value, str) else None


def day_duration(minutes):
    return f"{minutes // 1440}d{minutes % 1440 // 60:02}h"


def display_usage(used, estimated, rolled):
    return (0, True) if used is not None and rolled else (used, bool(estimated))


def quota_percent(used, estimated):
    return f"{'~' if estimated else ''}{used:.0f}%" if used is not None else "?"


def remaining(value, now):
    reset = _date(value)
    if reset is None:
        return "?"
    seconds = (reset - (now if now.tzinfo else now.replace(tzinfo=timezone.utc))).total_seconds()
    if seconds <= 0:
        return RESET_DUE
    minutes = int(seconds) // 60
    if minutes >= 1440:
        return day_duration(minutes)
    return f"{minutes // 60}h{minutes % 60:02}"


def limit_settings():
    """The main widget's pool choices; the app keeps them in its own config directory."""
    if os.name == "nt":
        root = Path(os.environ.get("APPDATA") or (Path.home() / "AppData" / "Roaming"))
    else:
        # The app ignores a relative XDG path, as the specification requires.
        root = Path(os.environ.get("XDG_CONFIG_HOME") or "")
        if not root.is_absolute():
            root = Path.home() / ".config"
    try:
        value = json.loads((root / "ai-usage" / "settings.json").read_text(encoding="utf-8"))
    except (OSError, ValueError, TypeError, RecursionError):
        return {}
    return value if isinstance(value, dict) else {}


def pool_key(provider, window):
    pool = window.get("pool")
    name = pool.get("id") if isinstance(pool, dict) else None
    name = name.strip() if isinstance(name, str) else ""
    return f"{provider}/{name or 'main'}"


def _amount(row, unit):
    used, limit, left = (number(row.get(field)) for field in ("used", "limit", "remaining"))
    if used is not None and limit is not None:
        return f"{used:g} {unit} of {limit:g} {unit} used"
    if left is not None:
        return f"{left:g} {unit} remaining"
    if used is not None:
        return f"{used:g} {unit} used"
    return f"{limit:g} {unit} limit" if limit is not None else "Usage unavailable"


def _limit_details(provider, key, now, visibility, stale):
    lines = []
    for row in read_limit_meters(provider, now=now.isoformat()):
        if visibility.get(pool_key(key, row)) is False:
            continue
        unit = single_line(row["unit"])
        reset = remaining(row.get("resets_at"), now)
        if unit == "%":
            used, estimated = display_usage(number(row.get("used")), row.get("estimated"), reset == RESET_DUE)
            usage = quota_percent(used, estimated) if used is not None else "Usage unavailable"
        else:
            usage = _amount(row, unit)
        values = [usage]
        if isinstance(row.get("credits"), dict):
            values.append(_amount(row["credits"], "credits"))
        if reset == RESET_DUE:
            values.append(reset)
        elif reset != "?":
            values.append(f"Resets in {reset}")
        elif unit == "%":
            values.append("Reset time unavailable")
        expiry = timestamp(row.get("expires_at"))
        if expiry and datetime.fromisoformat(expiry) > now:
            values.append(f"Next reported expiry {expiry}")
        if reset == RESET_DUE or row.get("stale", stale):
            captured = timestamp(row.get("captured_at") or provider.get("captured_at"))
            values.append(f"stale · captured {captured}" if captured else "stale")
        pool = row.get("pool")
        prefix = single_line(pool.get("label")) if isinstance(pool, dict) and pool_key(key, row) != f"{key}/main" else ""
        label = single_line(row["label"])
        if prefix and not label.startswith(prefix + " · "):
            label = f"{prefix} · {label}"
        lines.append(f"{label}: " + " · ".join(values))
    return lines


def report(snapshot, providers=None, window="session", now=None, visibility=None, show_all_limits=False):
    now = now or datetime.now(timezone.utc)
    generated_at = snapshot.get("generated_at")
    try:
        generated = datetime.fromisoformat(generated_at.replace("Z", "+00:00"))
        age = (now - generated).total_seconds()
        old_snapshot = age > 10 * 60
    except (TypeError, ValueError, AttributeError):
        old_snapshot = False
    records = {}
    for provider in snapshot.get("providers", []):
        if isinstance(provider, dict):
            provider_id = provider.get("id")
            if isinstance(provider_id, str) and provider_id.strip():
                records[provider_id] = provider
    visibility = visibility or {}
    default_providers = providers is None
    if default_providers:
        providers = [key for key, p in records.items() if key and p.get("state") in ("OK", "STALE")]
        if show_all_limits:
            providers = [key for key, p in records.items() if key and
                         (key in providers or p.get("state") not in ("DISABLED", "NOT_INSTALLED", "NO_SUBSCRIPTION"))]
    providers = list(providers)
    compact_providers = {key for key in providers if not default_providers or records[key].get("state") in ("OK", "STALE")}
    rows, details, percentages = [], [], []
    for key in providers:
        p = records.get(key, {})
        state = _text(p.get("state")) or "SOURCE_UNAVAILABLE"
        if old_snapshot and state in ("OK", "STALE"):
            state = "STALE"
        stale = bool(p.get("stale")) or state == "STALE"
        all_windows = []
        hidden_pool = False
        raw_windows = p.get("windows")
        for w in raw_windows if isinstance(raw_windows, list) else []:
            if not isinstance(w, dict):
                continue
            used = w.get("used_percent")
            if (isinstance(used, bool) or not isinstance(used, (int, float))
                    or (isinstance(used, float) and not math.isfinite(used))):
                used = None
            if state not in ("OK", "STALE", "RATE_LIMITED"):
                used = None
            if w.get("hidden_by_default") or used is None:
                continue
            if visibility.get(pool_key(key, w)) is False:
                hidden_pool = True
                continue
            reset = remaining(w.get("resets_at"), now)
            used, estimated = display_usage(max(0, min(100, used)), w.get("estimated"), reset == RESET_DUE)
            text = quota_percent(used, estimated)
            if reset == RESET_DUE:
                reset += " · stale"
            label = str(w.get("label") or w.get("id") or "Quota").replace("\n", " ")
            line = f"{label}: {text} · {reset}"
            all_windows.append({"label": label, "used_percent": used, "remaining": reset, "text": line, "kind": _text(w.get("kind")), "hidden": bool(w.get("hidden_by_default")), "estimated": estimated})
        # Every usable window was hidden by choice; drop non-error states so "?" is not read as a failure.
        skip_compact = key not in compact_providers or (hidden_pool and not all_windows and state in ("OK", "STALE"))
        label = LABELS.get(key) or str(p.get("label") or key).replace("\n", " ")
        heading = f"{label}: {state}" + (" [stale]" if stale else "")
        if show_all_limits:
            lines = _limit_details(p, key, now, visibility, stale) if state not in (
                "DISABLED", "NOT_INSTALLED", "NO_SUBSCRIPTION"
            ) else []
            if lines or (not skip_compact and state not in ("OK", "STALE")):
                details.append("\n".join([single_line(heading), *lines]))
        if skip_compact:
            continue
        selected = [w for w in all_windows if not w["hidden"] and (window == "both" and w["kind"] in ("session", "weekly") or w["kind"] == window)]
        bits = []
        for w in selected:
            pct = w["used_percent"]
            if pct is not None:
                percentages.append(pct)
            prefix = ("S " if w["kind"] == "session" else "W ") if window == "both" else ""
            bits.append(prefix + quota_percent(pct, w["estimated"]) + " · " + w["remaining"])
        compact = SHORT.get(key, key.upper()) + " " + (" / ".join(bits) or "?") + (" [stale]" if stale else "")
        rows.append({"id": key, "label": label, "short": SHORT.get(key, key.upper()), "plan": _text(p.get("plan")), "percentage": max((w["used_percent"] for w in selected if w["used_percent"] is not None), default=None), "text": compact, "state": state, "stale": stale, "windows": all_windows})
        if not show_all_limits:
            details.append(heading + "\n" + "\n".join(w["text"] for w in all_windows))
    percentage = max(percentages) if percentages else None
    severity = "crit" if percentage is not None and percentage >= 80 else "warn" if percentage is not None and percentage >= 50 else "ok"
    return {"text": " | ".join(r["text"] for r in rows) or "Quota ?", "tooltip": "\n\n".join(details), "class": severity, "percentage": percentage, "providers": rows, "generated_at": _text(snapshot.get("generated_at"))}


def render(format="plain", providers=None, window="session"):
    try:
        value = json.loads(data_path("snapshot.json").read_text(encoding="utf-8"))
        if not isinstance(value, dict) or not isinstance(value.get("providers"), list):
            value = {}
    except (OSError, ValueError, RecursionError):
        value = {}
    settings = limit_settings()
    visibility = settings.get("limitVisibility")
    result = report(value, providers, window, visibility=visibility if isinstance(visibility, dict) else {},
                    show_all_limits=settings.get("showExtraWindows") is True)
    if format == "waybar":
        import html

        result = {key: result[key] for key in ("text", "tooltip", "class", "percentage")}
        result["text"] = html.escape(result["text"])
        result["tooltip"] = html.escape(result["tooltip"])
    if format in ("json", "waybar"):
        text = json.dumps(result, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
    else:
        text = result["text"].replace("\n", " ")
    text = re.sub(r"[\ud800-\udfff]", "\ufffd", text)
    if format == "polybar":
        return text.replace("%{", "%%{")
    if format == "i3blocks":
        return text + "\n" + text
    return text
