import json
import os
from datetime import datetime, timedelta, timezone
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from quotacore import __main__ as cli
from quotacore.paths import config_dir
from quotacore.providers import METADATA


class FirstRunRecoveryTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        state = temporary.name
        self.root = Path(state)
        self.env = {
            "HOME": state, "USERPROFILE": state, "QUOTACORE_HOME": state,
            "AI_USAGE_DESKTOP_SETTINGS": str(self.root / "settings.json"),
            "PATH": state,
        }
        environment = patch.dict(os.environ, self.env, clear=True)
        environment.start()
        self.addCleanup(environment.stop)
        self.snapshot = self.root / "snapshot.json"

    def run_cli(self, command):
        return subprocess.run([sys.executable, "-B", "-m", "quotacore", command],
                              env=self.env, text=True, capture_output=True, timeout=10)

    def test_bad_snapshot_shapes_recover_in_doctor_and_refresh(self):
        for contents in ("", '{"providers":', '{"providers":null}', '{"providers":true}',
                         '{"providers":[{"id":[]},{"id":{}}]}', "[" * 1100 + "]" * 1100):
            with self.subTest(contents=contents[:30]):
                self.snapshot.write_text(contents, encoding="utf-8")
                report = cli.doctor()
                self.assertEqual(len(report["providers"]), len(METADATA))
                self.assertEqual(cli.write_snapshot(), json.loads(self.snapshot.read_text()))

    def test_invalid_config_reports_recovery_and_preserves_prior_snapshot(self):
        previous = cli.write_snapshot()
        config = config_dir() / "config.json"
        for contents in ("broken-private-fixture", "[]", "[" * 1100 + "]" * 1100):
            with self.subTest(contents=contents[:30]):
                config.write_text(contents, encoding="utf-8")
                for command in ("provider-config", "doctor", "write"):
                    result = self.run_cli(command)
                    self.assertEqual(result.returncode, 3, result.stderr)
                    self.assertIn("Check config.json and its permissions", result.stderr)
                    self.assertNotIn("broken-private-fixture", result.stderr)
                    self.assertEqual(result.stdout, "")
                self.assertEqual(config.read_text(encoding="utf-8"), contents)
                self.assertEqual(json.loads(self.snapshot.read_text()), previous)

    def test_unreadable_config_does_not_replace_snapshot_or_show_onboarding(self):
        previous = cli.write_snapshot()
        config = config_dir() / "config.json"
        config.unlink()
        config.mkdir()
        for command in ("provider-config", "write"):
            result = self.run_cli(command)
            self.assertEqual(result.returncode, 3, result.stderr)
            self.assertIn("Check config.json and its permissions", result.stderr)
        self.assertTrue(config.is_dir())
        self.assertEqual(json.loads(self.snapshot.read_text()), previous)

    def test_doctor_reports_unknown_age_for_invalid_or_future_captures(self):
        config = config_dir() / "config.json"
        config.write_text('{"providers":{"codex":{"enabled":true}}}', encoding="utf-8")
        now = datetime.now(timezone.utc)
        future = (now + timedelta(days=1)).isoformat()
        for stamp in (future, 123, "invalid"):
            with self.subTest(stamp=stamp):
                record = {"id": "codex", "state": "OK", "captured_at": stamp}
                self.snapshot.write_text(json.dumps({"providers": [record]}), encoding="utf-8")
                provider = next(row for row in cli.doctor()["providers"] if row["id"] == "codex")
                self.assertIsNone(provider["age_seconds"])
