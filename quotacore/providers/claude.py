"""Claude Code usage reader: live OAuth endpoint, statusline, then local cache."""
from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import time
import urllib.error
import urllib.request
from datetime import datetime, timezone
from http.client import HTTPException
from pathlib import Path
from typing import Any

from ..limit_meters import single_line
from ..paths import atomic_json, data_path
from ..schema import iso_now, meter_record, provider_record
from .common import (NoRedirect, can_write_snapshot_value, close_error, history_is_fresh, kind_for,
                     make_window, number, read_response, retry_after_seconds, safe_error, slugify, timestamp, valid_token)

LABEL = "Claude Code"
MAIN_POOL = {"id": "main", "label": "Claude"}
META = {"id": "claude", "label": LABEL, "category": "subscription", "auth": "local-file", "experimental": False, "docs_url": "https://docs.anthropic.com/"}
USAGE_URL = "https://api.anthropic.com/api/oauth/usage"
USAGE_GRANTS_URL = f"{USAGE_URL}?at_wall=1&skip_spend=1"
CLAUDE_CLI_VERSION_FALLBACK = "2.1.337"
_CLAUDE_CLI_VERSION: str | None = None
_MAX_RESET_GRANTS = 20
_MAX_GRANT_LABEL_LEN = 120
MAX_OBSERVATION_AGE = 45 * 60
_MAX_RETRY_WAIT = 30 * 60


def detect() -> bool:
    return (Path.home() / ".claude").is_dir()


def _claude_cli_version() -> str:
    """Resolve the installed Claude CLI version once per binary, falling back to a fixed constant."""
    global _CLAUDE_CLI_VERSION
    if _CLAUDE_CLI_VERSION is not None:
        return _CLAUDE_CLI_VERSION
    exe = shutil.which("claude")
    if exe:
        # Every refresh is a new process, so the answer is kept until the binary changes.
        try:
            target = os.path.realpath(exe)
            key = [target, os.stat(target).st_mtime_ns]
        except OSError:
            key = None
        try:
            saved = json.loads(data_path("claude-cli-version.json").read_text(encoding="utf-8"))
            if key and saved["key"] == key and re.fullmatch(r"\d+\.\d+\.\d+", saved["version"]):
                _CLAUDE_CLI_VERSION = saved["version"]
                return _CLAUDE_CLI_VERSION
        except (OSError, ValueError, KeyError, TypeError, RecursionError):
            pass
        try:
            proc = subprocess.run(
                [exe, "--version"],
                capture_output=True, text=True, timeout=2, check=False,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
            if proc.returncode == 0:
                match = re.search(r"\b(\d+\.\d+\.\d+)\b", proc.stdout or "")
                if match:
                    _CLAUDE_CLI_VERSION = match.group(1)
                    if key:
                        try:
                            atomic_json(data_path("claude-cli-version.json"), {"key": key, "version": _CLAUDE_CLI_VERSION})
                        except OSError:
                            pass
                    return _CLAUDE_CLI_VERSION
        except (OSError, subprocess.SubprocessError):
            pass
    _CLAUDE_CLI_VERSION = CLAUDE_CLI_VERSION_FALLBACK
    return _CLAUDE_CLI_VERSION


def _oauth() -> dict[str, Any]:
    try:
        data = json.loads((Path.home() / ".claude" / ".credentials.json").read_text(encoding="utf-8-sig"))
        value = data.get("claudeAiOauth", {}) if isinstance(data, dict) else {}
        return value if isinstance(value, dict) else {}
    except (OSError, ValueError, RecursionError):
        return {}


def _retry_wait() -> int | None:
    """Seconds left of the last Retry-After. The file carries it to the next collection process."""
    try:
        until = json.loads(data_path("claude-retry.json").read_text(encoding="utf-8"))["until"]
        wait = int(until - time.time())
    except (OSError, ValueError, KeyError, TypeError, OverflowError, RecursionError):
        return None
    # A longer wait means the clock moved back.
    return wait if 0 < wait <= _MAX_RETRY_WAIT else None


def _remember_retry(seconds: float) -> None:
    try:
        atomic_json(data_path("claude-retry.json"), {"until": time.time() + min(seconds, _MAX_RETRY_WAIT)})
    except OSError:
        pass


def _live(auth: dict[str, Any], *, reset_grants: bool = False) -> tuple[dict[str, Any] | None, str | None, str | None]:
    token = auth.get("accessToken")
    expiry = auth.get("expiresAt")
    if isinstance(expiry, str):
        expiry = number(expiry)
    # Compare in milliseconds so an enormous integer cannot overflow a float conversion.
    expired = (isinstance(expiry, (int, float)) and not isinstance(expiry, bool)
               and expiry < time.time() * 1000)
    if not valid_token(token) or expired:
        return None, "AUTH_REQUIRED", "Claude credentials unavailable or expired"
    wait = _retry_wait()
    if wait is not None:
        return None, "RATE_LIMITED", f"Usage endpoint rate limited the request; retry after {wait} seconds"

    # The undocumented reset-grants block requires the CLI query params and User-Agent.
    url = USAGE_GRANTS_URL if reset_grants else USAGE_URL
    user_agent = f"claude-cli/{_claude_cli_version()} (external, cli)" if reset_grants else "quotacore/0.1"
    request = urllib.request.Request(url, headers={
        "Authorization": "Bearer " + token,
        "anthropic-beta": "oauth-2025-04-20",
        "User-Agent": user_agent,
    })
    try:
        with urllib.request.build_opener(NoRedirect()).open(request, timeout=15) as response:
            body = read_response(response)
    except urllib.error.HTTPError as exc:
        try:
            if exc.code in (401, 403):
                return None, "AUTH_REQUIRED", "Usage endpoint rejected credentials"
            if exc.code == 429:
                retry_after = retry_after_seconds(exc.headers.get("Retry-After"), time.time()) if exc.headers else None
                detail = "Usage endpoint rate limited the request"
                if retry_after is not None:
                    _remember_retry(retry_after)
                    detail += f"; retry after {retry_after:g} seconds"
                return None, "RATE_LIMITED", detail
            return None, "SOURCE_UNAVAILABLE", f"Usage endpoint returned HTTP {exc.code}"
        finally:
            close_error(exc)
    except (OSError, HTTPException, ValueError, RecursionError):
        return None, "SOURCE_UNAVAILABLE", "Usage endpoint unavailable"
    try:
        parsed = json.loads(body.decode("utf-8"))
    except (ValueError, RecursionError):
        parsed = None
    return (parsed, None, None) if isinstance(parsed, dict) else (None, "SCHEMA_CHANGED", "Invalid usage response")


def reset_grant_meter(payload: Any, captured_at: str) -> dict[str, Any] | None:
    """Build the reset-credits meter from Claude's optional cedar_ember grant block."""
    if not isinstance(payload, dict):
        return None
    block = payload.get("cedar_ember")
    if not isinstance(block, dict) or block.get("eligible") is not True:
        return None
    raw_grants = block.get("grants")
    if not isinstance(raw_grants, list):
        return None
    try:
        now_dt = datetime.fromisoformat(captured_at)
    except (TypeError, ValueError):
        return None

    grants: list[dict[str, Any]] = []
    expiries: list[str] = []
    remaining = 0
    for entry in raw_grants:
        if len(grants) >= _MAX_RESET_GRANTS:
            break
        if not isinstance(entry, dict):
            continue
        raw_label = entry.get("label")
        if not isinstance(raw_label, str):
            continue
        label = single_line(raw_label)[:_MAX_GRANT_LABEL_LEN].strip()
        if not label or not can_write_snapshot_value(label):
            continue
        left = entry.get("resets_left")
        total = entry.get("resets_total")
        if type(left) is not int or not 0 <= left < 2**53:
            continue
        if type(total) is not int or not 0 <= total < 2**53:
            continue
        raw_ends = entry.get("ends_at")
        ends_at = timestamp(raw_ends) if isinstance(raw_ends, str) else None
        if not ends_at:
            continue
        paused = entry.get("paused", False)
        usable_now = entry.get("usable_now", False)
        if not isinstance(paused, bool) or not isinstance(usable_now, bool):
            continue
        grants.append({
            "label": label,
            "left": left,
            "total": total,
            "ends_at": ends_at,
            "paused": paused,
            "usable_now": usable_now,
        })
        if not paused and datetime.fromisoformat(ends_at) > now_dt:
            remaining += left
            if left > 0:
                expiries.append(ends_at)

    if remaining >= 2**53:
        return None
    row = meter_record("meter/main/reset-credits", "Reset credits", "credits", remaining=remaining)
    row.update(primary=False, pool=MAIN_POOL, captured_at=captured_at, stale=False, grants=grants)
    if expiries:
        row["credit_expiries"] = sorted(expiries)
        row["expires_at"] = row["credit_expiries"][0]
    return row


def _scope_name(scope: Any) -> str | None:
    if isinstance(scope, str) and scope.strip():
        return scope.strip()
    if not isinstance(scope, dict):
        return None
    for field in ("model", "surface"):
        sub = scope.get(field)
        if isinstance(sub, str) and sub.strip():
            return sub.strip()
        if isinstance(sub, dict):
            for key in ("display_name", "name", "id"):
                val = sub.get(key)
                if isinstance(val, str) and val.strip():
                    return val.strip()
    for key in ("display_name", "name", "id"):
        val = scope.get(key)
        if isinstance(val, str) and val.strip():
            return val.strip()
    for val in scope.values():
        if isinstance(val, str) and val.strip():
            return val.strip()
        if isinstance(val, dict):
            for key in ("display_name", "name", "id"):
                nested = val.get(key)
                if isinstance(nested, str) and nested.strip():
                    return nested.strip()
    return None


def _parse_limits(raw_limits: Any) -> tuple[dict[str, Any] | None, dict[str, Any] | None, list[dict[str, Any]], set[tuple[str, str]]]:
    fallback_session = None
    fallback_weekly = None
    scoped_windows: list[dict[str, Any]] = []
    covered_scoped: set[tuple[str, str]] = set()
    if not isinstance(raw_limits, list):
        return fallback_session, fallback_weekly, scoped_windows, covered_scoped
    source_keys = {}
    for entry in raw_limits:
        if not isinstance(entry, dict):
            continue
        raw_kind = entry.get("kind")
        entry_kind = raw_kind.strip() if isinstance(raw_kind, str) and raw_kind.strip() else ""
        raw_group = entry.get("group")
        group = raw_group.strip().lower() if isinstance(raw_group, str) else ""
        pct = entry.get("percent", entry.get("utilization", entry.get("used_percentage")))
        resets_at = entry.get("resets_at")
        if entry_kind == "session":
            if fallback_session is None or fallback_session["used_percent"] is None:
                fallback_session = make_window("five_hour", "5 hour", pct, resets_at, 300, "session", pool=MAIN_POOL)
            continue
        if entry_kind == "weekly_all":
            if fallback_weekly is None or fallback_weekly["used_percent"] is None:
                fallback_weekly = make_window("seven_day", "7 day", pct, resets_at, 10080, "weekly", pool=MAIN_POOL)
            continue
        if not entry_kind and number(pct) is None:
            continue
        minutes = 300 if group == "session" else 10080 if group == "weekly" else None
        human_kind = (entry_kind or "limit").replace("_", " ").strip()
        kind_part = re.sub(r"[^a-z0-9_]+", "-", (entry_kind or "limit").lower()).strip("-_") or "limit"
        extracted = _scope_name(entry.get("scope"))
        if extracted is not None:
            display_name = extracted
            scope_slug = slugify(extracted, fallback=slugify(entry_kind, fallback="extra"))
        else:
            display_name = human_kind.title() or "Extra"
            scope_slug = slugify(entry_kind, fallback="extra")
        if group == "weekly":
            label = f"{display_name} · weekly"
        elif group == "session":
            label = f"{display_name} · session"
        else:
            label = f"{display_name} · {human_kind.lower()}" if extracted is not None else display_name
        try:
            label.encode("utf-8")
        except UnicodeEncodeError:
            continue
        window = make_window(
            f"limit-{kind_part}-{scope_slug}",
            label,
            pct,
            resets_at,
            minutes,
            kind_for(label, minutes),
            pool={"id": scope_slug, "label": display_name},
        )
        window["hidden_by_default"] = True
        if entry_kind and (extracted is None or entry_kind not in ("weekly_scoped", "session_scoped", "session_surface")):
            window["limit_label"] = entry_kind
        source_key = (entry_kind, group, extracted or entry_kind)
        source_keys.setdefault(window["id"], set()).add(source_key)
        window["limit_source"] = source_key
        scoped_windows.append(window)
        if group in ("weekly", "session") and window["used_percent"] is not None:
            covered_scoped.add((group, scope_slug))
    for window in scoped_windows:
        source_key = window.pop("limit_source")
        if len(source_keys[window["id"]]) > 1:
            window["limit_identity"] = json.dumps([window["id"], *source_key], ensure_ascii=False)
    return fallback_session, fallback_weekly, scoped_windows, covered_scoped


def _usage_windows(data: dict[str, Any]) -> list[dict[str, Any]]:
    if not isinstance(data, dict):
        return []
    fallback_session, fallback_weekly, scoped_windows, covered_scoped = _parse_limits(data.get("limits"))
    windows: list[dict[str, Any]] = []
    known = {"five_hour": "5 hour", "fiveHour": "5 hour", "seven_day": "7 day", "sevenDay": "7 day"}
    has_five = False
    has_seven = False
    legacy_scopes = set()
    for key, entry in data.items():
        if not isinstance(entry, dict) or key in ("cedar_ember", "juniper_tide"):
            continue
        try:
            key.encode("utf-8")
        except UnicodeEncodeError:
            continue
        pct = entry.get("utilization", entry.get("used_percentage"))
        if key in known:
            minutes = 300 if key in ("five_hour", "fiveHour") else 10080
            label = known[key]
            window = make_window(key, label, pct, entry.get("resets_at"), minutes,
                                 kind_for(label, minutes), pool=MAIN_POOL)
            fallback = fallback_session if minutes == 300 else fallback_weekly
            if window["used_percent"] is None and fallback and fallback["used_percent"] is not None:
                window = dict(fallback, id=key)
            windows.append(window)
            if minutes == 300:
                has_five = True
            else:
                has_seven = True
            continue
        if key.startswith("seven_day_") and len(key) > len("seven_day_") and number(pct) is not None:
            suffix = key[len("seven_day_"):]
            slug = slugify(suffix, fallback="extra")
            if ("weekly", slug) in covered_scoped:
                continue
            name = suffix.replace("_", " ").strip().title()
            window = make_window(key, f"{name} · weekly", pct, entry.get("resets_at"), 10080,
                                 "weekly", pool={"id": slug, "label": name})
            window["hidden_by_default"] = True
            windows.append(window)
            if window["used_percent"] is not None:
                legacy_scopes.add(("weekly", slug))
            continue
        if key.startswith("five_hour_") and len(key) > len("five_hour_") and number(pct) is not None:
            suffix = key[len("five_hour_"):]
            slug = slugify(suffix, fallback="extra")
            if ("session", slug) in covered_scoped:
                continue
            name = suffix.replace("_", " ").strip().title()
            window = make_window(key, f"{name} · session", pct, entry.get("resets_at"), 300,
                                 "session", pool={"id": slug, "label": name})
            window["hidden_by_default"] = True
            windows.append(window)
            if window["used_percent"] is not None:
                legacy_scopes.add(("session", slug))
            continue
        raw_label = key.replace("_", " ").title()
        window = make_window(key, "Extra window", pct, entry.get("resets_at"), None,
                             kind_for("Extra window", None), pool=MAIN_POOL)
        window.update(hidden_by_default=True, raw_label=raw_label, limit_label=key)
        windows.append(window)
    missing_main = []
    if not has_five and fallback_session is not None:
        missing_main.append(fallback_session)
    if not has_seven and fallback_weekly is not None:
        missing_main.append(fallback_weekly)
    return missing_main + windows + [
        window for window in scoped_windows
        if window["used_percent"] is not None or (window["kind"], window["pool"]["id"]) not in legacy_scopes
    ]


def _observation_paths() -> list[Path]:
    override = os.environ.get("QUOTACORE_CLAUDE_OBSERVATION")
    paths = [Path(override)] if override else []
    paths.append(data_path("claude-observation.json"))
    return paths


def _read_observation() -> tuple[dict[str, Any] | None, str | None]:
    for path in _observation_paths():
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            if not isinstance(data, dict):
                continue
            epoch = number(data.get("epoch"))
            if epoch is None:
                continue
            age = time.time() - epoch
            if age < 0 or age > MAX_OBSERVATION_AGE:
                continue
            windows = []
            for key, label, minutes in (("five", "5 hour", 300), ("seven", "7 day", 10080)):
                pct = data.get(key)
                if isinstance(pct, (int, float)) and not isinstance(pct, bool) and 0 <= pct <= 100:
                    windows.append(make_window(key, label, pct, data.get(key + "_reset"), minutes,
                                               kind_for(label, minutes), pool=MAIN_POOL))
            if windows:
                return {"windows": windows, "captured_at": timestamp(epoch), "plan": None}, None
        except (OSError, ValueError, TypeError, AttributeError, RecursionError):
            continue
    return None, None


def _carry_scoped_windows(observation: dict[str, Any], prev: dict[str, Any] | None) -> dict[str, Any]:
    """Preserve unexpired scoped windows from prev when statusline only reports main windows."""
    if not isinstance(prev, dict) or not isinstance(prev.get("windows"), list):
        return observation
    now = datetime.now(timezone.utc)
    base = list(observation.get("windows") or [])
    seen_ids = {w.get("id") for w in base if isinstance(w, dict)}
    carried = []
    prev_captured = prev.get("captured_at")
    if not isinstance(prev_captured, str) or timestamp(prev_captured) is None:
        prev_captured = None
    for window in prev["windows"]:
        if not isinstance(window, dict):
            continue
        window_id = window.get("id")
        if not isinstance(window_id, str) or not window_id.strip() or window_id in seen_ids:
            continue
        pool = window.get("pool")
        is_scoped = (isinstance(pool, dict) and pool.get("id") and pool.get("id") != "main") or window_id.startswith("limit-")
        if not is_scoped:
            continue
        reset = timestamp(window.get("resets_at"))
        if not reset or datetime.fromisoformat(reset) <= now:
            continue
        item = dict(window)
        item["stale"] = True
        if prev_captured and "captured_at" not in item:
            item["captured_at"] = prev_captured
        if can_write_snapshot_value(item):
            carried.append(item)
    if not carried:
        return observation
    merged = dict(observation)
    merged["windows"] = base + carried
    return merged


def _read_cache() -> tuple[dict[str, Any] | None, str | None]:
    try:
        data = json.loads((Path.home() / ".claude.json").read_text(encoding="utf-8"))
    except (OSError, ValueError, RecursionError):
        return None, None
    cached = data.get("cachedUsageUtilization") if isinstance(data, dict) else None
    if not isinstance(cached, dict):
        return None, None
    fetched_ms = cached.get("fetchedAtMs")
    fetched_ms = number(fetched_ms) if isinstance(fetched_ms, (int, float)) else None
    captured = timestamp(fetched_ms / 1000) if fetched_ms is not None else None
    if not captured:
        return None, None
    try:
        age = datetime.now(timezone.utc).timestamp() - datetime.fromisoformat(captured).timestamp()
    except (ValueError, TypeError):
        return None, None
    if age < 0 or age > MAX_OBSERVATION_AGE:
        return None, None
    windows = _usage_windows(cached.get("utilization") or {})
    if any(window["used_percent"] is not None for window in windows):
        return {"windows": windows, "captured_at": captured, "plan": None}, "cache"
    return None, None


def _success(source: str, data: dict[str, Any], plan: str | None = None) -> dict[str, Any]:
    normalized = source in ("statusline", "cache")
    windows = data.get("windows") if normalized else _usage_windows(data)
    captured = data.get("captured_at") if normalized else iso_now()
    return provider_record("claude", LABEL, plan=plan, state="OK", source=source,
                           captured_at=captured, last_success_at=captured, windows=windows,
                           stale=source == "cache")


def read(prev: dict[str, Any] | None = None) -> dict[str, Any]:
    history_enabled = False
    reset_grants_enabled = False
    try:
        from ..paths import load_config
        claude_cfg = load_config()["providers"].get("claude", {})
        history_enabled = claude_cfg.get("local_history") is True
        reset_grants_enabled = claude_cfg.get("reset_grants") is True
    except Exception:  # noqa: BLE001, S110
        # Provider configuration failures must not interrupt quota collection.
        pass

    def with_history(record: dict[str, Any]) -> dict[str, Any]:
        if not history_enabled:
            record.pop("history", None)
            return record
        previous = (prev or {}).get("history")
        if history_is_fresh(previous):
            record["history"] = previous
            return record
        # A stale summary copied from prev must not survive a failed recompute.
        record.pop("history", None)
        try:
            from ..local_history import claude_history
            history = claude_history()
            if history is not None:
                record["history"] = history
        except Exception:  # noqa: BLE001, S110
            # Local history failures must not interrupt quota collection.
            pass
        return record

    def carry_reset_meter(record: dict[str, Any], fresh_credit: dict[str, Any] | None = None) -> dict[str, Any]:
        if not reset_grants_enabled:
            if isinstance(record.get("limit_meters"), list):
                filtered = [row for row in record["limit_meters"]
                            if not (isinstance(row, dict) and row.get("id") == "meter/main/reset-credits")]
                if filtered:
                    record["limit_meters"] = filtered
                else:
                    record.pop("limit_meters", None)
            return record
        if fresh_credit is not None:
            record["limit_meters"] = [fresh_credit]
            return record
        previous_meters = (prev or {}).get("limit_meters")
        if isinstance(previous_meters, list):
            credit = next((row for row in previous_meters if isinstance(row, dict)
                           and row.get("id") == "meter/main/reset-credits"), None)
            if credit is not None:
                record["limit_meters"] = [dict(credit, stale=True)]
        return record

    if not detect():
        return with_history(provider_record("claude", LABEL, state="NOT_INSTALLED", error="Claude Code not detected"))
    auth = _oauth()
    plan = auth.get("subscriptionType")
    if not isinstance(plan, str) or not can_write_snapshot_value(plan):
        plan = None
    live, state, error = _live(auth, reset_grants=True) if reset_grants_enabled else _live(auth)
    fresh_credit = None
    if live is not None:
        captured_at = iso_now()
        windows = _usage_windows(live)
        fresh_credit = reset_grant_meter(live, captured_at) if reset_grants_enabled else None
        if any(window["used_percent"] is not None for window in windows):
            record = provider_record("claude", LABEL, plan=plan, state="OK", source="oauth-usage",
                                     captured_at=captured_at, last_success_at=captured_at, windows=windows)
            if reset_grants_enabled:
                record["limit_meters"] = [fresh_credit] if fresh_credit is not None else []
            return with_history(record)
        state, error = "SCHEMA_CHANGED", "Usage response contained no recognized quota windows"
    observation, _ = _read_observation()
    if observation:
        return with_history(carry_reset_meter(_success("statusline", _carry_scoped_windows(observation, prev), plan), fresh_credit))
    cache, cache_source = _read_cache()
    if cache and cache_source:
        record = _success(cache_source, cache, plan)
        record.update(state=state if state in ("AUTH_REQUIRED", "RATE_LIMITED") else "STALE", error=safe_error(error))
        return with_history(carry_reset_meter(record, fresh_credit))
    if prev and prev.get("windows"):
        result = dict(prev)
        result.update(state=(state if state in ("AUTH_REQUIRED", "RATE_LIMITED") else "STALE"),
                      stale=True, error=safe_error(error or "No current quota source available"))
        return with_history(carry_reset_meter(result, fresh_credit))
    return with_history(carry_reset_meter(provider_record("claude", LABEL, plan=plan, state=state or "SOURCE_UNAVAILABLE",
                                                          source=None, error=safe_error(error or "No quota source available")), fresh_credit))
