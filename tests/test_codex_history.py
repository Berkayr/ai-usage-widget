import json
import os
import shutil
import sys
import tempfile
import time
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest.mock import Mock, patch

from quotacore.codex_history import codex_local_history, local_timezone_key
from quotacore.providers import codex

FIXTURES = Path(__file__).parent / "fixtures" / "codex-history"
NOW = datetime(2026, 11, 30, 15, tzinfo=timezone.utc)


class CodexHistoryTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name)
        self.custom = self.home / "custom"
        # The rollout fixtures expect UTC timestamps to fall on the same local calendar day.
        env = patch.dict(os.environ, {
            "CODEX_HOME": str(self.custom), "QUOTACORE_HOME": temp.name, "TZ": "UTC",
        })
        if hasattr(time, "tzset"):
            self.addCleanup(time.tzset)
        env.start()
        self.addCleanup(env.stop)
        if hasattr(time, "tzset"):
            time.tzset()
        home = patch.object(Path, "home", return_value=self.home)
        home.start()
        self.addCleanup(home.stop)
        clock = patch.object(codex, "datetime", wraps=datetime)
        clock.start().now.return_value = NOW
        self.addCleanup(clock.stop)

    def place(self, root, name):
        root.mkdir(parents=True, exist_ok=True)
        path = shutil.copyfile(FIXTURES / name, root / name)
        os.utime(path, (NOW.timestamp(), NOW.timestamp()))

    def allow_history(self):
        from quotacore.__main__ import main
        main(["local-history", "on", "--provider", "codex"])

    def test_logs_fill_sparse_six_month_window_and_deduplicate_home_copies(self):
        self.place(self.custom / "sessions" / "2026" / "11" / "30", "rollout-exec.jsonl")
        self.place(self.home / ".codex" / "sessions", "rollout-exec.jsonl")
        self.place(self.home / ".codex" / "archived_sessions", "rollout-interactive.jsonl")
        result = codex_local_history(NOW)
        self.assertEqual([(d["date"], d["tokens"]) for d in result["daily"]], [
            ("2026-06-04", 20), ("2026-11-29", 30), ("2026-11-30", 180),
        ])
        self.assertEqual(sum(result["today_hourly"]), 180)
        self.assertEqual([row["source"] for row in result["daily"]], ["local"] * 3)

    def test_read_prefers_account_buckets_and_keeps_local_fallback_independent(self):
        self.allow_history()
        self.place(self.custom / "sessions", "rollout-interactive.jsonl")
        quota = {"rateLimits": {"primary": {"usedPercent": 4}}}
        with patch.object(codex, "detect", return_value=True), patch.object(codex, "_exchange") as exchange:
            exchange.return_value = quota, {"dailyUsageBuckets": [{"startDate": "2026-11-29", "tokens": 90}]}
            prev = codex.read()
            self.assertEqual(prev["state"], "OK")
            history = prev["history"]
            self.assertEqual(history["daily"][-2:], [
                {"date": "2026-11-29", "tokens": 90},
                {"date": "2026-11-30", "tokens": 50, "source": "local", "partial": True},
            ])
            self.assertEqual(sum(history["today_hourly"]), 50)
            exchange.return_value = quota, {"dailyUsageBuckets": [{"startDate": "2026-11-30", "tokens": 0}]}
            updated = codex.read(prev)["history"]
            self.assertEqual(updated["daily"][-1], {"date": "2026-11-30", "tokens": 0})
            self.assertIsNone(updated["today_hourly"])
            self.assertEqual(updated["daily"][-2]["tokens"], 30)

    @unittest.skipUnless(hasattr(time, "tzset"), "requires POSIX timezone switching")
    def test_timezone_change_rebuckets_recent_codex_history(self):
        self.allow_history()
        root = self.custom / "sessions"
        root.mkdir(parents=True)
        path = root / "rollout-timezone.jsonl"
        for start, end, stamp, first_zone, next_zone, hour in (
            ("12-06T10:02", "12-06T10:04", "12-06T10:00", "UTC", "CET-1", 11),
            ("12-06T23:56", "12-06T23:58", "12-06T23:55", "UTC", "CET-1", 0),
            ("10-25T00:58", "10-25T01:02", "10-25T00:55",
             "CET-1CEST,M3.5.0,M10.5.0/3", "CET-1CEST,M3.5.0,M10.5.0/3", 2),
            ("07-10T12:02", "07-10T12:04", "03-15T04:30",
             "EST5EDT,M4.1.0,M10.5.0", "EST5EDT,M3.2.0,M11.1.0", None),
        ):
            with self.subTest(stamp=stamp, first_zone=first_zone, next_zone=next_zone):
                start, end, stamp = (datetime.fromisoformat(f"2026-{value}+00:00")
                                     for value in (start, end, stamp))
                event = {"type": "event_msg", "timestamp": stamp.isoformat(), "payload": {
                    "type": "token_count", "info": {"total_token_usage": {"total_tokens": 37}},
                }}
                path.write_text(json.dumps(event) + "\n", encoding="utf-8")
                os.utime(path, (start.timestamp(), start.timestamp()))
                os.environ["TZ"] = first_zone
                time.tzset()
                with patch.object(codex, "datetime", wraps=datetime) as clock:
                    clock.now.return_value = start
                    before = codex._with_history({}, None, {})["history"]
                    os.environ["TZ"] = next_zone
                    time.tzset()
                    clock.now.return_value = end
                    after = codex._with_history({}, None, before)["history"]
                    cold = codex._with_history({}, None, {})["history"]
                self.assertEqual(after["daily"], cold["daily"])
                self.assertEqual(after["today_hourly"], cold["today_hourly"])
                if hour is not None:
                    self.assertEqual(after["today_hourly"][hour], 37)
                if first_zone == next_zone:
                    self.assertIs(after["local"], before["local"])

    def test_missing_sources_do_not_create_a_zero_bucket(self):
        self.allow_history()
        with patch.object(codex, "detect", return_value=True), patch.object(codex, "_exchange", side_effect=OSError):
            record = codex.read()
        self.assertEqual(record["state"], "SOURCE_UNAVAILABLE")
        history = record["history"]
        self.assertEqual(history["scope"], "local")
        self.assertEqual(history["daily"], [])
        self.assertIsNone(history["today_hourly"])

    def test_unwritable_recent_local_history_is_recomputed_before_snapshot_write(self):
        from quotacore.__main__ import write_snapshot

        config = {"providers": {"codex": {"enabled": True, "local_history": True}}}
        (self.home / "config.json").write_text(json.dumps(config), encoding="utf-8")
        self.place(self.custom / "sessions", "rollout-interactive.jsonl")
        quota = {"rateLimits": {"primary": {"usedPercent": 4}}}
        path = self.home / "snapshot.json"
        for bad_value in ("\ud800", float("inf"), float("nan")):
            with self.subTest(bad_value=bad_value):
                local = {"computed_at": NOW.isoformat(), "today_hourly": [0] * 24,
                         "daily": [{"date": NOW.date().isoformat(), "tokens": 99, "source": bad_value}]}
                prior = {"providers": [{"id": "codex", "history": {"local": local}}]}
                path.write_text(json.dumps(prior), encoding="utf-8")
                with (patch.object(codex, "detect", return_value=True),
                      patch.object(codex, "_exchange", return_value=(quota, None))):
                    write_snapshot()
                saved = next(row for row in json.loads(path.read_text(encoding="utf-8"))["providers"]
                             if row["id"] == "codex")
                self.assertEqual(saved["windows"][0]["used_percent"], 4)
                self.assertEqual(saved["history"]["local"], codex_local_history(NOW))
                self.assertEqual(sum(saved["history"]["today_hourly"]), 50)

    def test_rollout_summary_keeps_zero_and_excludes_private_fields(self):
        root = self.custom / "sessions"
        root.mkdir(parents=True)
        path = root / "rollout-private.jsonl"
        stamp = "2026-11-30T12:00:00Z"
        rows = [
            {"type": "session_meta", "payload": {"cwd": "/sample/private-workspace"}},
            {"type": "event_msg", "payload": {"type": "token_count", "info": {
                "total_token_usage": {"total_tokens": 99},
            }}},
            {"type": "event_msg", "timestamp": stamp, "payload": {
                "type": "token_count", "info": {"total_token_usage": {"total_tokens": -3}},
            }},
            {"type": "event_msg", "timestamp": stamp, "payload": {
                "type": "token_count", "info": {"total_token_usage": {"total_tokens": 0}},
                "email": "fixture@example.invalid", "prompt": "fixture private prompt",
            }},
        ]
        path.write_text("\n".join(map(json.dumps, rows)), encoding="utf-8")
        os.utime(path, (NOW.timestamp(), NOW.timestamp()))

        result = codex_local_history(NOW)
        self.assertEqual(result, {
            "computed_at": NOW.astimezone().isoformat(),
            "timezone_key": local_timezone_key(),
            "daily": [{"date": NOW.astimezone().date().isoformat(), "tokens": 0,
                       "source": "local", "partial": True}],
            "today_hourly": [0] * 24,
        })

    def test_future_event_does_not_advance_the_cumulative_counter(self):
        root = self.custom / "sessions"
        root.mkdir(parents=True)
        path = root / "rollout-clock-skew.jsonl"
        samples = [
            (NOW - timedelta(days=181), 100),
            (NOW - timedelta(minutes=2), 110),
            (NOW + timedelta(days=1), 500),
            (NOW - timedelta(minutes=1), 130),
        ]
        rows = [{"type": "event_msg", "timestamp": stamp.isoformat(), "payload": {
            "type": "token_count", "info": {"total_token_usage": {"total_tokens": total}},
        }} for stamp, total in samples]
        path.write_text("\n".join(map(json.dumps, rows)), encoding="utf-8")
        os.utime(path, (NOW.timestamp(), NOW.timestamp()))

        result = codex_local_history(NOW)
        self.assertEqual([row["tokens"] for row in result["daily"]], [30])
        self.assertEqual(sum(result["today_hourly"]), 30)

    def test_unconvertible_timestamp_does_not_drop_later_token_events(self):
        root = self.custom / "sessions"
        root.mkdir(parents=True)
        path = root / "rollout-clock-error.jsonl"
        invalid = (NOW - timedelta(minutes=1)).isoformat()
        samples = [(NOW.isoformat(), 10), (invalid, 500), (NOW.isoformat(), 30)]
        events = [{"type": "event_msg", "timestamp": stamp, "payload": {
            "type": "token_count", "info": {"total_token_usage": {"total_tokens": total}},
        }} for stamp, total in samples]
        path.write_text("\n".join(map(json.dumps, events)), encoding="utf-8")
        os.utime(path, (NOW.timestamp(), NOW.timestamp()))

        def parse(stamp):
            if stamp == invalid:
                return Mock(astimezone=Mock(side_effect=OSError("unrepresentable time")))
            return datetime.fromisoformat(stamp)

        with patch("quotacore.codex_history.datetime", wraps=datetime) as clock:
            clock.fromisoformat.side_effect = parse
            result = codex_local_history(NOW)
        self.assertEqual([row["tokens"] for row in result["daily"]], [30])
        self.assertEqual(sum(result["today_hourly"]), 30)

    def test_oversized_rollout_counter_does_not_hide_valid_usage(self):
        root = self.custom / "sessions"
        root.mkdir(parents=True)
        path = root / "rollout-oversized.jsonl"
        samples = ((10, "total_token_usage"), (10**400, "total_token_usage"),
                   (10**400, "last_token_usage"), (30, "total_token_usage"))
        events = [{"type": "event_msg", "timestamp": NOW.isoformat(), "payload": {
            "type": "token_count", "info": {field: {"total_tokens": total}},
        }} for total, field in samples]
        path.write_text("\n".join(map(json.dumps, events)), encoding="utf-8")
        os.utime(path, (NOW.timestamp(), NOW.timestamp()))

        result = codex_local_history(NOW)
        self.assertEqual([row["tokens"] for row in result["daily"]], [30])
        self.assertEqual(sum(result["today_hourly"]), 30)

    def test_oversized_account_counter_does_not_hide_valid_quota_and_day(self):
        quota = {"rateLimits": {"primary": {"usedPercent": 4}}}
        today = NOW.date().isoformat()
        usage = {
            "summary": {"lifetimeTokens": 10**400, "peakDailyTokens": 30},
            "dailyUsageBuckets": [{"startDate": today, "tokens": 30},
                                  {"startDate": today, "tokens": 10**400}],
        }
        with patch.object(codex, "detect", return_value=True), \
             patch.object(codex, "_exchange", return_value=(quota, usage)):
            record = codex.read()
        self.assertEqual(record["windows"][0]["used_percent"], 4)
        self.assertEqual(record["history"]["daily"], [{"date": today, "tokens": 30}])
        self.assertIsNone(record["history"]["summary"]["lifetime_tokens"])
        self.assertEqual(record["history"]["summary"]["peak_daily_tokens"], 30)

    def test_deeply_nested_json_does_not_hide_valid_token_events(self):
        root = self.custom / "sessions"
        root.mkdir(parents=True)
        path = root / "rollout-nested.jsonl"
        depth = sys.getrecursionlimit() + 100
        events = [json.dumps({
            "type": "event_msg", "timestamp": NOW.isoformat(), "payload": {
                "type": "token_count", "info": {"total_token_usage": {"total_tokens": total}},
            },
        }) for total in (10, 30)]
        nested = '{"type":"token_count","nested":' + "[" * depth + "0" + "]" * depth + "}"
        path.write_text("\n".join((events[0], nested, events[1])), encoding="utf-8")
        os.utime(path, (NOW.timestamp(), NOW.timestamp()))

        result = codex_local_history(NOW)
        self.assertEqual([row["tokens"] for row in result["daily"]], [30])
        self.assertEqual(sum(result["today_hourly"]), 30)

    def test_default_off_and_revocation_never_open_rollouts(self):
        from quotacore.__main__ import main

        root = self.custom / "sessions"
        self.place(root, "rollout-interactive.jsonl")
        opened = []
        original_open = os.open

        def track_open(path, *args, **kwargs):
            if Path(path).name.startswith("rollout-"):
                opened.append(Path(path))
            return original_open(path, *args, **kwargs)

        quota = {"rateLimits": {"primary": {"usedPercent": 4}}}
        usage = {"dailyUsageBuckets": [{"startDate": "2026-11-29", "tokens": 90}]}
        with (patch.object(codex, "detect", return_value=True),
              patch.object(codex, "_exchange", return_value=(quota, usage)) as exchange,
              patch.object(os, "open", track_open)):
            baseline = codex.read()["history"]
            self.assertEqual(baseline["daily"], [{"date": "2026-11-29", "tokens": 90}])
            self.assertEqual(opened, [])
            self.allow_history()
            prev = codex.read()
            self.assertEqual(opened, [root / "rollout-interactive.jsonl"])
            self.assertIn("local", prev["history"])

            main(["local-history", "off", "--provider", "codex"])
            exchange.side_effect = OSError
            self.assertEqual(codex.read(prev)["history"], baseline)
            self.assertEqual(opened, [root / "rollout-interactive.jsonl"])

    def write_rollout(self, rows):
        root = self.custom / "sessions"
        root.mkdir(parents=True)
        path = root / "rollout-test.jsonl"
        path.write_bytes(b"\n".join(rows))
        os.utime(path, (NOW.timestamp(), NOW.timestamp()))

    @staticmethod
    def token_event(stamp, total):
        return json.dumps({
            "timestamp": stamp, "type": "event_msg",
            "payload": {"type": "token_count", "info": {"total_token_usage": {"total_tokens": total}}},
        }).encode("utf-8")

    @unittest.skipUnless(hasattr(os, "mkfifo"), "requires named pipes")
    def test_rollout_replaced_by_fifo_does_not_block_usage_history(self):
        self.place(self.custom / "sessions", "rollout-interactive.jsonl")
        replaced = self.custom / "sessions" / "rollout-replaced.jsonl"
        replaced.touch()
        os.utime(replaced, (NOW.timestamp(), NOW.timestamp()))
        path_stat, path_open, os_open = Path.stat, Path.open, os.open

        def stat_then_replace(path, *args, **kwargs):
            status = path_stat(path, *args, **kwargs)
            if path == replaced:
                path.unlink()
                os.mkfifo(path)
            return status

        def guard_path_open(path, *args, **kwargs):
            self.assertNotEqual(path, replaced, "Path.open would wait for a pipe writer")
            return path_open(path, *args, **kwargs)

        def guard_os_open(path, flags, *args, **kwargs):
            if Path(path) == replaced:
                self.assertTrue(flags & os.O_NONBLOCK)
            return os_open(path, flags, *args, **kwargs)

        with (patch.object(Path, "stat", stat_then_replace),
              patch.object(Path, "open", guard_path_open),
              patch.object(os, "open", guard_os_open)):
            result = codex_local_history(NOW)
        self.assertEqual(sum(result["today_hourly"]), 50)

    def test_pre_window_event_still_sets_the_cumulative_baseline(self):
        self.write_rollout([
            self.token_event("2026-01-01T12:00:00Z", 500),
            self.token_event("2026-11-30T14:00:00Z", 525),
        ])
        result = codex_local_history(NOW)
        self.assertEqual([row["tokens"] for row in result["daily"]], [25])

    def test_backed_up_rollout_is_counted_if_preferred_copy_disappears(self):
        from quotacore.codex_history import _open_usage_log

        name = "rollout-interactive.jsonl"
        self.place(self.custom / "sessions", name)
        self.place(self.home / ".codex" / "archived_sessions", name)
        preferred = self.custom / "sessions" / name
        with preferred.open("ab") as handle:
            handle.write(b"\n")
        os.utime(preferred, (NOW.timestamp(), NOW.timestamp()))
        archived = self.home / ".codex" / "archived_sessions" / name

        def open_after_move(path):
            if path == preferred:
                preferred.unlink()
            return _open_usage_log(path)

        with patch("quotacore.codex_history._open_usage_log", side_effect=open_after_move) as opened:
            result = codex_local_history(NOW)
        self.assertEqual([call.args[0] for call in opened.call_args_list], [preferred, archived])
        self.assertEqual(sum(result["today_hourly"]), 50)

    def test_backed_up_rollout_is_counted_if_preferred_copy_has_no_token_events(self):
        name = "rollout-interactive.jsonl"
        archive = self.home / ".codex" / "archived_sessions"
        self.place(archive, name)
        self.place(self.custom / "sessions", name)
        preferred = self.custom / "sessions" / name
        size = (archive / name).stat().st_size
        preferred.write_bytes(b'{"type":"session_meta"}'.ljust(size + 1) + b"\n")
        os.utime(preferred, (NOW.timestamp(), NOW.timestamp()))

        result = codex_local_history(NOW)
        self.assertEqual(sum(result["today_hourly"]), 50)

    def test_quota_refresh_without_usage_keeps_saved_account_history(self):
        from quotacore.__main__ import main, write_snapshot
        from quotacore.paths import data_path, edit_config

        self.allow_history()
        self.place(self.custom / "sessions", "rollout-interactive.jsonl")
        with edit_config() as config:
            config["initialized"] = True
            config["providers"]["codex"]["enabled"] = True

        def exchange_result(percent, tokens):
            quota = {"rateLimits": {"primary": {"usedPercent": percent}}}
            usage = None if tokens is None else {
                "dailyUsageBuckets": [{"startDate": "2026-11-29", "tokens": tokens}],
                "summary": {"lifetimeTokens": tokens},
            }
            return quota, usage

        path = data_path("snapshot.json")
        replies = [exchange_result(5, 9), exchange_result(10, None), exchange_result(15, 12)]
        with (patch.object(codex, "detect", return_value=True),
              patch.object(codex, "_exchange", side_effect=replies)):
            for percent, tokens in ((5, 9), (10, 9), (15, 12)):
                with self.subTest(percent=percent):
                    if percent == 10:
                        main(["local-history", "off", "--provider", "codex"])
                    write_snapshot()
                    saved = json.loads(path.read_text(encoding="utf-8"))
                    record = next(row for row in saved["providers"] if row["id"] == "codex")
                    self.assertEqual(record["state"], "OK")
                    self.assertEqual(record["windows"][0]["used_percent"], percent)
                    history = record.get("history", {})
                    account_row = {"date": "2026-11-29", "tokens": tokens}
                    self.assertEqual(history.get("scope"), "account")
                    self.assertEqual(history["summary"]["lifetime_tokens"], tokens)
                    if percent == 5:
                        self.assertIn(account_row, history["daily"])
                        self.assertTrue(any(row.get("source") == "local" for row in history["daily"]))
                    else:
                        self.assertEqual(history["daily"], [account_row])
                        self.assertNotIn("local", history)

    def test_unusable_usage_reply_keeps_saved_account_history(self):
        quota = {"rateLimits": {"primary": {"usedPercent": 18}}}
        saved = {"history": {
            "scope": "account", "summary": {"lifetime_tokens": 9},
            "daily": [{"date": "2026-11-29", "tokens": 9}],
        }}
        cases = (
            ({}, 9),
            ({"summary": {"lifetimeTokens": False},
              "dailyUsageBuckets": [{"startDate": "2026-11-29", "tokens": -1}]}, 9),
            ({"summary": {"lifetimeTokens": 0},
              "dailyUsageBuckets": [{"startDate": "2026-11-29", "tokens": 0}]}, 0),
        )
        for usage, tokens in cases:
            with (self.subTest(usage=usage),
                  patch.object(codex, "detect", return_value=True),
                  patch.object(codex, "_exchange", return_value=(quota, usage))):
                record = codex.read(saved)
                self.assertEqual(record["state"], "OK")
                self.assertEqual(record["windows"][0]["used_percent"], 18)
                history = record["history"]
                self.assertEqual(history["scope"], "account")
                self.assertEqual(history["summary"]["lifetime_tokens"], tokens)
                self.assertEqual(history["daily"], [{"date": "2026-11-29", "tokens": tokens}])

    def test_corrupt_account_cache_preserves_stale_quota_and_valid_days(self):
        valid = {"date": "2026-11-29", "tokens": 90}
        previous = {"windows": [{"used_percent": 4}], "history": {
            "scope": "account", "daily": [None, {"date": 123, "tokens": 50}, valid,
                                          {"date": "2026-11-2", "tokens": 50},
                                          {"date": "2026-11-28", "tokens": -1},
                                          {"date": "2026-11-27", "tokens": 10 ** 400}],
        }}
        with (patch.object(codex, "detect", return_value=True),
              patch.object(codex, "_exchange", side_effect=OSError)):
            record = codex.read(previous)
        self.assertEqual(record["state"], "STALE")
        self.assertEqual(record["windows"], previous["windows"])
        self.assertEqual(record["history"]["daily"], [valid])

    def test_corrupt_cached_account_metadata_does_not_block_snapshot_write(self):
        from quotacore.__main__ import write_snapshot
        from quotacore.paths import data_path, edit_config

        with edit_config() as config:
            config["initialized"] = True
            config["providers"]["codex"]["enabled"] = True
        path = data_path("snapshot.json")
        day = {"date": "2026-11-29", "tokens": 90}
        for source, account_day in (("\ud800", day), ("app-server", {**day, "source": "\ud800"})):
            previous = {"id": "codex", "windows": [{"used_percent": 4}], "history": {
                "scope": "account", "source": source, "unit": "tokens",
                "daily": [account_day, {"date": "2026-11-30", "tokens": 30, "source": "local"}],
            }}
            path.write_text(json.dumps({"providers": [previous]}), encoding="utf-8")
            with (self.subTest(source=source), patch.object(codex, "detect", return_value=True),
                  patch.object(codex, "_exchange", side_effect=OSError)):
                write_snapshot()
                saved = json.loads(path.read_text(encoding="utf-8"))
                record = next(row for row in saved["providers"] if row["id"] == "codex")
                self.assertEqual(record["state"], "STALE")
                self.assertEqual(record["windows"][0]["used_percent"], 4)
                self.assertEqual(record["history"]["source"], "app-server")
                self.assertEqual(record["history"]["daily"], [day])

    def test_account_summary_rejects_negative_counters_and_preserves_zero(self):
        quota = {"rateLimits": {"primary": {"usedPercent": 4}}}
        day = {"startDate": "2026-11-29", "tokens": 90}
        usage = {"summary": {
            "lifetimeTokens": -1, "peakDailyTokens": 90,
            "currentStreakDays": 0, "longestStreakDays": -2,
        }, "dailyUsageBuckets": [day]}
        expected = {"lifetime_tokens": None, "peak_daily_tokens": 90,
                    "current_streak_days": 0, "longest_streak_days": None}
        with (patch.object(codex, "detect", return_value=True),
              patch.object(codex, "_exchange", return_value=(quota, usage))):
            live = codex.read()
        daily = [{"date": day["startDate"], "tokens": 90}]
        with self.subTest(source="live"):
            self.assertEqual(live["history"]["summary"], expected)
            self.assertEqual(live["history"]["daily"], daily)

        live["history"]["summary"].update(lifetime_tokens=-1, longest_streak_days=-2)
        with (self.subTest(source="cache"), patch.object(codex, "detect", return_value=True),
              patch.object(codex, "_exchange", side_effect=OSError)):
            stale = codex.read(live)
            self.assertEqual(stale["state"], "STALE")
            self.assertEqual(stale["history"]["summary"], expected)
            self.assertEqual(stale["history"]["daily"], daily)

    def test_invalid_account_summary_alone_is_not_usage_history(self):
        usage = {"summary": {"lifetimeTokens": -1, "currentStreakDays": True}}
        self.assertIsNone(codex.history_from_usage(usage))

    @unittest.skipUnless(hasattr(time, "tzset"), "requires POSIX timezone selection")
    def test_utc_today_does_not_evict_first_local_history_day(self):
        os.environ["TZ"] = "EST5"
        time.tzset()
        utc_now = NOW.replace(hour=0, minute=30)
        local_edge = utc_now.astimezone().date() - timedelta(days=codex.HISTORY_DAYS - 1)
        self.allow_history()
        self.write_rollout([self.token_event(f"{local_edge}T12:00:00-05:00", 73)])
        quota = {"rateLimits": {"primary": {"usedPercent": 4}}}
        account = [
            {"startDate": (utc_now.date() - timedelta(days=i)).isoformat(), "tokens": i}
            for i in range(codex.HISTORY_DAYS)
        ]
        with (patch.object(codex, "datetime", wraps=datetime) as clock,
              patch.object(codex, "detect", return_value=True),
              patch.object(codex, "_exchange", return_value=(quota, {"dailyUsageBuckets": account})) as exchange):
            clock.now.return_value = utc_now
            live = codex.read()
            self.assertEqual(live["history"]["daily"], [
                {"date": local_edge.isoformat(), "tokens": 73, "source": "local", "partial": True},
                *[{"date": row["startDate"], "tokens": row["tokens"]} for row in reversed(account)],
            ])
            # After local midnight, the UTC bucket must still be usable from cache.
            clock.now.return_value = utc_now + timedelta(hours=5)
            exchange.side_effect = OSError
            stale = codex.read(live)
            self.assertEqual(stale["state"], "STALE")
            self.assertEqual(stale["history"]["daily"], live["history"]["daily"][1:])

    def test_future_account_days_do_not_evict_valid_usage(self):
        today = NOW.date()
        current = {"startDate": today.isoformat(), "tokens": 100}
        future = [{"startDate": (today + timedelta(days=offset)).isoformat(), "tokens": 42}
                  for offset in range(1, codex.HISTORY_DAYS + 1)]
        quota = {"rateLimits": {"primary": {"usedPercent": 4}}}
        cached = {"history": {"scope": "account", "daily": [
            {"date": today.isoformat(), "tokens": 90},
        ]}}
        for buckets, expected in (([current, *future], 100), (future, 90)):
            usage = {"dailyUsageBuckets": buckets}
            with (self.subTest(expected=expected), patch.object(codex, "detect", return_value=True),
                  patch.object(codex, "_exchange", return_value=(quota, usage))):
                result = codex.read(cached)
                self.assertEqual(result["state"], "OK")
                self.assertEqual(result["history"]["daily"], [{"date": today.isoformat(), "tokens": expected}])

    def test_corrupt_hourly_cache_does_not_block_snapshot_write(self):
        from quotacore.__main__ import write_snapshot
        from quotacore.paths import data_path, edit_config

        self.allow_history()
        with edit_config() as config:
            config["initialized"] = True
            config["providers"]["codex"]["enabled"] = True
        self.write_rollout([self.token_event("2026-11-30T14:00:00Z", 30)])
        path = data_path("snapshot.json")
        quota = {"rateLimits": {"primary": {"usedPercent": 4}}}
        for hourly in ([0] * 23 + ["\ud800"], [0] * 23, [0] * 23 + [True], [0] * 23 + [-1]):
            previous = {"id": "codex", "history": {"local": {
                "computed_at": NOW.isoformat(), "today_hourly": hourly,
                "daily": [{"date": "2026-11-30", "tokens": 99, "source": "local"}],
            }}}
            path.write_text(json.dumps({"providers": [previous]}), encoding="utf-8")
            with (self.subTest(hourly=hourly),
                  patch.object(codex, "detect", return_value=True),
                  patch.object(codex, "_exchange", return_value=(quota, None))):
                write_snapshot()
                saved = json.loads(path.read_text(encoding="utf-8"))
                record = next(row for row in saved["providers"] if row["id"] == "codex")
                self.assertEqual(record["windows"][0]["used_percent"], 4)
                self.assertEqual(record["history"]["daily"][0]["tokens"], 30)
                self.assertEqual(len(record["history"]["today_hourly"]), 24)
                self.assertEqual(sum(record["history"]["today_hourly"]), 30)

    def test_corrupt_daily_cache_does_not_block_snapshot_write(self):
        from quotacore.__main__ import write_snapshot
        from quotacore.paths import data_path, edit_config

        self.allow_history()
        with edit_config() as config:
            config["initialized"] = True
            config["providers"]["codex"]["enabled"] = True
        self.write_rollout([self.token_event("2026-11-30T14:00:00Z", 30)])
        path = data_path("snapshot.json")
        quota = {"rateLimits": {"primary": {"usedPercent": 4}}}
        for invalid in ("\ud800", float("inf"), float("nan"), 10 ** 400):
            previous = {"id": "codex", "history": {"local": {
                "computed_at": NOW.isoformat(), "today_hourly": [99] + [0] * 23,
                "daily": [{"date": "2026-11-30", "tokens": 99, "source": invalid}],
            }}}
            path.write_text(json.dumps({"providers": [previous]}), encoding="utf-8")
            with (self.subTest(invalid=invalid), patch.object(codex, "detect", return_value=True),
                  patch.object(codex, "_exchange", return_value=(quota, None))):
                write_snapshot()
                saved = json.loads(path.read_text(encoding="utf-8"), parse_constant=self.fail)
                record = next(row for row in saved["providers"] if row["id"] == "codex")
                self.assertEqual(record["windows"][0]["used_percent"], 4)
                self.assertEqual(record["history"]["daily"][0]["tokens"], 30)
                self.assertEqual(record["history"]["daily"][0]["source"], "local")
