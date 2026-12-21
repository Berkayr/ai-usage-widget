"""Quota panel for a terminal, drawn from the shared snapshot only."""
from __future__ import annotations

import os
import sys
import time
from datetime import datetime, timezone
from shutil import get_terminal_size

from .bar import RESET_DUE, _amount, quota_percent, remaining
from .display_privacy import private_snapshot
from .limit_meters import project_limit_meters, single_line
from .paths import desktop_settings, setting_enabled
from .statusline import (_cells, _duration, _limit_minutes, _percent, _provider_rows, _snapshot,
                         _stored_forecast, _used, _window_usage)

STATES = {"AUTH_REQUIRED": "Sign-in needed", "RATE_LIMITED": "Rate limited", "NO_SUBSCRIPTION": "No subscription",
          "NOT_INSTALLED": "Not installed", "SCHEMA_CHANGED": "Provider response changed"}
KINDS = {"session": "5 hour", "weekly": "7 day"}
BAR = 20
EMPTY = "No quota data yet. Open AI Usage or run: quotacore write"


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


def _reset(value, now):
    left = remaining(value, now)
    return "" if left == "?" else "awaiting refresh" if left == RESET_DUE else f"resets {left}"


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


def _provider_lines(provider, windows, snapshot, now):
    """Yield (label, used, percent, details) rows; balances have no percentage."""
    for window in windows:
        used, estimated = _window_usage(provider, window, now)
        if used is None:
            continue
        details = [_reset(window.get("resets_at"), now)]
        minutes = _limit_minutes(_stored_forecast(provider, window, now), now)
        if minutes is not None:
            details.append(f"limit in {_duration(minutes)}")
        label = single_line(window.get("label")) or KINDS.get(window.get("kind"), "Quota")
        yield label, used, quota_percent(used, estimated), details
    # Balances only make sense for accounts without quota windows.
    if not provider.get("windows") and provider.get("state") in ("OK", "STALE"):
        for row in project_limit_meters({**provider, "limit_meters": []}, now=now.isoformat()):
            if row["primary"]:
                yield row["label"], None, "", [_amount(row, row["unit"]).strip()]


def render_panel(*, width=0, color=True, ascii_only=False, now=None):
    now = now or datetime.now(timezone.utc)
    settings = desktop_settings()
    snapshot = _snapshot(now)
    visibility = settings.get("limitVisibility")
    # Pool choices are stored under real pool names, so filter before names are hidden.
    chosen = [dict(provider, windows=windows) for provider, windows in
              _provider_rows(snapshot, visibility if isinstance(visibility, dict) else None)]
    if setting_enabled(settings, "privacy", "hide_account"):
        chosen = private_snapshot({"providers": chosen})["providers"]
    sections = []
    for provider in chosen:
        state = provider.get("state")
        if state == "NOT_INSTALLED":
            continue
        rows = list(_provider_lines(provider, provider["windows"], snapshot, now))
        stale = provider.get("stale") or state == "STALE"
        note = STATES.get(state) or (_age(provider, snapshot, now) if stale and rows else "")
        if not rows and not note:
            note = "Usage unavailable" if state not in ("OK", "STALE") else "No visible limits"
        name = single_line(provider.get("label")) or single_line(provider["id"])
        sections.append((name, single_line(provider.get("plan")), note, rows))
    if not sections:
        return _clip(EMPTY, width)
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
            label = _clip(label, labels)
            start = f"  {label}{' ' * (labels - _cells(label))}"
            details = [part for part in details if part]
            joined = separator.join(details)
            if used is None:
                lines.append(_clip(f"{start} {joined}", width))
                continue
            meter = f" {_bar(used, bar, ascii_only)}" if bar >= 5 else ""
            plain = f"{start}{meter} {percent:>5}"
            line = start + _percent(f"{meter} {percent:>5}", used, color)
            indent = f"  {' ' * labels} "
            if not joined or not width or _cells(plain) + 2 + _cells(joined) <= width:
                lines.append(f"{line}  {joined}" if joined else line)
                continue
            fits = _cells(indent + joined) <= width
            lines += [line, *(_clip(indent + part, width) for part in ([joined] if fits else details))]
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
    """Wait for the next redraw. Return True when the user asked to close the panel."""
    if not sys.stdin.isatty():
        time.sleep(seconds)
        return False
    if os.name == "nt":
        import msvcrt

        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if msvcrt.kbhit():
                return msvcrt.getwch() in "qQ\x1b"
            time.sleep(.05)
        return False
    import select

    if not select.select([sys.stdin], [], [], seconds)[0]:
        return False
    key = os.read(sys.stdin.fileno(), 32)
    return not key or key in (b"q", b"Q", b"\x1b")


def watch_panel(interval, *, no_color=False, ascii_only=False, width=None):
    if not sys.stdout.isatty():
        print("status --watch needs a terminal; use status --panel for one reading.", file=sys.stderr)
        return 2
    saved = None
    if os.name != "nt" and sys.stdin.isatty():
        import termios
        import tty

        saved = termios.tcgetattr(sys.stdin)
        tty.setcbreak(sys.stdin)
    try:
        # The alternate screen keeps the user's scrollback intact.
        sys.stdout.write("\x1b[?1049h\x1b[?25l")
        while True:
            text = render_panel(**_options(no_color, ascii_only, width))
            rows = get_terminal_size().lines - 1
            body = text.split("\n")[:max(1, rows - 1)] + [""]
            hint = "q closes" if sys.stdin.isatty() else "Ctrl+C closes"
            frame = "\x1b[K\r\n".join([*body, hint])
            sys.stdout.write(f"\x1b[H{_printable(frame)}\x1b[K\x1b[J")
            sys.stdout.flush()
            if _wait(interval):
                return 0
    except KeyboardInterrupt:
        return 0
    finally:
        sys.stdout.write("\x1b[?25h\x1b[?1049l")
        sys.stdout.flush()
        if saved is not None:
            termios.tcsetattr(sys.stdin, termios.TCSADRAIN, saved)
