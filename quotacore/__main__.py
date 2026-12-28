"""Command line interface for quotacore."""
from __future__ import annotations

import json
import os
import sys
import time
from datetime import datetime, timedelta, timezone
from pathlib import Path

from . import __version__
from .paths import (HISTORY_PROVIDERS, ConfigReadError, atomic_json, config_dir, data_path, desktop_settings,
                    edit_config, file_lock, load_config, read_json_store, setting_enabled,
                    update_secret)
from .providers import METADATA, PROVIDERS
from .schema import provider_record, snapshot
from .pace import calculate_pace, reset_events
from .consent import DISCLOSURES



def detect_all() -> dict[str, bool]:
    # Detection must not open secrets.json or provider credential contents.
    return {key: module.detect() for key, module in PROVIDERS.items()}


def _config():
    detected = detect_all()
    return detected, load_config(detected, strict=True)


def collect(skip=frozenset()) -> dict:
    config = load_config(strict=True)
    previous = _snapshot_providers(_read_snapshot(data_path("snapshot.json")))
    settings = config["providers"]
    ordered = sorted(PROVIDERS, key=lambda key: settings.get(key, {}).get("order", 999))
    records = []
    for key in ordered:
        meta = METADATA[key]
        if not config["initialized"] or not settings[key]["enabled"]:
            records.append(provider_record(key, meta["label"], state="DISABLED"))
        else:
            prior = previous.get(key)
            record = prior if key in skip and prior else PROVIDERS[key].read(prior)
            if record.get("stale") or record.get("state") == "STALE":
                from .providers.common import estimate_expired_windows  # lazy: disabled runs load no adapter code
                record = estimate_expired_windows(record)
            from .limit_meters import project_limit_meters
            record["limit_meters"] = project_limit_meters(record)
            records.append(record)
        records[-1].pop("service_status", None)
        records[-1].update(category=meta["category"], experimental=meta["experimental"], auth=meta["auth"])
    if setting_enabled(desktop_settings(), "status_badge", "enabled"):
        from .service_status import attach_cached_status
        attach_cached_status(records)
    return snapshot(records)


def _schedule_service_status(result):
    if setting_enabled(desktop_settings(), "status_badge", "enabled"):
        from .service_status import schedule_status_refresh
        schedule_status_refresh(result.get("providers", []))


def printable_snapshot(result):
    if setting_enabled(desktop_settings(), "privacy", "hide_account"):
        from .display_privacy import private_snapshot
        return private_snapshot(result)
    return result


def write_snapshot(notification_batch: list | None = None, *, skip=frozenset()) -> dict:
    from .notifications import pending_events, record_refresh

    result = collect(skip)
    observations = []
    persisted = store_snapshot(result, observations=observations)
    _schedule_service_status(persisted)
    now = datetime.now().astimezone()
    record_refresh(observations[0], now)
    events = pending_events()
    if notification_batch is not None:
        notification_batch.extend(events)
    elif events:
        from .notification_delivery import spawn_delivery
        spawn_delivery(events)
    return persisted


def store_snapshot(result: dict, *, observations=None) -> dict:
    """Keep the file/inotify quiet when only generation or computation stamps changed.

    Provider timestamps remain significant: a successful fresh observation must
    still advance freshness even when its quota percentage has not changed.
    """
    from .forecast import append_observations, attach_forecasts, snapshot_content
    from .quota_history import local_day, summaries

    now = datetime.now(timezone.utc)
    path = data_path("snapshot.json")
    with file_lock(path):
        prior = _read_snapshot(path)
        samples, daily = append_observations(result.get("providers"), now)
        observed = attach_forecasts(result, now, samples)
        if observations is not None:
            observations.append(observed)
        result = _newest_providers(prior, observed)
        result = _with_current_claude_grant_permission(result)
        result = _with_quota_history(result, summaries(daily, local_day(now.timestamp())))
        if isinstance(prior.get("generated_at"), str) and snapshot_content(prior) == snapshot_content(result):
            return prior
        atomic_json(path, result)
        return result


def _with_current_claude_grant_permission(snapshot_value):
    providers = snapshot_value.get("providers")
    if not isinstance(providers, list):
        return snapshot_value
    for index, provider in enumerate(providers):
        if not isinstance(provider, dict) or provider.get("id") != "claude":
            continue
        meters = provider.get("limit_meters")
        if not isinstance(meters, list):
            return snapshot_value
        filtered = [meter for meter in meters
                    if not (isinstance(meter, dict) and meter.get("id") == "meter/main/reset-credits")]
        if len(filtered) == len(meters) or load_config()["providers"]["claude"].get("reset_grants") is True:
            return snapshot_value
        # A newer on-disk quota can bring back grants omitted by the collector.
        updated = providers.copy()
        updated[index] = dict(provider, limit_meters=filtered)
        return dict(snapshot_value, providers=updated)
    return snapshot_value


def _with_quota_history(snapshot_value, summaries):
    if not isinstance(snapshot_value.get("providers"), list):
        return snapshot_value
    providers = []
    for provider in snapshot_value["providers"]:
        if isinstance(provider, dict):
            provider = provider.copy()
            provider.pop("quota_history", None)
            pid = provider.get("id")
            if isinstance(pid, str) and pid in summaries and provider.get("state") != "DISABLED":
                provider["quota_history"] = summaries[pid]
        providers.append(provider)
    return dict(snapshot_value, providers=providers)


def _purge_pace():
    from .forecast import SAMPLE_FILE

    path = data_path("snapshot.json")
    with file_lock(path):
        sample_path = data_path(SAMPLE_FILE)
        with file_lock(sample_path):
            sample_path.unlink(missing_ok=True)
        prior = _read_snapshot(path)
        cleaned = _with_quota_history(prior, {})
        if cleaned != prior:
            atomic_json(path, cleaned)
        for name in ("pace-log.jsonl", "pace-state.json"):
            data_path(name).unlink(missing_ok=True)


def _read_snapshot(path):
    try:
        return read_json_store(path)
    except (OSError, ValueError, RecursionError):
        return {}


def _snapshot_providers(snapshot_value):
    providers = snapshot_value.get("providers")
    if not isinstance(providers, list):
        return {}
    return {record["id"]: record for record in providers
            if isinstance(record, dict) and isinstance(record.get("id"), str)}


def _newest_row_captures(old, record):
    from .forecast import _capture, _objects, _window_key
    from .schema import account_key

    if account_key(old) != account_key(record):
        return record
    result = record.copy()
    for field in ("windows", "meters", "limit_meters"):
        if not isinstance(record.get(field), list) or not isinstance(old.get(field), list):
            continue
        previous = {_window_key(old, row): row for row in _objects(old[field])}
        rows = []
        for row in record[field]:
            if isinstance(row, dict):
                earlier = previous.get(_window_key(record, row))
                captured = _capture(record, row, None)
                stored = _capture(old, earlier, None) if earlier else None
                if stored is not None and captured is not None and stored > captured:
                    from .providers.common import can_write_snapshot_value
                    if can_write_snapshot_value(earlier):
                        row = dict(earlier, captured_at=stored.isoformat())
            rows.append(row)
        result[field] = rows
    return result


def _newest_providers(prior, result):
    from .pace import _date

    def capture(record):
        return _date(record.get("captured_at") or record.get("last_success_at"))

    previous = prior.get("providers")
    providers = result.get("providers")
    if _date(prior.get("generated_at")) is None or not isinstance(previous, list) or not isinstance(providers, list):
        return result
    old_records = _snapshot_providers(prior)
    merged = []
    for record in providers:
        if isinstance(record, dict) and isinstance(record.get("id"), str) and record.get("state") != "DISABLED":
            old = old_records.get(record["id"], {})
            incoming, stored = capture(record), capture(old)
            if stored is not None and incoming is not None and stored > incoming:
                from .providers.common import can_write_snapshot_value
                if can_write_snapshot_value(old):
                    if record.get("state") == "OK" and not record.get("stale"):
                        record = old
                    else:
                        # An availability failure can be new even when its fallback reading is older.
                        record = dict(record, **{key: old[key] for key in
                                      ("captured_at", "last_success_at", "windows", "meters", "limit_meters")
                                      if key in old})
            elif old:
                record = _newest_row_captures(old, record)
        merged.append(record)
    return dict(result, providers=merged)


def _quota_history(args):
    from .forecast import SAMPLE_FILE, read_daily_quota
    from .quota_history import export_history, local_day, summaries

    now = datetime.now(timezone.utc)
    today = local_day(now.timestamp())
    try:
        if args.out is not None:
            source = data_path(SAMPLE_FILE)
            if Path(os.path.realpath(args.out)) == Path(os.path.realpath(source)):
                raise OSError("output path is the quota history source; choose a different file")
        rows = [row for row in read_daily_quota(now, strict=args.export is not None)
                if args.provider in (None, row["provider"])]
        if args.summary:
            print(json.dumps(summaries(rows, today), indent=2))
        else:
            if args.days is not None:
                start = (today - timedelta(days=args.days - 1)).isoformat()
                rows = [row for row in rows if row["date"] >= start]
            payload = export_history(rows, args.export, args.out)
            if payload is not None:
                sys.stdout.buffer.write(payload)
    except OSError as exc:
        print(f"Unable to read or export quota history: {exc}", file=sys.stderr)
        return 2
    return 0


def doctor(live: bool = False) -> dict:
    import shutil
    from .pace import _date

    detected, config = _config()
    states = _snapshot_providers(_read_snapshot(data_path("snapshot.json")))
    now = datetime.now(timezone.utc)
    result = []
    for key, module in PROVIDERS.items():
        enabled = config["initialized"] and config["providers"].get(key, {}).get("enabled", False)
        record = (module.read(states.get(key)) if live and enabled else
                  states.get(key, {}) if enabled else {"state": "DISABLED"})
        captured = _date(record.get("captured_at"))
        age = int((now - captured).total_seconds()) if captured is not None and captured <= now else None
        result.append({"id": key, "detected": detected[key], "enabled": enabled,
                       "state": record.get("state"), "source": record.get("source"), "age_seconds": age})
    return {"version": __version__, "providers": result, "live": live,
            "paths": {"python": sys.executable, "module": str(__file__),
                      "codex": PROVIDERS["codex"]._executable(), "agy": PROVIDERS["gemini"]._agy(),
                      "gh": shutil.which("gh"),
                      "python_override": os.environ.get("QUOTACORE_PYTHON"),
                      "runtime_source": os.environ.get("QUOTACORE_RUNTIME_SOURCE", "direct"),
                      "python_version": sys.version.split()[0]}}


def daemon(interval: int) -> int:
    backoff = {key: 0 for key in PROVIDERS}
    due = dict.fromkeys(PROVIDERS, 0.0)
    while True:
        try:
            now = time.monotonic()
            # A failing provider waits on its own; the others keep the configured interval.
            skip = {key for key in PROVIDERS if due[key] > now}
            for record in write_snapshot(skip=skip)["providers"]:
                key = record["id"]
                if key in skip:
                    continue
                if record["state"] in ("OK", "STALE", "DISABLED"):
                    backoff[key] = 0
                else:
                    backoff[key] = min(1800, max(30, backoff[key] * 2 if backoff[key] else 30))
                due[key] = now + backoff[key]
            time.sleep(interval)
        except KeyboardInterrupt:
            return 0
        except Exception:
            time.sleep(min(1800, max(30, interval)))


def _pace(snapshot_value: dict, *, no_log: bool, mode: str, persist: bool = True) -> int:
    config_path = data_path("pace.json")
    state_path = data_path("pace-state.json")
    try:
        options = json.loads(config_path.read_text(encoding="utf-8"))
        if not isinstance(options, dict): options = {}
    except (OSError, ValueError): options = {}
    ceilings = options.get("ceilings", {}) if isinstance(options.get("ceilings", {}), dict) else {}
    try:
        max_age_minutes = max(0.0, float(options.get("max_age_minutes", 30)))
    except (TypeError, ValueError):
        max_age_minutes = 30
    try:
        state = json.loads(state_path.read_text(encoding="utf-8"))
        previous_profiles = state.get("profiles", {}) if isinstance(state, dict) else {}
        previous_record = state.get("last", {}) if isinstance(state, dict) else {}
    except (OSError, ValueError):
        previous_profiles, previous_record = {}, {}
    now = datetime.now(timezone.utc)
    samples = None
    if mode == "json":
        from .forecast import read_samples
        samples = read_samples(now)
    report = calculate_pace(snapshot_value, now=now, ceilings=ceilings, previous_profiles=previous_profiles,
                            max_age_minutes=max_age_minutes, forecast_samples=samples)
    if persist and not no_log:
        log_path = data_path("pace-log.jsonl")
        events = reset_events(report, previous_record)
        from .history import append_history
        append_history(log_path, [{"event": "run", **report}, *events])
        atomic_json(state_path, {"profiles": {p["id"]: p["profile"] for p in report["providers"]}, "last": report})
    elif persist:
        atomic_json(state_path, {"profiles": {p["id"]: p["profile"] for p in report["providers"]}, "last": previous_record})
    report = printable_snapshot(report)
    if mode == "json":
        print(json.dumps(report, ensure_ascii=False, indent=2))
    elif mode == "line":
        pieces = []
        for p in report["providers"]:
            windows = [w for w in p["windows"] if w["status"] == "known"]
            details = []
            for w in windows:
                short = w["window_minutes"] <= 300
                if short:
                    details.append(f"5h{w['used']:.0f}%")
                else:
                    days = w["hours_left"] / 24
                    left = f"{w['hours_left']:.0f}h" if w["hours_left"] < 48 else f"{days:.0f}d"
                    details.append(f"w{w['gap']:+.0f} {left}")
            pieces.append(" ".join([p["id"], p["profile"], *details]))
        print("QUOTA " + " | ".join(pieces))
    else:
        print(f"{'PROVIDER':12} {'PROFILE':10} {'WINDOW':24} {'USED':>7} {'GAP':>7} {'LEFT':>7} {'UNUSED':>8}")
        for p in report["providers"]:
            for w in p["windows"]:
                if w["status"] == "unknown":
                    label = str(w.get('label') or w.get('id')).replace("·", "-")
                    print(f"{p['id']:12} {p['profile']:10} {label:24} unknown")
                else:
                    label = str(w.get('label') or w.get('id')).replace("·", "-")
                    print(f"{p['id']:12} {p['profile']:10} {label:24} {w['used']:6.1f}% {w['gap']:+6.1f} {w['hours_left']:6.1f}h {w['projected_unused']:7.1f}%")
    return 0


def _chain_options(parser):
    options = parser.add_mutually_exclusive_group()
    options.add_argument("--chain-cmd", "--chain", dest="chain_cmd",
                         help="JSON array of executable and arguments (no shell)")
    options.add_argument("--chain-shell", help="explicit trusted shell command; receives raw hook input")


def _parse_chain(value, parser):
    if value is None:
        return None
    try:
        chain = json.loads(value)
        if isinstance(chain, list) and chain and all(isinstance(item, str) and item for item in chain):
            return chain
    except (ValueError, RecursionError):
        pass
    parser.error("--chain-cmd requires a nonempty JSON array of strings")


def main(argv: list[str] | None = None) -> int:
    try:
        return _run(argv)
    except ConfigReadError as error:
        print(error, file=sys.stderr)
        return 3


def _run(argv: list[str] | None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    # Claude refreshes the default invocation frequently, so skip building the CLI parser.
    if argv == ["statusline"]:
        from .statusline import run_statusline
        return run_statusline()

    import argparse

    parser = argparse.ArgumentParser(prog="quotacore")
    parser.add_argument("--version", action="version", version=__version__)
    sub = parser.add_subparsers(dest="command", required=True)
    bar_parser = sub.add_parser("bar", help="read the shared snapshot for a desktop panel")
    bar_parser.add_argument("--format", choices=("plain", "waybar", "polybar", "i3blocks", "json"), default="plain")
    bar_parser.add_argument("--providers", help="comma-separated IDs; defaults to all OK/STALE providers")
    bar_parser.add_argument("--window", choices=("session", "weekly", "both"), default="session")
    statusline_parser = sub.add_parser("statusline", help="render a local Claude Code status line")
    statusline_parser.add_argument("--preset", choices=("compact", "full", "two-line"))
    statusline_parser.add_argument("--segments", help="comma-separated segment IDs")
    statusline_parser.add_argument("--no-color", action="store_true")
    statusline_parser.add_argument("--ascii", action="store_true")
    statusline_parser.add_argument("--width", type=int,
                                   help="maximum columns, except for chained output (defaults to COLUMNS)")
    _chain_options(statusline_parser)
    if argv[:1] == ["statusline"]:
        from .statusline import parse_segments, run_statusline
        args = statusline_parser.parse_args(argv[1:])
        if args.width is not None and args.width < 1:
            statusline_parser.error("--width must be positive")
        if args.segments is not None:
            try:
                args.segments = parse_segments([item.strip() for item in args.segments.split(",")])
            except ValueError as exc:
                statusline_parser.error(str(exc))
        return run_statusline(_parse_chain(args.chain_cmd, statusline_parser), chain_shell=args.chain_shell,
                              preset=args.preset, segments=args.segments, no_color=args.no_color,
                              ascii_only=args.ascii, width=args.width)

    status_parser = sub.add_parser("status", help="read quota status from the shared snapshot")
    status_mode = status_parser.add_mutually_exclusive_group()
    status_mode.add_argument("--line", action="store_true")
    status_mode.add_argument("--json", action="store_true")
    status_mode.add_argument("--panel", action="store_true", help="show every visible limit with a usage bar")
    status_parser.add_argument("--watch", type=int, nargs="?", const=5, metavar="SECONDS",
                             help="keep the panel open and redraw it (default: every 5 seconds)")
    status_parser.add_argument("--no-color", action="store_true", help="panel without ANSI color")
    status_parser.add_argument("--ascii", action="store_true", help="panel with ASCII bars and separators")
    status_parser.add_argument("--width", type=int, help="panel width in columns (defaults to the terminal)")
    quote_parser = sub.add_parser("quote", help="explicitly request daily Wikiquote cards")
    quote_parser.add_argument("--mode", choices=("qotd", "born", "died", "on-this-day", "mixed"), default="qotd")
    quote_parser.add_argument("--json", action="store_true")
    sub.add_parser("snapshot")
    from .quota_history import HISTORY_DAYS as QUOTA_HISTORY_DAYS

    history_parser = sub.add_parser("history", help="summarize token history or read saved quota history")
    history_parser.add_argument("--json", action="store_true", help="return local token history as JSON")
    history_parser.add_argument("--provider", choices=PROVIDERS, help="filter quota history or select a token log")
    history_mode = history_parser.add_mutually_exclusive_group()
    history_mode.add_argument("--summary", action="store_true", help="return provider quota summaries as JSON")
    history_mode.add_argument("--export", choices=("csv", "json"), help="export saved daily quota peaks")
    history_parser.add_argument("--days", type=int, help=f"export the last N local days (1–{QUOTA_HISTORY_DAYS})")
    history_parser.add_argument("--out", type=Path, help="save an export to this path instead of stdout")
    write_parser = sub.add_parser("write")
    write_parser.add_argument("--print", dest="print_snapshot", action="store_true",
                              help="also print the written snapshot as JSON")
    write_parser.add_argument("--notification-batch", action="store_true", help=argparse.SUPPRESS)
    notify_parser = sub.add_parser("notify", help="test or inspect quota notifications")
    notify_mode = notify_parser.add_mutually_exclusive_group(required=True)
    notify_mode.add_argument("--test", action="store_true", help="send a clearly labelled test notification")
    notify_mode.add_argument("--dry-run", action="store_true", help="print eligible events without sending them")
    for mode in ("deliver", "webhook-status", "set-webhook", "clear-webhook"):
        notify_mode.add_argument("--" + mode, action="store_true", help=argparse.SUPPRESS)
    notify_parser.add_argument("--desktop-only", action="store_true", help=argparse.SUPPRESS)
    notify_parser.add_argument("--report", action="store_true", help=argparse.SUPPRESS)
    sub.add_parser("detect")
    sub.add_parser("doctor").add_argument("--live", action="store_true")
    sub.add_parser("init", help="choose providers before first collection")
    local_history_parser = sub.add_parser("local-history", help="allow or stop reading local session logs")
    local_history_parser.add_argument("mode", choices=("on", "off"))
    local_history_parser.add_argument("--provider", choices=HISTORY_PROVIDERS, default="claude")
    reset_grants_parser = sub.add_parser("reset-grants", help="opt in or out of reading Claude limit reset grants")
    reset_grants_parser.add_argument("mode", choices=("on", "off"))
    sub.add_parser("provider-config", help="show consent status without reading credentials")
    consent_parser = sub.add_parser("configure", help="explicitly enable the selected providers")

    def provider_id(value: str) -> str:
        if value not in PROVIDERS:
            choices = ", ".join(map(repr, PROVIDERS))
            consent_parser.error(f"argument providers: invalid choice: {value!r} (choose from {choices})")
        return value

    # Older argparse versions check the empty selection against choices.
    consent_parser.add_argument("providers", nargs="*", type=provider_id,
                                metavar="{" + ",".join(PROVIDERS) + "}")
    sub.add_parser("refresh-gemini")
    key_parser = sub.add_parser("key")
    key_sub = key_parser.add_subparsers(dest="key_command", required=True)
    for name in ("set", "clear"):
        cmd = key_sub.add_parser(name); cmd.add_argument("provider", choices=("openrouter", "deepseek", "zai", "moonshot", "siliconflow", "openai_admin", "anthropic_admin"))
    daemon_parser = sub.add_parser("daemon")
    daemon_parser.add_argument("--interval", type=int, default=None)
    hook_parser = sub.add_parser("hook")
    hook_parser.add_argument("provider", choices=("claude", "agy"))
    _chain_options(hook_parser)
    pace_parser = sub.add_parser("pace")
    pace_mode = pace_parser.add_mutually_exclusive_group()
    pace_mode.add_argument("--json", action="store_true")
    pace_mode.add_argument("--line", action="store_true")
    pace_source = pace_parser.add_mutually_exclusive_group()
    pace_source.add_argument("--from-file", help="evaluate a saved snapshot without writing pace history or state")
    pace_parser.add_argument("--no-log", action="store_true", help="for live collection, skip history appends; still update pace state")
    pace_source.add_argument("--purge", action="store_true", help="delete pace history, state and stored quota history without collecting")
    from . import queue
    queue_parser = queue.register(sub)
    args = parser.parse_args(argv)
    if args.command == "queue":
        return queue.dispatch(args, queue_parser)
    if args.command == "history":
        if args.days is not None or args.out is not None:
            if not args.export:
                history_parser.error("--days and --out require --export")
            if args.days is not None and not 1 <= args.days <= QUOTA_HISTORY_DAYS:
                history_parser.error(f"--days must be between 1 and {QUOTA_HISTORY_DAYS}")
        if args.summary or args.export:
            if args.json and args.export:
                history_parser.error("select the output format with --export")
            return _quota_history(args)
        if args.provider not in (None, "claude", "gemini"):
            history_parser.error("local token history is available for claude and gemini")
        from .local_history import HISTORY_DAYS, claude_history, gemini_history
        gemini = args.provider == "gemini"
        result = gemini_history() if gemini else claude_history()
        if args.json:
            print(json.dumps(result, ensure_ascii=False, indent=2))
        elif result is None:
            print(f"No {'Antigravity CLI' if gemini else 'Claude Code'} usage found in the last {HISTORY_DAYS} days.")
        else:
            totals = result["totals"]
            if totals["cost"] is not None:
                price = f"; API price equivalent: ${totals['cost']:.2f}"
                if totals["unpriced_tokens"]:
                    price += " (priced tokens only)"
            else:
                price = "" if gemini else "; API price unavailable"
            print(f"{HISTORY_DAYS} days: {totals['tokens']:,} tokens{price}")
            for machine in result["machines"]:
                label = " (this computer)" if machine["id"] == result["this_machine"] else ""
                cost = f"${machine['cost']:.2f}" if machine["cost"] is not None else "unpriced"
                if machine["cost"] is not None and machine["unpriced_tokens"]:
                    cost += " (priced tokens only)"
                print(f"  {machine['id']}{label}: {machine['tokens']:,} tokens, {cost}")
            print("Top models: " + ", ".join(f"{m['model']} ({m['tokens']:,})" for m in result["models"][:3]))
    elif args.command == "quote":
        from .quote import daily_quote
        result = daily_quote(enabled=True, mode=args.mode)
        print(json.dumps(result) if args.json else "\n\n".join(c["quote"] + " — " + c["author"] + "\n" + c["reason"] + "\n" + c["source_url"] + " · " + c["license"] for c in result["cards"]) or result["status"])
    elif args.command == "bar":
        from .bar import render
        providers = None if args.providers is None else list(dict.fromkeys(x.strip() for x in args.providers.split(",") if x.strip()))
        if providers is not None and (not providers or any(x not in PROVIDERS for x in providers)):
            parser.error("--providers must be a comma-separated list of known provider IDs")
        print(render(args.format, providers, args.window))
    elif args.command == "snapshot":
        result = collect()
        print(json.dumps(printable_snapshot(result), ensure_ascii=False, indent=2))
        _schedule_service_status(result)
    elif args.command == "write":
        if args.notification_batch:
            events = []
            write_snapshot(events)
            print(json.dumps(events, ensure_ascii=False))
        else:
            result = write_snapshot()
        if args.print_snapshot and not args.notification_batch:
            print(json.dumps(printable_snapshot(result), ensure_ascii=False, indent=2))
    elif args.command == "notify":
        from .notification_delivery import run_command
        return run_command(args)
    elif args.command == "detect":
        detected = detect_all()
        print(json.dumps([{"id": key, "detected": detected[key], "auth": module.META["auth"]} for key, module in PROVIDERS.items()], ensure_ascii=False, indent=2))
    elif args.command == "doctor":
        print(json.dumps(doctor(args.live), ensure_ascii=False, indent=2))
    elif args.command == "provider-config":
        detected, config = _config()
        for key in HISTORY_PROVIDERS:
            item = config.get("providers", {}).get(key)
            if isinstance(item, dict):
                item["local_history"] = item.get("local_history") is True
        claude_item = config.get("providers", {}).get("claude")
        if isinstance(claude_item, dict):
            claude_item["reset_grants"] = claude_item.get("reset_grants") is True
        disclosures = {key: DISCLOSURES[key] for key in PROVIDERS}
        print(json.dumps({"detected": detected, "disclosures": disclosures, **config}))
    elif args.command in ("init", "configure", "local-history", "reset-grants"):
        selected = args.providers if args.command == "configure" else []
        if args.command == "init":
            detected = detect_all()
            print("Choose what to track. No provider is enabled until you finish.")
            for key in PROVIDERS:
                disclosure = DISCLOSURES[key]
                answer = input(f"{key} ({'detected' if detected[key] else 'not detected'}): {disclosure} Enable? [y/N] ")
                if answer.strip().lower() in ("y", "yes"): selected.append(key)
        try:
            with edit_config() as config:
                if args.command == "local-history":
                    config["providers"][args.provider]["local_history"] = args.mode == "on"
                elif args.command == "reset-grants":
                    config["providers"]["claude"]["reset_grants"] = args.mode == "on"
                else:
                    for key, item in config["providers"].items():
                        item["enabled"] = key in selected
                    config["initialized"] = True
        except (OSError, ValueError):
            print("Unable to update provider configuration.", file=sys.stderr)
            return 2
    elif args.command == "refresh-gemini":
        return PROVIDERS["gemini"].refresh_gemini()
    elif args.command == "key":
        value = None
        try:
            if args.key_command == "set":
                value = sys.stdin.read().strip()
                if not value:
                    return 2
            update_secret(args.provider, value)
        except (OSError, ValueError):
            print("Unable to update the API key store.", file=sys.stderr)
            return 2
        return 0
    elif args.command == "daemon":
        config = load_config(detect_all())
        return daemon(max(30, args.interval if args.interval is not None else config["interval"]))
    elif args.command == "hook":
        from .hooks import run_hook
        return run_hook(args.provider, _parse_chain(args.chain_cmd, hook_parser), chain_shell=args.chain_shell)
    elif args.command == "status":
        if args.width is not None and args.width <= 0:
            status_parser.error("--width must be positive")
        if args.watch is not None and args.watch <= 0:
            status_parser.error("--watch must be positive")
        if args.watch is not None and (args.line or args.json):
            status_parser.error("--watch cannot be combined with --line or --json")
        if args.panel or args.watch is not None:
            from .panel import print_panel, watch_panel
            options = {"no_color": args.no_color, "ascii_only": args.ascii, "width": args.width}
            return watch_panel(args.watch, **options) if args.watch is not None else print_panel(**options)
        from .statusline import render_status
        print(render_status(args.json))
    elif args.command == "pace":
        if args.purge:
            _purge_pace()
            return 0
        replay = args.from_file is not None
        if replay:
            try:
                with open(args.from_file, encoding="utf-8") as handle:
                    value = json.load(handle)
            except (OSError, ValueError) as exc:
                print(f"Unable to read snapshot: {exc}", file=sys.stderr)
                return 2
        else:
            value = collect()
        return _pace(value, no_log=args.no_log, mode="json" if args.json else "line" if args.line else "table",
                     persist=not replay)
    return 0


if __name__ == "__main__":
    sys.exit(main())
