"""Local status output for Claude Code and terminal integrations."""
from __future__ import annotations

import json
import os
import sys
import threading
from datetime import datetime, timedelta, timezone
from unicodedata import combining, east_asian_width

from .bar import SHORT, day_duration, display_usage, pool_key, quota_percent, remaining, snapshot_is_old
from .forecast import _objects, calculate_forecast, read_samples
from .hooks import MAX_HOOK_INPUT, _chain, _claude, _write_claude_observation, claude_windows
from .limit_meters import single_line
from .numbers import number
from .pace import _date
from .providers import METADATA
from .paths import data_path, desktop_settings, read_json_store, setting_enabled
from .display_privacy import private_snapshot, public_account

PRESETS = {
    "compact": ("session", "limit", "weekly"),
    "full": ("model", "session", "limit", "pace", "weekly", "context", "others"),
    "two-line": ("model", "session", "limit", "pace", "weekly", "context", "others"),
}
DROP_ORDER = ("others", "model", "context", "pace", "weekly", "limit", "session")
FIRST_LINE = {"model", "session", "limit", "pace"}
INPUT_TIMEOUT = .020
FALLBACK = "AI Usage"


def parse_segments(segments):
    if not segments or any(not isinstance(item, str) or item not in DROP_ORDER for item in segments):
        raise ValueError("expected statusline segment IDs")
    return tuple(dict.fromkeys(segments))


def _settings():
    try:
        config = read_json_store(data_path("statusline.json"))
        if ("preset" in config and config["preset"] not in PRESETS
                or "segments" in config and not isinstance(config["segments"], list)
                or "color" in config and type(config["color"]) is not bool):
            raise ValueError("invalid statusline settings")
        if "segments" in config:
            config["segments"] = parse_segments(config["segments"])
        return config, False
    except (OSError, ValueError, TypeError, RecursionError):
        return {}, True


def _input():
    stream = getattr(sys.stdin, "buffer", sys.stdin)
    chunks = []

    def read():
        try:
            try:
                fd = stream.fileno()
            except (AttributeError, OSError):
                data = stream.read(MAX_HOOK_INPUT + 1)
                chunks.append(data.encode("utf-8") if isinstance(data, str) else data)
                return
            # A blocked daemon must not hold Python's buffered stdin lock at exit.
            left = MAX_HOOK_INPUT + 1
            while left:
                chunk = os.read(fd, min(left, 65536))
                if not chunk:
                    break
                chunks.append(chunk)
                left -= len(chunk)
        except (OSError, ValueError):
            chunks.clear()

    reader = threading.Thread(target=read, daemon=True)
    reader.start()
    reader.join(timeout=INPUT_TIMEOUT)
    if reader.is_alive():
        return b""
    raw = b"".join(chunks)
    return raw if len(raw) <= MAX_HOOK_INPUT else b""


def _snapshot(now):
    try:
        snapshot = read_json_store(data_path("snapshot.json"))
    except (OSError, ValueError, RecursionError):
        return {}
    if snapshot_is_old(snapshot, now):
        # Hides forecasts, which only hold for readings that are still being refreshed.
        for provider in _objects(snapshot.get("providers")):
            provider["stale"] = True
    return snapshot


def provider_hidden(settings, provider_id):
    """Whether the user hid this provider, or `provider~pool`, in the widget."""
    hidden = settings.get("hiddenProviders")
    return isinstance(hidden, list) and provider_id in hidden


def limit_hidden(settings, provider_id, row):
    """Whether the user hid this limit, its pool or its provider in the widget."""
    key = pool_key(provider_id, row)
    visibility = settings.get("limitVisibility")
    return (provider_hidden(settings, provider_id)
            or provider_hidden(settings, f"{provider_id}~{key[len(provider_id) + 1:]}")
            or isinstance(visibility, dict) and visibility.get(key) is False)


def _provider_rows(snapshot):
    for provider in _objects(snapshot.get("providers")):
        pid = provider.get("id")
        if isinstance(pid, str) and pid and provider.get("state") != "DISABLED":
            yield provider, [w for w in _objects(provider.get("windows")) if not w.get("hidden_by_default")]


def _used(provider, window):
    if provider.get("state") not in ("OK", "STALE", "RATE_LIMITED"):
        return None
    used = number(window.get("used_percent"))
    return used if used is not None and 0 <= used <= 100 else None


def _primary(windows):
    return min(windows, key=lambda w: (
        pool_key("", w) != "/main", w.get("kind") != "session", w.get("kind") != "weekly"),
        default={})


def _short(provider):
    pid = provider["id"]
    return SHORT.get(pid) or single_line(pid).upper() or "?"


def _window_usage(provider, window, now):
    reset = _date(window.get("resets_at"))
    return display_usage(_used(provider, window), window.get("estimated"), reset is not None and reset <= now)


def _limit_label(window):
    pool = window.get("pool")
    if isinstance(pool, dict) and pool_key("", window) != "/main":
        return single_line(pool.get("label")) or single_line(pool.get("id"))
    kind = window.get("kind")
    if kind == "session":
        return ""
    if kind == "weekly":
        return "W"
    return single_line(window.get("label")) or single_line(kind) or single_line(window.get("id"))


def _limit_minutes(forecast, now):
    if not isinstance(forecast, dict) or forecast.get("will_last") is not False:
        return None
    exhausts = _date(forecast.get("exhausts_at"))
    if exhausts is not None:
        return max(0, round((exhausts - now).total_seconds() / 60))
    minutes = number(forecast.get("minutes_to_limit"))
    return round(minutes) if minutes is not None and minutes >= 0 else None


def _duration(minutes):
    if minutes >= 1440:
        return f"~{day_duration(minutes)}"
    hours, minutes = divmod(minutes, 60)
    if hours:
        return f"~{hours}h{minutes:02}m"
    return f"~{minutes}m"


def _stored_forecast(provider, window, now):
    reset = _date(window.get("resets_at"))
    forecast = window.get("forecast")
    used = _used(provider, window)
    if (provider.get("state") == "OK" and not provider.get("stale") and reset and reset > now
            and used is not None and 0 < used < 100 and isinstance(forecast, dict)):
        # As in the widget, a forecast expires ten minutes after the reading behind it.
        stamp = next((value for value in (forecast.get("computed_at"), window.get("captured_at"),
                                          provider.get("captured_at"), provider.get("last_success_at"))
                      if value is not None), None)
        measured = _date(stamp)
        if stamp is None or (measured is not None and timedelta(0) <= now - measured <= timedelta(minutes=10)):
            return forecast
    return None


def render_status(as_json=False):
    now = datetime.now(timezone.utc)
    settings = desktop_settings()
    hide_account = setting_enabled(settings, "privacy", "hide_account")
    snapshot = _snapshot(now)
    # Choices are stored under real names, so they are matched before names are hidden.
    for provider, windows in _provider_rows(snapshot):
        provider["hidden"] = provider_hidden(settings, provider["id"])
        for w in windows:
            w["hidden"] = limit_hidden(settings, provider["id"], w)
    if hide_account:
        snapshot = private_snapshot(snapshot)
    rows, pieces = [], []
    for provider, windows in _provider_rows(snapshot):
        account = public_account(provider)
        identity = {"account": account} if hide_account or account is not None else {}
        # Scripts keep every row and can skip the marked ones; only the line leaves them out.
        rows.extend({"provider": provider["id"], "window": w.get("id"), "used": _window_usage(provider, w, now)[0],
                     "resets_at": w.get("resets_at"), "forecast": _stored_forecast(provider, w, now), **identity,
                     **({"hidden": True} if w.get("hidden") else {})}
                    for w in windows)
        shown = [w for w in windows if not w.get("hidden")]
        if provider.get("hidden") or windows and not shown:
            continue
        primary = _primary([w for w in shown if _used(provider, w) is not None])
        used, estimated = _window_usage(provider, primary, now)
        minutes = _limit_minutes(_stored_forecast(provider, primary, now), now)
        label = _limit_label(primary) if minutes is not None else ""
        text = " ".join(part for part in (_short(provider), label, quota_percent(used, estimated)) if part)
        pieces.append(text if minutes is None else f"{text} {_duration(minutes)}")
    return json.dumps(rows, separators=(",", ":")) if as_json else " │ ".join(pieces) or FALLBACK


def _claude_segments(provider, windows, live, samples, now, ascii_only, hide_account):
    values, forecasts, labels = {}, {}, {}
    for kind, prefix in (("session", "CL"), ("weekly", "W")):
        source = provider
        window = live.get(kind)
        if window is None:
            window = _primary([w for w in windows if w.get("kind") == kind and _used(provider, w) is not None])
        else:
            source = {"id": "claude", "state": "OK"}
        used, estimated = _window_usage(source, window, now)
        if used is None:
            continue
        if hide_account:
            label = "Quota pool" if pool_key("", window) != "/main" else "W" if kind == "weekly" else ""
        else:
            label = _limit_label(window)
        if label:
            prefix = f"CL {label}" if kind == "session" else label
        countdown = ""
        reset = _date(window.get("resets_at"))
        if kind == "session" and reset:
            countdown = " " + remaining(reset.isoformat(), now)
        values[kind] = (f"{prefix} {quota_percent(used, estimated)}{countdown}", used)
        forecast = calculate_forecast(source, window, now=now, samples=samples)
        if forecast is None and kind not in live and samples is not None:
            forecast = _stored_forecast(source, window, now)
        if forecast is not None:
            forecasts[kind] = forecast
            labels[kind] = label
    limits = [(minutes, kind) for kind, forecast in forecasts.items()
              if (minutes := _limit_minutes(forecast, now)) is not None]
    attached_limit = None
    if limits:
        minutes, kind = min(limits)
        duration = _duration(minutes)
        label = labels[kind]
        values["limit"] = (f"{label} {duration}" if label else duration, None)
        if label:
            attached_limit = kind, duration
    if forecasts:
        delta = number((forecasts.get("session") or forecasts["weekly"]).get("pace_delta"))
        if delta is not None and round(delta):
            arrow = ("+" if delta > 0 else "-") if ascii_only else ("⇡" if delta > 0 else "⇣")
            values["pace"] = (f"{arrow}{abs(delta):.0f}%", None)
    return values, attached_limit


def _percent(text, used, color):
    if used is None or not color:
        return text
    code = 31 if used >= 80 else 33 if used >= 50 else 32
    return f"\x1b[{code}m{text}\x1b[0m"


def _cells(text):
    return sum(0 if combining(ch) else 2 if east_asian_width(ch) in ("W", "F") else 1 for ch in text)


def _lines(values, segments, preset, separator, width, styled, bad_config, attached_limit):
    keys = [key for key in segments if key in values]
    attached_to, duration = attached_limit or (None, "")
    if attached_to in keys and "limit" in keys:
        keys.remove("limit")
        keys.insert(keys.index(attached_to) + 1, "limit")
    first_line = FIRST_LINE - {"limit"} if attached_to == "weekly" else FIRST_LINE
    lines = [keys]
    if preset == "two-line":
        lines = [[key for key in keys if key in first_line], [key for key in keys if key not in first_line]]

    def join(line, text):
        pieces = []
        for index, key in enumerate(line):
            if key == "limit" and index and line[index - 1] == attached_to:
                pieces[-1] += " " + duration
            else:
                pieces.append(text.get(key, values[key]))
        return separator.join(pieces)

    if width:
        for line in lines:
            for key in DROP_ORDER:
                if _cells(join(line, values)) <= width:
                    break
                if key in line:
                    line.remove(key)
    if bad_config:
        # The warning only takes space that the quota data left over.
        values["!cfg"] = "!cfg"
        lines[-1].append("!cfg")
        if width and _cells(join(lines[-1], values)) > width:
            lines[-1].pop()
    return "\n".join(join(line, styled) for line in lines if line)


def _width(value):
    if value is not None:
        return value
    try:
        return max(0, int(os.environ.get("COLUMNS", "0")))
    except ValueError:
        return 0


def _render(payload, observation, now, samples, *, preset=None, segments=None,
            no_color=False, ascii_only=False, width=None):
    config, bad_config = _settings()
    preset = preset or config.get("preset", "compact")
    segments = segments or config.get("segments", PRESETS[preset])
    color = config.get("color", True) and not no_color and "NO_COLOR" not in os.environ
    desktop = desktop_settings()
    snapshot = _snapshot(now)
    hide_account = setting_enabled(desktop, "privacy", "hide_account")
    providers = [(provider, [w for w in windows if not limit_hidden(desktop, provider["id"], w)])
                 for provider, windows in _provider_rows(snapshot)]
    claude, windows = next(((p, w) for p, w in providers if p["id"] == "claude"), ({}, []))
    live = {w["kind"]: w for w in claude_windows(observation or {}) if not limit_hidden(desktop, "claude", w)}
    values, attached_limit = _claude_segments(claude, windows, live, samples, now, ascii_only, hide_account)
    model = payload.get("model")
    if not hide_account and isinstance(model, dict):
        model = single_line(model.get("display_name")) or single_line(model.get("id"))
        if model:
            values["model"] = model, None
    context = payload.get("context_window")
    if isinstance(context, dict):
        used = number(context.get("used_percentage"))
        if used is not None and 0 <= used <= 100:
            values["context"] = f"Ctx {used:.0f}%", used
    others = []
    for provider, windows in providers:
        if provider["id"] == "claude":
            continue
        primary = _primary([w for w in windows if _used(provider, w) is not None])
        used, estimated = _window_usage(provider, primary, now)
        if used is not None:
            short = "Provider" if hide_account and provider["id"] not in METADATA else _short(provider)
            others.append((f"{short} {quota_percent(used, estimated)}", used))
    styled = {key: _percent(text, used, color) for key, (text, used) in values.items()}
    plain = {key: text for key, (text, _) in values.items()}
    if others:
        plain["others"] = " / ".join(text for text, _ in others)
        styled["others"] = " / ".join(_percent(text, used, color) for text, used in others)
    width = _width(width)
    separator = " | " if ascii_only else " · "
    return (_lines(plain, segments, preset, separator, width, styled, bad_config, attached_limit)
            or FALLBACK[:width or None])


def run_statusline(chain=None, *, chain_shell=None, **options):
    raw = b""
    try:
        raw = _input()
        try:
            payload = json.loads(raw.decode("utf-8"))
        except (ValueError, RecursionError):
            payload = {}
        payload = payload if isinstance(payload, dict) else {}
        observation = _claude(payload)
        if observation:
            samples = _write_claude_observation(observation)
            now = datetime.fromtimestamp(observation["epoch"], timezone.utc)
        else:
            now = datetime.now(timezone.utc)
            samples = read_samples(now)
        line = _render(payload, observation, now, samples, **options)
    except Exception:
        line = FALLBACK
    if chain or chain_shell:
        try:
            _, output = _chain(chain_shell or chain, raw, shell=bool(chain_shell))
            if output:
                output = output if output.endswith(b"\n") else output + b"\n"
                if hasattr(sys.stdout, "buffer"):
                    sys.stdout.buffer.write(output)
                    sys.stdout.buffer.flush()
                else:
                    print(output.decode("utf-8", errors="replace"), end="")
        except Exception:
            # The local statusline remains available if a chained command fails.
            pass
    try:
        print(line)
    except UnicodeError:
        print(FALLBACK)
    return 0
