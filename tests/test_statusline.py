import json
import os
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

from quotacore import statusline


class StatuslineTests(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.path = Path(root.name) / "snapshot.json"
        self.env = {**os.environ, "QUOTACORE_HOME": root.name}
        self.now = datetime.now(timezone.utc)
        self.payload = {"rate_limits": {"five_hour": {"used_percentage": 42},
                                       "seven_day": {"used_percentage": 61}}}

    def snapshot(self, *providers, age=0):
        self.path.write_text(json.dumps({"generated_at": (self.now - timedelta(minutes=age)).isoformat(),
                                         "providers": list(providers)}), encoding="utf-8")

    def cli(self, *args, data=b""):
        result = subprocess.run([sys.executable, "-m", "quotacore", "statusline", *args],
                                input=data, capture_output=True, env=self.env, timeout=5)
        self.assertEqual((result.returncode, result.stderr), (0, b""))
        line = result.stdout.decode("utf-8")
        self.assertEqual(len(line.splitlines()), 1)
        return line.rstrip("\n")

    def test_prefers_claude_stdin_and_reads_other_providers_from_snapshot(self):
        self.snapshot({"id": "claude", "state": "OK", "windows": [{"kind": "session", "used_percent": 9}]},
                      {"id": "codex", "state": "OK", "windows": [{"kind": "session", "used_percent": 12}]})
        self.assertEqual(self.cli("--provider", "claude,codex", data=json.dumps(self.payload).encode()),
                         "5h 42% · 7d 61% · codex 12%")
        self.assertEqual(self.cli("--provider", "claude,codex"), "5h 9% · 7d ? · codex 12%")
        self.assertEqual(list(self.path.parent.iterdir()), [self.path])

    def test_partial_input_and_old_snapshot_mark_only_cached_windows(self):
        self.snapshot({"id": "claude", "state": "OK", "windows": [{"kind": "weekly", "used_percent": 61}]}, age=11)
        del self.payload["rate_limits"]["seven_day"]
        report = json.loads(self.cli("--provider", "claude", "--format", "json",
                                     data=json.dumps(self.payload).encode()))
        self.assertEqual(report, {"text": "5h 42% · 7d 61% · stale", "stale": True, "providers": [
            {"id": "claude", "windows": [{"kind": "session", "used_percent": 42, "stale": False},
                                         {"kind": "weekly", "used_percent": 61, "stale": True}]}]})

    def test_empty_corrupt_or_unusable_input_and_snapshot_are_unknown(self):
        cases = ((b"", None), (b"\xff", b"{"), (b"[]", b'{"providers": null}'),
                 (b" " * (1024 * 1024 + 1), b"null"))
        for data, snapshot in cases:
            with self.subTest(snapshot=snapshot):
                if snapshot is not None:
                    self.path.write_bytes(snapshot)
                self.assertEqual(self.cli(data=data), "5h ? · 7d ? · codex ? · gemini ?")

    def test_actual_zero_and_stale_estimated_zero_are_distinct(self):
        self.snapshot({"id": "gemini", "state": "OK", "windows": [{"kind": "weekly", "used_percent": 0}]},
                      {"id": "codex", "state": "STALE", "windows": [
                          {"kind": "session", "used_percent": 0, "estimated": True},
                          {"kind": "session", "used_percent": 10, "pool": {"id": "model"}}]})
        self.assertEqual(self.cli("--provider", "gemini,codex", "--format", "powerline", "--no-color"),
                         "gemini 0% \ue0b0 codex ? \ue0b0 stale")

    def test_expired_input_and_old_provider_capture_are_stale(self):
        self.payload["rate_limits"]["five_hour"]["resets_at"] = int(self.now.timestamp()) - 60
        self.snapshot({"id": "codex", "state": "OK", "captured_at": (self.now - timedelta(minutes=11)).isoformat(),
                       "windows": [{"kind": "session", "used_percent": 12}]})
        report = json.loads(self.cli("--provider", "claude,codex", "--format", "json",
                                     data=json.dumps(self.payload).encode()))
        self.assertEqual(report["text"], "5h 42% · 7d 61% · codex 12% · stale")
        self.assertEqual([window["stale"] for row in report["providers"] for window in row["windows"]],
                         [True, False, True])

    def test_powerline_colors_respect_both_opt_outs(self):
        observation = {"five": 82}
        for no_color, env, colored in ((False, {}, True), (True, {}, False), (False, {"NO_COLOR": "1"}, False)):
            with self.subTest(no_color=no_color, env=env), \
                 mock.patch.dict(os.environ, {**env, "QUOTACORE_HOME": self.env["QUOTACORE_HOME"]}, clear=True), \
                 mock.patch.object(statusline, "_claude_input", return_value=observation), \
                 mock.patch("sys.stdout") as stdout:
                stdout.isatty.return_value = True
                self.assertEqual(statusline.run(("claude",), "powerline", no_color), 0)
                self.assertEqual(b"\x1b[31m82%\x1b[0m" in stdout.buffer.write.call_args.args[0], colored)
