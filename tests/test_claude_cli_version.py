import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from quotacore.providers import claude


class ClaudeCliVersionCacheTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.exe = self.root / "claude"
        self.exe.write_bytes(b"one")
        os.utime(self.exe, (1_000, 1_000))
        for patch in (mock.patch.dict(os.environ, {"QUOTACORE_HOME": str(self.root / "data")}),
                      mock.patch.object(claude.shutil, "which", return_value=str(self.exe))):
            patch.start()
            self.addCleanup(patch.stop)
        self.addCleanup(setattr, claude, "_CLAUDE_CLI_VERSION", None)

    def resolve(self, output, code=0):
        claude._CLAUDE_CLI_VERSION = None  # every refresh is a new process
        done = subprocess.CompletedProcess([], code, stdout=output)
        with mock.patch.object(claude.subprocess, "run", return_value=done) as run:
            return claude._claude_cli_version(), run.call_count

    def test_next_process_reuses_the_version_until_the_binary_changes(self):
        self.assertEqual(self.resolve("9.8.7 (Claude Code)"), ("9.8.7", 1))
        self.assertEqual(self.resolve("0.0.0"), ("9.8.7", 0))
        os.utime(self.exe, (2_000, 2_000))
        self.assertEqual(self.resolve("9.9.0"), ("9.9.0", 1))

    def test_failed_probe_is_not_remembered(self):
        self.assertEqual(self.resolve("", 1), (claude.CLAUDE_CLI_VERSION_FALLBACK, 1))
        self.assertEqual(self.resolve("9.8.7"), ("9.8.7", 1))

    def test_damaged_cache_is_probed_again(self):
        self.assertEqual(self.resolve("9.8.7"), ("9.8.7", 1))
        for text in ("[]", "{", '{"key": null}'):
            (self.root / "data" / "claude-cli-version.json").write_text(text, encoding="utf-8")
            self.assertEqual(self.resolve("9.8.7"), ("9.8.7", 1))


if __name__ == "__main__":
    unittest.main()
