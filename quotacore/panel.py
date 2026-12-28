"""Quota panel for a terminal, drawn from the shared snapshot only."""
from __future__ import annotations

import os
import signal
import sys
import time
from datetime import datetime, timezone
from shutil import get_terminal_size
from textwrap import wrap

from .bar import RESET_DUE, _amount, pool_key, quota_percent, remaining
from .display_privacy import private_snapshot
from .forecast import _objects
from .limit_meters import project_limit_meters, single_line
from .pace import _date
from .paths import desktop_settings, setting_enabled
from .statusline import (_cells, _duration, _limit_minutes, _percent, _provider_rows, _snapshot,
                         _stored_forecast, _used, _window_usage, limit_hidden, provider_hidden)

STATES = {"AUTH_REQUIRED": "Sign-in needed", "RATE_LIMITED": "Rate limited", "NO_SUBSCRIPTION": "No subscription",
          "NOT_INSTALLED": "Not installed", "SCHEMA_CHANGED": "Provider response changed"}
KINDS = {"session": "5 hour", "weekly": "7 day"}
BAR = 20
EMPTY = "No quota data yet. Open AI Usage or run: quotacore write"
ALL_HIDDEN = "Every provider is hidden. Show one in AI Usage: Settings, Providers"
ALL_DISABLED = "No provider is enabled. Enable one in AI Usage: Settings, Providers"


def _clip(text, width):
    if width <= 0 or _cells(text) <= width:
        return text
    while text and _cells(text) > width - 1:
        text = text[:-1]
    return text + "…"


def _bar(used, cells, ascii_only):
    full, empty = "#-" if ascii_only else "█░"
    # A started quota never looks untouched and an unfinished one never looks full.
    filled = min(cells - (used < 100), max(int(used > 0), round(used * cells / 100)))
    return full * filled + empty * (cells - filled)


def _reset(value, now, local):
    left = remaining(value, now)
    if left == "?":
        return ""
    if left == RESET_DUE:
        return "awaiting refresh"
    if local:
        try:
            reset = _date(value).astimezone()
            day = "" if reset.date() == now.astimezone().date() else f"{reset.date().isoformat()} "
            return f"resets {day}{reset:%H:%M %z}"
        except (ValueError, OverflowError, OSError):
            # Some platforms cannot convert extreme timestamps to local time.
            pass
    return f"resets {left}"


def _age(provider, snapshot, now):
    try:
        captured = datetime.fromisoformat((provider.get("captured_at") or snapshot["generated_at"]).replace("Z", "+00:00"))
        minutes = int((now - captured).total_seconds()) // 60
    except (AttributeError, KeyError, TypeError, ValueError):
        return "cached"
    if minutes < 1:
        return "cached"
    return f"cached {minutes}m ago" if minutes < 60 else f"cached {minutes // 60}h ago" if minutes < 1440 \
        else f"cached {minutes // 1440}d ago"


def _provider_lines(provider, windows, snapshot, now, local_reset):
    """Yield (label, used, percent, details) rows; balances have no percentage."""
    for window in windows:
        used, estimated = _window_usage(provider, window, now)
        if used is None:
            continue
        details = [_reset(window.get("resets_at"), now, local_reset)]
        minutes = _limit_minutes(_stored_forecast(provider, window, now), now)
        if minutes is not None:
            details.append(f"limit in {_duration(minutes)}")
        # A partial reading keeps the last value of the limits it left out.
        if window.get("stale") and not provider.get("stale"):
            details.append(_age(window, {}, now))
        label = single_line(window.get("label")) or KINDS.get(window.get("kind"), "Quota")
        yield label, used, quota_percent(used, estimated), details
    if provider.get("state") in ("OK", "STALE"):
        for row in project_limit_meters({**provider, "limit_meters": []}, now=now.isoformat()):
            # A window already drew its row, and the projection folds its credits into it.
            if "source_window_id" in row:
                continue
            yield single_line(row["label"]) or "Balance", None, "", [_amount(row, row["unit"]).strip()]


def render_panel(*, width=0, color=True, ascii_only=False, now=None):
    now = now or datetime.now(timezone.utc)
    settings = desktop_settings()
    snapshot = _snapshot(now)
    visibility = settings.get("limitVisibility")
    visibility = visibility if isinstance(visibility, dict) else {}

    def visible(provider, row):
        flag = visibility.get(pool_key(provider["id"], row))
        return not limit_hidden(settings, provider["id"], row) and (
            flag is True or not row.get("hidden_by_default") or settings.get("showExtraWindows") is True)

    providers = [provider for provider, _ in _provider_rows(snapshot)]
    # Choices are stored under real names, so filter before names are hidden.
    chosen = [dict(provider,
                   windows=[row for row in _objects(provider.get("windows")) if visible(provider, row)],
                   meters=[row for row in _objects(provider.get("meters")) if visible(provider, row)])
              for provider in providers if not provider_hidden(settings, provider["id"])]
    if setting_enabled(settings, "privacy", "hide_account"):
        chosen = private_snapshot({"providers": chosen})["providers"]
    sections = []
    for provider in chosen:
        state = provider.get("state")
        if state == "NOT_INSTALLED":
            continue
        rows = list(_provider_lines(provider, provider["windows"], snapshot, now,
                                    settings.get("localResetTime") is True))
        stale = provider.get("stale") or state == "STALE"
        note = STATES.get(state) or (_age(provider, snapshot, now) if stale and rows else "")
        if not rows and not note:
            note = "Usage unavailable" if state not in ("OK", "STALE") else "No visible limits"
        name = single_line(provider.get("label")) or single_line(provider["id"])
        sections.append((name, single_line(provider.get("plan")), note, rows))
    if not sections:
        message = EMPTY
        if providers and not chosen:
            message = ALL_HIDDEN
        elif not providers and any(_objects(snapshot.get("providers"))):
            message = ALL_DISABLED
        empty = _clip(message, width)
        return empty.replace("…", "~") if ascii_only else empty
    labels = max((_cells(row[0]) for _, _, _, rows in sections for row in rows), default=0)
    if width:
        labels = min(labels, max(6, width // 3))
    # "100%" plus the estimate mark needs five cells; the bar gives way before the numbers do.
    bar = BAR if not width else min(BAR, width - labels - 9)
    separator = " | " if ascii_only else " · "
    lines = []
    for name, plan, note, rows in sections:
        if lines:
            lines.append("")
        title = _clip(separator.join(part for part in (name, plan, note) if part), width)
        lines.append(f"\x1b[1m{title}\x1b[0m" if color else title)
        for label, used, percent, details in rows:
            short_label = _clip(label, labels)
            start = f"  {short_label}{' ' * (labels - _cells(short_label))}"
            details = [part for part in details if part]
            joined = separator.join(details)
            if used is None:
                balance = f"{start} {joined}"
                if width and _cells(balance) > width:
                    lines.extend([_clip(label, width), _clip(joined, width)])
                else:
                    lines.append(balance)
                continue
            if width and _cells(start) + 6 > width:
                lines.extend([_clip(label, width), _percent(_clip(percent, width), used, color)])
                for part in details:
                    lines.extend(wrap(part, width))
                continue
            meter = f" {_bar(used, bar, ascii_only)}" if bar >= 5 else ""
            plain = f"{start}{meter} {percent:>5}"
            line = start + _percent(f"{meter} {percent:>5}", used, color)
            indent = f"  {' ' * labels} "
            if not joined or not width or _cells(plain) + 2 + _cells(joined) <= width:
                lines.append(f"{line}  {joined}" if joined else line)
                continue
            lines.append(line)
            if _cells(indent + joined) <= width:
                lines.append(indent + joined)
                continue
            for part in details:
                if _cells(indent + part) <= width:
                    lines.append(indent + part)
                else:
                    lines.extend(wrap(part, width))
    text = "\n".join(lines)
    return text.translate({ord("·"): "|", ord("…"): "~"}) if ascii_only else text


def _options(no_color, ascii_only, width):
    encoding = (getattr(sys.stdout, "encoding", None) or "ascii").lower()
    return {"color": not no_color and "NO_COLOR" not in os.environ and sys.stdout.isatty(),
            "ascii_only": ascii_only or not encoding.startswith("utf"),
            "width": width or (get_terminal_size().columns if sys.stdout.isatty() else 0)}


def print_panel(*, no_color=False, ascii_only=False, width=None):
    print(_printable(render_panel(**_options(no_color, ascii_only, width))))
    return 0


def _printable(text):
    encoding = getattr(sys.stdout, "encoding", None) or "ascii"
    return text.encode(encoding, "replace").decode(encoding)


def _wait(seconds):
    """Return the pressed keys, or nothing when it is time to redraw."""
    if not sys.stdin.isatty():
        time.sleep(seconds)
        return None
    if os.name == "nt":
        import msvcrt

        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if msvcrt.kbhit():
                key = msvcrt.getwch().lower()
                return "q" if key == "\x1b" else key
            time.sleep(.05)
        return None
    import select

    if not select.select([sys.stdin], [], [], seconds)[0]:
        return None
    keys = os.read(sys.stdin.fileno(), 32).lower()
    if not keys or keys == b"\x1b":
        return "q"
    # A longer escape sequence is a function key.
    return None if keys.startswith(b"\x1b") else keys.decode("ascii", "ignore")


def _screen_size():
    """The live size; COLUMNS and LINES may date from before a resize."""
    try:
        size = os.get_terminal_size(sys.stdout.fileno())
    except (AttributeError, OSError, ValueError):
        return get_terminal_size()
    return size if size.columns and size.lines else get_terminal_size()


def _terminated(signum, _frame):
    # Senders such as timeout signal twice; the second one must not interrupt the terminal cleanup.
    signal.signal(signum, signal.SIG_IGN)
    raise SystemExit(128 + signum)


def watch_panel(interval, *, no_color=False, ascii_only=False, width=None):
    if not sys.stdout.isatty():
        print("status --watch needs a terminal; use status --panel for one reading.", file=sys.stderr)
        return 2
    saved = None
    previous = signal.signal(signal.SIGTERM, _terminated)
    if os.name != "nt" and sys.stdin.isatty():
        import termios
        import tty

        saved = termios.tcgetattr(sys.stdin)
        tty.setcbreak(sys.stdin)
    try:
        # The alternate screen keeps the user's scrollback intact.
        sys.stdout.write("\x1b[?1049h\x1b[?25l")
        page = 0
        while True:
            size = _screen_size()
            text = render_panel(**_options(no_color, ascii_only, min(width or size.columns, size.columns)))
            lines = text.split("\n")
            rows = max(1, size.lines - 2)
            last = (len(lines) - 1) // rows
            page = min(page, last)
            start = page * rows
            body = lines[start:start + rows] + [""]
            if page and lines[start] and lines[start - 1]:
                # The page starts inside a provider, so its title takes the spacer row.
                title = max(n for n in range(start) if not n or not lines[n - 1])
                body = [lines[title], *body[:-1]]
            hint = "q closes" if sys.stdin.isatty() else "Ctrl+C closes"
            if last:
                hint = f"{page + 1}/{last + 1}  j/k pages  {hint}"
            frame = "\x1b[K\r\n".join([*body, _clip(hint, size.columns)])
            sys.stdout.write(f"\x1b[H{_printable(frame)}\x1b[K\x1b[J")
            sys.stdout.flush()
            # Fast typing can deliver several keys in one read.
            for key in _wait(interval) or "":
                if key == "q":
                    return 0
                if key == "j":
                    page = min(last, page + 1)
                elif key == "k":
                    page = max(0, page - 1)
    except KeyboardInterrupt:
        return 0
    finally:
        try:
            sys.stdout.write("\x1b[?25h\x1b[?1049l")
            sys.stdout.flush()
        finally:
            if saved is not None:
                termios.tcsetattr(sys.stdin, termios.TCSADRAIN, saved)
            signal.signal(signal.SIGTERM, previous)
