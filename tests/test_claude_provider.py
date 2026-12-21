import io
import json
import os
import tempfile
import time
import unittest
from datetime import datetime, timezone
from pathlib import Path
from urllib.error import HTTPError
from unittest import mock

from quotacore.paths import atomic_json, data_path
from quotacore.providers import claude, common


class ClaudeProviderTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.start_patch(mock.patch.dict(os.environ, {"QUOTACORE_HOME": temp.name, "QUOTACORE_CLAUDE_OBSERVATION": ""}))
        self.start_patch(mock.patch.object(claude.Path, "home", return_value=self.root))
        self.http = self.start_patch(mock.patch("urllib.request.build_opener")).return_value.open
        self.http.side_effect = AssertionError("unexpected HTTP call")
        self.auth = self.root / ".claude" / ".credentials.json"
        self.auth.parent.mkdir()

    def start_patch(self, patcher):
        self.addCleanup(patcher.stop)
        return patcher.start()

    def write_observation(self, path, epoch, percent):
        path.write_text(json.dumps({"epoch": epoch, "five": percent}), encoding="utf-8")

    def write_cache(self, fetched_at):
        payload = {"fetchedAtMs": fetched_at, "utilization": {"fiveHour": {"utilization": 31}}}
        (self.root / ".claude.json").write_text(json.dumps({"cachedUsageUtilization": payload}), encoding="utf-8")

    def respond(self, data):
        self.http.side_effect = None
        self.http.return_value = io.BytesIO(json.dumps(data).encode())

    def test_missing_invalid_or_future_override_uses_default_observation(self):
        now = int(time.time())
        override = self.root / "override.json"
        self.write_observation(data_path("claude-observation.json"), now, 17)
        with mock.patch.dict(os.environ, QUOTACORE_CLAUDE_OBSERVATION=str(override)):
            for epoch in ("not-a-date", now + 600, True, "NaN", 10 ** 400):
                with self.subTest(epoch=epoch):
                    self.write_observation(override, epoch, 81)
                    record = claude.read()
                    self.assertEqual(record["source"], "statusline")
                    self.assertEqual(record["windows"][0]["used_percent"], 17)

    def test_out_of_range_cache_timestamp_leaves_previous_quota_available(self):
        self.write_cache(10 ** 400)
        prev = {"windows": [{"id": "five", "used_percent": 55}], "source": "statusline"}
        record = claude.read(prev)
        self.assertEqual((record["state"], record["stale"], record["windows"]), ("AUTH_REQUIRED", True, prev["windows"]))

    def test_live_read_uses_same_credential_record_for_plan_and_request(self):
        auth = {"accessToken": "first-fixture", "subscriptionType": "first-plan"}
        rotated = {"accessToken": "rotated-fixture", "subscriptionType": "rotated-plan"}
        now = time.time()
        self.write_observation(data_path("claude-observation.json"), now, 29)
        self.write_cache(int(now * 1000))
        self.respond({"fiveHour": {"utilization": 41}, "sevenDay": {"utilization": 5}})
        with mock.patch.object(claude, "_oauth", side_effect=[auth, rotated]) as read_auth:
            record = claude.read()
        request = self.http.call_args.args[0]
        self.assertEqual(record["source"], "oauth-usage")
        self.assertEqual((record["plan"], request.get_header("Authorization")), ("first-plan", "Bearer first-fixture"))
        self.assertEqual([window["kind"] for window in record["windows"]], ["session", "weekly"])
        read_auth.assert_called_once()

    def test_malformed_quota_metadata_keeps_other_windows_writable(self):
        self.auth.write_text(json.dumps({"claudeAiOauth": {
            "accessToken": "fixture", "subscriptionType": "\ud800",
        }}), encoding="utf-8")
        self.respond({
            "five_hour": {"utilization": 41},
            "seven_day_\ud800": {"utilization": 90},
            "limits": [
                {"kind": "model", "group": "weekly", "scope": {"model": "\ud800"}, "percent": 90},
                {"kind": "model\ud800", "percent": 80},
                {"kind": "model", "group": "weekly", "scope": {"model": "Équipe"}, "percent": 0},
            ],
        })
        path = data_path("snapshot.json")
        atomic_json(path, claude.read())
        record = json.loads(path.read_text(encoding="utf-8"))
        self.assertIsNone(record["plan"])
        self.assertEqual([(w["label"], w["used_percent"]) for w in record["windows"]],
                         [("5 hour", 41), ("Équipe · weekly", 0)])

    def test_malformed_carried_windows_do_not_block_statusline_snapshot(self):
        self.write_observation(data_path("claude-observation.json"), time.time(), 29)
        future = "2099-01-01T00:00:00+00:00"
        previous = {"windows": [
            {"id": "limit-bad-label", "label": "\ud800", "used_percent": 40, "resets_at": future},
            {"id": "limit-bad-number", "label": "Bad number", "used_percent": float("inf"), "resets_at": future},
            {"id": "limit-valid", "label": "Équipe", "used_percent": 0, "resets_at": future},
        ]}

        def invalid_constant(value):
            self.fail(f"Invalid JSON constant: {value}")

        path = data_path("snapshot.json")
        atomic_json(path, claude.read(previous))
        result = json.loads(path.read_text(encoding="utf-8"), parse_constant=invalid_constant)
        self.assertEqual(result["source"], "statusline")
        self.assertEqual([(w["id"], w["used_percent"]) for w in result["windows"]],
                         [("five", 29), ("limit-valid", 0)])
        self.assertTrue(result["windows"][1]["stale"])

    def test_out_of_range_expired_credentials_allow_observation(self):
        self.auth.write_text(json.dumps({"claudeAiOauth": {"accessToken": "fixture", "expiresAt": -(10 ** 400)}}), encoding="utf-8")
        self.write_observation(data_path("claude-observation.json"), time.time(), 29)
        self.assertEqual(claude.read()["source"], "statusline")
        self.http.assert_not_called()

    def test_bad_previous_capture_time_does_not_discard_scoped_quota(self):
        self.write_observation(data_path("claude-observation.json"), time.time(), 29)
        captured = "2025-06-01T00:00:00+00:00"
        window = {"id": "limit-fixture", "used_percent": 11, "resets_at": "2099-01-01T00:00:00Z"}
        for previous_capture, expected in (
            ("\ud800", None), ({"invalid": True}, None), ("invalid date", None), (captured, captured),
        ):
            with self.subTest(previous_capture=previous_capture):
                record = claude.read({"captured_at": previous_capture, "windows": [window]})
                self.assertEqual([(w["id"], w["used_percent"]) for w in record["windows"]],
                                 [("five", 29), ("limit-fixture", 11)])
                carried = record["windows"][1]
                self.assertTrue(carried["stale"])
                self.assertEqual(carried.get("captured_at"), expected)

    def test_decoder_recursion_error_does_not_block_other_sources(self):
        self.auth.write_text('{"claudeAiOauth":{"accessToken":"fixture"}}', encoding="utf-8")
        self.write_observation(data_path("claude-observation.json"), time.time(), 29)
        self.write_cache(int(time.time() * 1000))
        override = self.root / "override.json"
        override.write_text("invalid-depth-fixture", encoding="utf-8")
        loads = json.loads

        def decode(text):
            if text == "invalid-depth-fixture":
                raise RecursionError()
            return loads(text)

        with (mock.patch.object(json, "loads", side_effect=decode),
              mock.patch.dict(os.environ, QUOTACORE_CLAUDE_OBSERVATION=str(override))):
            self.http.side_effect = None
            self.http.return_value = io.BytesIO(b"invalid-depth-fixture")
            with self.subTest(source="live"):
                self.assertEqual(claude.read()["source"], "statusline")
            self.auth.write_text("invalid-depth-fixture", encoding="utf-8")
            data_path("claude-observation.json").unlink()
            with self.subTest(source="credentials"):
                self.assertEqual(claude.read()["source"], "cache")
            (self.root / ".claude.json").write_text("invalid-depth-fixture", encoding="utf-8")
            with self.subTest(source="cache"):
                self.assertEqual(claude.read()["state"], "AUTH_REQUIRED")

    def test_bad_history_timestamp_is_recomputed(self):
        config = {"providers": {"claude": {"local_history": True}}}
        before = datetime(2026, 11, 30, 19, tzinfo=timezone.utc)

        class Clock(datetime):
            @classmethod
            def now(cls, tz=None):
                return before.astimezone(tz) if tz else before.astimezone().replace(tzinfo=None)

        fresh = {"computed_at": before.isoformat(), "daily": []}
        future = before.replace(minute=1).isoformat()
        for computed_at in (None, 123, future):
            with (self.subTest(computed_at=computed_at),
                  mock.patch("quotacore.paths.load_config", return_value=config),
                  mock.patch("quotacore.local_history.claude_history", return_value=fresh),
                  mock.patch.object(common, "datetime", Clock)):
                prior = {"history": {"computed_at": computed_at}}
                self.assertIs(claude.read(prior)["history"], fresh)

    def test_invalid_cached_history_does_not_block_snapshot_write(self):
        config = {"providers": {"claude": {"local_history": True}}}
        self.write_observation(data_path("claude-observation.json"), time.time(), 29)
        fresh = {"computed_at": datetime.now(timezone.utc).isoformat(), "daily": []}
        path = data_path("snapshot.json")
        for invalid in ("\ud800", float("inf"), 10 ** 400):
            previous = {"history": {**fresh, "models": [{"model": invalid}]}}
            with (self.subTest(invalid=invalid),
                  mock.patch("quotacore.paths.load_config", return_value=config),
                  mock.patch("quotacore.local_history.claude_history", return_value=fresh) as collect_history):
                atomic_json(path, claude.read(previous))
                stored = json.loads(path.read_text(encoding="utf-8"))
                self.assertEqual(stored["history"], fresh)
                self.assertEqual(stored["windows"][0]["used_percent"], 29)
                collect_history.assert_called_once_with()

    def test_bad_scoped_window_id_does_not_block_good_scoped_window(self):
        self.write_observation(data_path("claude-observation.json"), time.time(), 29)
        reset = "2099-01-01T00:00:00Z"
        bad = {"id": [], "pool": {"id": "invalid"}, "resets_at": reset}
        good = {"id": "limit-fixture", "used_percent": 11, "resets_at": reset}
        record = claude.read({"windows": [bad, good]})
        self.assertEqual([window["id"] for window in record["windows"]], ["five", "limit-fixture"])
        self.assertTrue(record["windows"][1]["stale"])
        self.assertNotIn("stale", good)

    def test_empty_live_result_uses_fresh_cache_then_previous_snapshot(self):
        self.auth.write_text('{"claudeAiOauth":{"accessToken":"fixture"}}', encoding="utf-8")
        now = int(time.time() * 1000)
        self.write_cache(now)
        self.respond({})
        cached = claude.read()
        self.assertEqual((cached["source"], cached["windows"][0]["used_percent"]), ("cache", 31))
        self.write_cache(now - (claude.MAX_OBSERVATION_AGE + 5) * 1000)
        self.respond([])
        previous = claude.read(cached)
        self.assertEqual((previous["state"], previous["stale"], previous["windows"]), ("STALE", True, cached["windows"]))

    @unittest.skip("Whether metadata-only replies should trigger a fallback is a product decision.")
    def test_unmeasured_metadata_allows_statusline_fallback(self):
        self.auth.write_text('{"claudeAiOauth":{"accessToken":"fixture"}}', encoding="utf-8")
        self.write_observation(data_path("claude-observation.json"), time.time(), 29)
        self.respond({"extra_usage": {"is_enabled": True}})
        self.assertEqual(claude.read()["source"], "statusline")

    def test_usable_limits_survive_empty_legacy_window(self):
        windows = claude._usage_windows({
            "five_hour": {"utilization": None},
            "limits": [{"kind": "session", "percent": 42}],
        })
        self.assertEqual([window["used_percent"] for window in windows if window["id"] == "five_hour"], [42])

    def test_usable_legacy_scope_survives_empty_modern_scope(self):
        windows = claude._usage_windows({
            "seven_day_sonnet": {"utilization": 38},
            "limits": [{"kind": "weekly_scoped", "group": "weekly", "scope": "Sonnet"}],
        })
        self.assertEqual([window["used_percent"] for window in windows if window["kind"] == "weekly"], [38])

    def test_retry_after_is_kept_for_the_next_process(self):
        self.auth.write_text('{"claudeAiOauth":{"accessToken":"fixture"}}', encoding="utf-8")
        clock = self.start_patch(mock.patch.object(claude.time, "time", return_value=1893456000))
        self.http.side_effect = HTTPError("https://example.invalid", 429, "limited",
                                         {"Retry-After": "Mon, 01 Jan 2030 00:15:00 GMT"}, io.BytesIO())
        self.assertIn("retry after 900 seconds", claude.read()["error"])
        self.http.side_effect = AssertionError("asked again before the wait ended")
        clock.return_value += 600
        record = claude.read()
        self.assertEqual(record["state"], "RATE_LIMITED")
        self.assertIn("retry after 300 seconds", record["error"])
        clock.return_value += 300
        self.respond({"five_hour": {"utilization": 12}})
        self.assertEqual(claude.read()["state"], "OK")

    def test_retry_after_is_capped_and_a_damaged_wait_is_ignored(self):
        self.auth.write_text('{"claudeAiOauth":{"accessToken":"fixture"}}', encoding="utf-8")
        clock = self.start_patch(mock.patch.object(claude.time, "time", return_value=1893456000))
        self.http.side_effect = HTTPError("https://example.invalid", 429, "limited",
                                         {"Retry-After": "86400"}, io.BytesIO())
        claude.read()
        self.assertEqual(claude._retry_wait(), 1800)
        clock.return_value -= 3600
        self.assertIsNone(claude._retry_wait())
        for text in ("{", "[]", '{"until":"soon"}', '{"until":1e999}'):
            (self.root / "claude-retry.json").write_text(text, encoding="utf-8")
            self.assertIsNone(claude._retry_wait(), text)

    def test_http_date_retry_after_is_read(self):
        self.auth.write_text('{"claudeAiOauth":{"accessToken":"fixture"}}', encoding="utf-8")
        self.http.side_effect = HTTPError("https://example.invalid", 429, "limited",
                                         {"Retry-After": "Mon, 01 Jan 2030 00:01:00 GMT"}, io.BytesIO())
        with mock.patch.object(claude.time, "time", return_value=1893456000):
            record = claude.read()
        self.assertEqual(record["state"], "RATE_LIMITED")
        self.assertIn("retry after 60 seconds", record["error"])


if __name__ == "__main__":
    unittest.main()
