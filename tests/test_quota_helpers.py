import io
import json
import os
import stat
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import patch

from quotacore import hooks
from quotacore.consent import DISCLOSURES
from quotacore.privacy import restrict_file
from quotacore.providers import PROVIDERS
from quotacore.providers.common import make_window
from quotacore.schema import window_record


class SchemaTests(unittest.TestCase):
    def test_unrepresentable_duration_keeps_the_quota_reading(self):
        for duration in (float("inf"), float("-inf")):
            with self.subTest(duration=duration):
                window = make_window("session", "Session", 42, "2030-01-01T12:00:00Z",
                                     duration, "session")
                self.assertIsNone(window["window_minutes"])
                self.assertEqual(window["used_percent"], 42)
                self.assertEqual(window["resets_at"], "2030-01-01T12:00:00+00:00")

    def test_window_percentage_is_bounded_and_zero_remains_visible(self):
        for raw, expected in ((-1, 0), (0, 0), (100, 100), (101, 100)):
            with self.subTest(raw=raw):
                window = window_record("primary", "Session", raw)
                self.assertEqual(window["used_percent"], expected)
                self.assertNotIn("hidden_by_default", window)

    def test_incomplete_pool_is_omitted_and_missing_usage_stays_unknown(self):
        for pool in ({"id": "main"}, {"label": "Primary"}):
            with self.subTest(pool=pool):
                window = window_record("primary", "Session", None, pool=pool)
                self.assertNotIn("pool", window)
                self.assertIsNone(window["used_percent"])
                self.assertTrue(window["hidden_by_default"])


class ConsentTests(unittest.TestCase):
    def test_each_registered_provider_has_an_access_disclosure(self):
        for provider_id in PROVIDERS:
            with self.subTest(provider_id=provider_id):
                self.assertTrue(DISCLOSURES[provider_id].strip())


class PrivacyTests(unittest.TestCase):
    @unittest.skipIf(os.name == "nt", "POSIX mode bits")
    def test_restrict_file_revokes_group_and_other_access(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "fictional-observation.json"
            path.write_text("fictional observation", encoding="utf-8")
            path.chmod(0o644)
            restrict_file(path)
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600)
            self.assertEqual(path.read_text(encoding="utf-8"), "fictional observation")


class HookTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        env = patch.dict(os.environ, QUOTACORE_HOME=temp.name)
        env.start()
        self.addCleanup(env.stop)

    def test_claude_persists_only_quota_fields_at_valid_bounds(self):
        data = {
            "account": {"email": "fixture@example.invalid"},
            "workspace": {"current_dir": "/sample/private-workspace"},
            "rate_limits": {
                "five_hour": {"used_percentage": 0, "note": "fixture private note"},
                "seven_day": {"used_percentage": 100, "resets_at": 1900000000},
            },
        }
        with patch("sys.stdin", io.StringIO(json.dumps(data))):
            self.assertEqual(hooks.run_hook("claude"), 0)
        path = hooks.data_path("claude-observation.json")
        observed = json.loads(path.read_text(encoding="utf-8"))
        self.assertIsInstance(observed.pop("epoch"), float)
        self.assertEqual(observed, {"five": 0.0, "seven": 100.0, "seven_reset": 1900000000.0})

    def test_claude_ignores_invalid_quota_without_dropping_valid_window(self):
        for invalid in (-1, 101, True, None):
            with self.subTest(invalid=invalid):
                data = {"rate_limits": {
                    "five_hour": {"used_percentage": invalid},
                    "seven_day": {"used_percentage": 20},
                }}
                with patch("sys.stdin", io.StringIO(json.dumps(data))), patch.object(hooks, "atomic_json") as save:
                    self.assertEqual(hooks.run_hook("claude"), 0)
                save.assert_called_once()
                snapshot = save.call_args.args[1]
                self.assertEqual(snapshot["seven"], 20.0)
                self.assertNotIn("five", snapshot)

    def test_claude_keeps_usage_when_reset_timestamp_is_invalid(self):
        path = hooks.data_path("claude-observation.json")
        for reset in (10**400, float("inf"), float("nan"), 10**12):
            with self.subTest(reset=reset):
                path.unlink(missing_ok=True)
                payload = {"rate_limits": {
                    "five_hour": {"used_percentage": 42, "resets_at": reset},
                    "seven_day": {"used_percentage": 20, "resets_at": 1900000000},
                }}
                with patch("sys.stdin", io.StringIO(json.dumps(payload))):
                    self.assertEqual(hooks.run_hook("claude"), 0)
                observed = json.loads(path.read_text(encoding="utf-8"))
                self.assertNotIn("five_reset", observed)
                self.assertEqual(observed["five"], 42)
                self.assertEqual(observed["seven"], 20)
                self.assertEqual(observed["seven_reset"], 1900000000)

    def test_observation_write_failure_still_runs_chained_hook(self):
        raw = '{"rate_limits":{"five_hour":{"used_percentage":42}}}'
        command = ["fictional-statusline"]
        output = io.StringIO()
        with (
            patch("sys.stdin", io.StringIO(raw)),
            patch.object(hooks, "atomic_json", side_effect=PermissionError) as save,
            patch.object(hooks, "_chain", return_value=(7, b"statusline\n")) as chain,
            redirect_stdout(output),
        ):
            self.assertEqual(hooks.run_hook("claude", command), 7)
        save.assert_called_once()
        chain.assert_called_once_with(command, raw, shell=False)
        self.assertEqual(output.getvalue(), "statusline\n")
