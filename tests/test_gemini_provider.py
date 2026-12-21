import io
import json
import os
import subprocess
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

from quotacore import hooks
from quotacore.paths import atomic_json
from quotacore.providers import gemini


def usage(*groups):
    return {"command": {"data": {"groups": list(groups)}}}


def group(name, *buckets):
    return {"name": name, "buckets": list(buckets)}


def bucket(key, window="5h"):
    return {"id": key, "window": window, "remaining_fraction": 0.75}


class GeminiProviderTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name) / "gemini-kota.json"
        for patcher in (
            mock.patch.object(gemini, "snapshot_path", return_value=self.path),
            mock.patch.object(gemini, "_agy", return_value="agy"),
            mock.patch("quotacore.paths.load_config", return_value={"providers": {}}),
        ):
            patcher.start()
            self.addCleanup(patcher.stop)

    def write_snapshot(self, payload):
        self.path.write_text(json.dumps(payload), encoding="utf-8")

    def refresh(self, stdout, stderr=""):
        completed = subprocess.CompletedProcess([], 0, stdout=stdout, stderr=stderr)
        with mock.patch.object(gemini.subprocess, "run", return_value=completed):
            return gemini.refresh_gemini()

    def test_delayed_hook_and_refresh_keep_the_newer_snapshot(self):
        now = datetime.now(timezone.utc)
        older = (now - timedelta(minutes=2)).isoformat()
        newer = {"checked_at": (now - timedelta(minutes=1)).isoformat(), "plan": "Example tier",
                 "windows": [{"id": "session", "used_percent": 50}]}
        older_usage = usage(group("Core", bucket("session")))
        older_usage["command"]["data"]["plan_tier"] = "Older tier"
        payload = json.dumps(older_usage)
        parse = gemini.windows_from_usage

        def publish_newer_during_normalization(data):
            self.write_snapshot(newer)
            return parse(data)

        for writer in ("hook", "refresh"):
            self.path.unlink(missing_ok=True)
            with self.subTest(writer=writer), \
                 mock.patch.object(gemini, "iso_now", return_value=older), \
                 mock.patch.object(hooks, "datetime", wraps=datetime) as hook_clock, \
                 mock.patch.object(gemini, "snapshot_path", return_value=self.path), \
                 mock.patch.object(gemini, "windows_from_usage", side_effect=publish_newer_during_normalization), \
                 mock.patch("sys.stdin", io.StringIO(payload)):
                hook_clock.now.return_value = datetime.fromisoformat(older)
                code = hooks.run_hook("agy") if writer == "hook" else self.refresh(payload)
                self.assertEqual(code, 0)
                self.assertEqual(json.loads(self.path.read_text(encoding="utf-8")), newer)

    def test_refresh_preserves_plan_from_expired_hook_snapshot(self):
        self.write_snapshot({"checked_at": (datetime.now(timezone.utc) - timedelta(days=8)).isoformat(),
                             "plan": "Example tier", "windows": [{"id": "session", "used_percent": 50}]})
        self.assertIsNone(gemini.read_snapshot())
        self.assertEqual(self.refresh(json.dumps(usage(group("Core", bucket("session"))))), 0)
        record = gemini.read_snapshot()
        self.assertEqual(record["plan"], "Example tier")
        self.assertEqual(record["windows"][0]["used_percent"], 25)

    def test_usage_keeps_quota_with_unrepresentable_durations(self):
        windows, _ = gemini.windows_from_usage(usage(group(
            "Core", bucket("infinite", "1e309m"), bucket("overflow", "1e308h"),
            bucket("negative", "-2h"), bucket("valid"),
        )))
        self.assertEqual([w["window_minutes"] for w in windows], [None, None, None, 300])
        self.assertEqual([w["used_percent"] for w in windows], [25, 25, 25, 25])
        self.assertEqual(windows[2]["kind"], "other")

    def test_invalid_durations_do_not_infer_a_session_window(self):
        windows, _ = gemini.windows_from_usage(usage(group(
            "Core", bucket("zero", "0m"), bucket("sub-minute", "0.5m"), bucket("valid", "1m"),
        )))
        with self.subTest(format="raw"):
            self.assertEqual([(w["window_minutes"], w["kind"]) for w in windows],
                             [(None, "other"), (None, "other"), (1, "session")])
        self.write_snapshot({"windows": [
            {"id": key, "used_percent": 0, "window_minutes": minutes}
            for key, minutes in (("boolean", True), ("negative", -30), ("zero", 0), ("valid", 300))
        ]})
        by_id = {w["id"]: w for w in gemini.read_snapshot()["windows"]}
        self.assertEqual([(w["window_minutes"], w["kind"], w["used_percent"]) for w in by_id.values()
                          if w["id"] != "valid"], [(None, "other", 0)] * 3)
        self.assertEqual((by_id["valid"]["window_minutes"], by_id["valid"]["kind"]), (300, "session"))

    def test_oversized_durations_preserve_usage_without_inventing_weekly_quota(self):
        windows, _ = gemini.windows_from_usage(usage(group("Core", bucket("oversized", "1e308m"))))
        self.write_snapshot({"windows": [
            {"id": "oversized", "used_percent": 0, "window_minutes": 10 ** 400},
            {"id": "weekly", "used_percent": 42, "window_minutes": 10080},
        ]})
        saved = {w["id"]: w for w in gemini.read_snapshot()["windows"]}
        for window, percent in ((windows[0], 25), (saved["oversized"], 0)):
            with self.subTest(percent=percent):
                self.assertIsNone(window["window_minutes"])
                self.assertEqual(window["kind"], "other")
                self.assertEqual(window["used_percent"], percent)
        self.assertEqual((saved["weekly"]["window_minutes"], saved["weekly"]["kind"]), (10080, "weekly"))

    def test_secondary_pool_id_avoids_colliding_with_existing_suffix(self):
        windows, _ = gemini.windows_from_usage(usage(
            group("Core", bucket("core")),
            group("Shared", bucket("one")),
            group("Shared 3", bucket("two")),
            group("Shared", bucket("three")),
        ))
        pool_ids = [window["pool"]["id"] for window in windows]
        self.assertEqual(pool_ids[:3], ["main", "shared", "shared-3"])
        self.assertEqual(len(set(pool_ids)), len(pool_ids))

    def test_first_group_with_a_measurement_supplies_the_main_pool(self):
        payload = usage(
            None,
            group("Empty"),
            group("Unmeasured", {"id": "missing", "remaining_fraction": None}),
            group("Core", dict(bucket("session"), remaining_fraction=1)),
            group("Extra", bucket("secondary")),
        )
        self.write_snapshot(payload)
        for source in ("raw", "refreshed"):
            with self.subTest(source=source):
                if source == "refreshed":
                    self.assertEqual(self.refresh(json.dumps(payload)), 0)
                main, extra = gemini.read_snapshot()["windows"]
                self.assertEqual(main["pool"], {"id": "main", "label": "Core"})
                self.assertEqual(main["used_percent"], 0)
                self.assertFalse(main.get("hidden_by_default", False))
                self.assertEqual(extra["pool"], {"id": "extra", "label": "Extra"})
                self.assertTrue(extra["hidden_by_default"])

    def test_bad_history_timestamp_recomputes_without_dropping_quota(self):
        self.write_snapshot({"windows": [{"id": "valid", "used_percent": 25}]})
        config = {"providers": {"gemini": {"local_history": True}}}
        new_history = {"daily": []}
        cached_values = (None, 12, "9999-12-31T23:59:59-23:59",
                         (datetime.now(timezone.utc) + timedelta(minutes=1)).isoformat())
        with mock.patch("quotacore.paths.load_config", return_value=config):
            for computed_at in cached_values:
                with self.subTest(computed_at=computed_at), mock.patch(
                    "quotacore.local_history.gemini_history", return_value=new_history,
                ) as collect_history:
                    record = gemini.read({"history": {"computed_at": computed_at}})
                    self.assertEqual(record["windows"][0]["used_percent"], 25)
                    self.assertIs(record["history"], new_history)
                    collect_history.assert_called_once_with()

    def test_unwritable_history_cache_cannot_block_quota_snapshot(self):
        self.write_snapshot({"windows": [{"id": "valid", "used_percent": 25}]})
        config = {"providers": {"gemini": {"local_history": True}}}
        fresh = {"scope": "local", "daily": [], "computed_at": datetime.now(timezone.utc).isoformat()}
        output = self.path.with_name("snapshot.json")
        with mock.patch("quotacore.paths.load_config", return_value=config):
            for invalid in ("\ud800", float("inf"), 10 ** 400):
                cached = {**fresh, "models": [{"model": invalid}]}
                with self.subTest(invalid=invalid), mock.patch(
                    "quotacore.local_history.gemini_history", return_value=fresh,
                ) as collect_history:
                    record = gemini.read({"history": cached})
                    atomic_json(output, record)
                    stored = json.loads(output.read_text(encoding="utf-8"))
                    self.assertEqual(stored["windows"][0]["used_percent"], 25)
                    self.assertEqual(stored["history"], fresh)
                    collect_history.assert_called_once_with()
            with mock.patch("quotacore.local_history.gemini_history") as collect_history:
                self.assertIs(gemini.read({"history": fresh})["history"], fresh)
                collect_history.assert_not_called()

    def test_over_nested_snapshot_falls_back_to_previous_quota(self):
        self.write_snapshot({"windows": []})
        previous = {"windows": [{"used_percent": 17}]}
        with mock.patch.object(gemini.json, "loads", side_effect=RecursionError):
            record = gemini.read(previous)
        self.assertEqual(record["state"], "SCHEMA_CHANGED")
        self.assertTrue(record["stale"])
        self.assertEqual(record["windows"], previous["windows"])

    def test_over_nested_refresh_output_leaves_snapshot_unchanged(self):
        self.write_snapshot({"windows": [{"used_percent": 25}]})
        before = self.path.read_bytes()
        with mock.patch.object(gemini.json, "loads", side_effect=RecursionError):
            self.assertEqual(self.refresh('{"nested":[]}'), 1)
        self.assertEqual(self.path.read_bytes(), before)

    def test_refresh_selects_latest_usage_among_diagnostic_lines(self):
        stdout = "\n".join((
            "starting",
            json.dumps(usage(group("Core", bucket("old")))),
            json.dumps(usage(group("Core", bucket("latest")))),
            json.dumps({"command": {"data": {"groups": []}}}),
            '{"message":"finished"}',
            "{incomplete",
        ))
        self.assertEqual(self.refresh(stdout), 0)
        self.assertEqual([w["id"] for w in gemini.read_snapshot()["windows"]], ["latest"])

    def test_refresh_keeps_unicode_separator_inside_json_line(self):
        payload = usage(group("Core\u2028Team", bucket("one")))
        stdout = "starting\n" + json.dumps(payload, ensure_ascii=False)
        self.assertEqual(self.refresh(stdout), 0)
        self.assertEqual(gemini.read_snapshot()["windows"][0]["pool"]["label"], "Core\u2028Team")

    def test_snapshot_rejects_invalid_explicit_capture_time(self):
        for raw in (usage(group("Core", bucket("one"))), {"windows": [{"used_percent": 25}]}):
            with self.subTest(raw=raw):
                self.write_snapshot({**raw, "checked_at": "not-a-date"})
                self.assertIsNone(gemini.read_snapshot())

    def test_normalized_snapshot_keeps_legacy_fields_and_visibility_order(self):
        self.write_snapshot({
            "source": "unrecognized",
            "captured_at": datetime.now(timezone.utc).isoformat(),
            "windows": [
                None,
                {"id": "hidden-session", "window": "5h", "usedPercent": 19,
                 "pool": {"id": "extra", "label": "Extra"}, "hidden_by_default": True},
                {"id": "weekly", "label": "Core · weekly", "remaining_fraction": 0,
                 "window_minutes": 10080, "reset_time": "2030-01-01T00:00:00Z"},
                {"id": "session", "label": "Core · session", "usedPercent": 0},
            ],
        })
        record = gemini.read_snapshot()
        session, weekly, hidden = record["windows"]
        self.assertEqual(record["source"], "agy-statusline")
        self.assertEqual((session["id"], session["used_percent"], session["pool"]["id"]), ("session", 0, "main"))
        self.assertEqual((weekly["id"], weekly["used_percent"], weekly["window_minutes"]), ("weekly", 100, 10080))
        self.assertEqual(weekly["resets_at"], "2030-01-01T00:00:00+00:00")
        self.assertEqual((hidden["id"], hidden["pool"]["id"], hidden["hidden_by_default"]),
                         ("hidden-session", "extra", True))

    def test_snapshot_rejects_old_and_future_capture_times(self):
        now = datetime.now(timezone.utc)
        for delta in (timedelta(days=-8), timedelta(minutes=1)):
            with self.subTest(delta=delta):
                self.write_snapshot({"checked_at": (now + delta).isoformat(), "windows": [{"used_percent": 25}]})
                self.assertIsNone(gemini.read_snapshot())

    def test_snapshot_without_capture_time_uses_file_modification_time(self):
        now = datetime.now(timezone.utc)
        recent = (now - timedelta(minutes=10)).replace(microsecond=0)
        for payload in (usage(group("Core", bucket("one"))),
                        {"windows": [{"used_percent": 25}]}):
            with self.subTest(payload=payload):
                self.write_snapshot(payload)
                os.utime(self.path, (recent.timestamp(),) * 2)
                first = gemini.read()
                self.assertEqual(first["state"], "OK")
                self.assertEqual(first["captured_at"], recent.isoformat())
                self.assertEqual(gemini.read()["captured_at"], first["captured_at"])
                expired = (now - timedelta(days=8)).timestamp()
                os.utime(self.path, (expired, expired))
                stale = gemini.read(first)
                self.assertEqual(stale["state"], "STALE")
                self.assertEqual(stale["last_success_at"], recent.isoformat())
                self.assertEqual(stale["windows"], first["windows"])
                self.write_snapshot({**payload, "checked_at": recent.isoformat()})
                os.utime(self.path, (expired, expired))
                self.assertEqual(gemini.read()["captured_at"], recent.isoformat())

    def test_normalized_snapshot_without_measurements_preserves_last_quota(self):
        self.write_snapshot({"windows": [{"id": "valid", "used_percent": 25}]})
        previous = gemini.read()
        self.assertEqual(previous["windows"][0]["used_percent"], 25)
        for window in ({}, {"used_percent": "unknown", "resets_at": "invalid"}):
            with self.subTest(window=window):
                self.write_snapshot({"windows": [window]})
                record = gemini.read(previous)
                self.assertEqual(record["state"], "SCHEMA_CHANGED")
                self.assertTrue(record["stale"])
                self.assertEqual(record["windows"], previous["windows"])
                self.assertEqual(record["last_success_at"], previous["last_success_at"])
        self.write_snapshot({"windows": [{"id": "reset", "resets_at": "2030-01-01T00:00:00Z"}, {}]})
        record = gemini.read(previous)
        self.assertEqual(record["state"], "OK")
        reset = next(window for window in record["windows"] if window["id"] == "reset")
        self.assertEqual(reset["resets_at"], "2030-01-01T00:00:00+00:00")
        self.assertIsNone(reset["used_percent"])

    def test_invalid_usage_shapes_return_no_windows(self):
        for payload in ([], {"command": []}, {"command": {"data": False}}, usage(None, {"buckets": {}})):
            with self.subTest(payload=payload):
                self.assertEqual(gemini.windows_from_usage(payload), ([], None))

    @unittest.skip("Choose a snapshot budget compatible with both agy and statusline writers")
    def test_snapshot_over_size_budget_is_unavailable(self):
        self.write_snapshot({"windows": [{"used_percent": 25}], "extra": "x" * (1024 * 1024)})
        self.assertIsNone(gemini.read_snapshot())

    @unittest.skip("Bound both streams during capture with cross-platform timeout and cleanup")
    def test_refresh_over_output_budget_preserves_snapshot(self):
        self.write_snapshot({"windows": [{"used_percent": 25}]})
        before = self.path.read_bytes()
        valid = json.dumps(usage(group("Core", bucket("one"))))
        oversized = "x" * (1024 * 1024 + 1)
        for stdout, stderr in ((oversized + "\n" + valid, ""), (valid, oversized)):
            with self.subTest(stream="stderr" if stderr else "stdout"):
                self.assertEqual(self.refresh(stdout, stderr), 1)
                self.assertEqual(self.path.read_bytes(), before)
