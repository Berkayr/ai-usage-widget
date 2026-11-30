"""Collect fictional accounts together so one failed source cannot hide the next."""
import io
import json
import os
import queue
import subprocess
import tempfile
import time
import unittest
from datetime import datetime, timedelta, timezone
from http.client import BadStatusLine
from pathlib import Path
from unittest.mock import Mock, patch
from urllib.error import HTTPError

from quotacore.__main__ import collect, write_snapshot
from quotacore.providers import METADATA, claude, codex, common, copilot, gemini, jetbrains
from quotacore.schema import iso_now


API_KEYS = tuple(key for key, meta in METADATA.items() if meta["auth"] == "api-key")
QUOTA_XML = """<application><option name="quotaInfo"
    value='{"current":100000,"maximum":400000}'/></application>"""


class ProviderFailures(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        env = patch.dict(os.environ, {"HOME": temp.name, "USERPROFILE": temp.name,
                                      "QUOTACORE_HOME": temp.name}, clear=True)
        env.start()
        self.addCleanup(env.stop)
        self.xml = self.root / "quota.xml"
        self.xml.write_text(QUOTA_XML, encoding="utf-8-sig")
        self.auth = self.root / ".claude" / ".credentials.json"
        self.auth.parent.mkdir()
        self.secrets = self.root / "secrets.json"
        self.cache = self.root / "gemini-kota.json"
        self.cache.write_text(json.dumps({"checked_at": iso_now(), "windows": [{"used_percent": 25}]}))
        self.mock(jetbrains, "quota_files", return_value=[self.xml])
        self.mock(copilot, "_gh", return_value="fixture")
        self.mock(gemini, "_agy", return_value="fixture")
        self.mock(codex, "_executable", return_value="fixture")
        self.run_cli = self.mock(subprocess, "run", side_effect=AssertionError("unexpected CLI call"))
        opener = patch("urllib.request.build_opener")
        self.http = opener.start().return_value.open
        self.addCleanup(opener.stop)
        self.http.side_effect = AssertionError("unexpected HTTP request")
        self.addCleanup(setattr, claude, "RETRY_AFTER", claude.RETRY_AFTER)

    def mock(self, module, name, **kwargs):
        p = patch.object(module, name, **kwargs)
        self.addCleanup(p.stop)
        return p.start()

    def check_collection(self, provider, state, detail=None):
        sibling = "gemini" if provider == "jetbrains" else "jetbrains"
        settings = {key: {"enabled": True, "order": index}
                    for index, key in enumerate((provider, sibling))}
        (self.root / "config.json").write_text(json.dumps({"providers": settings}))
        records = {r["id"]: r for r in collect()["providers"]}
        self.assertEqual(records[sibling]["state"], "OK")
        if sibling == "jetbrains":
            self.assertEqual(records[sibling]["meters"][0]["remaining"], 3)
        else:
            self.assertEqual(records[sibling]["windows"][0]["used_percent"], 25)
        self.assertEqual(records[provider]["state"], state)
        if detail:
            self.assertIn(detail, records[provider]["error"])
        elif state != "OK":
            self.assertTrue(records[provider]["error"])
        return records[provider]

    def test_invalid_local_history_timestamp_recomputes_without_losing_provider(self):
        settings = {name: {"enabled": True, "local_history": True} for name in ("claude", "gemini")}
        (self.root / "config.json").write_text(json.dumps({"providers": settings}))
        now = datetime(2026, 11, 3, 12).astimezone()
        self.cache.write_text(json.dumps({"checked_at": now.isoformat(), "windows": [{"used_percent": 25}]}))
        old_stamp = (now - timedelta(minutes=5)).isoformat()
        future_stamp = (now + timedelta(minutes=5)).isoformat()
        current = {"computed_at": now.isoformat(), "daily": []}
        self.mock(claude, "detect", return_value=False)
        for provider, name, state in ((claude, "claude", "NOT_INSTALLED"), (gemini, "gemini", "OK")):
            with patch.object(provider, "datetime", wraps=datetime, create=True) as provider_clock, \
                    patch("quotacore.providers.common.datetime", wraps=datetime) as shared_clock, \
                    patch(f"quotacore.local_history.{name}_history", return_value=current) as parser:
                provider_clock.now.side_effect = shared_clock.now.side_effect = lambda tz=None: now.astimezone(tz)
                cached = {"computed_at": old_stamp, "daily": []}
                self.assertIs(provider.read({"history": cached})["history"], cached)
                parser.assert_not_called()
                for stamp in (None, 42, future_stamp):
                    with self.subTest(provider=name, stamp=stamp):
                        previous = {"computed_at": stamp, "daily": []}
                        result = provider.read({"history": previous})
                        self.assertEqual(result["state"], state)
                        self.assertIs(result["history"], current)
                        parser.assert_called_once_with()
                        parser.reset_mock()

    def test_unwritable_recent_history_recomputes_without_blocking_snapshot(self):
        names = ("claude", "gemini", "jetbrains")
        settings = {name: {"enabled": True, "local_history": True} for name in names}
        (self.root / "config.json").write_text(json.dumps({"providers": settings}), encoding="utf-8")
        self.mock(claude, "detect", return_value=True)
        self.mock(claude, "_live", return_value=({"five_hour": {"utilization": 42}}, None, None))
        path = self.root / "snapshot.json"
        for bad_value in ("\ud800", float("inf"), float("nan"), 10**400):
            with self.subTest(bad_value=bad_value):
                stamp = iso_now()
                refreshed = {"computed_at": stamp, "daily": [{"tokens": 160}]}
                broken = {"computed_at": stamp, "daily": [{"tokens": bad_value}]}
                path.write_text(json.dumps({"providers": [
                    {"id": name, "history": broken} for name in names[:2]
                ]}), encoding="utf-8")
                with (patch("quotacore.local_history.claude_history", return_value=refreshed) as claude_history,
                      patch("quotacore.local_history.gemini_history", return_value=refreshed) as gemini_history):
                    write_snapshot()
                claude_history.assert_called_once_with()
                gemini_history.assert_called_once_with()
                saved = {row["id"]: row for row in json.loads(path.read_text(encoding="utf-8"))["providers"]}
                self.assertEqual(saved["claude"]["history"], refreshed)
                self.assertEqual(saved["gemini"]["history"], refreshed)
                self.assertEqual(saved["claude"]["windows"][0]["used_percent"], 42)
                self.assertEqual(saved["gemini"]["windows"][0]["used_percent"], 25)
                self.assertEqual(saved["jetbrains"]["meters"][0]["remaining"], 3)

    def test_invalid_codex_plan_does_not_pollute_the_shared_snapshot(self):
        settings = {name: {"enabled": True} for name in ("codex", "jetbrains")}
        (self.root / "config.json").write_text(json.dumps({"providers": settings}), encoding="utf-8")
        exchange = self.mock(codex, "_exchange")
        path = self.root / "snapshot.json"
        for field, plan in (("planType", "sample"), ("plan_type", "sample"),
                            ("planType", {"unexpected": float("inf")}), ("plan_type", True)):
            with self.subTest(field=field, plan=plan):
                exchange.return_value = ({"rateLimits": {
                    field: plan, "primary": {"usedPercent": 5},
                }}, None)
                write_snapshot()
                raw = path.read_text(encoding="utf-8")
                self.assertNotIn("Infinity", raw)
                saved = {row["id"]: row for row in json.loads(raw)["providers"]}
                self.assertEqual(saved["codex"]["plan"], plan if isinstance(plan, str) else None)
                self.assertEqual([(w["id"], w["used_percent"]) for w in saved["codex"]["windows"]],
                                 [("primary", 5)])
                self.assertEqual(saved["jetbrains"]["meters"][0]["remaining"], 3)

    def test_corrupt_codex_account_history_fields_preserve_saved_totals(self):
        settings = {name: {"enabled": True} for name in ("codex", "jetbrains")}
        (self.root / "config.json").write_text(json.dumps({"providers": settings}), encoding="utf-8")
        self.mock(codex, "_exchange", side_effect=OSError)
        path = self.root / "snapshot.json"
        day = datetime.now().astimezone().date().isoformat()
        row = {"date": day, "tokens": 9}
        for corrupt_history in (
            {"source": "\ud800", "unit": float("inf")},
            {"daily": [dict(row, unexpected="\ud800"), dict(row, tokens=20, source="local")]},
            {"summary": {"\ud800": 2, "peak_daily_tokens": 9}},
        ):
            with self.subTest(corrupt_history=corrupt_history):
                previous = {"id": "codex", "windows": [{"id": "primary", "used_percent": 5}],
                            "history": {"scope": "account", "source": "app-server", "unit": "tokens",
                                        "daily": [row], "summary": {"peak_daily_tokens": 9}, **corrupt_history}}
                path.write_text(json.dumps({"providers": [previous]}), encoding="utf-8")
                write_snapshot()
                saved = {record["id"]: record for record in json.loads(path.read_text(encoding="utf-8"))["providers"]}
                history = saved["codex"]["history"]
                self.assertEqual(history["scope"], "account")
                self.assertEqual(history["daily"], [row])
                self.assertEqual(history["summary"], {"peak_daily_tokens": 9})
                self.assertEqual(saved["codex"]["windows"][0]["used_percent"], 5)
                self.assertEqual(saved["jetbrains"]["meters"][0]["remaining"], 3)

    def test_codex_missing_usage_reply_preserves_account_history_during_quota_refresh(self):
        settings = {name: {"enabled": True} for name in ("codex", "jetbrains")}
        (self.root / "config.json").write_text(json.dumps({"providers": settings}), encoding="utf-8")
        day = datetime.now().astimezone().date().isoformat()
        exchange = self.mock(codex, "_exchange")
        path = self.root / "snapshot.json"

        for quota, tokens, expected in ((5, 9, 9), (10, None, 9), (15, 12, 12)):
            with self.subTest(quota=quota, tokens=tokens):
                usage = None if tokens is None else {
                    "dailyUsageBuckets": [{"startDate": day, "tokens": tokens}],
                    "summary": {"peakDailyTokens": tokens},
                }
                exchange.return_value = ({"rateLimits": {"primary": {"usedPercent": quota}}}, usage)
                write_snapshot()
                saved = {row["id"]: row for row in json.loads(path.read_text(encoding="utf-8"))["providers"]}
                self.assertEqual(saved["codex"]["state"], "OK")
                self.assertEqual(saved["codex"]["windows"][0]["used_percent"], quota)
                history = saved["codex"].get("history", {})
                self.assertEqual(history.get("daily"), [{"date": day, "tokens": expected}])
                self.assertEqual(history["summary"]["peak_daily_tokens"], expected)
                self.assertEqual(saved["jetbrains"]["meters"][0]["remaining"], 3)

    def test_key_file_missing_malformed_or_empty(self):
        for contents in (None, "{", ""):
            if contents is not None:
                self.secrets.write_text(contents)
            for provider in API_KEYS:
                with self.subTest(provider=provider, contents=contents):
                    self.check_collection(provider, "AUTH_REQUIRED")
        self.http.assert_not_called()

    def test_key_file_json_depth_failure_preserves_other_provider(self):
        self.secrets.write_text('{"deepseek":"fixture"}', encoding="utf-8")
        with patch.object(common, "json", wraps=json) as decoder:
            decoder.loads.side_effect = RecursionError("JSON nesting limit")
            self.check_collection("deepseek", "AUTH_REQUIRED")
            decoder.loads.assert_called_once()
        self.http.assert_not_called()

    def test_malformed_credentials_never_reach_the_http_client(self):
        self.run_cli.side_effect = None
        for token in ("fixture\ninvalid", "fixture invalid", "fixture\x00invalid",
                      "fixture\x7finvalid", "fixture\u00e9", "fixture\ud800"):
            self.secrets.write_text(json.dumps(dict.fromkeys(API_KEYS, token)))
            self.auth.write_text(json.dumps({"claudeAiOauth": {"accessToken": token}}))
            self.run_cli.return_value = Mock(returncode=0, stdout=token + "\n")
            for provider in (*API_KEYS, "claude", "copilot"):
                with self.subTest(provider=provider, character=repr(token)):
                    self.check_collection(provider, "AUTH_REQUIRED")
        self.http.assert_not_called()

    def test_blank_environment_key_falls_back_to_saved_key(self):
        self.secrets.write_text('{"deepseek":"fixture-saved"}', encoding="utf-8-sig")
        self.http.side_effect = lambda *args, **kwargs: io.BytesIO(
            b'{"balance_infos":[{"currency":"USD","total_balance":"5"}]}'
        )
        for env_value, expected in ((" \t ", "fixture-saved"), (" fixture-env ", "fixture-env")):
            with self.subTest(env_value=env_value):
                with patch.dict(os.environ, {"DEEPSEEK_API_KEY": env_value}):
                    self.check_collection("deepseek", "OK")
                request = self.http.call_args.args[0]
                self.assertEqual(request.get_header("Authorization"), f"Bearer {expected}")

    def test_copilot_malformed_text_does_not_block_snapshot_write(self):
        (self.root / "config.json").write_text(json.dumps({"providers": {
            "copilot": {"enabled": True}, "jetbrains": {"enabled": True},
        }}))
        self.run_cli.side_effect = None
        self.run_cli.return_value = subprocess.CompletedProcess([], 0, stdout="fixture-token\n")
        for fields, expected_plan in (
            ({"copilot_plan": "bad\ud800", "copilotPlan": "Équipe"}, "Équipe"),
            ({"copilot_plan": "bad\ud800"}, None),
            ({"copilot_plan": "Équipe"}, "Équipe"),
        ):
            with self.subTest(plan=expected_plan):
                payload = {**fields, "quota_snapshots": {"chat": {
                    "percent_remaining": 50, "credits_used": 5, "entitlement": 10,
                    "quota_reset_date": "2026-10-31\ud80000:00:00Z",
                }}}
                self.http.side_effect = [io.BytesIO(json.dumps(payload).encode("ascii"))]
                write_snapshot()
                saved = json.loads((self.root / "snapshot.json").read_text(encoding="utf-8"))
                records = {record["id"]: record for record in saved["providers"]}
                copilot_record = records["copilot"]
                self.assertEqual(copilot_record["state"], "OK")
                self.assertEqual(copilot_record["plan"], expected_plan)
                self.assertEqual(copilot_record["windows"][0]["used_percent"], 50)
                self.assertEqual(copilot_record["windows"][0]["resets_at"], "2026-10-31T00:00:00+00:00")
                self.assertEqual(copilot_record["meters"][0]["remaining"], 5)
                self.assertEqual(copilot_record["meters"][0]["resets_at"],
                                 copilot_record["windows"][0]["resets_at"])
                self.assertEqual(records["jetbrains"]["meters"][0]["remaining"], 3)

    def test_claude_missing_malformed_and_expired_credentials(self):
        for contents in (None, "{", json.dumps({"claudeAiOauth": {"accessToken": "fixture", "expiresAt": 1}})):
            if contents is not None:
                self.auth.write_text(contents)
            with self.subTest(contents=contents):
                self.check_collection("claude", "AUTH_REQUIRED", "expired")
        self.http.assert_not_called()

    def test_claude_expiry_compares_milliseconds_without_overflow(self):
        now = time.time()
        (self.root / "claude-observation.json").write_text(
            json.dumps({"epoch": now, "five": 42}), encoding="utf-8",
        )
        for expiry in (-(10**400), int(now * 1000) - 1000):
            with self.subTest(expiry=expiry):
                self.auth.write_text(json.dumps({"claudeAiOauth": {
                    "accessToken": "fixture", "expiresAt": expiry,
                }}), encoding="utf-8")
                record = self.check_collection("claude", "OK")
                self.assertEqual(record["source"], "statusline")
                self.assertEqual(record["windows"][0]["used_percent"], 42)
        self.http.assert_not_called()

        for expiry in (10**400, int(now * 1000) + 60_000):
            with self.subTest(expiry=expiry):
                self.auth.write_text(json.dumps({"claudeAiOauth": {
                    "accessToken": "fixture", "expiresAt": expiry,
                }}), encoding="utf-8")
                self.http.side_effect = [io.BytesIO(b'{"five_hour":{"utilization":25}}')]
                record = self.check_collection("claude", "OK")
                self.assertEqual(record["source"], "oauth-usage")
                self.assertEqual(record["windows"][0]["used_percent"], 25)
        self.assertEqual(self.http.call_count, 2)

    def test_claude_malformed_window_text_does_not_block_snapshot_write(self):
        utilization = {
            "five_hour": {"utilization": 42},
            "seven_day_\ud800": {"utilization": 99},
            "limits": [
                {"kind": "model", "group": "weekly", "scope": "Mod\ud800el", "percent": 99},
                {"kind": "model\ud800", "scope": "Extra", "percent": 99},
                {"kind": "model", "group": "weekly", "scope": "Modèle", "percent": 35},
            ],
        }
        (self.root / "config.json").write_text(json.dumps({"providers": {
            "claude": {"enabled": True}, "jetbrains": {"enabled": True},
        }}), encoding="utf-8")
        self.auth.write_text('{"claudeAiOauth":{"accessToken":"fixture"}}', encoding="utf-8")
        self.http.side_effect = [io.BytesIO(json.dumps(utilization).encode("utf-8"))]
        cache_file = self.root / ".claude.json"
        cache_file.write_text(json.dumps({"cachedUsageUtilization": {
            "fetchedAtMs": time.time() * 1000, "utilization": utilization,
        }}), encoding="utf-8")

        for source in ("oauth-usage", "cache"):
            with self.subTest(source=source):
                if source == "cache":
                    self.auth.unlink()
                result = write_snapshot()
                saved = json.loads((self.root / "snapshot.json").read_text(encoding="utf-8"))
                self.assertEqual(saved, result)
                records = {record["id"]: record for record in saved["providers"]}
                self.assertEqual(records["jetbrains"]["meters"][0]["remaining"], 3)
                self.assertEqual(records["claude"]["source"], source)
                windows = records["claude"]["windows"]
                self.assertEqual([window["used_percent"] for window in windows], [42, 35])
                self.assertEqual(windows[1]["pool"]["label"], "Modèle")

    def test_claude_live_plan_and_request_use_the_same_credentials(self):
        first = {"accessToken": "fixture-first", "subscriptionType": "max"}
        second = {"accessToken": "fixture-second", "subscriptionType": "pro"}
        oauth = self.mock(claude, "_oauth", side_effect=[first, second])
        self.http.side_effect = [io.BytesIO(b'{"five_hour":{"utilization":42}}')]

        record = self.check_collection("claude", "OK")

        self.assertEqual(record["plan"], "max")
        self.assertEqual(record["source"], "oauth-usage")
        self.assertEqual(record["windows"][0]["used_percent"], 42)
        self.assertEqual(self.http.call_args.args[0].get_header("Authorization"), "Bearer fixture-first")
        oauth.assert_called_once_with()

    def test_claude_unwritable_plan_does_not_block_snapshot_write(self):
        (self.root / "config.json").write_text(json.dumps({"providers": {
            "claude": {"enabled": True}, "jetbrains": {"enabled": True},
        }}), encoding="utf-8")
        for plan, expected in (("broken\ud800", None), ("Équipe", "Équipe")):
            with self.subTest(expected=expected):
                self.auth.write_text(json.dumps({"claudeAiOauth": {
                    "accessToken": "fixture", "subscriptionType": plan,
                }}), encoding="utf-8")
                self.http.side_effect = [io.BytesIO(b'{"five_hour":{"utilization":42}}')]

                write_snapshot()

                saved = json.loads((self.root / "snapshot.json").read_text(encoding="utf-8"))
                records = {record["id"]: record for record in saved["providers"]}
                self.assertEqual(records["claude"]["plan"], expected)
                self.assertEqual(records["claude"]["windows"][0]["used_percent"], 42)
                self.assertEqual(records["jetbrains"]["meters"][0]["remaining"], 3)

    def test_claude_statusline_carries_only_writable_scoped_windows(self):
        (self.root / "config.json").write_text(json.dumps({"providers": {
            "claude": {"enabled": True}, "jetbrains": {"enabled": True},
        }}), encoding="utf-8")
        (self.root / "claude-observation.json").write_text(
            json.dumps({"epoch": time.time(), "five": 42}), encoding="utf-8",
        )
        future = (datetime.now(timezone.utc) + timedelta(days=1)).isoformat()
        previous_window = {"id": "limit-valid", "label": "Valid", "used_percent": 30, "resets_at": future}
        cases = (
            (iso_now(), {"label": "broken\ud800"}, True),
            (iso_now(), {"used_percent": float("inf")}, True),
            ("broken\ud800", None, False),
        )
        for stamp, bad_fields, valid_capture in cases:
            with self.subTest(bad_fields=bad_fields, valid_capture=valid_capture):
                windows = [previous_window]
                if bad_fields is not None:
                    windows.append(dict(previous_window, id="limit-invalid", **bad_fields))
                previous = {"id": "claude", "captured_at": stamp, "windows": windows}
                path = self.root / "snapshot.json"
                path.write_text(json.dumps({"providers": [previous]}), encoding="utf-8")

                write_snapshot()

                saved = json.loads(path.read_text(encoding="utf-8"))
                records = {record["id"]: record for record in saved["providers"]}
                self.assertEqual(records["claude"]["source"], "statusline")
                fresh, carried = records["claude"]["windows"]
                self.assertEqual(fresh["used_percent"], 42)
                expected = dict(previous_window, stale=True)
                if valid_capture:
                    expected["captured_at"] = stamp
                self.assertEqual(carried, expected)
                self.assertEqual(records["jetbrains"]["meters"][0]["remaining"], 3)

    def test_claude_invalid_observation_time_uses_default_observation(self):
        now = time.time()
        default = self.root / "claude-observation.json"
        default.write_text(json.dumps({"epoch": str(now), "five": 42}), encoding="utf-8")
        override = self.root / "observation-override.json"

        with patch.dict(os.environ, {"QUOTACORE_CLAUDE_OBSERVATION": str(override)}):
            for stamp in (float("nan"), float("inf"), 10**400, now + 300):
                with self.subTest(stamp=stamp):
                    override.write_text(json.dumps({"epoch": stamp, "five": 99}), encoding="utf-8")
                    record = self.check_collection("claude", "OK")
                    self.assertEqual(record["source"], "statusline")
                    self.assertEqual(record["captured_at"], common.timestamp(now))
                    self.assertEqual(record["windows"][0]["used_percent"], 42)
        self.http.assert_not_called()

    def test_claude_invalid_cache_time_preserves_previous_quota(self):
        (self.root / "snapshot.json").write_text(json.dumps({"providers": [
            {"id": "claude", "windows": [{"id": "five_hour", "used_percent": 20}]},
        ]}), encoding="utf-8")
        cache_file = self.root / ".claude.json"
        for stamp in (float("nan"), float("inf"), 10**400, 10**100):
            with self.subTest(stamp=stamp):
                cache_file.write_text(json.dumps({"cachedUsageUtilization": {
                    "fetchedAtMs": stamp, "utilization": {"five_hour": {"utilization": 99}},
                }}), encoding="utf-8")
                record = self.check_collection("claude", "AUTH_REQUIRED")
                self.assertTrue(record["stale"])
                self.assertEqual(record["windows"][0]["used_percent"], 20)
        self.http.assert_not_called()

    def test_claude_invalid_scoped_window_id_does_not_hide_valid_quota(self):
        now = datetime.now(timezone.utc)
        reset = (now + timedelta(days=1)).isoformat()
        captured = (now - timedelta(minutes=10)).isoformat()
        (self.root / "claude-observation.json").write_text(json.dumps({"epoch": now.timestamp(), "five": 42}))
        valid = {"id": "limit-weekly-sonnet", "pool": {"id": "sonnet"}, "used_percent": 35, "resets_at": reset}
        invalid = [dict(valid, id=bad_id) for bad_id in (["bad"], {"bad": 1}, None, "", 42)]
        (self.root / "snapshot.json").write_text(json.dumps({"providers": [
            {"id": "claude", "captured_at": captured, "windows": invalid + [valid]},
        ]}), encoding="utf-8")

        record = self.check_collection("claude", "OK")

        self.assertEqual(record["source"], "statusline")
        self.assertEqual([window["id"] for window in record["windows"]], ["five", valid["id"]])
        self.assertEqual(record["windows"][0]["used_percent"], 42)
        self.assertEqual(record["windows"][1], dict(valid, stale=True, captured_at=captured))
        self.http.assert_not_called()

    def test_claude_json_depth_failure_falls_through_to_available_quota(self):
        malformed = '{"too_deep":[]}'
        auth = '{"claudeAiOauth":{"accessToken":"fixture"}}'
        observation = json.dumps({"epoch": time.time(), "five": 42})
        cache = json.dumps({"cachedUsageUtilization": {
            "fetchedAtMs": time.time() * 1000, "utilization": {"five_hour": {"utilization": 31}},
        }})
        observation_file = self.root / "claude-observation.json"
        override_file = self.root / "observation-override.json"
        cache_file = self.root / ".claude.json"
        saved_window = {"id": "five_hour", "used_percent": 20}
        (self.root / "snapshot.json").write_text(json.dumps({"providers": [
            {"id": "claude", "windows": [saved_window]},
        ]}))

        def load(value):
            if value == malformed:
                raise RecursionError("JSON nesting limit")
            return json.loads(value)

        cases = (
            ("credentials", malformed, None, None, observation, cache, "OK", "statusline", 42),
            ("HTTP", auth, malformed, None, observation, cache, "OK", "statusline", 42),
            ("observation override", "{}", None, malformed, observation, cache, "OK", "statusline", 42),
            ("default observation", "{}", None, None, malformed, cache, "AUTH_REQUIRED", "cache", 31),
            ("cache", "{}", None, None, None, malformed, "AUTH_REQUIRED", None, 20),
        )
        for name, credentials, live, override, local, cached, state, source, percent in cases:
            with self.subTest(source=name), patch.dict(os.environ, {"QUOTACORE_CLAUDE_OBSERVATION": str(override_file)}), \
                    patch.object(claude, "json", wraps=json) as decoder:
                decoder.loads.side_effect = load
                self.auth.write_text(credentials, encoding="utf-8")
                for path, content in ((observation_file, local), (override_file, override), (cache_file, cached)):
                    if content is None:
                        path.unlink(missing_ok=True)
                    else:
                        path.write_text(content, encoding="utf-8")
                response = io.BytesIO(live.encode("utf-8")) if live is not None else None
                self.http.reset_mock()
                self.http.side_effect = [response] if response else AssertionError("unexpected HTTP request")
                record = self.check_collection("claude", state)
                self.assertEqual(record.get("source"), source)
                self.assertEqual(record["windows"][0]["used_percent"], percent)
                self.assertEqual(record["stale"], source in (None, "cache"))
                if response is not None:
                    self.http.assert_called_once()
                    self.assertTrue(response.closed)
                else:
                    self.http.assert_not_called()

    def test_http_failures_with_bom_credentials(self):
        self.secrets.write_text(json.dumps(dict.fromkeys(API_KEYS, "fixture")), encoding="utf-8-sig")
        self.auth.write_text('{"claudeAiOauth":{"accessToken":"fixture"}}', encoding="utf-8-sig")
        self.run_cli.side_effect = None
        self.run_cli.return_value = subprocess.CompletedProcess([], 0, stdout="fixture")
        for provider in (*API_KEYS, "claude", "copilot"):
            for case, state in ((401, "AUTH_REQUIRED"), (429, "RATE_LIMITED"), (500, "SOURCE_UNAVAILABLE"),
                                ("timeout", "SOURCE_UNAVAILABLE"), ("empty", "SCHEMA_CHANGED"),
                                ("invalid JSON", "SCHEMA_CHANGED")):
                with self.subTest(provider=provider, case=case):
                    self.http.reset_mock()
                    if isinstance(case, int):
                        body = io.BytesIO()
                        err = HTTPError("https://example.invalid", case, "fixture", {"Retry-After": "30"}, body)
                        self.addCleanup(err.close)
                        self.http.side_effect = err
                    elif case == "timeout":
                        self.http.side_effect = TimeoutError()
                    else:
                        self.http.side_effect = None
                        self.http.return_value = io.BytesIO(b"" if case == "empty" else b"{")
                    self.check_collection(provider, state)
                    self.http.assert_called_once()
                    if isinstance(case, int):
                        self.assertTrue(body.closed)

    def test_http_json_depth_failure_preserves_other_provider(self):
        self.secrets.write_text('{"deepseek":"fixture"}', encoding="utf-8")
        response = io.BytesIO(b'{"balance_infos": []}')
        self.http.side_effect = None
        self.http.return_value = response
        with patch.object(common, "json", wraps=json) as decoder:
            decoder.loads.side_effect = [
                {"deepseek": "fixture"}, RecursionError("JSON nesting limit"),
            ]
            self.check_collection("deepseek", "SCHEMA_CHANGED", "invalid JSON")
        self.assertTrue(response.closed)

    def test_invalid_http_status_does_not_interrupt_snapshot_write(self):
        self.secrets.write_text('{"moonshot":"fixture"}', encoding="utf-8")
        self.auth.write_text('{"claudeAiOauth":{"accessToken":"fixture"}}', encoding="utf-8")
        for provider in ("moonshot", "claude"):
            with self.subTest(provider=provider):
                settings = {name: {"enabled": True, "order": index}
                            for index, name in enumerate((provider, "jetbrains"))}
                (self.root / "config.json").write_text(json.dumps({"providers": settings}), encoding="utf-8")
                self.http.side_effect = BadStatusLine("invalid response")
                write_snapshot()
                saved = json.loads((self.root / "snapshot.json").read_text(encoding="utf-8"))
                records = {record["id"]: record for record in saved["providers"]}
                self.assertEqual(records[provider]["state"], "SOURCE_UNAVAILABLE")
                self.assertEqual(records["jetbrains"]["meters"][0]["remaining"], 3)

    def test_copilot_cli_has_no_usable_login(self):
        for outcome in (subprocess.CompletedProcess([], 1, stdout=""), subprocess.CompletedProcess([], 0, stdout="")):
            with self.subTest(outcome=outcome):
                self.run_cli.side_effect = [outcome]
                self.check_collection("copilot", "AUTH_REQUIRED", "login")
        # A command that never answers is a source failure, not a missing login.
        self.run_cli.side_effect = [subprocess.TimeoutExpired("fixture", 10)]
        self.check_collection("copilot", "SOURCE_UNAVAILABLE")
        self.http.assert_not_called()

    def test_missing_cli_leaves_other_providers_available(self):
        for provider, module, lookup in (("copilot", copilot, "_gh"), ("codex", codex, "_executable"),
                                         ("gemini", gemini, "_agy")):
            with self.subTest(provider=provider), patch.object(module, lookup, return_value=None):
                self.check_collection(provider, "NOT_INSTALLED")
        self.run_cli.assert_not_called()
        self.http.assert_not_called()

    def test_codex_failed_or_empty_exchange(self):
        for outcome, state in ((queue.Empty(), "SOURCE_UNAVAILABLE"), (({}, None), "SCHEMA_CHANGED")):
            with self.subTest(outcome=outcome), patch.object(codex, "_exchange", side_effect=[outcome]):
                self.check_collection("codex", state)

    def test_codex_app_server_unusable_rate_limit_replies(self):
        replies = [(b"", "SOURCE_UNAVAILABLE"), (b"{", "SCHEMA_CHANGED"), (b'{"id":2,"result":null}', "SCHEMA_CHANGED")]
        for code, state in ((401, "AUTH_REQUIRED"), (429, "RATE_LIMITED"), (500, "SOURCE_UNAVAILABLE")):
            replies.append((json.dumps({"id": 2, "error": {"code": code}}).encode(), state))
        for reply, state in replies:
            child = Mock(stdin=io.BytesIO(), stdout=io.BytesIO(reply))
            with self.subTest(reply=reply), patch.object(subprocess, "Popen", return_value=child):
                self.check_collection("codex", state)
                child.wait.assert_called_once()

    def test_gemini_local_snapshot(self):
        self.cache.unlink()
        for contents, state in ((None, "SOURCE_UNAVAILABLE"), ("", "SCHEMA_CHANGED"),
                                ("{", "SCHEMA_CHANGED"),
                                ('{"windows":[{"used_percent":20}],"checked_at":"2000-01-01T00:00:00Z"}',
                                 "SOURCE_UNAVAILABLE"), ('{"windows":[{"used_percent":20}]}', "OK")):
            with self.subTest(contents=contents):
                if contents is not None:
                    self.cache.write_text(contents, encoding="utf-8-sig" if state == "OK" else "utf-8")
                self.check_collection("gemini", state)
        self.run_cli.assert_not_called()

    def test_gemini_snapshot_json_depth_failure_preserves_other_provider_and_last_quota(self):
        previous = gemini.read_snapshot()
        with patch.object(gemini, "json", wraps=json) as decoder:
            decoder.load.side_effect = RecursionError("JSON nesting limit")
            self.check_collection("gemini", "SCHEMA_CHANGED")
            stale = gemini.read(previous)
        self.assertEqual(stale["state"], "SCHEMA_CHANGED")
        self.assertTrue(stale["stale"])
        self.assertEqual(stale["last_success_at"], previous["last_success_at"])
        self.assertEqual(stale["windows"], previous["windows"])
        self.run_cli.assert_not_called()

    def test_gemini_snapshot_without_measurements_preserves_last_quota(self):
        self.check_collection("gemini", "OK")
        previous = next(row for row in write_snapshot()["providers"] if row["id"] == "gemini")
        for windows in ([{}], [{"used_percent": "unknown", "resets_at": "invalid"}]):
            with self.subTest(windows=windows):
                self.cache.write_text(json.dumps({"checked_at": iso_now(), "windows": windows}))
                stale = self.check_collection("gemini", "SCHEMA_CHANGED")
                self.assertTrue(stale["stale"])
                self.assertEqual(stale["last_success_at"], previous["last_success_at"])
                self.assertEqual(stale["windows"], previous["windows"])

        reset = (datetime.now(timezone.utc) + timedelta(hours=1)).isoformat()
        self.cache.write_text(json.dumps({"checked_at": iso_now(), "windows": [{"resets_at": reset}]}))
        valid = self.check_collection("gemini", "OK")
        self.assertIsNone(valid["windows"][0]["used_percent"])
        self.assertEqual(valid["windows"][0]["resets_at"], reset)
        self.run_cli.assert_not_called()

    def test_stale_collection_keeps_valid_windows_beside_malformed_entries(self):
        self.cache.unlink()
        now = datetime.now(timezone.utc)
        expired = {"id": "session", "used_percent": 60, "resets_at": (now - timedelta(hours=1)).isoformat()}
        current = {"id": "weekly", "used_percent": 35, "resets_at": (now + timedelta(hours=1)).isoformat()}
        path = self.root / "snapshot.json"
        for windows, expected in (
            ([None, expired, 7, current], [dict(expired, used_percent=0, estimated=True), current]),
            ({"broken": True}, []),
        ):
            with self.subTest(windows=windows):
                saved = json.dumps({"providers": [{"id": "gemini", "windows": windows}]})
                path.write_text(saved, encoding="utf-8")
                record = self.check_collection("gemini", "STALE")
                self.assertEqual(record["windows"], expected)
                self.assertTrue(record["stale"])
                self.assertEqual(path.read_text(encoding="utf-8"), saved)

    def test_stale_records_cannot_poison_the_next_snapshot(self):
        self.cache.unlink()
        self.secrets.write_text('{"moonshot":"fixture"}', encoding="utf-8")
        self.http.side_effect = TimeoutError
        settings = {key: {"enabled": True} for key in ("gemini", "moonshot", "jetbrains")}
        (self.root / "config.json").write_text(json.dumps({"providers": settings}))
        path = self.root / "snapshot.json"
        window = {"id": "weekly", "used_percent": 0}
        meter = {"id": "balance", "remaining": 0}
        now = iso_now()
        path.write_text(json.dumps({"providers": [
            {"id": "gemini", "plan": "\ud800", "source": "agy-statusline", "captured_at": now,
             "windows": [dict(window, label="\ud800"), window, dict(window, used_percent=float("inf"))]},
            {"id": "moonshot", "last_success_at": now,
             "meters": [None, dict(meter, remaining=float("nan")), dict(meter, remaining=-(10**400)), meter]},
        ]}), encoding="utf-8")

        write_snapshot()
        saved = path.read_text(encoding="utf-8")
        self.assertNotRegex(saved, r"\b(?:NaN|Infinity)\b")
        records = {record["id"]: record for record in json.loads(saved)["providers"]}
        self.assertEqual(records["gemini"]["windows"], [window])
        self.assertIsNone(records["gemini"].get("plan"))
        self.assertEqual(records["gemini"]["captured_at"], now)
        self.assertEqual(records["gemini"]["source"], "agy-statusline")
        self.assertEqual(records["moonshot"]["meters"], [meter])
        self.assertTrue(records["moonshot"]["stale"])
        self.assertEqual(records["moonshot"]["last_success_at"], now)
        self.assertEqual(records["jetbrains"]["meters"][0]["remaining"], 3)

    def test_gemini_failed_refresh_preserves_cache(self):
        before = self.cache.read_bytes()
        for outcome in (subprocess.TimeoutExpired("fixture", 1), subprocess.CompletedProcess([], 1, stdout=""),
                        subprocess.CompletedProcess([], 0, stdout=""), subprocess.CompletedProcess([], 0, stdout="{")):
            with self.subTest(outcome=outcome):
                self.run_cli.side_effect = [outcome]
                self.assertNotEqual(gemini.refresh_gemini(), 0)
                self.assertEqual(self.cache.read_bytes(), before)

    def test_gemini_refresh_uses_last_quota_line_before_diagnostics(self):
        def quota(fraction):
            return json.dumps({"command": {"data": {"groups": [{
                "name": "Core\u2028Preview", "buckets": [{"remaining_fraction": fraction}],
            }]}}}, ensure_ascii=False)

        for output, label in ((quota(0.75) + '\n{"diagnostic":"completed"}\n', "diagnostic"),
                              (quota(0.5) + "\n" + quota(0.75) + '\n{"command":{"data":{"groups":[]}}}', "empty quota"),
                              (quota(0.75) + '\n{broken', "invalid JSON")):
            with self.subTest(trailer=label):
                self.run_cli.side_effect = [subprocess.CompletedProcess([], 0, stdout=output)]
                self.assertEqual(gemini.refresh_gemini(), 0)
                window, = gemini.read_snapshot()["windows"]
                self.assertEqual(window["used_percent"], 25)
                self.assertEqual(window["pool"]["label"], "Core\u2028Preview")

    def test_gemini_invalid_capture_time_does_not_make_quota_look_fresh(self):
        raw = {"command": {"data": {"groups": [{"buckets": [{"remaining_fraction": 0.75}]}]}}}
        normalized = {"windows": [{"used_percent": 25}]}
        for payload, field in ((raw, "checked_at"), (normalized, "checked_at"),
                               (normalized, "captured_at")):
            captured = iso_now()
            self.cache.write_text(json.dumps({**payload, field: captured}), encoding="utf-8")
            previous = gemini.read_snapshot()
            self.assertEqual(previous["captured_at"], captured)
            for invalid in ("not a timestamp", "", None):
                with self.subTest(field=field, raw=payload is raw, invalid=invalid):
                    self.cache.write_text(json.dumps({**payload, field: invalid}), encoding="utf-8")
                    self.assertIsNone(gemini.read_snapshot())
                    stale = gemini.read(previous)
                    self.assertEqual(stale["state"], "SCHEMA_CHANGED")
                    self.assertEqual(stale["captured_at"], captured)
                    self.assertEqual(stale["windows"], previous["windows"])
            self.cache.write_text(json.dumps(payload), encoding="utf-8")
            self.assertEqual(gemini.read_snapshot()["windows"][0]["used_percent"], 25)
        self.run_cli.assert_not_called()

    def test_gemini_uses_file_mtime_when_capture_time_is_absent(self):
        raw = {"command": {"data": {"groups": [{"buckets": [{"remaining_fraction": 0.75}]}]}}}
        normalized = {"windows": [{"used_percent": 25}]}
        now = datetime.now(timezone.utc).replace(microsecond=0)
        previous_stamp = now - timedelta(hours=2)
        expired = now - timedelta(days=8)
        for payload in (raw, normalized):
            with self.subTest(raw=payload is raw):
                self.cache.write_text(json.dumps(payload), encoding="utf-8")
                os.utime(self.cache, (previous_stamp.timestamp(),) * 2)
                previous = gemini.read()
                self.assertEqual(previous["state"], "OK")
                self.assertEqual(previous["captured_at"], previous_stamp.isoformat())
                self.assertEqual(previous["last_success_at"], previous_stamp.isoformat())
                self.assertEqual(gemini.read()["captured_at"], previous["captured_at"])

                os.utime(self.cache, (expired.timestamp(),) * 2)
                stale = gemini.read(previous)
                self.assertEqual(stale["state"], "STALE")
                self.assertEqual(stale["captured_at"], previous["captured_at"])
                self.assertEqual(stale["windows"][0]["used_percent"], 25)
                self.assertEqual(gemini.read()["state"], "SOURCE_UNAVAILABLE")

                self.cache.write_text(json.dumps({**payload, "checked_at": previous_stamp.isoformat()}),
                                      encoding="utf-8")
                os.utime(self.cache, (expired.timestamp(),) * 2)
                self.assertEqual(gemini.read()["captured_at"], previous_stamp.isoformat())
        self.run_cli.assert_not_called()

    def test_gemini_unusable_duration_preserves_quota(self):
        for duration in ("infm", "1e308h", "1e308m", "-5m"):
            with self.subTest(duration=duration):
                payload = {"command": {"data": {"groups": [{"buckets": [
                    {"id": "opaque", "window": duration, "remaining_fraction": 0.75},
                    {"id": "usual", "window": "5h", "remaining_fraction": 0.5},
                ]}]}}}
                stdout = json.dumps(payload)
                self.cache.write_text(stdout, encoding="utf-8")
                passive = gemini.read_snapshot()
                self.run_cli.side_effect = [subprocess.CompletedProcess([], 0, stdout=stdout)]
                self.assertEqual(gemini.refresh_gemini(), 0)
                for record in (passive, gemini.read_snapshot()):
                    windows = {window["id"]: window for window in record["windows"]}
                    self.assertEqual(windows["opaque"]["used_percent"], 25)
                    self.assertIsNone(windows["opaque"]["window_minutes"])
                    self.assertEqual(windows["opaque"]["kind"], "other")
                    self.assertEqual(windows["usual"]["window_minutes"], 300)

    def test_jetbrains_missing_empty_or_malformed_cache(self):
        self.xml.unlink()
        for contents, state in ((None, "NOT_INSTALLED"), ("", "SCHEMA_CHANGED"),
                                ('<option name="quotaInfo" value="{"/>', "SCHEMA_CHANGED"), (QUOTA_XML, "OK")):
            with self.subTest(contents=contents):
                if contents is not None:
                    self.xml.write_text(contents, encoding="utf-8-sig")
                self.check_collection("jetbrains", state)

    def test_unwritable_gemini_file_keeps_last_quota_and_allows_shared_write(self):
        (self.root / "config.json").write_text(json.dumps({
            "providers": {"gemini": {"enabled": True}, "jetbrains": {"enabled": True}},
        }))
        path = self.root / "snapshot.json"
        initial = {r["id"]: r for r in write_snapshot()["providers"]}
        malformed_snapshots = (
            {"windows": [{"id": "new", "used_percent": 63}], "plan": "\ud800"},
            {"command": {"data": {"groups": [{
                "name": "\ud800", "buckets": [{"id": "new", "remaining_fraction": 0.37}],
            }]}}},
        )
        for used, payload in enumerate(malformed_snapshots, start=2):
            with self.subTest(payload=payload):
                self.cache.write_text(json.dumps({"checked_at": iso_now(), **payload}), encoding="utf-8")
                self.xml.write_text(QUOTA_XML.replace("100000", str(used * 100000)), encoding="utf-8")
                write_snapshot()
                records = {r["id"]: r for r in json.loads(path.read_text(encoding="utf-8"))["providers"]}
                self.assertEqual(records["gemini"]["state"], "SCHEMA_CHANGED")
                self.assertEqual(records["gemini"]["windows"], initial["gemini"]["windows"])
                self.assertEqual(records["gemini"]["last_success_at"], initial["gemini"]["last_success_at"])
                self.assertEqual(records["jetbrains"]["meters"][0]["remaining"], 4 - used)
