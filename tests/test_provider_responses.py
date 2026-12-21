"""Offline provider responses with fictional usage and account data."""

import json
import os
import shutil
import unittest
import xml.etree.ElementTree as ET
from copy import deepcopy
from datetime import datetime, timezone
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch
from urllib.parse import parse_qs, urlsplit

from quotacore.providers import PROVIDERS, claude, codex, copilot, costs, gemini, jetbrains


FIXTURES = Path(__file__).parent / "fixtures" / "providers"
RESPONSES = json.loads((FIXTURES / "responses.json").read_text(encoding="utf-8"))
MIDNIGHT = "2030-01-01T00:00:00+00:00"


def http_reply(payload):
    return payload, None, None, None


def read_keyed(provider, *payloads, previous=None):
    module = PROVIDERS[provider]
    with patch.object(module, "api_key", return_value="fixture"), patch.object(
        module, "get_json", side_effect=map(http_reply, payloads)
    ) as request:
        result = module.read(previous)
    urls = [call.args[0] for call in request.call_args_list]
    return result, urls


class ProviderResponseTests(unittest.TestCase):
    def setUp(self):
        config = {"providers": {"codex": {}}}
        for target in ("quotacore.paths.load_config", "quotacore.providers.codex.load_config"):
            patcher = patch(target, return_value=config)
            patcher.start()
            self.addCleanup(patcher.stop)

    def assert_windows(self, record, expected):
        self.assertEqual(record["state"], "OK")
        self.assertEqual(
            [(w["id"], w["label"], w["kind"], w["used_percent"], w["resets_at"],
              w["window_minutes"], w.get("hidden_by_default", False)) for w in record["windows"]],
            expected,
        )

    def assert_meters(self, record, expected):
        self.assertEqual(record["state"], "OK")
        self.assertEqual(
            [(m["id"], m["label"], m["unit"], m["used"], m["limit"], m["remaining"], m["resets_at"])
             for m in record["meters"]],
            expected,
        )

    def assert_no_data(self, record, state="SCHEMA_CHANGED", plan=None):
        self.assertEqual(record["state"], state)
        self.assertEqual(record["plan"], plan)
        self.assertEqual(record["windows"], [])
        self.assertEqual(record["meters"], [])

    def test_claude_oauth_windows_and_missing_utilization(self):
        payload = deepcopy(RESPONSES["claude"])
        with (
            patch.object(claude, "detect", return_value=True),
            patch.object(claude, "_oauth", return_value=payload["oauth"]),
            patch.object(claude, "_live", side_effect=lambda auth: (payload["usage"], None, None)),
            patch.object(claude, "_read_observation", return_value=(None, None)),
            patch.object(claude, "_read_cache", return_value=(None, None)),
        ):
            record = claude.read()
            self.assertEqual(record["plan"], "max")
            self.assertEqual(record["source"], "oauth-usage")
            self.assert_windows(record, [
                ("five_hour", "5 hour", "session", 37.5, "2030-01-01T00:30:00+00:00", 300, False),
                ("seven_day", "7 day", "weekly", 0, "2030-01-07T12:00:00+00:00", 10080, False),
                ("seven_day_sonnet", "Sonnet · weekly", "weekly", 68, None, 10080, True),
            ])

            del payload["oauth"]["subscriptionType"]
            del payload["usage"]["five_hour"]["utilization"]
            record = claude.read()
            self.assertIsNone(record["plan"])
            self.assertIsNone(record["windows"][0]["used_percent"])
            self.assertEqual(record["windows"][0]["resets_at"], "2030-01-01T00:30:00+00:00")

            payload["usage"].clear()
            self.assert_no_data(claude.read())

    def test_codex_app_server_windows_and_missing_plan(self):
        payload = deepcopy(RESPONSES["codex"])
        with (
            patch.object(codex, "detect", return_value=True),
            patch.object(codex, "_exchange", return_value=(payload, None)),
        ):
            record = codex.read()
            self.assertEqual(record["plan"], "plus")
            self.assertEqual(record["source"], "app-server")
            self.assert_windows(record, [
                ("primary", "5 hour", "session", 27, MIDNIGHT, 300, False),
                ("secondary", "7 day", "weekly", 62, None, 10080, False),
                ("codex-spark-primary", "Codex Spark · 5 hour", "session", 0, MIDNIGHT, 300, True),
            ])
            self.assertEqual(record["windows"][2]["pool"]["id"], "codex-spark")

            del payload["rateLimits"]["planType"]
            del payload["rateLimits"]["primary"]["usedPercent"]
            record = codex.read()
            self.assertIsNone(record["plan"])
            self.assertIsNone(record["windows"][0]["used_percent"])
            self.assertEqual(record["windows"][0]["resets_at"], MIDNIGHT)

            payload.clear()
            self.assert_no_data(codex.read())

    def test_codex_invalid_duration_preserves_measured_quota(self):
        payload = deepcopy(RESPONSES["codex"])
        primary = payload["rateLimits"]["primary"]
        with (
            patch.object(codex, "detect", return_value=True),
            patch.object(codex, "_exchange", return_value=(payload, None)),
        ):
            for duration in (float("inf"), -5):
                with self.subTest(duration=duration):
                    primary["windowDurationMins"] = duration
                    record = codex.read()
                    self.assertEqual(record["state"], "OK")
                    window = record["windows"][0]
                    self.assertEqual(window["used_percent"], 27)
                    self.assertEqual(window["resets_at"], MIDNIGHT)
                    self.assertEqual(window["kind"], "other")
                    self.assertIsNone(window["window_minutes"])
                    self.assertEqual(record["windows"][1]["window_minutes"], 10080)

    def test_gemini_usage_snapshot_and_missing_bucket_fraction(self):
        payload = deepcopy(RESPONSES["gemini"])
        completed = Mock(returncode=0, stdout=json.dumps(payload))
        with (
            TemporaryDirectory() as folder,
            patch.object(gemini, "_agy", return_value="fixture-agy"),
            patch.object(gemini.subprocess, "run", return_value=completed),
            patch.object(gemini, "snapshot_path") as snapshot_path,
        ):
            snapshot_path.return_value = Path(folder) / "gemini-kota.json"
            self.assertEqual(gemini.refresh_gemini(), 0)
            record = gemini.read()
            self.assertEqual(record["plan"], "Google AI Pro")
            self.assertEqual(record["source"], "agy-usage")
            self.assert_windows(record, [
                ("pro-session", "Gemini Pro · 5h", "session", 25, MIDNIGHT, 300, False),
                ("pro-weekly", "Gemini Pro · weekly", "weekly", 100, None, None, False),
                ("flash-weekly", "Gemini Flash · weekly", "weekly", 0, None, None, True),
            ])

            del payload["command"]["data"]["plan_tier"]
            completed.stdout = json.dumps(payload)
            self.assertEqual(gemini.refresh_gemini(), 0)
            self.assertEqual(gemini.read()["plan"], "Google AI Pro")

            for invalid in ({"bad": "plan"}, "\ud800", " "):
                payload["command"]["data"]["plan_tier"] = invalid
                completed.stdout = json.dumps(payload)
                self.assertEqual(gemini.refresh_gemini(), 0)
                self.assertEqual(gemini.read()["plan"], "Google AI Pro")

            payload["command"]["data"]["plan_tier"] = "Example tier"
            completed.stdout = json.dumps(payload)
            self.assertEqual(gemini.refresh_gemini(), 0)
            self.assertEqual(gemini.read()["plan"], "Example tier")

            snapshot_path.return_value.unlink()
            del payload["command"]["data"]["plan_tier"]
            completed.stdout = json.dumps(payload)
            self.assertEqual(gemini.refresh_gemini(), 0)
            self.assertIsNone(gemini.read()["plan"])

            del payload["command"]["data"]["groups"]
            completed.stdout = json.dumps(payload)
            self.assertEqual(gemini.refresh_gemini(), 1)
            self.assertEqual(gemini.read()["windows"], record["windows"])

    def test_copilot_credit_windows_and_missing_subscription(self):
        payload = RESPONSES["copilot"]
        login = Mock(returncode=0, stdout="fixture")
        with (
            patch.object(copilot, "_gh", return_value="fixture-gh"),
            patch.object(copilot.subprocess, "run", return_value=login),
            patch.object(copilot, "get_json", side_effect=map(http_reply, [
                payload, {"quota_snapshots": {"chat": {"percent_remaining": 100}}},
                {"copilot_plan": "free"},
                {"copilotPlan": "free", "quotaSnapshots": None},
            ])),
        ):
            record = copilot.read()
            self.assertEqual(record["plan"], "individual")
            self.assert_windows(record, [
                ("premium_interactions", "Premium interactions", "other", 25, MIDNIGHT, None, False),
                ("chat", "Chat", "other", 0, None, None, False),
            ])
            self.assert_meters(record, [
                ("premium_interactions-credits", "Premium interactions credits", "credits",
                 75, 300, 225, "2030-01-01T00:00:00Z"),
            ])

            record = copilot.read()
            self.assertIsNone(record["plan"])
            self.assert_windows(record, [("chat", "Chat", "other", 0, None, None, False)])
            self.assertEqual(record["meters"], [])
            self.assert_no_data(copilot.read(), state="NO_SUBSCRIPTION")
            self.assert_no_data(copilot.read(), state="NO_SUBSCRIPTION")

    def test_copilot_invalid_metadata_keeps_quota_serializable(self):
        for plan, reset in (
            ("\ud800", None),
            ("Tést plan", {"broken": "\ud800"}),
            ("Tést plan", "invalid date"),
            ("Tést plan", "2030-01-01\ud800"),
        ):
            payload = {
                "copilot_plan": plan,
                "copilotPlan": "Tést plan",
                "quota_snapshots": {"premium_interactions": {
                    "percent_remaining": 75, "credits_used": 75, "entitlement": 300,
                    "quota_reset_date": reset,
                }},
            }
            with (
                self.subTest(plan=plan, reset=reset),
                patch.object(copilot, "_gh", return_value="fixture-gh"),
                patch.object(copilot.subprocess, "run", return_value=Mock(returncode=0, stdout="fixture")),
                patch.object(copilot, "get_json", return_value=http_reply(payload)),
            ):
                record = copilot.read()
                json.dumps(record, ensure_ascii=False, allow_nan=False).encode("utf-8")
                self.assertEqual(record["plan"], "Tést plan")
                self.assert_windows(record, [
                    ("premium_interactions", "Premium interactions", "other", 25, None, None, False),
                ])
                self.assert_meters(record, [
                    ("premium_interactions-credits", "Premium interactions credits", "credits",
                     75, 300, 225, None),
                ])

    def test_copilot_uses_account_reset_when_snapshot_has_no_valid_reset(self):
        account_reset = "2030-01-01T01:00:00+01:00"
        local_reset = "2030-02-01T00:00:00Z"
        for account_key, chat_reset in (("quota_reset_date", {}), ("quotaResetDate", {"quota_reset_date": "invalid date"})):
            payload = {
                account_key: account_reset,
                "quota_snapshots": {
                    "premium_interactions": {"percent_remaining": 90, "credits_used": 10,
                                             "quotaResetDate": local_reset},
                    "chat": {"percent_remaining": 100, "credits_used": 0, **chat_reset},
                },
            }
            with (
                self.subTest(account_key=account_key),
                patch.object(copilot, "_gh", return_value="fixture-gh"),
                patch.object(copilot.subprocess, "run", return_value=Mock(returncode=0, stdout="fixture")),
                patch.object(copilot, "get_json", return_value=http_reply(payload)),
            ):
                record = copilot.read()
                self.assertEqual([w["resets_at"] for w in record["windows"]],
                                 ["2030-02-01T00:00:00+00:00", MIDNIGHT])
                self.assertEqual([m["resets_at"] for m in record["meters"]], [local_reset, account_reset])

    def test_copilot_undecodable_cli_output_reports_invalid_response(self):
        error = UnicodeDecodeError("utf-8", b"\xff", 0, 1, "invalid start byte")
        with (
            patch.object(copilot, "_gh", return_value="fixture-gh"),
            patch.object(copilot.subprocess, "run", side_effect=error),
            patch.object(copilot, "get_json") as request,
        ):
            self.assert_no_data(copilot.read(), state="SCHEMA_CHANGED")
            request.assert_not_called()

    def test_copilot_malformed_quota_is_not_no_subscription(self):
        for quota_key in ("quota_snapshots", "quotaSnapshots"):
            for quota in ([], "invalid", 0):
                payload = {"copilot_plan": "individual", quota_key: quota}
                with (
                    self.subTest(quota_key=quota_key, quota=quota),
                    patch.object(copilot, "_gh", return_value="fixture-gh"),
                    patch.object(copilot.subprocess, "run", return_value=Mock(returncode=0, stdout="fixture")),
                    patch.object(copilot, "get_json", return_value=http_reply(payload)),
                ):
                    self.assert_no_data(copilot.read(), state="SCHEMA_CHANGED")

    @unittest.skipUnless(os.name != "nt", "XDG configuration is used outside Windows")
    def test_jetbrains_discovers_quota_with_empty_xdg_or_literal_glob_characters(self):
        with TemporaryDirectory() as folder:
            home = Path(folder)
            for configured, base in (("", home / ".config"),
                                     (str(home / "config [local]"), home / "config [local]")):
                with (self.subTest(configured=configured),
                      patch.object(Path, "home", return_value=home),
                      patch.dict(os.environ, {"XDG_CONFIG_HOME": configured})):
                    path = base / "JetBrains" / "ExampleIDE" / "options" / "AIAssistantQuotaManager2.xml"
                    path.parent.mkdir(parents=True)
                    shutil.copyfile(FIXTURES / "jetbrains.xml", path)
                    self.assertTrue(jetbrains.detect())
                    self.assertEqual(jetbrains.quota_files(), [path])
                    self.assertEqual(jetbrains.read()["state"], "OK")

    def test_jetbrains_xml_refill_and_missing_optional_fields(self):
        tree = ET.parse(FIXTURES / "jetbrains.xml")
        component = tree.getroot().find("component")
        quota_option = component.find("./option[@name='quotaInfo']")
        with TemporaryDirectory() as folder, patch.object(jetbrains, "quota_files") as files:
            path = Path(folder) / "AIAssistantQuotaManager2.xml"
            files.return_value = [path]
            tree.write(path, encoding="utf-8")
            record = jetbrains.read()
            self.assertIsNone(record["plan"])
            self.assertEqual(record["windows"], [])
            self.assert_meters(record, [
                ("monthly-credits", "Monthly AI credits", "credits",
                 1.25, 5, 3.75, "2029-12-31T23:00:00+00:00"),
                ("top-up-credits", "Top-up credits", "credits", None, None, 0, None),
            ])

            component.remove(component.find("./option[@name='nextRefill']"))
            quota = json.loads(quota_option.get("value"))
            del quota["topUpQuota"]
            quota_option.set("value", json.dumps(quota))
            tree.write(path, encoding="utf-8")
            self.assert_meters(jetbrains.read(), [
                ("monthly-credits", "Monthly AI credits", "credits", 1.25, 5, 3.75, None),
            ])

            del quota["tariffQuota"]["maximum"]
            quota_option.set("value", json.dumps(quota))
            tree.write(path, encoding="utf-8")
            self.assert_no_data(jetbrains.read())

    @unittest.skipUnless(os.name != "nt", "XDG configuration is used outside Windows")
    def test_jetbrains_ignores_relative_xdg_config_home(self):
        with TemporaryDirectory() as folder:
            home = Path(folder)
            path = home / ".config/JetBrains/ExampleIDE/options/AIAssistantQuotaManager2.xml"
            path.parent.mkdir(parents=True)
            shutil.copyfile(FIXTURES / "jetbrains.xml", path)
            with (patch.object(Path, "home", return_value=home),
                  patch.dict(os.environ, {"XDG_CONFIG_HOME": "relative-config"})):
                self.assertTrue(jetbrains.detect())
                self.assertEqual(jetbrains.quota_files(), [path])
                self.assertEqual(jetbrains.read()["state"], "OK")

    def test_jetbrains_invalid_refill_keeps_monthly_and_top_up_credits(self):
        tree = ET.parse(FIXTURES / "jetbrains.xml")
        refill = tree.getroot().find(".//option[@name='nextRefill']")
        with TemporaryDirectory() as folder:
            path = Path(folder) / "quota.xml"
            with patch.object(jetbrains, "quota_files", return_value=[path]):
                for value in ("{", "null", '{"next":"invalid"}'):
                    with self.subTest(value=value):
                        refill.set("value", value)
                        tree.write(path, encoding="utf-8")
                        self.assert_meters(jetbrains.read(), [
                            ("monthly-credits", "Monthly AI credits", "credits", 1.25, 5, 3.75, None),
                            ("top-up-credits", "Top-up credits", "credits", None, None, 0, None),
                        ])

    def test_jetbrains_uses_surviving_file_when_newest_disappears(self):
        with TemporaryDirectory() as folder:
            old = Path(folder) / "old.xml"
            newest = Path(folder) / "newest.xml"
            shutil.copyfile(FIXTURES / "jetbrains.xml", old)
            newest.touch()
            os.utime(old, (1_600_000_000, 1_600_000_000))
            os.utime(newest, (1_700_000_000, 1_700_000_000))
            original_stat = Path.stat

            def stat_then_remove(path, *args, **kwargs):
                status = original_stat(path, *args, **kwargs)
                if path == newest:
                    path.unlink()
                return status

            with (
                patch.object(jetbrains, "quota_files", return_value=[old, newest]),
                patch.object(Path, "stat", stat_then_remove),
            ):
                record = jetbrains.read()

            self.assertEqual(record["state"], "OK")
            self.assertEqual(record["meters"][0]["used"], 1.25)
            self.assertEqual(record["captured_at"], "2020-09-13T12:26:40+00:00")

    @unittest.skipUnless(hasattr(os, "mkfifo") and hasattr(os, "O_NONBLOCK"), "FIFO requires POSIX")
    def test_jetbrains_skips_a_quota_file_replaced_by_a_fifo(self):
        with TemporaryDirectory() as folder:
            older = Path(folder) / "older.xml"
            newest = Path(folder) / "newest.xml"
            shutil.copyfile(FIXTURES / "jetbrains.xml", older)
            newest.touch()
            os.utime(older, (1_600_000_000, 1_600_000_000))
            os.utime(newest, (1_700_000_000, 1_700_000_000))
            path_stat, path_open, os_open = Path.stat, Path.open, os.open

            def stat_then_replace(path, *args, **kwargs):
                status = path_stat(path, *args, **kwargs)
                if path == newest:
                    path.unlink()
                    os.mkfifo(path)
                return status

            def guard_path_open(path, *args, **kwargs):
                self.assertNotEqual(path, newest, "Path.open would wait for a FIFO writer")
                return path_open(path, *args, **kwargs)

            def guard_os_open(path, flags, *args, **kwargs):
                if Path(path) == newest:
                    self.assertTrue(flags & os.O_NONBLOCK)
                return os_open(path, flags, *args, **kwargs)

            with (
                patch.object(jetbrains, "quota_files", return_value=[older, newest]),
                patch.object(Path, "stat", stat_then_replace),
                patch.object(Path, "open", guard_path_open),
                patch.object(os, "open", guard_os_open),
            ):
                record = jetbrains.read()

            self.assertEqual(record["state"], "OK")
            self.assertEqual(record["meters"][0]["used"], 1.25)
            self.assertEqual(record["captured_at"], "2020-09-13T12:26:40+00:00")

    def test_jetbrains_timestamp_matches_the_opened_file(self):
        with TemporaryDirectory() as folder:
            path = Path(folder) / "quota.xml"
            replacement = Path(folder) / "replacement.xml"
            path.touch()
            shutil.copyfile(FIXTURES / "jetbrains.xml", replacement)
            os.utime(path, (1_600_000_000, 1_600_000_000))
            os.utime(replacement, (1_700_000_000, 1_700_000_000))
            original_stat = Path.stat

            def stat_then_replace(candidate, *args, **kwargs):
                status = original_stat(candidate, *args, **kwargs)
                if candidate == path:
                    if replacement.exists():
                        replacement.replace(path)
                    else:
                        # A later path lookup observes a different timestamp.
                        return Mock(st_mode=status.st_mode, st_mtime=1_800_000_000)
                return status

            with (
                patch.object(jetbrains, "quota_files", return_value=[path]),
                patch.object(Path, "stat", stat_then_replace),
            ):
                record = jetbrains.read()

            self.assertEqual(record["state"], "OK")
            self.assertEqual(record["meters"][0]["used"], 1.25)
            self.assertEqual(record["captured_at"], "2023-11-14T22:13:20+00:00")
            self.assertEqual(record["last_success_at"], record["captured_at"])

    def test_jetbrains_malformed_file_returns_schema_changed(self):
        decoder = json.JSONDecoder()
        decoder.scan_once = json.scanner.py_make_scanner(decoder)
        fixtures = {
            "XML encoding": b'<?xml version="1.0" encoding="unknown-fixture"?><application />',
            "deep quota JSON": (
                b'<application><option name="quotaInfo" value="'
                + b"[" * 2_000 + b"0" + b"]" * 2_000 + b'" /></application>'
            ),
        }
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "quota.xml"
            for case, content in fixtures.items():
                with (
                    self.subTest(case=case),
                    patch.object(jetbrains, "quota_files", return_value=[path]),
                    patch("json._default_decoder", decoder),
                ):
                    path.write_bytes(content)
                    self.assert_no_data(jetbrains.read())

    def test_zai_invalid_window_types_do_not_corrupt_snapshot(self):
        payload = {"data": {"limits": [
            {"type": "\ud800", "percentage": 99},
            {"type": [], "percentage": 99},
            {"type": " ", "percentage": 99},
            {"type": "TOKENS_LIMIT", "percentage": 27},
            {"type": "Équipe", "percentage": 0},
            {"percentage": 10},
        ]}}
        record, _ = read_keyed("zai", payload)
        json.dumps(record, ensure_ascii=False, allow_nan=False).encode("utf-8")
        self.assert_windows(record, [
            ("session", "5-hour session", "session", 27, None, 300, False),
            ("équipe", "Équipe", "other", 0, None, None, False),
            ("limit", "limit", "other", 10, None, None, False),
        ])

    def test_zai_oversized_reset_keeps_measured_quota(self):
        payload = {"data": {"limits": [
            {"type": "TOKENS_LIMIT", "percentage": 27, "nextResetTime": 10**400},
            {"type": "TIME_LIMIT", "percentage": 0, "nextResetTime": 1893456000},
        ]}}
        record, _ = read_keyed("zai", payload)
        self.assert_windows(record, [
            ("session", "5-hour session", "session", 27, None, 300, False),
            ("time_limit", "Tool calls (monthly)", "other", 0, MIDNIGHT, None, False),
        ])

    def test_zai_derived_percentage_saturates_without_overflow(self):
        for used, total, expected in (
            (1e308, 1, 100),
            (1e308, 1e-308, 100),
            (3, 12, 25),
            (0, 12, 0),
        ):
            with self.subTest(used=used, total=total):
                payload = {"data": {"limits": [
                    {"type": "TOKENS_LIMIT", "usage": total, "currentValue": used},
                ]}}
                record, _ = read_keyed("zai", payload)
                self.assert_windows(record, [
                    ("session", "5-hour session", "session", expected, None, 300, False),
                ])

    def test_zai_token_and_tool_call_windows(self):
        record, _ = read_keyed("zai", RESPONSES["zai"])
        self.assertIsNone(record["plan"])
        self.assert_windows(record, [
            ("session", "5-hour session", "session", 42, MIDNIGHT, 300, False),
            ("time_limit", "Tool calls (monthly)", "other", 15, None, None, False),
        ])
        record, _ = read_keyed("zai", {"success": True, "data": {"limits": [{"type": "TOKENS_LIMIT"}]}})
        self.assert_no_data(record)

    def test_zai_negative_percentage_uses_counters_or_skips_window(self):
        record, _ = read_keyed("zai", {"data": {"limits": [
            {"type": "TOKENS_LIMIT", "percentage": -10, "usage": 100, "currentValue": 25},
            {"type": "TIME_LIMIT", "percentage": -5},
            {"type": "MEASURED_ZERO", "percentage": 0, "usage": 100, "currentValue": 80},
        ]}})
        self.assertEqual(record["state"], "OK")
        self.assertEqual([(window["id"], window["used_percent"]) for window in record["windows"]],
                         [("session", 25), ("measured_zero", 0)])

    def test_zai_negative_counters_do_not_create_quota_percentages(self):
        record, _ = read_keyed("zai", {"data": {"limits": [
            {"type": "TOKENS_LIMIT", "usage": -10, "currentValue": -5},
            {"type": "TIME_LIMIT", "usage": 10, "currentValue": -1},
            {"type": "zero", "usage": 10, "currentValue": 0},
            {"type": "measured", "percentage": 42, "usage": -10, "currentValue": -5},
        ]}})
        self.assert_windows(record, [
            ("zero", "zero", "other", 0, None, None, False),
            ("measured", "measured", "other", 42, None, None, False),
        ])

    def test_deepseek_balances_and_missing_currency(self):
        record, _ = read_keyed("deepseek", RESPONSES["deepseek"])
        self.assertIsNone(record["plan"])
        self.assertEqual(record["windows"], [])
        self.assert_meters(record, [
            ("balance-usd-0", "USD balance", "USD", None, None, 7.25, None),
            ("balance-cny-1", "CNY balance", "CNY", None, None, 0, None),
        ])
        record, _ = read_keyed("deepseek", {"balance_infos": [{"total_balance": "7.25"}]})
        self.assert_no_data(record)

    def test_deepseek_invalid_currency_row_prevents_partial_balance(self):
        valid = {"currency": "USD", "total_balance": "7.25"}
        invalid = (
            {"currency": "CNY", "granted_balance": "0"},
            {"currency": "CNY", "total_balance": "unknown"},
            {"currency": "CNY", "total_balance": "Infinity"},
            {"currency": "CNY", "total_balance": True},
            {"currency": " ", "total_balance": "0"},
            {"currency": "\ud800", "total_balance": "0"},
        )
        for row in invalid:
            with self.subTest(row=row):
                record, _ = read_keyed("deepseek", {"balance_infos": [valid, row]})
                self.assert_no_data(record)

    def test_invalid_balance_payload_keeps_the_previous_measurement(self):
        cases = (
            ("deepseek", {"balance_infos": []}),
            ("deepseek", {"balance_infos": [
                {"currency": "USD", "total_balance": "901"}, {"currency": "CNY"},
            ]}),
            ("moonshot", {"data": {"cash_balance": 901}}),
            ("siliconflow", {"code": False, "data": {"totalBalance": 901}}),
            ("openrouter", {"data": {"unexpected": 901}}),
        )
        for provider, payload in cases:
            with self.subTest(provider=provider, payload=payload):
                valid = RESPONSES[provider]
                pages = (valid["key"], valid["credits"]) if provider == "openrouter" else (valid,)
                previous, _ = read_keyed(provider, *pages)
                result, _ = read_keyed(provider, payload, previous=previous)
                self.assertEqual(result["state"], "SCHEMA_CHANGED")
                self.assertTrue(result["stale"])
                for key in ("captured_at", "last_success_at", "meters"):
                    self.assertEqual(result[key], previous[key])
                self.assertEqual(previous["state"], "OK")
                self.assertFalse(previous["stale"])

    def test_moonshot_balance_and_missing_available_balance(self):
        record, _ = read_keyed("moonshot", RESPONSES["moonshot"])
        self.assertIsNone(record["plan"])
        self.assertEqual(record["windows"], [])
        self.assert_meters(record, [("balance", "Available balance", "USD", None, None, 12.5, None)])
        record, _ = read_keyed("moonshot", {"status": True, "data": {"cash_balance": 10}})
        self.assert_no_data(record)

    def test_siliconflow_total_balance_and_legacy_balance_field(self):
        record, _ = read_keyed("siliconflow", RESPONSES["siliconflow"])
        self.assertIsNone(record["plan"])
        self.assertEqual(record["windows"], [])
        self.assert_meters(record, [("balance", "Total balance", "CNY", None, None, 8.25, None)])
        record, _ = read_keyed("siliconflow", {"code": 20000, "data": {"balance": "0.00"}})
        self.assert_meters(record, [("balance", "Total balance", "CNY", None, None, 0, None)])
        record, _ = read_keyed("siliconflow", {"code": 20000, "data": {"chargeBalance": "1.25"}})
        self.assert_no_data(record)

    def test_siliconflow_boolean_code_is_not_success(self):
        for code, state in ((False, "SCHEMA_CHANGED"), (True, "SCHEMA_CHANGED"), (0, "OK")):
            with self.subTest(code=repr(code)):
                record, _ = read_keyed("siliconflow", {"code": code, "data": {"totalBalance": "0.00"}})
                if state == "OK":
                    self.assert_meters(record, [("balance", "Total balance", "CNY", None, None, 0, None)])
                else:
                    self.assert_no_data(record)

    def test_openrouter_uncapped_key_and_optional_credit_balance(self):
        payload = RESPONSES["openrouter"]
        record, urls = read_keyed("openrouter", payload["key"], payload["credits"])
        self.assertTrue(urls[0].endswith("/api/v1/key"))
        self.assertTrue(urls[1].endswith("/api/v1/credits"))
        self.assertIsNone(record["plan"])
        self.assertEqual(record["windows"], [])
        key_meter = ("key-usage", "API key usage", "USD", 2.5, None, None, None)
        self.assert_meters(record, [
            key_meter, ("account-credits", "Account credits", "USD", 7.25, 20, 12.75, None),
        ])
        record, _ = read_keyed("openrouter", payload["key"], {"data": {"total_credits": 20}})
        self.assert_meters(record, [key_meter])

    def test_admin_spend_totals_and_missing_buckets(self):
        for provider, total in (("openai_admin", 3.25), ("anthropic_admin", 1.625)):
            with self.subTest(provider=provider):
                record, _ = read_keyed(provider, RESPONSES[provider])
                self.assertIsNone(record["plan"])
                self.assertEqual(record["windows"], [])
                self.assert_meters(record, [("month-spend", "This month", "USD", total, None, None, None)])
                record, _ = read_keyed(provider, {"has_more": False})
                self.assert_no_data(record)

    def test_admin_invalid_cost_rows_do_not_publish_a_partial_month_total(self):
        for provider in ("openai_admin", "anthropic_admin"):
            first = {**RESPONSES[provider], "has_more": True, "next_page": "second"}
            invalid_buckets = (None, {}, {"results": [{}]}, {"results": [None]},
                               {"results": [{"amount": True}]})
            for bucket in invalid_buckets:
                with self.subTest(provider=provider, bucket=bucket):
                    record, urls = read_keyed(provider, first, {"data": [bucket], "has_more": False})
                    self.assertEqual(len(urls), 2)
                    self.assert_no_data(record)

    def test_admin_spend_accepts_empty_buckets_zero_and_negative_adjustments(self):
        for provider, amount in (("openai_admin", lambda n: {"value": n}),
                                 ("anthropic_admin", lambda n: str(n * 100))):
            with self.subTest(provider=provider):
                cursor = "page-é+2"
                first = {"data": [{"results": []}], "has_more": True, "next_page": cursor}
                second = {"data": [{"results": [{"amount": amount(0)}, {"amount": amount(-2)}]}], "has_more": False}
                record, urls = read_keyed(provider, first, second)
                self.assertEqual(parse_qs(urlsplit(urls[1]).query)["page"], [cursor])
                self.assert_meters(record, [("month-spend", "This month", "USD", -2, None, None, None)])

    def test_admin_spend_checks_currency_on_later_pages(self):
        for provider in ("openai_admin", "anthropic_admin"):
            first = {**RESPONSES[provider], "has_more": True, "next_page": "second"}
            for currency, expected in (("EUR", None), (None, None), ("usd", 2), ("USD", 2)):
                with self.subTest(provider=provider, currency=currency):
                    row = ({"amount": {"value": 2, "currency": currency}}
                           if provider == "openai_admin" else {"amount": "200", "currency": currency})
                    record, urls = read_keyed(provider, first, {"data": [{"results": [row]}], "has_more": False})
                    self.assertEqual(len(urls), 2)
                    if expected is None:
                        self.assert_no_data(record)
                    else:
                        previous = 3.25 if provider == "openai_admin" else 1.625
                        self.assert_meters(record, [
                            ("month-spend", "This month", "USD", previous + expected, None, None, None),
                        ])

    def test_admin_spend_keeps_last_complete_total_on_malformed_later_page(self):
        for provider in ("openai_admin", "anthropic_admin"):
            module = PROVIDERS[provider]
            complete = RESPONSES[provider]
            partial_page = dict(complete, data=complete["data"] * 2, has_more=True, next_page="next")
            malformed_page = {"data": [{"results": [{}]}], "has_more": False}
            previous, _ = read_keyed(provider, complete)
            self.assertEqual(previous["state"], "OK")
            with (self.subTest(provider=provider),
                  patch.object(module, "api_key", return_value="fixture"),
                  patch.object(module, "get_json", side_effect=map(http_reply, [partial_page, malformed_page])) as request):
                result = module.read(previous)
                self.assertEqual(request.call_count, 2)
                self.assertEqual(result["state"], "SCHEMA_CHANGED")
                self.assertTrue(result["stale"])
                self.assertEqual(result["meters"], previous["meters"])
                self.assertEqual(result["captured_at"], previous["captured_at"])
                self.assertEqual(result["last_success_at"], previous["last_success_at"])

    def test_admin_spend_keeps_last_completed_total_across_utc_month_boundary(self):
        before = datetime(2026, 11, 30, 23, 59, tzinfo=timezone.utc)
        after = datetime(2026, 12, 1, 0, 1, tzinfo=timezone.utc)
        for provider in ("openai_admin", "anthropic_admin"):
            module = PROVIDERS[provider]
            for completed_at in (before, after):
                with (self.subTest(provider=provider, completed_at=completed_at),
                      patch.object(module, "datetime") as clock,
                      patch.object(costs, "iso_now", return_value=completed_at.isoformat())):
                    clock.now.return_value = before
                    previous, _ = read_keyed(provider, RESPONSES[provider])
                    self.assertEqual(previous["state"], "OK")
                    self.assertEqual(previous["captured_at"], completed_at.isoformat())
                    self.assertEqual(previous["last_success_at"], completed_at.isoformat())

                    clock.now.return_value = after
                    result, _ = read_keyed(provider, None, previous=previous)
                    self.assertEqual(result["state"], "SCHEMA_CHANGED")
                    self.assertTrue(result["stale"])
                    for field in ("meters", "captured_at", "last_success_at"):
                        self.assertEqual(result[field], previous[field])

    def test_admin_spend_rejects_replayed_pages_before_requesting_them(self):
        for provider in ("openai_admin", "anthropic_admin"):
            with self.subTest(provider=provider):
                final = RESPONSES[provider]
                pages = [dict(final, has_more=True, next_page=cursor)
                         for cursor in ("second", "third", "second")]
                record, urls = read_keyed(provider, *pages, final)
                requested = [parse_qs(urlsplit(url).query).get("page") for url in urls]
                self.assertEqual(requested, [None, ["second"], ["third"]])
                self.assert_no_data(record)

    def test_admin_spend_rejects_malformed_pagination_metadata(self):
        for provider in ("openai_admin", "anthropic_admin"):
            final = RESPONSES[provider]
            first = dict(final, has_more=True, next_page="second")
            for metadata in ({"has_more": "true"}, {"has_more": None},
                             {"has_more": True, "next_page": "\ud800"}):
                with self.subTest(provider=provider, metadata=metadata):
                    record, urls = read_keyed(provider, first, {**final, **metadata}, final)
                    self.assertEqual(len(urls), 2)
                    self.assert_no_data(record)

    def test_admin_spend_rejects_cursor_without_pagination_flag(self):
        for provider in ("openai_admin", "anthropic_admin"):
            with self.subTest(provider=provider):
                final = RESPONSES[provider]
                first = dict(final, has_more=True, next_page="second")
                ambiguous = dict(final, next_page="third")
                ambiguous.pop("has_more", None)
                record, urls = read_keyed(provider, first, ambiguous, final)
                self.assertEqual(len(urls), 2)
                self.assert_no_data(record)

                record, _ = read_keyed(provider, dict(ambiguous, has_more=False))
                self.assertEqual(record["state"], "OK")
