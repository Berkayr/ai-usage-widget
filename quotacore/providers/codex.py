"""Codex app-server quota reader using JSON-RPC only (no model requests)."""
from __future__ import annotations

import io
import json
import os
import queue
import select
import shutil
import subprocess
import threading
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from time import monotonic
from typing import Any

from ..local_history import HISTORY_DAYS
from ..numbers import is_uint64
from ..paths import load_config
from ..schema import iso_now, meter_record, provider_record
from .common import (can_write_snapshot_value, failed_record, http_error_state, kind_for, make_window, number,
                     quota_minutes, safe_error, slugify, timestamp)

MAIN_POOL = {"id": "main", "label": "Codex"}
META = {"id": "codex", "label": "OpenAI Codex", "category": "subscription", "auth": "cli-login", "experimental": False, "docs_url": "https://developers.openai.com/codex/"}
_MAX_EXCHANGE_BYTES = 8 * 1024 * 1024


class RateLimitsError(RuntimeError):
    def __init__(self, error):
        super().__init__("Codex rate limits unavailable")
        self.state = http_error_state(error.get("code"))


def _executable() -> str | None:
    found = shutil.which("codex")
    if found:
        return found
    if os.name == "nt":
        roots = [Path.home() / "AppData" / "Roaming" / "npm"]
        if roaming := os.environ.get("APPDATA"):
            roots.insert(0, Path(roaming) / "npm")
        for root in roots:
            for name in ("codex.cmd", "codex.exe", "codex"):
                candidate = root / name
                if candidate.is_file():
                    return str(candidate)
    return None


def detect() -> bool:
    return _executable() is not None


def _command(exe: str) -> list[str] | str:
    # A .cmd shim must go through cmd.exe as ONE string: passing a list makes
    # subprocess backslash-escape the inner quotes, which cmd.exe does not
    # understand, so app-server never starts.
    if os.name == "nt" and exe.lower().endswith((".cmd", ".bat")):
        comspec = os.environ.get("COMSPEC") or "cmd.exe"
        return f'"{comspec}" /d /s /c ""{exe}" app-server"'
    return [exe, "app-server"]


def _exchange_output(pipe, stopped):
    try:
        pipe.fileno()
    except (OSError, ValueError, AttributeError):
        # An in-memory stream has no descriptor to poll and cannot block.
        return pipe
    windows = os.name == "nt"
    if windows:
        from _winapi import PeekNamedPipe
        from msvcrt import get_osfhandle
        handle = get_osfhandle(pipe.fileno())
    else:
        poller = select.poll()
        poller.register(pipe, select.POLLIN)

    class Output(io.RawIOBase):
        def readable(self):
            return True

        def readinto(self, buffer):
            while not stopped.is_set():
                try:
                    if windows:
                        size = PeekNamedPipe(handle)[0]
                        if size:
                            # Keep bytes that arrive after the peek in the pipe.
                            return pipe.raw.readinto(memoryview(buffer)[:size])
                        stopped.wait(0.05)
                    elif poller.poll(50):
                        return pipe.readinto1(buffer)
                except BrokenPipeError:
                    return 0
            return 0

    return io.BufferedReader(Output())


def _exchange(timeout: float = 20.0) -> tuple[dict[str, Any], Any | None]:
    deadline = monotonic() + timeout
    process = subprocess.Popen(_command(_executable() or "codex"), stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                               creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    # At most one message for each expected ID, plus the end-of-stream marker.
    responses: queue.Queue[dict[str, Any] | None] = queue.Queue(maxsize=3)
    stopped = threading.Event()  # Descendants can keep the stdout pipe open.
    malformed_output = False

    def reader() -> None:
        nonlocal malformed_output
        pending = {2, 3}
        remaining = _MAX_EXCHANGE_BYTES
        try:
            with process.stdout as pipe, _exchange_output(pipe, stopped) as output:
                while pending and remaining:
                    line = output.readline(remaining + 1)
                    if not line or len(line) > remaining:
                        break
                    remaining -= len(line)
                    try:
                        message = json.loads(line.decode("utf-8"))
                    except (ValueError, RecursionError):
                        malformed_output = True
                        continue
                    if not isinstance(message, dict) or "method" in message:
                        continue
                    response_id = message.get("id")
                    if type(response_id) is int and response_id in pending:
                        body = message.get("error") if "error" in message else message.get("result")
                        if not isinstance(body, dict):
                            malformed_output = True
                            continue
                        if b"\\u" in line:
                            # JSON escapes can decode into unpaired surrogates.
                            try:
                                json.dumps(message, ensure_ascii=False).encode("utf-8")
                            except (ValueError, RecursionError):
                                continue
                        pending.remove(response_id)
                        responses.put_nowait(message)
        except (OSError, ValueError):
            pass
        finally:
            responses.put_nowait(None)

    def receive(until: float) -> dict[str, Any] | None:
        remaining = until - monotonic()
        if remaining <= 0:
            raise queue.Empty
        return responses.get(timeout=remaining)

    thread = threading.Thread(target=reader, daemon=True)
    try:
        thread.start()
        messages = [
            {"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "quotacore", "version": "1"}}},
            {"method": "initialized", "params": {}},
            {"id": 2, "method": "account/rateLimits/read", "params": None},
            {"id": 3, "method": "account/usage/read", "params": None},
        ]
        process.stdin.write("".join(json.dumps(item) + "\n" for item in messages).encode("utf-8"))
        process.stdin.flush()
        # app-server may answer the two reads in either order.
        received: dict[int, dict[str, Any]] = {}
        while 2 not in received:
            message = receive(deadline)
            if message is None:
                if malformed_output:
                    raise ValueError("Invalid Codex response")
                raise RuntimeError("Codex rate limits unavailable")
            received[message["id"]] = message
        response = received[2]
        if "error" in response:
            error = response["error"]
            if not isinstance(error, dict):
                raise ValueError("Invalid Codex error response")
            raise RateLimitsError(error)
        result = response.get("result")
        if not isinstance(result, dict):
            raise ValueError("Invalid Codex response")
        usage_deadline = min(deadline, monotonic() + 5)
        try:
            if 3 not in received:
                history = receive(usage_deadline)
                if history is not None:
                    received[3] = history
        except queue.Empty:
            pass
        history_response = received.get(3)
        history_payload = history_response.get("result") if history_response and "error" not in history_response else None
        return result, history_payload
    finally:
        cleanup_deadline = monotonic() + 2
        stopped.set()
        try:
            process.kill()
        except OSError:
            pass
        try:
            process.wait(timeout=2)
        except (subprocess.TimeoutExpired, OSError):
            pass
        if process.stdin:
            try:
                process.stdin.close()
            except OSError:
                pass
        if thread.ident is None:
            process.stdout.close()
        else:
            thread.join(timeout=max(0, cleanup_deadline - monotonic()))


def history_from_usage(payload: Any) -> dict[str, Any] | None:
    if not isinstance(payload, dict):
        return None
    raw_summary = payload.get("summary")
    fields = {
        "lifetime_tokens": "lifetimeTokens",
        "peak_daily_tokens": "peakDailyTokens",
        "current_streak_days": "currentStreakDays",
        "longest_streak_days": "longestStreakDays",
    }
    summary = {}
    if isinstance(raw_summary, dict):
        for key, source in fields.items():
            value = raw_summary.get(source)
            summary[key] = value if is_uint64(value) else None
    else:
        summary = {key: None for key in fields}

    buckets = payload.get("dailyUsageBuckets")
    daily = {}
    if isinstance(buckets, list):
        today = datetime.now(timezone.utc).date().isoformat()
        for bucket in buckets:
            if not isinstance(bucket, dict):
                continue
            day, tokens = bucket.get("startDate"), bucket.get("tokens")
            if not _valid_history_date(day) or day > today:
                continue
            if not is_uint64(tokens):
                continue
            daily[day] = {"date": day, "tokens": tokens}
    daily = [daily[day] for day in sorted(daily)[-HISTORY_DAYS:]]
    if not daily and all(value is None for value in summary.values()):
        return None
    return {"scope": "account", "source": "app-server", "unit": "tokens",
            "summary": summary, "daily": daily}


def _valid_history_date(day: Any) -> bool:
    try:
        return isinstance(day, str) and date.fromisoformat(day).isoformat() == day
    except ValueError:
        return False


def _has_usage_bucket(row: Any) -> bool:
    return isinstance(row, dict) and _valid_history_date(row.get("date")) and is_uint64(row.get("tokens"))


def _local_history(now, previous_history):
    from ..codex_history import codex_local_history, local_timezone_key

    local = previous_history.get("local")
    try:
        recorded = datetime.fromisoformat(local["computed_at"])
        computed = recorded.astimezone()
        # Poll sooner until the first token event for today has been observed.
        hourly = local["today_hourly"]
        max_age = timedelta(minutes=30 if hourly is not None else 5)
        fresh = (local.get("timezone_key") == local_timezone_key()
                 and recorded.utcoffset() == computed.utcoffset()
                 and computed.date() == now.date() and timedelta() <= now - computed < max_age
                 and isinstance(local["daily"], list) and all(map(_has_usage_bucket, local["daily"]))
                 and (hourly is None or isinstance(hourly, list) and len(hourly) == 24
                      and all(map(is_uint64, hourly)))
                 and can_write_snapshot_value(local))
    except (KeyError, TypeError, ValueError, OverflowError, OSError):
        fresh = False
    return local if fresh else codex_local_history(now)


def _with_history(record, account, previous_history):
    utc_now = datetime.now(timezone.utc)
    now = utc_now.astimezone()
    today = now.date().isoformat()
    allowed = load_config()["providers"]["codex"].get("local_history") is True
    local = _local_history(now, previous_history) if allowed else None
    if account is None and local is None:
        record.pop("history", None)
        return record

    if account is None:
        history = {"scope": "local", "source": "codex-session-logs", "unit": "tokens"}
    else:
        # A cached account history can also contain an earlier local summary.
        history = {"scope": "account", "source": "app-server", "unit": "tokens"}
        history.update({key: account[key] for key in ("scope", "source", "unit")
                   if isinstance(account.get(key), str) and can_write_snapshot_value(account[key])})
        summary = account.get("summary")
        if isinstance(summary, dict):
            history["summary"] = {key: value if is_uint64(value) else None
                                  for key, value in summary.items() if can_write_snapshot_value(key)}
    # A local bucket fills a gap in the account series. Never add it to an account bucket.
    cutoff = (now.date() - timedelta(days=HISTORY_DAYS - 1)).isoformat()
    daily = {row["date"]: row for row in local["daily"]
             if cutoff <= row["date"] <= today} if local is not None else {}
    account_cutoff = (utc_now.date() - timedelta(days=HISTORY_DAYS - 1)).isoformat()
    account_today = utc_now.date().isoformat()
    account_daily = (account or {}).get("daily")
    account_days = {}
    if isinstance(account_daily, list):
        for row in account_daily:
            if (_has_usage_bucket(row) and row.get("source") != "local"
                    and account_cutoff <= row["date"] <= account_today):
                account_days[row["date"]] = {key: value for key, value in row.items()
                                             if can_write_snapshot_value({key: value})}
    daily.update(account_days)
    history["missing_days_unknown"] = True
    # The separately bounded UTC and local windows can span 181 date labels.
    history["daily"] = [daily[day] for day in sorted(daily)]
    if local is not None:
        history["local"] = local
        history["computed_at"] = local["computed_at"]
        history["today_hourly"] = local["today_hourly"] if today not in account_days else None
    record["history"] = history
    return record


def _parse_duration(entry: dict[str, Any]) -> int | None:
    return quota_minutes(entry.get("windowDurationMins", entry.get("window_duration_mins")))


def _window_label(key: str, entry: dict[str, Any], duration: int | None) -> str:
    if duration == 300:
        return "5 hour"
    if duration == 10080:
        return "7 day"
    return str(entry.get("name") or key).replace("_", " ").title()


def windows_from_response(payload: dict[str, Any]) -> tuple[list[dict[str, Any]], str | None]:
    if not isinstance(payload, dict):
        return [], None
    raw_limits = payload.get("rateLimits") or payload.get("rate_limits")
    limits = raw_limits if isinstance(raw_limits, dict) else {}
    windows = []
    for key, entry in limits.items():
        if key in ("planType", "plan_type") or not isinstance(entry, dict):
            continue
        duration = _parse_duration(entry)
        label = _window_label(str(key), entry, duration)
        window = make_window(str(key), label, entry.get("usedPercent", entry.get("used_percent")),
                             entry.get("resetsAt", entry.get("resets_at")), duration,
                             kind_for(label, duration), pool=MAIN_POOL)
        if key not in ("primary", "secondary", "credits"):
            name = entry.get("name")
            window.update(hidden_by_default=True, label="Extra window", raw_label=label,
                          limit_label=name if isinstance(name, str) and name.strip() else key)
        windows.append(window)

    raw_main_id = limits.get("limitId") or limits.get("limit_id")
    main_limit_id = raw_main_id.strip() if isinstance(raw_main_id, str) and raw_main_id.strip() else "codex"
    by_id = payload.get("rateLimitsByLimitId")
    if by_id is None:
        by_id = payload.get("rate_limits_by_limit_id")
    pool_sources = {}
    if isinstance(by_id, dict):
        for limit_key, group in by_id.items():
            if not isinstance(group, dict):
                continue
            raw_gid = group.get("limitId") or group.get("limit_id")
            effective_id = raw_gid.strip() if isinstance(raw_gid, str) and raw_gid.strip() else str(limit_key)
            if effective_id == main_limit_id or str(limit_key) == main_limit_id:
                continue
            raw_name = group.get("limitName") or group.get("limit_name")
            limit_name = raw_name.strip() if isinstance(raw_name, str) and raw_name.strip() else effective_id
            pool_id = slugify(effective_id, fallback=slugify(limit_name, fallback="extra"))
            if pool_id == "main":
                pool_id = slugify(limit_name, fallback="extra")
                if pool_id == "main":
                    pool_id = "extra"
            pool = {"id": pool_id, "label": limit_name}
            for key, entry in group.items():
                if key == "credits" or not isinstance(entry, dict):
                    continue
                used_pct = entry.get("usedPercent", entry.get("used_percent"))
                if number(used_pct) is None and not (
                    key in ("primary", "secondary") and timestamp(entry.get("resetsAt", entry.get("resets_at")))
                ):
                    continue
                duration = _parse_duration(entry)
                suffix = _window_label(str(key), entry, duration)
                window = make_window(f"{effective_id}-{key}", f"{limit_name} · {suffix}", used_pct,
                                     entry.get("resetsAt", entry.get("resets_at")), duration,
                                     kind_for(suffix, duration), pool=pool)
                window["hidden_by_default"] = True
                if key not in ("primary", "secondary"):
                    name = entry.get("name")
                    window["limit_label"] = name if isinstance(name, str) and name.strip() else key
                if effective_id != str(limit_key):
                    window["limit_source"] = str(limit_key)
                pool_sources.setdefault((pool_id, window["id"]), []).append(window)
                windows.append(window)

    for duplicates in pool_sources.values():
        for window in duplicates:
            source = window.pop("limit_source", None)
            if source is not None and len(duplicates) > 1:
                window["limit_identity"] = json.dumps([window["id"], source], ensure_ascii=False)
    plan = limits.get("planType", limits.get("plan_type"))
    return windows, plan if isinstance(plan, str) and can_write_snapshot_value(plan) else None


def reset_credit_meter(payload, captured_at):
    summary = payload.get("rateLimitResetCredits", payload.get("rate_limit_reset_credits"))
    summary = summary if isinstance(summary, dict) else {}
    count = summary.get("availableCount", summary.get("available_count"))
    if type(count) is not int or not 0 <= count < 2**53:
        return None
    row = meter_record("meter/main/reset-credits", "Reset credits", "credits", remaining=count)
    row.update(primary=False, pool=MAIN_POOL, captured_at=captured_at, stale=False)
    details = summary.get("credits")
    if count and isinstance(details, list):
        expiries = []
        for detail in details:
            if not isinstance(detail, dict) or detail.get("status") != "available":
                continue
            raw = detail.get("expiresAt", detail.get("expires_at"))
            expiry = timestamp(raw) if type(raw) is int else None
            if expiry and expiry > captured_at:
                expiries.append(expiry)
        if expiries:
            row["credit_expiries"] = sorted(expiries)
            row["expires_at"] = row["credit_expiries"][0]
    return row


def read(prev: dict[str, Any] | None = None) -> dict[str, Any]:
    if not detect():
        return provider_record("codex", "OpenAI Codex", state="NOT_INSTALLED", error="Codex CLI not detected")
    previous_history = (prev or {}).get("history")
    if not isinstance(previous_history, dict):
        previous_history = {}
    try:
        payload, usage = _exchange()
        windows, plan = windows_from_response(payload)
        account = history_from_usage(usage)
        if account is None and previous_history.get("scope") == "account":
            account = previous_history
    except Exception as exc:  # noqa: BLE001
        state = exc.state if isinstance(exc, RateLimitsError) else "SOURCE_UNAVAILABLE"
        error = "Codex app-server unavailable"
        if state == "AUTH_REQUIRED":
            error = "Codex app-server rejected credentials"
        elif state == "RATE_LIMITED":
            error = "Codex app-server rate limited the request"
        elif not isinstance(exc, (RuntimeError, OSError, subprocess.SubprocessError, queue.Empty)):
            state, error = "SCHEMA_CHANGED", "Codex app-server returned invalid data"
        elif prev and prev.get("windows"):
            state = "STALE"
        record = failed_record(META, prev, state, error, source="app-server")
        previous_meters = (prev or {}).get("limit_meters")
        if isinstance(previous_meters, list):
            credit = next((row for row in previous_meters if isinstance(row, dict)
                           and row.get("id") == "meter/main/reset-credits"), None)
            if credit is not None:
                record["limit_meters"] = [dict(credit, stale=True)]
        account = previous_history if previous_history.get("scope") == "account" else None
    else:
        captured_at = iso_now()
        if any(
            window["used_percent"] is not None or (window["id"] != "credits" and window["resets_at"] is not None)
            for window in windows
        ):
            record = provider_record("codex", "OpenAI Codex", plan=plan, state="OK", source="app-server",
                                     captured_at=captured_at, last_success_at=captured_at, windows=windows)
        else:
            record = failed_record(META, prev, "SCHEMA_CHANGED", "No quota measurements in app-server response",
                                   source="app-server")
        credit = reset_credit_meter(payload, captured_at)
        record["limit_meters"] = [credit] if credit is not None else []
    return _with_history(record, account, previous_history)
