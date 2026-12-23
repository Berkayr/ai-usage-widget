"""Decide quota notifications from saved settings and fresh observations."""
from datetime import timedelta, timezone
import json
import sys
from uuid import uuid4

from .forecast import MAX_MINUTES, _objects, _sample_number
from .limit_meters import _pool
from .pace import _date, window_length
from .paths import atomic_json, config_dir, data_path, desktop_settings, file_lock, read_json_store
from .providers import METADATA
from .schema import CLAUDE_WINDOW_ALIASES, account_key, identity_digest

STATE_FILE = "notification-state.json"
PENDING = "_pending"
REVISION = "_revision"
RECOVERING = "_recovering"
WEBHOOK_TARGET_KEY = "notification_webhook_target"
MAX_AGE = timedelta(minutes=10)
KINDS = ("threshold", "forecast", "reset", "use_or_lose")
SAFE_WINDOW_LABELS = {
    "Chat", "Premium interactions", "Tool calls (monthly)", "Monthly spend",
    "Credits", "Extra window",
}


def _object(value):
    return value if isinstance(value, dict) else {}


def _clock(value):
    if (isinstance(value, str) and len(value) == 5 and value[2] == ":"
            and value.isascii() and value[:2].isdigit() and value[3:].isdigit()):
        hours, minutes = int(value[:2]), int(value[3:])
        if hours < 24 and minutes < 60:
            return 60 * hours + minutes
    return None


def _quiet(options, now):
    start, end = (_clock(options.get(key)) for key in ("quiet_start", "quiet_end"))
    if start is None or end is None or start == end:
        return False
    current = 60 * now.hour + now.minute
    return start <= current < end if start < end else current >= start or current < end


def _fresh(stamp, now):
    return stamp is not None and timedelta(0) <= now - stamp <= MAX_AGE


def _unreliable(row):
    return (any(row.get(flag) for flag in ("stale", "cached", "estimated", "unknown"))
            or row.get("source") in ("cache", "cached", "estimated", "unknown"))


def _widget_visibility(settings):
    keys = ("limitVisibility", "showExtraWindows", "shape", "widgetProviders")
    main = {key: settings.get(key) for key in keys}
    yield main
    for widget in _objects(settings.get("widgets")):
        overrides = _object(widget.get("overrides"))
        yield dict(main, **{key: overrides[key] for key in keys if key in overrides})


def _window_visible(widgets, provider_id, pool, extra):
    card = f"{provider_id}~{pool}"
    for widget in widgets:
        selection = widget.get("widgetProviders")
        if (widget.get("shape") in ("pill", "circle") and isinstance(selection, list)
                and provider_id not in selection and card not in selection):
            continue
        flag = _object(widget.get("limitVisibility")).get(f"{provider_id}/{pool}")
        if flag is not False and (not extra or flag is True or widget.get("showExtraWindows") is True):
            return True
    return False


def _visibility(settings):
    raw_hidden = settings.get("hiddenProviders")
    hidden = raw_hidden if isinstance(raw_hidden, list) else []
    widgets = list(_widget_visibility(settings))

    def visible(provider_id, pool, extra):
        return (provider_id not in hidden and f"{provider_id}~{pool}" not in hidden
                and _window_visible(widgets, provider_id, pool, extra))
    return visible


def _visible_windows(snapshot, settings, now):
    visible = _visibility(settings)
    for provider in _objects(snapshot.get("providers")):
        provider_id = provider.get("id")
        if (not isinstance(provider_id, str) or provider_id not in METADATA
                or provider.get("state") != "OK" or _unreliable(provider)):
            continue
        provider_stamp = _date(provider.get("captured_at") or provider.get("last_success_at"))
        if not _fresh(provider_stamp, now):
            continue
        account = account_key(provider)
        for window in _objects(provider.get("windows")):
            pool = _pool(provider, window)["id"]
            extra = bool(pool != "main" or window.get("hidden_by_default") or window.get("limit_extra"))
            if not visible(provider_id, pool, extra):
                continue
            used = _sample_number(window.get("used_percent"))
            captured = _date(window["captured_at"]) if "captured_at" in window else provider_stamp
            reset = _date(window.get("resets_at"))
            identity = window.get("limit_identity") or window.get("id")
            if (not isinstance(identity, str) or not identity or _unreliable(window)
                    or not _fresh(captured, now) or used is None or not 0 <= used <= 100
                    or (window.get("resets_at") is not None and (reset is None or reset <= now))):
                continue
            if provider_id == "claude" and pool == "main":
                identity = CLAUDE_WINDOW_ALIASES.get(identity, identity)
            key = identity_digest(provider_id, pool, identity, account)
            yield key, (provider_id, pool, extra), window, used, captured, reset


def _window_label(window, length):
    # Provider-supplied pool and window names can contain account identifiers.
    label = window.get("label")
    if isinstance(label, str) and label in SAFE_WINDOW_LABELS:
        return label
    for unit, minutes in (("day", 1440), ("hour", 60), ("minute", 1)):
        if length and length % minutes == 0:
            return f"{length // minutes}-{unit} limit"
    return "Model quota" if window.get("kind") == "model" else "Quota"


def _thresholds(options):
    raw = options.get("thresholds", [70, 90, 100])
    if not isinstance(raw, list):
        raw = [70, 90, 100]
    return sorted({level for level in raw if type(level) is int and 1 <= level <= 100})


def _forecast_due(window, used, remaining, lead, now):
    forecast = _object(window.get("forecast"))
    minutes = _sample_number(forecast.get("minutes_to_limit"))
    if minutes is not None and minutes >= MAX_MINUTES:
        minutes = _sample_number(forecast.get("uncapped_minutes_to_limit"))
    computed = _date(forecast.get("computed_at"))
    if (not 0 < used < 100 or minutes is None or minutes < 0
            or forecast.get("method") not in ("recent", "window_avg")
            or forecast.get("will_last") is not False or _unreliable(forecast) or not _fresh(computed, now)):
        return False
    until_exhaustion = minutes - (now - computed).total_seconds() / 60 if minutes else 0
    return 0 <= until_exhaustion < remaining and remaining - until_exhaustion >= lead


def _threshold_events(options, previous, used, quiet, pending):
    events = []
    defer = False
    if options.get("threshold") is True:
        for level in _thresholds(options):
            if used < level or not (previous < level or (level == 100 and pending)):
                continue
            if not quiet:
                events.append(("threshold", level))
            elif level == 100:
                defer = True
    return events, defer


def _evaluate(window, used, captured, reset, prior, options, now):
    old_stamp = _date(prior.get("captured"))
    if old_stamp is not None and captured < old_stamp <= now:
        return None
    old_reset = _date(prior.get("reset"))
    # Before the previous deadline, a revised reset timestamp still describes the same period.
    past_deadline = old_reset is not None and old_reset <= captured
    rolled = past_deadline and reset is not None and reset > old_reset
    previous = _sample_number(prior.get("used"))
    pre_reset = _sample_number(prior.get("pre_reset_used"))
    quiet = _quiet(options, now)
    events, pending = _threshold_events(
        options, 0 if rolled and pre_reset is None else used if previous is None else previous, used, quiet,
        not rolled and prior.get("pending_100") is True)
    old_fired = prior.get("fired")
    fired = set() if rolled or not isinstance(old_fired, list) else {kind for kind in KINDS if kind in old_fired}
    old_used = pre_reset if pre_reset is not None else previous
    if rolled and old_used is not None and old_used >= 50 and options.get("reset") is True and not quiet:
        events.insert(0, ("reset", None))
    length = window_length(window)
    if reset is not None:
        remaining = (reset - now).total_seconds() / 60
        lead = options.get("forecast_lead_minutes")
        lead = lead if type(lead) is int and 0 <= lead <= 10080 else 30
        for kind, due in (
                ("forecast", _forecast_due(window, used, remaining, lead, now)),
                ("use_or_lose", length is not None and length >= 1440 and remaining <= 1440 and used < 50)):
            if due and options.get(kind) is True and kind not in fired:
                fired.add(kind)
                if not quiet:
                    events.append((kind, None))
    period = reset or old_reset
    state = {"used": used, "captured": captured.isoformat(), "reset": period.isoformat() if period else None,
             "fired": sorted(fired), "pending_100": pending}
    if past_deadline and reset is None and old_used is not None:
        state["pre_reset_used"] = old_used
    # Usage that fell after the deadline proves the old period ended, even before its new deadline is known.
    ended = rolled or (past_deadline and reset is None and previous is not None and used < previous)
    return events, state, length, ended


def decide(previous, snapshot, settings, now):
    """Return events and next state without modifying any input. Pass local, aware time."""
    events, state, _ = _decide(previous, snapshot, settings, now)
    return [event for event, _ in events], state


def _decide(previous, snapshot, settings, now):
    """Pair each event with its limit, and return the limits whose old period ended."""
    options = _object(settings.get("notifications"))
    if options.get("enabled") is not True or not _fresh(_date(snapshot.get("generated_at")), now):
        return [], previous, set()
    events, state, seen, renewed = [], dict(previous), set(), set()
    for key, card, window, used, captured, reset in _visible_windows(snapshot, settings, now):
        if key in seen:
            continue
        seen.add(key)
        result = _evaluate(window, used, captured, reset, _object(previous.get(key)), options, now)
        if result is None:
            continue
        selected, state[key], length, ended = result
        if ended:
            renewed.add(key)
        for kind, level in selected:
            event = {"provider": METADATA[card[0]]["label"], "window": _window_label(window, length),
                     "used_percent": used, "resets_at": reset.astimezone(timezone.utc).isoformat() if reset else None,
                     "kind": kind}
            if level is not None:
                event["level"] = level
            events.append((event, {"limit": key, "card": card}))
    if seen and state.pop(RECOVERING, False):
        # Both copies were lost. Establish a fresh baseline without replaying alerts.
        events = []
    return events, state, renewed


def _current_deliveries(pending, visible, renewed):
    """Drop queued alerts about a finished period or a limit hidden in every widget."""
    current = {}
    for key, entry in _object(pending).items():
        if not isinstance(entry, dict):
            continue
        if "limit" in entry:
            card = entry.get("card")
            if (not isinstance(entry["limit"], str) or not isinstance(card, (list, tuple))
                    or len(card) != 3 or not all(isinstance(part, str) for part in card[:2])
                    or type(card[2]) is not bool or entry["limit"] in renewed or not visible(*card)):
                continue
        current[key] = entry
    return current


def _revision(state):
    revision = state.get(REVISION, 0)
    return revision if type(revision) is int and revision >= 0 else 0


def _backup(path):
    return path.with_name("notification-state.backup.json")


def _previous(path):
    copies, damaged = [], False
    for candidate in (path, _backup(path)):
        try:
            state = json.loads(candidate.read_bytes())
            if not isinstance(state, dict):
                raise ValueError("Expected a JSON object")
            copies.append(state)
        except FileNotFoundError:
            continue
        except (OSError, ValueError, RecursionError):
            damaged = True
    previous = max(copies, key=_revision) if copies else {RECOVERING: True} if damaged else {}
    # Existing state belongs to the unidentified account for each provider.
    for key in list(previous):
        if key.startswith("["):
            try:
                parts = json.loads(key)
            except (ValueError, RecursionError):
                continue
            if isinstance(parts, list) and len(parts) == 3 and all(isinstance(part, str) for part in parts):
                previous.setdefault(identity_digest(*parts, None), previous.pop(key))
    return previous


def _write_state(path, state):
    update = dict(state, **{REVISION: _revision(state) + 1})
    atomic_json(_backup(path), update)
    atomic_json(path, update)


def _webhook_target_id():
    try:
        return read_json_store(config_dir() / "secrets.json").get(WEBHOOK_TARGET_KEY)
    except (OSError, ValueError, RecursionError):
        return None


def record_refresh(snapshot, now):
    settings = desktop_settings()
    if _object(settings.get("notifications")).get("enabled") is not True:
        return []
    path = data_path(STATE_FILE)
    try:
        with file_lock(path):
            previous = _previous(path)
            events, state, renewed = _decide(previous, snapshot, settings, now)
            if PENDING in state:
                state = dict(state, **{PENDING: _current_deliveries(state[PENDING], _visibility(settings), renewed)})
            if events:
                pending = dict(_object(state.get(PENDING)))
                options = _object(settings.get("notifications"))
                channels = ["desktop"]
                if _object(options.get("webhook")).get("enabled") is True:
                    channels.append("webhook")
                target = _webhook_target_id() if "webhook" in channels else None
                for event, source in events:
                    pending[uuid4().hex] = {"event": event, "channels": channels, **source,
                                            **({"webhook_target": target} if target else {})}
                state[PENDING] = pending
            if state != previous:
                _write_state(path, state)
            return [event for event, _ in events]
    except OSError:
        print("Unable to update notification state.", file=sys.stderr)
        return []


def pending_events():
    path = data_path(STATE_FILE)
    try:
        pending = _object(_previous(path).get(PENDING))
        return [dict(entry["event"], _id=key) for key, entry in pending.items()]
    except (OSError, KeyError, TypeError):
        return []


def acknowledge(event_id, channel):
    path = data_path(STATE_FILE)
    with file_lock(path):
        state = _previous(path)
        pending = _object(state.get(PENDING))
        entry = pending.get(event_id)
        if entry is None:
            return
        entry["channels"] = [name for name in entry["channels"] if name != channel]
        if not entry["channels"]:
            del pending[event_id]
        _write_state(path, state)


def pending_deliveries(ids):
    path = data_path(STATE_FILE)
    with file_lock(path):
        state = _previous(path)
        pending = _object(state.get(PENDING))
        current = _current_deliveries(pending, _visibility(desktop_settings()), set())
        if current != pending:
            state[PENDING] = current
            _write_state(path, state)
        return [(key, current[key]) for key in ids if key in current]


def dry_run(now):
    try:
        snapshot = read_json_store(data_path("snapshot.json"))
        return decide(_previous(data_path(STATE_FILE)), snapshot, desktop_settings(), now)[0]
    except (OSError, ValueError, RecursionError):
        return []
