import json
import os
import shutil
import sys
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest.mock import Mock, patch

from quotacore.codex_history import codex_local_history
from quotacore.providers import codex

FIXTURES = Path(__file__).parent / "fixtures" / "codex-history"
NOW = datetime(2026, 11, 30, 15, tzinfo=timezone.utc)


class CodexHistoryTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name)
        self.custom = self.home / "custom"
        env = patch.dict(os.environ, {"CODEX_HOME": str(self.custom), "QUOTACORE_HOME": temp.name})
        env.start()
        self.addCleanup(env.stop)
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
        today = NOW.astimezone().date().isoformat()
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
