import json
import os
import sys
import tempfile
import time
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

from quotacore.local_history import claude_history
from quotacore.paths import load_config
from quotacore.providers import claude


class ClaudeHistoryTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "projects"
        self.root.mkdir()

    def add(self, filename, rows):
        path = self.root / filename
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("\n".join(json.dumps(row) for row in rows), encoding="utf-8")
        return path

    def row(self, mid="m1", rid="r1", *, stamp="2026-11-09T10:00:00Z", model="claude-opus-5-5", usage=None, typ="assistant"):
        return {"type": typ, "timestamp": stamp, "requestId": rid,
                "message": {"id": mid, "model": model, "usage": usage or {"input_tokens": 100, "output_tokens": 20,
                "cache_read_input_tokens": 10, "cache_creation_input_tokens": 30}}}

    def test_deduplicates_across_files_and_stream_repeats_filters_synthetic(self):
        row = self.row()
        self.add("a.jsonl", [row, row, self.row("s", "s", model="<synthetic>"), self.row("u", "u", typ="user")])
        self.add("nested/b.jsonl", [row])
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual(result["totals"]["tokens"], 160)

    def test_unconvertible_timestamp_does_not_drop_later_usage(self):
        now = datetime(2026, 11, 9, 12, tzinfo=timezone.utc)
        invalid = "2026-11-09T10:01:00+00:00"
        path = self.add("clock-error.jsonl", [
            self.row(), self.row("m2", "r2", stamp=invalid), self.row("m3", "r3"),
        ])
        os.utime(path, (now.timestamp(), now.timestamp()))

        def parse(stamp):
            if stamp == invalid:
                return mock.Mock(astimezone=mock.Mock(side_effect=OSError("unrepresentable time")))
            return datetime.fromisoformat(stamp)

        with mock.patch("quotacore.local_history.datetime", wraps=datetime) as clock:
            clock.fromisoformat.side_effect = parse
            result = claude_history(now, self.root)
        self.assertEqual(result["totals"]["tokens"], 320)

    def test_cost_cache_tiers_fast_and_unknown(self):
        usage = {"input_tokens": 1_000_000, "output_tokens": 0, "cache_read_input_tokens": 0,
                 "cache_creation_input_tokens": 3_000_000,
                 "cache_creation": {"ephemeral_5m_input_tokens": 1_000_000, "ephemeral_1h_input_tokens": 2_000_000}, "speed": "fast"}
        self.add("a.jsonl", [self.row(usage=usage), self.row("u", "u", model="unknown-model", usage={"input_tokens": 7})])
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertAlmostEqual(result["totals"]["cost"], 50.0)
        self.assertEqual(result["totals"]["unpriced_tokens"], 7)
        self.assertIsNone(next(m["cost"] for m in result["models"] if m["model"] == "unknown-model"))

    def test_daily_price_coverage_includes_only_that_days_unpriced_tokens(self):
        now = datetime(2026, 11, 9, 12, tzinfo=timezone.utc)
        path = self.add("a.jsonl", [
            self.row(usage={"input_tokens": 1_000_000}),
            self.row("u", "u", model="unknown-model", usage={"input_tokens": 7}),
            self.row("v", "v", stamp="2026-11-08T10:00:00Z", model="unknown-model",
                     usage={"output_tokens": 11}),
            self.row("w", "w", stamp="2026-11-07T10:00:00Z", usage={"input_tokens": 1}),
        ])
        os.utime(path, (now.timestamp(), now.timestamp()))
        result = claude_history(now, self.root)
        self.assertEqual([(row["cost"], row.get("unpriced_tokens")) for row in result["daily"]],
                         [(0.0, 0), (None, 11), (4.0, 7)])
        self.assertEqual(result["totals"]["unpriced_tokens"], 18)

    def test_inconsistent_cache_breakdown_does_not_replace_valid_streaming_row(self):
        valid = self.row(usage={"output_tokens": 20, "cache_creation_input_tokens": 100_000})
        invalid = self.row(usage={
            "output_tokens": 400,
            "cache_creation_input_tokens": 100_000,
            "cache_creation": {"ephemeral_5m_input_tokens": 100_000, "ephemeral_1h_input_tokens": 100_000},
        })
        self.add("a.jsonl", [valid, invalid])

        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)

        self.assertEqual(result["totals"]["tokens"], 100_020)
        self.assertEqual(result["totals"]["cost"], 0.50)

    def test_cache_breakdown_counts_tokens_when_aggregate_is_missing(self):
        self.add("a.jsonl", [self.row(usage={
            "cache_creation": {"ephemeral_5m_input_tokens": 100_000, "ephemeral_1h_input_tokens": 100_000},
        })])

        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)

        self.assertEqual(result["totals"]["tokens"], 200_000)
        self.assertEqual(result["totals"]["cost"], 1.30)

    def test_only_known_models_and_their_dated_versions_use_listed_prices(self):
        usage = {"input_tokens": 1_000_000}
        models = ["claude-opus-5", "claude-opus-5-5-20261101", "claude-opus-5-99"]
        self.add("a.jsonl", [self.row(str(i), str(i), model=model, usage=usage)
                             for i, model in enumerate(models)])

        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)

        self.assertEqual({row["model"]: row["cost"] for row in result["models"]},
                         dict(zip(models, [5.0, 4.0, None])))
        self.assertEqual(result["totals"], {"tokens": 3_000_000, "cost": 9.0, "unpriced_tokens": 1_000_000})

    def test_window_is_180_local_calendar_days_including_today(self):
        old_tz = os.environ.get("TZ")
        os.environ["TZ"] = "Europe/Warsaw"
        time.tzset()
        self.addCleanup(self._restore_tz, old_tz)
        rows = [
            self.row("inside", "inside", stamp="2026-05-14T00:01:00+02:00"),
            self.row("outside", "outside", stamp="2026-05-13T23:59:00+02:00"),
        ]
        path = self.add("a.jsonl", rows)
        mtime = datetime(2026, 11, 9, 12, tzinfo=timezone.utc).timestamp()
        os.utime(path, (mtime, mtime))
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual([item["date"] for item in result["daily"]], ["2026-05-14"])
        self.assertLessEqual(len(result["daily"]), 180)

    def test_bad_lines_old_messages_local_heatmap_and_privacy(self):
        old_tz = os.environ.get("TZ")
        os.environ["TZ"] = "Europe/Warsaw"
        time.tzset()
        self.addCleanup(self._restore_tz, old_tz)
        self.add("a.jsonl", [self.row(stamp="2026-11-08T23:00:00-05:00"), {"oops": True}])
        path = self.root / "a.jsonl"
        with path.open("a", encoding="utf-8") as handle:
            handle.write("{bad json\n")
            handle.write(json.dumps(self.row("old", "old", stamp="2026-05-12T00:00:00Z")) + "\n")
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual(sum(map(sum, result["heatmap"])), 160)
        self.assertEqual(result["heatmap"][0][5], 160)
        self.assertNotIn(str(self.root), json.dumps(result))
        self.assertNotIn("cwd", json.dumps(result))

    def test_streaming_repeat_keeps_final_output_in_any_order(self):
        partial = self.row(usage={"input_tokens": 100, "output_tokens": 3, "cache_read_input_tokens": 10, "cache_creation_input_tokens": 30})
        final = self.row(usage={"input_tokens": 100, "output_tokens": 400, "cache_read_input_tokens": 10, "cache_creation_input_tokens": 30})
        for rows in ([partial, final, partial], [final, partial]):
            self.add("a.jsonl", rows)
            result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
            self.assertEqual(result["totals"]["tokens"], 540)

    def test_undecodable_file_does_not_hide_other_files(self):
        self.add("a.jsonl", [self.row()])
        (self.root / "b.jsonl").write_bytes(b'\xff\xfe"usage" \xff\n')
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertIsNotNone(result)
        self.assertEqual(result["totals"]["tokens"], 160)

    def test_invalid_utf8_does_not_hide_valid_rows_in_the_same_file(self):
        first = json.dumps(self.row()).encode("utf-8")
        last = json.dumps(self.row("m2", "r2")).encode("utf-8")
        now = datetime(2026, 11, 9, 12, tzinfo=timezone.utc)
        (self.root / "a.jsonl").write_bytes(b"\n".join([first, b'{"usage":"\xff"}', last]))
        result = claude_history(now, self.root)
        self.assertIsNotNone(result)
        self.assertEqual(result["totals"]["tokens"], 320)

    def test_deeply_nested_json_does_not_hide_valid_rows(self):
        depth = sys.getrecursionlimit() + 100
        path = self.add("a.jsonl", [self.row("before", "before")])
        with path.open("a", encoding="utf-8") as handle:
            handle.write('\n{"usage":' + "[" * depth + "0" + "]" * depth + "}\n")
            handle.write(json.dumps(self.row("after", "after")))

        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual(result["totals"]["tokens"], 320)

    def test_overflowing_usage_does_not_replace_valid_streaming_row(self):
        usage = {"output_tokens": 10 ** 400}
        self.add("a.jsonl", [self.row(), self.row(usage=usage), self.row("m2", "r2")])
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual(result["totals"]["tokens"], 320)

    def test_malformed_usage_does_not_replace_valid_streaming_row(self):
        now = datetime(2026, 11, 9, 12, tzinfo=timezone.utc)
        for field, value in (("input_tokens", True), ("cache_read_input_tokens", -1),
                             ("output_tokens", 400.5), ("cache_creation_input_tokens", 1.5),
                             ("cache_creation", {"ephemeral_1h_input_tokens": -1})):
            with self.subTest(field=field, value=value):
                usage = {"output_tokens": 400, field: value}
                self.add("a.jsonl", [self.row(), self.row(usage=usage), self.row("m2", "r2")])
                result = claude_history(now, self.root)
                self.assertEqual(result["totals"]["tokens"], 320)

    def test_unpaired_surrogate_does_not_break_utf8_history(self):
        self.add("a.jsonl", [self.row(), self.row(model="invalid\ud800", usage={"output_tokens": 200}),
                             self.row("m2", "r2", model="model-\U0001f680")])

        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        encoded = json.dumps(result, ensure_ascii=False).encode("utf-8")

        self.assertEqual(json.loads(encoded)["totals"]["tokens"], 320)
        self.assertEqual({row["model"] for row in result["models"]}, {"claude-opus-5-5", "model-\U0001f680"})

    @unittest.skipUnless(hasattr(os, "mkfifo"), "requires POSIX named pipes")
    def test_does_not_open_named_pipe_with_jsonl_extension(self):
        self.add("regular.jsonl", [self.row()])
        pipe = self.root / "pipe.jsonl"
        os.mkfifo(pipe)
        original_open = os.open

        def guarded_open(path, *args, **kwargs):
            self.assertNotEqual(Path(path), pipe, "usage history must skip a discovered named pipe")
            return original_open(path, *args, **kwargs)

        with mock.patch.object(os, "open", guarded_open):
            result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)

        self.assertEqual(result["totals"]["tokens"], 160)

    def test_today_hourly_uses_local_date_deduplicates_and_excludes_future(self):
        old_tz = os.environ.get("TZ")
        os.environ["TZ"] = "Europe/Warsaw"
        time.tzset()
        self.addCleanup(self._restore_tz, old_tz)
        today = self.row("today", "today", stamp="2026-11-08T23:30:00Z")
        self.add("hours.jsonl", [today, today,
                 self.row("prior", "prior", stamp="2026-11-08T22:30:00Z"),
                 self.row("later", "later", stamp="2026-11-09T12:01:00Z")])
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual(len(result["today_hourly"]), 24)
        self.assertEqual(result["today_hourly"][0], 160)
        self.assertEqual(sum(result["today_hourly"]), 160)
        self.assertEqual(result["totals"]["tokens"], 320)
        previous = claude_history(datetime(2026, 11, 10, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual(previous["today_hourly"], [0] * 24)

    def test_machine_breakdown_and_private_cwd(self):
        rows = [
            {**self.row("w", "w"), "cwd": r"C:\\Users\\example\\project"},
            {**self.row("l", "l"), "cwd": "/home/example/project"},
            {**self.row("m", "m"), "cwd": "/Users/example/project"},
            self.row("u", "u"),
            {**self.row("x", "x"), "cwd": "relative/path"},
        ]
        self.add("machines.jsonl", rows)
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual({item["id"]: item["tokens"] for item in result["machines"]},
                         {"windows": 160, "linux": 160, "macos": 160, "unknown": 320})
        self.assertEqual(sum(item["tokens"] for item in result["machines"]), result["totals"]["tokens"])
        self.assertEqual(sum(item["by_machine"].get("windows", 0) for item in result["daily"]), 160)
        self.assertEqual(result["this_machine"], "linux")
        rendered = json.dumps(result)
        for path in (r"C:\\Users\\example", "/home/example", "/Users/example", "cwd"):
            self.assertNotIn(path, rendered)

    def test_machine_price_coverage_and_unknown_only_total(self):
        rows = [
            {**self.row("l", "l", usage={"input_tokens": 1_000_000}), "cwd": "/home/example/project"},
            {**self.row("u", "u", model="unknown-model", usage={"input_tokens": 7}), "cwd": "/home/example/project"},
            {**self.row("w", "w", usage={"input_tokens": 1}), "cwd": r"C:\Users\example\project"},
        ]
        self.add("machines.jsonl", rows)
        now = datetime(2026, 11, 9, 12, tzinfo=timezone.utc)
        result = claude_history(now, self.root)
        self.assertEqual(result["machines"], [
            {"id": "linux", "tokens": 1_000_007, "cost": 4.0, "unpriced_tokens": 7},
            {"id": "windows", "tokens": 1, "cost": 0.0, "unpriced_tokens": 0},
        ])
        self.add("machines.jsonl", [rows[1]])
        result = claude_history(now, self.root)
        self.assertIsNone(result["totals"]["cost"])
        self.assertEqual(result["machines"][0]["unpriced_tokens"], 7)

    def test_excludes_message_content_and_identifiers_from_usage_history(self):
        row = self.row("fixture-message-id", "fixture-request-id")
        row["message"]["content"] = [{"type": "text", "text": "fixture@example.invalid"}]
        self.add("conversation.jsonl", [row])
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual(result["totals"]["tokens"], 160)
        rendered = json.dumps(result)
        for private in ("fixture-message-id", "fixture-request-id", "fixture@example.invalid"):
            self.assertNotIn(private, rendered)

    def test_excludes_personal_data_from_model_label(self):
        labels = ("fixture@example.invalid", "/home/fictional/private/model", "C:\\Users\\fictional\\model")
        self.add("conversation.jsonl", [self.row(str(i), str(i), model=label) for i, label in enumerate(labels)])
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual(result["totals"]["tokens"], 480)
        self.assertEqual(result["models"], [{"model": "unknown", "tokens": 480, "cost": None}])

    def test_skips_hidden_project_directories(self):
        self.add(".stversions/old.jsonl", [self.row()])
        self.add("visible.jsonl", [self.row("visible", "visible")])
        result = claude_history(datetime(2026, 11, 9, 12, tzinfo=timezone.utc), self.root)
        self.assertEqual(result["totals"]["tokens"], 160)

    def _restore_tz(self, old_tz):
        if old_tz is None:
            os.environ.pop("TZ", None)
        else:
            os.environ["TZ"] = old_tz
        time.tzset()

    def test_disabled_does_not_read_logs_and_enabled_reuses_recent_history(self):
        config_root = Path(self.temp.name) / "config"
        config_root.mkdir()
        with mock.patch.dict(os.environ, QUOTACORE_HOME=str(config_root)):
            cfg = load_config()
            self.assertFalse(cfg["providers"]["claude"].get("local_history", False))
            with (mock.patch("quotacore.local_history.claude_history", side_effect=AssertionError("read logs")),
                  mock.patch.object(claude, "detect", return_value=False)):
                claude.read()
            cfg["providers"]["claude"]["local_history"] = True
            (config_root / "config.json").write_text(json.dumps(cfg), encoding="utf-8")
            prior = {"history": {"computed_at": datetime.now(timezone.utc).isoformat(), "daily": []}}
            with mock.patch.object(claude, "detect", return_value=False):
                result = claude.read(prior)
            self.assertIs(result["history"], prior["history"])

    def _enable_history(self, config_root):
        config_root.mkdir()
        cfg = load_config()
        cfg["providers"]["claude"]["local_history"] = True
        (config_root / "config.json").write_text(json.dumps(cfg), encoding="utf-8")

    def test_recent_history_from_previous_local_day_is_recomputed(self):
        config_root = Path(self.temp.name) / "config"
        with mock.patch.dict(os.environ, QUOTACORE_HOME=str(config_root)):
            self._enable_history(config_root)
            old_tz = os.environ.get("TZ")
            os.environ["TZ"] = "Europe/Warsaw"
            time.tzset()
            self.addCleanup(self._restore_tz, old_tz)
            now = datetime(2026, 11, 18, 23, 5, tzinfo=timezone.utc)  # 00:05 local

            class Clock(datetime):
                @classmethod
                def now(cls, tz=None):
                    return now if tz else now.astimezone().replace(tzinfo=None)

            prior = {"history": {"computed_at": "2026-11-18T22:55:00+00:00", "daily": [],
                                 "today_hourly": [5] + [0] * 23}}
            fresh = {"computed_at": "now", "daily": [], "today_hourly": [0] * 24}
            with (mock.patch.object(claude, "datetime", Clock),
                  mock.patch.object(claude, "detect", return_value=False),
                  mock.patch("quotacore.local_history.claude_history", return_value=fresh)):
                result = claude.read(prior)
            self.assertIs(result["history"], fresh)

    def test_failed_recompute_drops_stale_history_on_quota_fallback(self):
        config_root = Path(self.temp.name) / "config"
        with mock.patch.dict(os.environ, QUOTACORE_HOME=str(config_root)):
            self._enable_history(config_root)
            old = (datetime.now(timezone.utc) - timedelta(hours=1)).isoformat()
            prior = {"windows": [{"id": "five_hour"}], "history": {"computed_at": old, "daily": []}}
            for failure in ({"return_value": None}, {"side_effect": OSError("disk")}):
                with (mock.patch.object(claude, "detect", return_value=True),
                      mock.patch.object(claude, "_oauth", return_value={}),
                      mock.patch.object(claude, "_live", return_value=(None, "SOURCE_UNAVAILABLE", None)),
                      mock.patch.object(claude, "_read_observation", return_value=(None, None)),
                      mock.patch.object(claude, "_read_cache", return_value=(None, None)),
                      mock.patch("quotacore.local_history.claude_history", **failure)):
                    result = claude.read(prior)
                self.assertNotIn("history", result)
                self.assertEqual(result["windows"], prior["windows"])

    @unittest.skipUnless(hasattr(os, "mkfifo"), "requires named pipes")
    def test_log_replaced_by_fifo_does_not_block_usage_history(self):
        now = datetime(2026, 11, 9, 12, tzinfo=timezone.utc)
        self.add("good.jsonl", [self.row()])
        replaced = self.add("replaced.jsonl", [self.row("m2", "r2")])
        os.utime(replaced, (now.timestamp(), now.timestamp()))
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

        with (mock.patch.object(Path, "stat", stat_then_replace),
              mock.patch.object(Path, "open", guard_path_open),
              mock.patch.object(os, "open", guard_os_open)):
            result = claude_history(now, self.root)
        self.assertEqual(result["totals"]["tokens"], 160)


class HistoryConsentCommandTests(unittest.TestCase):
    def test_permission_command_preserves_other_config_and_can_disable(self):
        from quotacore.__main__ import main
        from quotacore.paths import atomic_json, config_dir
        with tempfile.TemporaryDirectory() as root, mock.patch.dict(os.environ, {"QUOTACORE_HOME": root}):
            config = load_config()
            config["providers"]["codex"]["enabled"] = True
            atomic_json(config_dir() / "config.json", config)
            with mock.patch.object(sys, "argv", ["quotacore", "local-history", "on"]):
                main()
            self.assertTrue(load_config()["providers"]["claude"]["local_history"])
            self.assertTrue(load_config()["providers"]["codex"]["enabled"])
            with mock.patch.object(sys, "argv", ["quotacore", "local-history", "off"]):
                main()
            self.assertFalse(load_config()["providers"]["claude"].get("local_history", False))


if __name__ == "__main__":
    unittest.main()
