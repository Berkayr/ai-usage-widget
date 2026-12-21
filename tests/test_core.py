from __future__ import annotations

import io
import json
import os
import sys
import tempfile
import unittest
import urllib.error
from datetime import date, datetime, timedelta
from pathlib import Path
from unittest import mock

from quotacore import __main__
from quotacore.hooks import run_hook
from quotacore.paths import home_dir, config_dir, load_config, atomic_json, data_path
from quotacore.providers import claude, codex, gemini, copilot, openrouter, deepseek, jetbrains, PROVIDERS
from quotacore.schema import provider_record, snapshot
from quotacore.limit_meters import project_limit_meters
from quotacore.providers.common import estimate_expired_windows

CLAUDE_RESET_GRANTS_FIXTURE = {
    "five_hour": {"utilization": 25.0, "resets_at": "2026-12-06T12:00:00+00:00"},
    "seven_day": {"utilization": 40.0, "resets_at": "2026-12-12T00:00:00+00:00"},
    "cedar_ember": {
        "eligible": True, "ineligible_reason": None, "at_limit": False, "exhausted": [],
        "grants": [
            {
                "id": "full-reset-2611",
                "label": "One full limit reset (November 2026)",
                "resets_total": 1, "resets_left": 0,
                "starts_at": "2026-11-10T21:30:00+00:00",
                "ends_at": "2026-12-10T22:00:00+00:00",
                "clears": ["five_hour", "seven_day", "seven_day_overage_included"],
                "paused": False, "usable_now": False,
                "use_requires_limit": False, "type": "full",
                "unavailable_reason": "unavailable", "gives_back_weekly": False,
            },
            {
                "id": "launch-2610-fable",
                "label": "New model launch: one Fable reset for Max, Team Premium and Enterprise Premium",
                "resets_total": 1, "resets_left": 1,
                "starts_at": "2026-11-09T18:00:00+00:00",
                "ends_at": "2027-03-09T07:59:00+00:00",
                "clears": ["five_hour", "seven_day_overage_included"],
                "paused": False, "usable_now": True,
                "use_requires_limit": False, "type": "full",
                "unavailable_reason": None, "gives_back_weekly": True,
            },
        ],
        "next_grant_id": None, "weekly_resets_at": None, "cooldown_until": None,
    },
    "juniper_tide": {
        "eligible": False, "ineligible_reason": "surface", "available": False,
        "next_available_at": None, "resets_per_week": 1,
    },
}


class CoreTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.env = mock.patch.dict(os.environ, {"QUOTACORE_HOME": self.temp.name}, clear=False)
        self.env.start()
        self.addCleanup(self.env.stop)

    def codex_stdout(self, messages):
        payload = "".join(json.dumps(item) + "\n" for item in messages).encode("utf-8")
        read_fd, write_fd = os.pipe()
        output = os.fdopen(read_fd, "rb")
        self.addCleanup(output.close)
        with os.fdopen(write_fd, "wb") as writer:
            writer.write(payload)
        return output

    def test_schema_fields_and_unknown_usage(self):
        record = provider_record("claude", "Claude Code", windows=[{"used_percent": None}])
        value = snapshot([record])
        self.assertEqual(value["schema"], 1)
        self.assertIsNotNone(value["generated_at"])
        self.assertEqual(set(record), {"id", "label", "plan", "state", "source", "captured_at", "last_success_at", "stale", "error", "windows", "category", "meters", "experimental", "auth"})
        self.assertIsNone(record["windows"][0]["used_percent"])

    def test_atomic_json_retries_permission_error_and_cleans_up_on_failure(self):
        path = Path(self.temp.name) / "retry.json"
        data = {"ready": True}
        real_replace = os.replace
        attempts = 0
        def fail_once_then_replace(source, destination):
            nonlocal attempts
            attempts += 1
            if attempts == 1:
                raise PermissionError("busy")
            return real_replace(source, destination)
        with mock.patch("quotacore.paths.os.replace", side_effect=fail_once_then_replace):
            atomic_json(path, data)
        self.assertEqual(json.loads(path.read_text(encoding="utf-8")), data)
        with mock.patch("quotacore.paths.os.replace", side_effect=PermissionError("busy")):
            with self.assertRaises(PermissionError):
                atomic_json(path, data)
        self.assertEqual(list(path.parent.glob("retry.json.*.tmp")), [])

    def test_claude_429_preserves_previous_without_zero(self):
        prev = provider_record("claude", "Claude Code", state="OK", source="statusline",
                               windows=[{"id": "five", "label": "5 hour", "used_percent": 42.0}])
        with mock.patch.object(claude, "detect", return_value=True), \
             mock.patch.object(claude, "_oauth", return_value={"accessToken": "fixture-token"}), \
             mock.patch.object(claude, "_live", return_value=(None, "RATE_LIMITED", "rate limited")), \
             mock.patch.object(claude, "_read_observation", return_value=(None, None)), \
             mock.patch.object(claude, "_read_cache", return_value=(None, None)):
            result = claude.read(prev)
        self.assertEqual(result["state"], "RATE_LIMITED")
        self.assertEqual(result["windows"][0]["used_percent"], 42.0)

    def test_claude_401_requires_auth(self):
        with mock.patch.object(claude, "detect", return_value=True), \
             mock.patch.object(claude, "_oauth", return_value={"accessToken": "fixture-token"}), \
             mock.patch.object(claude, "_live", return_value=(None, "AUTH_REQUIRED", "rejected")), \
             mock.patch.object(claude, "_read_observation", return_value=(None, None)), \
             mock.patch.object(claude, "_read_cache", return_value=(None, None)):
            result = claude.read()
        self.assertEqual(result["state"], "AUTH_REQUIRED")

    def test_claude_cache_preserves_normalized_windows_and_capture_time(self):
        captured = "2026-11-06T10:00:00+00:00"
        cached = {"windows": [{"id": "five", "label": "5 hour", "used_percent": 42.0}],
                  "captured_at": captured, "plan": None}
        with mock.patch.object(claude, "detect", return_value=True), \
             mock.patch.object(claude, "_oauth", return_value={}), \
             mock.patch.object(claude, "_live", return_value=(None, "AUTH_REQUIRED", "offline")), \
             mock.patch.object(claude, "_read_observation", return_value=(None, None)), \
             mock.patch.object(claude, "_read_cache", return_value=(cached, "cache")):
            result = claude.read()
        self.assertEqual(result["windows"], cached["windows"])
        self.assertEqual(result["captured_at"], captured)

    def test_claude_http_429_records_retry_after_without_token_output(self):
        failure = urllib.error.HTTPError("https://service.invalid/usage", 429, "limited",
                                         {"Retry-After": "37"}, io.BytesIO())
        opener = mock.Mock()
        opener.open.side_effect = failure
        with tempfile.TemporaryDirectory() as home, mock.patch.dict(os.environ, {"QUOTACORE_HOME": home}), \
             mock.patch("urllib.request.build_opener", return_value=opener):
            result = claude._live({"accessToken": "fixture-secret"})
        self.assertEqual(result[1], "RATE_LIMITED")
        self.assertIn("retry after 37 seconds", result[2])
        self.assertNotIn("fixture-secret", result[2])

    def test_claude_reset_grants_off_preserves_request_and_omits_meter(self):
        captured_requests = []

        class FakeResponse(io.BytesIO):
            def __enter__(self):
                return self

            def __exit__(self, *args):
                self.close()

        def fake_open(req, timeout=15):
            captured_requests.append(req)
            return FakeResponse(json.dumps(CLAUDE_RESET_GRANTS_FIXTURE).encode("utf-8"))

        opener = mock.Mock()
        opener.open.side_effect = fake_open
        with mock.patch.object(claude, "detect", return_value=True), \
             mock.patch.object(claude, "_oauth", return_value={"accessToken": "fixture-token"}), \
             mock.patch("urllib.request.build_opener", return_value=opener):
            record = claude.read()
        self.assertEqual(len(captured_requests), 1)
        self.assertEqual(captured_requests[0].full_url, claude.USAGE_URL)
        self.assertEqual(captured_requests[0].get_header("User-agent"), "quotacore/0.1")
        self.assertNotIn("limit_meters", record)
        self.assertEqual({w["id"] for w in record["windows"]}, {"five_hour", "seven_day"})

    def test_claude_reset_grants_on_parses_fixture_and_keeps_stale_on_429(self):
        captured_at = "2026-12-06T10:00:00+00:00"
        captured_requests = []

        class FakeResponse(io.BytesIO):
            def __enter__(self):
                return self

            def __exit__(self, *args):
                self.close()

        def fake_open(req, timeout=15):
            captured_requests.append(req)
            return FakeResponse(json.dumps(CLAUDE_RESET_GRANTS_FIXTURE).encode("utf-8"))

        opener = mock.Mock()
        opener.open.side_effect = fake_open
        self.assertEqual(__main__.main(["reset-grants", "on"]), 0)
        with mock.patch.object(claude, "detect", return_value=True), \
             mock.patch.object(claude, "_oauth", return_value={"accessToken": "fixture-token"}), \
             mock.patch.object(claude, "_claude_cli_version", return_value="2.1.337"), \
             mock.patch.object(claude, "iso_now", return_value=captured_at), \
             mock.patch("urllib.request.build_opener", return_value=opener):
            record = claude.read()
        self.assertEqual(len(captured_requests), 1)
        self.assertEqual(captured_requests[0].full_url, claude.USAGE_GRANTS_URL)
        self.assertEqual(captured_requests[0].get_header("User-agent"), "claude-cli/2.1.337 (external, cli)")
        self.assertEqual(captured_requests[0].get_header("Anthropic-beta"), "oauth-2025-04-20")
        self.assertEqual({w["id"] for w in record["windows"]}, {"five_hour", "seven_day"})
        projected = project_limit_meters(record, now=captured_at)
        credit = next(row for row in projected if row["id"] == "meter/main/reset-credits")
        self.assertEqual(credit["remaining"], 1)
        self.assertEqual(credit["credit_expiries"], ["2027-03-09T07:59:00+00:00"])
        self.assertEqual(credit["expires_at"], "2027-03-09T07:59:00+00:00")
        self.assertEqual(len(credit["grants"]), 2)
        self.assertEqual(credit["grants"][1]["left"], 1)
        self.assertEqual(credit["grants"][1]["total"], 1)
        self.assertTrue(credit["grants"][1]["usable_now"])

        # On HTTP 429, keep the previous reset-grant meter marked stale.
        record["limit_meters"] = projected
        failure = urllib.error.HTTPError(claude.USAGE_GRANTS_URL, 429, "limited",
                                         {"Retry-After": "12"}, io.BytesIO())
        opener.open.side_effect = failure
        with mock.patch.object(claude, "detect", return_value=True), \
             mock.patch.object(claude, "_oauth", return_value={"accessToken": "fixture-token"}), \
             mock.patch.object(claude, "_claude_cli_version", return_value="2.1.337"), \
             mock.patch.object(claude, "_read_observation", return_value=(None, None)), \
             mock.patch.object(claude, "_read_cache", return_value=(None, None)), \
             mock.patch("urllib.request.build_opener", return_value=opener):
            limited = claude.read(record)
        self.assertEqual(limited["state"], "RATE_LIMITED")
        stale_credit = next(row for row in project_limit_meters(limited, now=captured_at)
                            if row["id"] == "meter/main/reset-credits")
        self.assertTrue(stale_credit["stale"])
        self.assertEqual(stale_credit["remaining"], 1)
        self.assertEqual(len(stale_credit["grants"]), 2)

    def test_claude_reset_grant_meter_skips_malformed_grants_and_blocks(self):
        captured_at = "2026-12-06T10:00:00+00:00"
        self.assertIsNone(claude.reset_grant_meter({"cedar_ember": "bad"}, captured_at))
        self.assertIsNone(claude.reset_grant_meter({"cedar_ember": {"eligible": False, "grants": []}}, captured_at))
        self.assertIsNone(claude.reset_grant_meter({"cedar_ember": {"eligible": True, "grants": "bad"}}, captured_at))
        payload = {"cedar_ember": {"eligible": True, "grants": [
            None,
            {"label": "", "resets_left": 1, "resets_total": 1, "ends_at": "2027-01-01T00:00:00+00:00"},
            {"label": "Negative", "resets_left": -1, "resets_total": 1, "ends_at": "2027-01-01T00:00:00+00:00"},
            {"label": "Bool left", "resets_left": True, "resets_total": 1, "ends_at": "2027-01-01T00:00:00+00:00"},
            {"label": "Bad date", "resets_left": 1, "resets_total": 1, "ends_at": "not-a-date"},
            {"label": "Bad paused", "resets_left": 1, "resets_total": 1, "ends_at": "2027-01-01T00:00:00+00:00", "paused": "no"},
            {"label": "Paused valid", "resets_left": 2, "resets_total": 2, "ends_at": "2027-02-01T00:00:00+00:00", "paused": True, "usable_now": False},
            {"label": "Expired valid", "resets_left": 3, "resets_total": 3, "ends_at": "2026-11-01T00:00:00+00:00", "paused": False, "usable_now": False},
            {"label": "x" * 150, "resets_left": 2, "resets_total": 4, "ends_at": "2027-01-15T00:00:00+00:00", "paused": False, "usable_now": True},
        ]}}
        meter = claude.reset_grant_meter(payload, captured_at)
        self.assertIsNotNone(meter)
        self.assertEqual(meter["remaining"], 2)
        self.assertEqual(meter["credit_expiries"], ["2027-01-15T00:00:00+00:00"])
        self.assertEqual(len(meter["grants"]), 3)
        self.assertEqual([grant["paused"] for grant in meter["grants"]], [True, False, False])
        self.assertEqual(len(meter["grants"][-1]["label"]), 120)

    def test_cli_reset_grants_on_off_and_provider_config(self):
        with mock.patch("sys.stdout", new_callable=io.StringIO) as out:
            self.assertEqual(__main__.main(["provider-config"]), 0)
        self.assertFalse(json.loads(out.getvalue())["providers"]["claude"]["reset_grants"])

        self.assertEqual(__main__.main(["reset-grants", "on"]), 0)
        self.assertTrue(load_config()["providers"]["claude"].get("reset_grants"))
        with mock.patch("sys.stdout", new_callable=io.StringIO) as out:
            self.assertEqual(__main__.main(["provider-config"]), 0)
        self.assertTrue(json.loads(out.getvalue())["providers"]["claude"]["reset_grants"])

        self.assertEqual(__main__.main(["reset-grants", "off"]), 0)
        self.assertIsNot(load_config()["providers"]["claude"].get("reset_grants"), True)
        with mock.patch("sys.stdout", new_callable=io.StringIO) as out:
            self.assertEqual(__main__.main(["provider-config"]), 0)
        self.assertFalse(json.loads(out.getvalue())["providers"]["claude"]["reset_grants"])

    def test_write_does_not_restore_claude_grants_after_opt_out(self):
        from datetime import timezone

        captured = datetime.now(timezone.utc).replace(microsecond=0)
        expiry = (captured + timedelta(days=5)).isoformat()
        credit_id = "meter/main/reset-credits"
        usage = {"five_hour": {"utilization": 23, "resets_at": expiry}}
        grants = {**usage, "cedar_ember": {"eligible": True, "grants": [{
            "label": "Synthetic grant", "resets_left": 2, "resets_total": 2,
            "ends_at": expiry, "usable_now": True,
        }]}}
        path = data_path("snapshot.json")

        def saved_claude():
            return next(row for row in json.loads(path.read_text(encoding="utf-8"))["providers"]
                        if row["id"] == "claude")

        def credits(record):
            return [row["remaining"] for row in record["limit_meters"] if row["id"] == credit_id]

        with mock.patch("sys.stdout", new_callable=io.StringIO), \
             mock.patch.object(claude, "detect", return_value=True), \
             mock.patch.object(claude, "_oauth", return_value={}), \
             mock.patch.object(claude, "iso_now", return_value=captured.isoformat()), \
             mock.patch.object(claude, "_read_observation", return_value=(None, None)), \
             mock.patch.object(claude, "_read_cache", return_value=(None, None)):
            self.assertEqual(__main__.main(["configure", "claude"]), 0)
            for enabled, fallback_age, live_ok in ((False, 2, False), (False, 0, False),
                                                   (False, 0, True), (True, 2, False)):
                with self.subTest(enabled=enabled, fallback_age=fallback_age, live_ok=live_ok):
                    path.unlink(missing_ok=True)
                    self.assertEqual(__main__.main(["reset-grants", "on"]), 0)
                    with mock.patch.object(claude, "_live", return_value=(grants, None, None)):
                        self.assertEqual(__main__.main(["write", "--notification-batch"]), 0)
                    self.assertEqual(credits(saved_claude()), [2])
                    if not enabled:
                        self.assertEqual(__main__.main(["reset-grants", "off"]), 0)
                    fallback_at = (captured - timedelta(minutes=fallback_age)).isoformat()
                    fallback = {"captured_at": fallback_at, "windows": [{
                        "id": "five_hour", "kind": "session", "used_percent": 17, "resets_at": expiry,
                    }]}
                    reply = (usage, None, None) if live_ok else (None, "RATE_LIMITED", "fixture")
                    with mock.patch.object(claude, "_live", return_value=reply) as live, \
                         mock.patch.object(claude, "_read_cache", return_value=(fallback, "cache")):
                        self.assertEqual(__main__.main(["write", "--notification-batch"]), 0)
                    self.assertEqual(live.call_args.kwargs, {"reset_grants": True} if enabled else {})
                    saved = saved_claude()
                    self.assertEqual(saved["state"], "OK" if live_ok else "RATE_LIMITED")
                    self.assertEqual(saved["captured_at"], captured.isoformat())
                    self.assertEqual(saved["windows"][0]["used_percent"], 23 if live_ok or fallback_age else 17)
                    self.assertEqual(credits(saved), [2] if enabled else [])

    def test_store_filters_only_claude_grants_from_an_inflight_snapshot(self):
        credit_id = "meter/main/reset-credits"
        other_id = "meter/main/extra"
        incoming = {"providers": [dict(provider_record(provider, provider), limit_meters=[
            {"id": credit_id, "remaining": 2}, {"id": other_id, "remaining": 4},
        ]) for provider in ("claude", "codex", "gemini")]}
        with mock.patch("sys.stdout", new_callable=io.StringIO):
            self.assertEqual(__main__.main(["reset-grants", "off"]), 0)
        __main__.store_snapshot(incoming)
        saved = json.loads(data_path("snapshot.json").read_text(encoding="utf-8"))
        self.assertEqual({row["id"]: [meter["id"] for meter in row["limit_meters"]]
                          for row in saved["providers"]}, {
            "claude": [other_id], "codex": [credit_id, other_id], "gemini": [credit_id, other_id],
        })
        self.assertEqual([meter["id"] for meter in incoming["providers"][0]["limit_meters"]],
                         [credit_id, other_id])

    def test_old_claude_observation_is_ignored(self):
        path = Path(self.temp.name) / "old.json"
        path.write_text(json.dumps({"epoch": 1, "five": 55, "seven": 60}), encoding="utf-8")
        with mock.patch.dict(os.environ, {"QUOTACORE_CLAUDE_OBSERVATION": str(path)}):
            self.assertIsNone(claude._read_observation()[0])

    def test_codex_dynamic_windows(self):
        windows, plan = codex.windows_from_response({"rateLimits": {
            "primary": {"usedPercent": 23, "windowDurationMins": 300, "resetsAt": 1900000000},
            "secondary": {"usedPercent": 67, "windowDurationMins": 10080},
            "model-extra": {"usedPercent": 9, "windowDurationMins": 60},
            "planType": "sample"}})
        self.assertEqual(len(windows), 3)
        self.assertEqual({w["id"] for w in windows}, {"primary", "secondary", "model-extra"})
        self.assertEqual(plan, "sample")

    def test_window_visibility_metadata(self):
        claude_windows = claude._usage_windows({
            "five_hour": {"utilization": 20}, "seven_day": {"utilization": 30},
            "opaque_key": {"utilization": 21, "resets_at": "2030-01-01T00:00:00Z"},
        })
        extra = claude_windows[-1]
        self.assertTrue(extra["hidden_by_default"])
        self.assertEqual(extra["label"], "Extra window")
        self.assertEqual(extra["raw_label"], "Opaque Key")
        codex_windows, _ = codex.windows_from_response({"rateLimits": {
            "primary": {"usedPercent": 5}, "credits": {"usedPercent": None, "resetsAt": None}}})
        self.assertEqual(len(codex_windows), 2)
        self.assertTrue(codex_windows[1]["hidden_by_default"])

    def test_gemini_hides_non_primary_groups(self):
        windows, _ = gemini.windows_from_usage({"command": {"data": {"groups": [
            {"name": "Main", "buckets": [{"id": "main", "window": "weekly", "remaining_fraction": .5}]},
            {"name": "Other", "buckets": [{"id": "other", "window": "weekly", "remaining_fraction": .5}]},
        ]}}})
        self.assertNotIn("hidden_by_default", windows[0])
        self.assertTrue(windows[1]["hidden_by_default"])

    def test_gemini_banked_resets_are_read_defensively(self):
        captured = datetime.now().astimezone().isoformat()
        future_a = (datetime.now().astimezone() + timedelta(days=3)).isoformat()
        future_b = (datetime.now().astimezone() + timedelta(days=1)).isoformat()
        base = {"command": {"data": {"groups": [{"name": "Main", "buckets": [
            {"id": "weekly", "window": "weekly", "remaining_fraction": .5},
        ]}]}}}
        variants = [
            ("banked_resets", [{"claimable": True, "expires_at": future_a},
                               {"claimable": True, "expiresAt": future_b},
                               {"claimable": False, "expiresAt": future_b},
                               {"claimable": True, "expiresAt": "bad"}, None]),
            ("bankedResets", [{"claimable": True, "expiration_time": future_a}]),
        ]
        for key, entries in variants:
            with self.subTest(key=key):
                payload = json.loads(json.dumps(base))
                payload["command"]["data"][key] = entries
                record = gemini._snapshot_record({"checked_at": captured, **payload}, 0)
                meter = next(row for row in record["limit_meters"]
                             if row["id"] == "meter/main/reset-credits")
                self.assertEqual(meter["remaining"], len([entry for entry in entries if isinstance(entry, dict)
                                                           and entry.get("claimable") is True
                                                           and entry.get("expiresAt", entry.get("expires_at", entry.get("expiration_time"))) != "bad"]))
                self.assertEqual(meter["credit_expiries"], sorted(meter["credit_expiries"]))
        nested = json.loads(json.dumps(base))
        nested["command"]["data"]["groups"][0]["bankedResets"] = [
            {"claimable": True, "expiresAt": future_a}, {"claimable": True, "expiresAt": "bad"},
        ]
        nested_record = gemini._snapshot_record({"checked_at": captured, **nested}, 0)
        self.assertEqual(nested_record["limit_meters"][0]["remaining"], 1)
        absent = gemini._snapshot_record({"checked_at": captured, **base}, 0)
        self.assertNotIn("limit_meters", absent)

    def test_write_is_silent_unless_print_requested(self):
        with mock.patch.object(__main__, "write_snapshot", return_value={"schema": 1}), \
             mock.patch("sys.stdout", new_callable=io.StringIO) as output:
            self.assertEqual(__main__.main(["write"]), 0)
            self.assertEqual(output.getvalue(), "")
        with mock.patch.object(__main__, "write_snapshot", return_value={"schema": 1}), \
             mock.patch("sys.stdout", new_callable=io.StringIO) as output:
            self.assertEqual(__main__.main(["write", "--print"]), 0)
            self.assertIn('"schema": 1', output.getvalue())

    def test_codex_app_server_exchange_uses_json_rpc_and_closes(self):
        response = [{"id": 2, "result": {"rateLimits": {"primary": {"usedPercent": 4}}}},
                    {"id": 3, "result": {"dailyUsageBuckets": []}}]

        class FakeInput(io.BytesIO):
            close_called = False

            def close(self):
                self.close_called = True

        output = self.codex_stdout(response)

        class FakeProcess:
            def __init__(self):
                self.stdin = FakeInput()
                self.stdout = output
                self.killed = False

            def kill(self):
                self.killed = True

            def wait(self, timeout=None):
                return 0

        process = FakeProcess()
        with mock.patch.object(codex, "_executable", return_value="codex"), \
             mock.patch.object(codex.subprocess, "Popen", return_value=process):
            result, history = codex._exchange()
        self.assertIn("rateLimits", result)
        self.assertEqual(history, {"dailyUsageBuckets": []})
        self.assertTrue(process.killed)
        self.assertTrue(process.stdin.close_called)
        self.assertTrue(process.stdout.closed)
        self.assertIn(b"account/rateLimits/read", process.stdin.getvalue())
        self.assertIn(b"account/usage/read", process.stdin.getvalue())

    def test_codex_history_normalizes_summary_and_skips_null_or_invalid_buckets(self):
        history = codex.history_from_usage({
            "summary": {"lifetimeTokens": 12, "peakDailyTokens": None,
                        "currentStreakDays": 2, "longestStreakDays": 4},
            "dailyUsageBuckets": [
                {"startDate": "2026-11-08", "tokens": 0},
                {"startDate": "2026-11-09", "tokens": None},
                {"startDate": "2026-02-30", "tokens": 10},
                {"startDate": "2026-11-07", "tokens": -1},
            ], "threadUsage": [{"private": "ignored"}],
        })
        self.assertEqual(history, {
            "scope": "account", "source": "app-server", "unit": "tokens",
            "summary": {"lifetime_tokens": 12, "peak_daily_tokens": None,
                        "current_streak_days": 2, "longest_streak_days": 4},
            "daily": [{"date": "2026-11-08", "tokens": 0}],
        })

    def test_codex_history_keeps_latest_180_daily_buckets_in_order(self):
        start = date(2026, 1, 1)
        days = [(start + timedelta(days=i)).isoformat() for i in range(200)]
        buckets = [{"startDate": day, "tokens": i} for i, day in enumerate(days)]
        history = codex.history_from_usage({"dailyUsageBuckets": buckets[::-1]})
        self.assertEqual(len(history["daily"]), 180)
        self.assertEqual(history["daily"][0]["date"], days[20])
        self.assertEqual(history["daily"][-1]["date"], days[-1])

    def test_codex_history_error_or_missing_does_not_break_quota(self):
        quota = {"rateLimits": {"primary": {"usedPercent": 4}}}
        for usage in (None, {"error": {"code": -1}}):
            with mock.patch.object(codex, "detect", return_value=True), \
                 mock.patch.object(codex, "_exchange", return_value=(quota, usage)), \
                 mock.patch.object(codex, "load_config", return_value={"providers": {"codex": {}}}):
                record = codex.read()
            self.assertEqual(record["state"], "OK")
            self.assertNotIn("history", record)

    def test_codex_reset_credits_preserve_zero_validate_details_and_clear_on_success(self):
        captured = "2030-01-01T00:00:00+00:00"
        config = {"providers": {"codex": {}}}
        quota = {"rateLimits": {"primary": {"usedPercent": 4, "resetsAt": 1893455999}}}
        credit = {"availableCount": 5, "credits": [
            {"status": "available", "expiresAt": 1893456002, "id": "private-fixture"},
            {"status": "available", "expiresAt": 1893456001},
            {"status": "available", "expiresAt": 1893456002},
            {"status": "redeemed", "expiresAt": 1893456000},
            {"status": "available", "expiresAt": 1893455999},
            {"status": "available", "expiresAt": None},
            {"status": "available", "expiresAt": "1893456001"},
            {"status": "available", "expiresAt": 10**30},
            None,
        ]}
        with mock.patch.object(codex, "detect", return_value=True), \
             mock.patch.object(codex, "load_config", return_value=config), \
             mock.patch.object(codex, "iso_now", return_value=captured), \
             mock.patch.object(codex, "_exchange") as exchange:
            exchange.return_value = ({**quota, "rateLimitResetCredits": credit}, None)
            result = codex.read()
            result["limit_meters"] = project_limit_meters(result, now=captured)
            row = result["limit_meters"][-1]
            self.assertEqual(row["remaining"], 5)
            self.assertEqual(row["expires_at"], "2030-01-01T00:00:01+00:00")
            self.assertEqual(row["credit_expiries"], [
                "2030-01-01T00:00:01+00:00", "2030-01-01T00:00:02+00:00", "2030-01-01T00:00:02+00:00",
            ])
            self.assertNotIn("private-fixture", json.dumps(result))

            exchange.side_effect = OSError()
            stale = estimate_expired_windows(codex.read(result), datetime.fromisoformat(captured))
            _, row = project_limit_meters(stale, now="2030-01-01T00:00:01+00:00")
            self.assertEqual(row["expires_at"], "2030-01-01T00:00:02+00:00")
            self.assertEqual(row["credit_expiries"], [row["expires_at"], row["expires_at"]])
            window, row = project_limit_meters(stale, now="2030-01-01T00:00:02+00:00")
            self.assertTrue(window["estimated"])
            self.assertEqual(window["used"], 0)
            self.assertTrue(row["stale"])
            self.assertEqual(row["captured_at"], captured)
            self.assertNotIn("expires_at", row)
            self.assertNotIn("credit_expiries", row)

            exchange.side_effect = None
            exchange.return_value = (quota, None)
            self.assertEqual(codex.read(stale)["limit_meters"], [])
            for key in ("resetCredits", "reset_credits"):
                with self.subTest(undocumented_count=key):
                    exchange.return_value = ({**quota, key: 3}, None)
                    self.assertEqual(codex.read()["limit_meters"], [])
            for invalid in (None, -1, False, 2.0, "2", 2**53, 10**400):
                exchange.return_value = ({**quota, "rateLimitResetCredits": {"availableCount": invalid}}, None)
                self.assertEqual(codex.read()["limit_meters"], [])
            for count, details in [(0, credit["credits"]), (3, None), (3, [])]:
                exchange.return_value = ({"rateLimitResetCredits": {"availableCount": count, "credits": details}}, None)
                record = codex.read()
                self.assertEqual(record["state"], "SCHEMA_CHANGED")
                [row] = project_limit_meters(record, now=captured)
                self.assertEqual(row["remaining"], count)
                self.assertNotIn("expires_at", row)
            exchange.side_effect = OSError()
            failed = codex.read(record)
            self.assertEqual(failed["state"], "SOURCE_UNAVAILABLE")
            [row] = project_limit_meters(failed, now=captured)
            self.assertTrue(row["stale"])
            self.assertEqual(row["remaining"], count)

    def test_codex_writes_reset_credit_count_and_reported_dates_into_snapshot(self):
        captured = "2030-01-01T00:00:00+00:00"
        quota = {
            "rateLimits": {"primary": {"usedPercent": 4}},
            "rateLimitResetCredits": {"availableCount": 3, "credits": None},
        }
        config = {"initialized": True, "providers": {key: {"enabled": key == "codex"} for key in PROVIDERS}}
        with mock.patch.object(__main__, "load_config", return_value=config), \
             mock.patch.object(codex, "detect", return_value=True), \
             mock.patch.object(codex, "load_config", return_value=config), \
             mock.patch.object(codex, "iso_now", return_value=captured), \
             mock.patch("quotacore.limit_meters.iso_now", return_value=captured), \
             mock.patch.object(codex, "_exchange", return_value=(quota, None)):
            for with_details in (False, True):
                if with_details:
                    quota["rateLimitResetCredits"]["credits"] = [
                        {"status": "available", "expiresAt": 1893456002},
                        {"status": "available", "expiresAt": 1893456001},
                    ]
                __main__.write_snapshot()
                snapshot_json = json.loads(data_path("snapshot.json").read_text(encoding="utf-8"))
                record = next(row for row in snapshot_json["providers"] if row["id"] == "codex")
                self.assertEqual(record["state"], "OK")
                credit = record["limit_meters"][-1]
                self.assertEqual(credit["id"], "meter/main/reset-credits")
                self.assertEqual(credit["remaining"], 3)
                if with_details:
                    self.assertEqual(credit["credit_expiries"], [
                        "2030-01-01T00:00:01+00:00", "2030-01-01T00:00:02+00:00",
                    ])
                else:
                    self.assertNotIn("credit_expiries", credit)
                    self.assertNotIn("expires_at", credit)

    def test_collect_rebuilds_projection_after_stale_window_estimate(self):
        window = {"id": "primary", "kind": "session", "label": "5 hour",
                  "used_percent": 91, "resets_at": "2000-01-01T00:00:00+00:00"}
        record = provider_record("codex", "OpenAI Codex", state="STALE", stale=True, windows=[window])
        record["limit_meters"] = project_limit_meters(record)
        config = {"initialized": True, "providers": {key: {"enabled": key == "codex"} for key in PROVIDERS}}
        with mock.patch.object(__main__, "load_config", return_value=config), \
             mock.patch.object(codex, "read", return_value=record):
            result = __main__.collect()
        quota = next(row for row in result["providers"] if row["id"] == "codex")
        self.assertEqual(quota["windows"][0]["used_percent"], 0)
        [meter] = quota["limit_meters"]
        self.assertEqual(meter["used"], 0)
        self.assertTrue(meter["estimated"])
        self.assertEqual(record["limit_meters"][0]["used"], 91)

    def test_codex_missing_rate_limit_response_still_fails(self):
        output = self.codex_stdout([{"id": 3, "result": {}}])

        class FakeProcess:
            stdin = io.BytesIO()
            stdout = output
            def kill(self): pass
            def wait(self, timeout=None): return 0
        with mock.patch.object(codex, "_executable", return_value="codex"), \
             mock.patch.object(codex.subprocess, "Popen", return_value=FakeProcess()), \
             self.assertRaisesRegex(RuntimeError, "Codex rate limits unavailable"):
            codex._exchange(timeout=1)

    def test_gemini_weekly_only_bucket(self):
        windows, _ = gemini.windows_from_usage({"command": {"data": {"groups": [{"buckets": [
            {"id": "fixture-weekly", "window": "weekly", "remaining_fraction": 0.25,
             "reset_time": "2030-01-01T00:00:00Z"}]}]}}})
        self.assertEqual(len(windows), 1)
        self.assertEqual(windows[0]["used_percent"], 75.0)
        self.assertEqual(windows[0]["kind"], "weekly")

    def test_gemini_grouped_labels_and_session_kind(self):
        windows, _ = gemini.windows_from_usage({"command": {"data": {"groups": [{"name": "Gemini 4 Argon", "buckets": [{"id": "g-weekly", "window": "weekly", "remaining_fraction": .4}, {"id": "g-session", "window": "5h", "remaining_fraction": .8}]}]}}})
        self.assertEqual(windows[0]["label"], "Gemini 4 Argon · weekly")
        self.assertEqual(windows[1]["label"], "Gemini 4 Argon · 5h")
        self.assertEqual(windows[1]["kind"], "session")

    def test_codex_cmd_string_invocation(self):
        with mock.patch.object(codex.os, "name", "nt"), mock.patch.dict(os.environ, {"COMSPEC": "cmd.exe"}):
            command = codex._command("C:\\tools\\codex.cmd")
        self.assertIsInstance(command, str)
        self.assertEqual(command, '"cmd.exe" /d /s /c ""C:\\tools\\codex.cmd" app-server"')

    def test_gemini_refresh_source_marker_and_5h(self):
        payload = {"command": {"data": {"groups": [{"name": "Gemini", "buckets": [{"id": "session", "window": "5h", "remaining_fraction": .3}]}]}}}
        completed = mock.Mock(returncode=0, stdout=json.dumps(payload), stderr="")
        with mock.patch.object(gemini, "_agy", return_value="agy"), mock.patch.object(gemini.subprocess, "run", return_value=completed):
            self.assertEqual(gemini.refresh_gemini(), 0)
        result = gemini.read_snapshot()
        self.assertEqual(result["source"], "agy-usage")
        self.assertEqual(result["windows"][0]["kind"], "session")

    def test_api_key_secret_is_not_in_snapshot_or_errors(self):
        secret = "fictional-secret-value"
        with mock.patch.dict(os.environ, {"OPENROUTER_API_KEY": secret}), mock.patch.object(openrouter, "get_json", return_value=(None, "AUTH_REQUIRED", "Provider rejected credentials", None)):
            record = openrouter.read()
        records = [record] + [provider_record(key, module.META["label"]) for key, module in PROVIDERS.items() if key != "openrouter"]
        atomic_json(data_path("snapshot.json"), {"schema": 1, "generated_at": "2030-01-01T00:00:00+00:00", "providers": records})
        content = json.dumps(record) + json.dumps(__main__.doctor())
        self.assertNotIn(secret, content)
        self.assertNotIn(secret, record["error"] or "")

    def test_api_provider_success_schema_and_http_states(self):
        with mock.patch.dict(os.environ, {"OPENROUTER_API_KEY": "fixture"}), mock.patch.object(openrouter, "get_json", return_value=({"data": {"usage": 2.5, "limit": 9, "limit_remaining": 6.5}}, None, None, None)):
            value = openrouter.read()
        self.assertEqual(value["category"], "api-balance")
        self.assertEqual(value["meters"][0]["remaining"], 6.5)
        with mock.patch.dict(os.environ, {"OPENROUTER_API_KEY": "fixture"}), mock.patch.object(openrouter, "get_json", return_value=(None, "AUTH_REQUIRED", "Provider rejected credentials", None)):
            self.assertEqual(openrouter.read()["state"], "AUTH_REQUIRED")
        with mock.patch.dict(os.environ, {"OPENROUTER_API_KEY": "fixture"}), mock.patch.object(openrouter, "get_json", return_value=({"unexpected": True}, None, None, None)):
            changed = openrouter.read()
        self.assertEqual(changed["state"], "SCHEMA_CHANGED")
        self.assertEqual(changed["meters"], [])
        previous = dict(value)
        with mock.patch.dict(os.environ, {"OPENROUTER_API_KEY": "fixture"}), mock.patch.object(openrouter, "get_json", return_value=(None, "RATE_LIMITED", "Provider rate limited the request", "23")):
            limited = openrouter.read(previous)
        self.assertEqual(limited["state"], "RATE_LIMITED")
        self.assertTrue(limited["stale"])
        self.assertEqual(limited["meters"], previous["meters"])
        self.assertIn("23", limited["error"])

    def test_deepseek_balance_and_missing_key(self):
        with mock.patch.dict(os.environ, {"DEEPSEEK_API_KEY": ""}, clear=False):
            self.assertFalse(deepseek.detect())
            self.assertEqual(deepseek.read()["state"], "AUTH_REQUIRED")
        payload = {"is_available": True, "balance_infos": [{"currency": "USD", "total_balance": "7.25", "granted_balance": "2", "topped_up_balance": "5.25"}]}
        with mock.patch.dict(os.environ, {"DEEPSEEK_API_KEY": "fixture"}), mock.patch.object(deepseek, "get_json", return_value=(payload, None, None, None)):
            self.assertEqual(deepseek.read()["meters"][0]["remaining"], 7.25)
        with mock.patch.dict(os.environ, {"DEEPSEEK_API_KEY": "fixture"}), mock.patch.object(deepseek, "get_json", return_value=(None, "AUTH_REQUIRED", "Provider rejected credentials", None)):
            self.assertEqual(deepseek.read()["state"], "AUTH_REQUIRED")
        with mock.patch.dict(os.environ, {"DEEPSEEK_API_KEY": "fixture"}), mock.patch.object(deepseek, "get_json", return_value=({"balance_infos": "changed"}, None, None, None)):
            self.assertEqual(deepseek.read()["state"], "SCHEMA_CHANGED")

    def test_copilot_success_and_401(self):
        command = mock.Mock(returncode=0, stdout="fixture-token\n")
        payload = {"copilotPlan": "fictional", "quotaSnapshots": {"premiumInteractions": {"percent_remaining": 80, "quota_reset_date": None}}}
        with mock.patch.object(copilot, "_gh", return_value="gh"), mock.patch.object(copilot.subprocess, "run", return_value=command) as lookup, mock.patch.object(copilot, "get_json", return_value=(payload, None, None, None)):
            record = copilot.read()
        self.assertEqual(lookup.call_args.args[0], ["gh", "auth", "token", "--hostname", "github.com"])
        self.assertEqual(record["state"], "OK")
        self.assertEqual(record["windows"][0]["used_percent"], 20)
        with mock.patch.object(copilot, "_gh", return_value="gh"), mock.patch.object(copilot.subprocess, "run", return_value=command), mock.patch.object(copilot, "get_json", return_value=(None, "AUTH_REQUIRED", "Provider rejected credentials", None)):
            self.assertEqual(copilot.read()["state"], "AUTH_REQUIRED")

    def test_copilot_skips_request_without_github_com_login(self):
        command = mock.Mock(returncode=1, stdout="")
        with mock.patch.object(copilot, "_gh", return_value="gh"), \
             mock.patch.object(copilot.subprocess, "run", return_value=command), \
             mock.patch.object(copilot, "get_json") as request:
            self.assertEqual(copilot.read()["state"], "AUTH_REQUIRED")
        request.assert_not_called()

    def test_jetbrains_parse_xml_fixture_and_schema_change(self):
        path = Path(self.temp.name) / "quota.xml"
        path.write_text('<application><component><option name="quotaInfo" value="{&quot;type&quot;:&quot;Available&quot;,&quot;tariffQuota&quot;:{&quot;current&quot;:12000,&quot;maximum&quot;:50000}}" /></component></application>', encoding="utf-8")
        self.assertEqual(jetbrains.parse_file(path)[0]["used"], .12)
        path.write_text('<application><component><option name="quotaInfo" value="{&quot;changed&quot;:true}" /></component></application>', encoding="utf-8")
        self.assertIsNone(jetbrains.parse_file(path))

    def test_registry_provider_metadata_and_missing_installation(self):
        self.assertEqual(set(PROVIDERS), {"claude", "codex", "gemini", "copilot", "openrouter", "deepseek", "jetbrains", "zai", "moonshot", "siliconflow", "openai_admin", "anthropic_admin"})
        with mock.patch.object(copilot, "_gh", return_value=None): self.assertEqual(copilot.read()["state"], "NOT_INSTALLED")
        for module in PROVIDERS.values():
            self.assertTrue({"id", "label", "category", "auth", "experimental", "docs_url"} <= set(module.META))

    def test_broken_hook_input_is_silent(self):
        with mock.patch("sys.stdin", io.StringIO("not-json")), mock.patch("sys.stdout", new_callable=io.StringIO) as output:
            self.assertEqual(run_hook("claude"), 0)
        self.assertEqual(output.getvalue(), "")

    def test_hook_chain_passes_stdout(self):
        payload = {"rate_limits": {"five_hour": {"used_percentage": 33, "resets_at": 1900000000}}}
        chain = [sys.executable, "-c", "import os;os.write(1,b'chain output\\x0a')"]
        with mock.patch("sys.stdin", io.StringIO(json.dumps(payload))), mock.patch("sys.stdout", new_callable=io.StringIO) as output:
            self.assertEqual(run_hook("claude", chain), 0)
        self.assertEqual(output.getvalue(), "chain output\n")

    def test_not_installed_states(self):
        with mock.patch.object(claude, "detect", return_value=False), \
             mock.patch.object(codex, "detect", return_value=False), \
             mock.patch.object(gemini, "detect", return_value=False):
            self.assertEqual(claude.read()["state"], "NOT_INSTALLED")
            self.assertEqual(codex.read()["state"], "NOT_INSTALLED")
            self.assertEqual(gemini.read()["state"], "NOT_INSTALLED")

    def test_config_defaults_require_consent(self):
        self.assertEqual(home_dir(), Path(self.temp.name))
        self.assertEqual(config_dir(), Path(self.temp.name))
        config = load_config({"claude": True, "codex": False, "gemini": True})
        self.assertFalse(config["providers"]["claude"]["enabled"])
        self.assertFalse(config["providers"]["codex"]["enabled"])

    def test_gemini_hook_snapshot_roundtrip(self):
        payload = {"command": {"data": {"groups": [{"buckets": [
            {"id": "test-bucket", "window": "5h", "remaining_fraction": 0.5}]}]}}}
        with mock.patch("sys.stdin", io.StringIO(json.dumps(payload))):
            self.assertEqual(run_hook("agy"), 0)
        result = gemini.read_snapshot()
        self.assertIsNotNone(result)
        self.assertEqual(result["windows"][0]["used_percent"], 50.0)


if __name__ == "__main__":
    unittest.main()
