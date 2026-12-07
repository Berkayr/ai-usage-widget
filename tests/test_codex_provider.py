import json
import unittest
from datetime import datetime, timedelta, timezone
from types import SimpleNamespace
from unittest.mock import patch

from quotacore import codex_history
from quotacore.providers import codex


NOW = datetime(2026, 10, 20, 12, tzinfo=timezone.utc)
QUOTA = {"rateLimits": {"primary": {"usedPercent": 5}}}


class CodexProviderTests(unittest.TestCase):
    def setUp(self):
        self.enter_patch(codex, "detect", return_value=True)
        self.exchange = self.enter_patch(codex, "_exchange", return_value=(QUOTA, None))
        self.settings = {}
        self.enter_patch(codex, "load_config", return_value={"providers": {"codex": self.settings}})
        self.clock = self.enter_patch(codex, "datetime", wraps=datetime)
        self.clock.now.return_value = NOW

    def enter_patch(self, module, name, **kwargs):
        patcher = patch.object(module, name, **kwargs)
        self.addCleanup(patcher.stop)
        return patcher.start()

    def test_empty_windows_comspec_uses_default_command_interpreter(self):
        exe = r"C:\Program Files\nodejs\codex.CMD"
        with patch.object(codex, "os", SimpleNamespace(name="nt", environ={"COMSPEC": ""})):
            self.assertEqual(codex._command(exe), f'"cmd.exe" /d /s /c ""{exe}" app-server"')

    def test_nonfinite_window_duration_preserves_valid_usage(self):
        quota = json.loads('{"rateLimits":{"primary":{"usedPercent":12,"windowDurationMins":1e400}}}')
        self.exchange.return_value = quota, None
        record = codex.read()
        self.assertEqual(record["state"], "OK")
        self.assertEqual(record["windows"][0]["used_percent"], 12)
        self.assertIsNone(record["windows"][0]["window_minutes"])

    def test_negative_window_duration_does_not_classify_it_as_session(self):
        quota = {"rateLimits": {"primary": {"usedPercent": 12, "windowDurationMins": -5}}}
        self.exchange.return_value = quota, None
        window = codex.read()["windows"][0]
        self.assertEqual(window["used_percent"], 12)
        self.assertIsNone(window["window_minutes"])
        self.assertEqual(window["kind"], "other")

    def test_negative_summary_counters_are_unknown_and_zero_is_preserved(self):
        summary = {"lifetimeTokens": -1, "peakDailyTokens": 0,
                   "currentStreakDays": -3, "longestStreakDays": True}
        self.exchange.return_value = QUOTA, {"summary": summary}
        self.assertEqual(codex.read()["history"]["summary"], {
            "lifetime_tokens": None, "peak_daily_tokens": 0,
            "current_streak_days": None, "longest_streak_days": None,
        })

    def test_account_history_uses_utc_day_in_live_and_cached_data(self):
        class LocalTime(datetime):
            def astimezone(self, tz=None):
                return super().astimezone(local_zone if tz is None else tz)

        self.clock.now.return_value = LocalTime(2026, 10, 20, 10, 30, tzinfo=timezone.utc)
        today = {"date": "2026-10-20", "tokens": 9}
        future = {"date": "2026-10-21", "tokens": 100}
        for offset in (-12, 0, 14):
            with self.subTest(utc_offset_hours=offset):
                local_zone = timezone(timedelta(hours=offset))
                self.exchange.return_value = QUOTA, {"dailyUsageBuckets": [
                    {"startDate": row["date"], "tokens": row["tokens"]} for row in (today, future)
                ]}
                live = codex.read()
                self.assertEqual(live["history"]["daily"], [today])
                live["history"]["daily"].append(future)
                self.exchange.return_value = QUOTA, None
                self.assertEqual(codex.read(live)["history"]["daily"], [today])

    def test_corrupt_local_history_cache_is_recomputed(self):
        self.settings["local_history"] = True
        local = {"computed_at": NOW.astimezone().isoformat(), "today_hourly": None, "daily": []}
        local["timezone_key"] = codex_history.local_timezone_key()
        scan = self.enter_patch(codex_history, "codex_local_history", return_value=local)
        for history in ([], ["legacy"], {"local": {**local, "daily": [None]}},
                        {"local": {**local, "daily": [{"date": NOW.date().isoformat(), "tokens": 10**400}]}},
                        {"local": {**local, "today_hourly": [10**400] + [0] * 23}},
                        {"local": {**local, "computed_at": "0001-01-01T00:00:00+01:00"}}):
            with self.subTest(history=history):
                scan.reset_mock()
                record = codex.read({"history": history})
                self.assertEqual(record["state"], "OK")
                self.assertEqual(record["history"]["local"], local)
                scan.assert_called_once()

    def test_stale_quota_survives_malformed_account_history_rows(self):
        self.exchange.side_effect = OSError
        day = {"date": NOW.date().isoformat(), "tokens": 9}
        prev = {"windows": [{"id": "primary", "used_percent": 6}], "captured_at": NOW.isoformat(),
                "history": {"scope": "account", "daily": [day, None, {"date": 10}, dict(day, tokens=10**400)],
                            "summary": {"lifetime_tokens": 10**400, "peak_daily_tokens": 9}}}
        record = codex.read(prev)
        self.assertEqual(record["state"], "STALE")
        self.assertEqual(record["windows"], prev["windows"])
        self.assertEqual(record["captured_at"], prev["captured_at"])
        self.assertEqual(record["history"]["daily"], [day])
        self.assertIsNone(record["history"]["summary"]["lifetime_tokens"])
        self.assertEqual(record["history"]["summary"]["peak_daily_tokens"], 9)
        self.assertEqual(len(prev["history"]["daily"]), 4)

    def test_fresh_local_cache_avoids_rescan_and_future_cache_is_refreshed(self):
        self.settings["local_history"] = True
        local = {"computed_at": NOW.astimezone().isoformat(), "today_hourly": None, "daily": []}
        refreshed = {**local, "timezone_key": codex_history.local_timezone_key()}
        scan = self.enter_patch(codex_history, "codex_local_history", return_value=refreshed)
        self.assertEqual(codex.read({"history": {"local": refreshed}})["history"]["local"], refreshed)
        scan.assert_not_called()
        future = {**refreshed, "computed_at": NOW.replace(minute=1).isoformat()}
        for stale in (local, future):
            with self.subTest(stale=stale):
                scan.reset_mock()
                self.assertEqual(codex.read({"history": {"local": stale}})["history"]["local"], refreshed)
                scan.assert_called_once()

    def test_snake_case_windows_reserve_main_pool_for_primary_limits(self):
        payload = {"rate_limits": {"limit_id": "baseline", "plan_type": "sample",
                                   "primary": {"used_percent": 0, "window_duration_mins": 300}},
                   "rate_limits_by_limit_id": {
                       "baseline": {"primary": {"used_percent": 70}},
                       "main": {"limit_name": "Alternative", "primary": {"used_percent": 9}},
                   }}
        windows, plan = codex.windows_from_response(payload)
        self.assertEqual(plan, "sample")
        self.assertEqual([(w["id"], w["pool"]["id"], w["used_percent"]) for w in windows],
                         [("primary", "main", 0), ("main-primary", "alternative", 9)])
        self.assertEqual(windows[0]["kind"], "session")
        self.assertTrue(windows[1]["hidden_by_default"])

    @unittest.skip("Unique pool IDs need a compatibility decision for saved visibility settings")
    def test_distinct_limit_ids_keep_separate_pools_after_slug_collision(self):
        payload = {**QUOTA, "rateLimitsByLimitId": {
            "example-fast": {"primary": {"usedPercent": 9}},
            "example_fast": {"primary": {"usedPercent": 70}},
        }}
        windows, _ = codex.windows_from_response(payload)
        extras = [w for w in windows if w["pool"]["id"] != "main"]
        self.assertEqual(len(extras), 2)
        self.assertEqual(len({w["pool"]["id"] for w in extras}), 2)

    def test_oversize_integer_does_not_prevent_valid_codex_window(self):
        self.exchange.return_value = {"rateLimits": {
            "primary": {"usedPercent": 5}, "secondary": {"usedPercent": 10**400},
        }}, None
        record = codex.read()
        self.assertEqual(record["state"], "OK")
        self.assertEqual(record["windows"][0]["used_percent"], 5)
