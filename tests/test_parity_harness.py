import contextlib
import io
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch

PARITY = Path(__file__).resolve().parent / "parity"
with patch.object(sys, "path", [str(PARITY), *sys.path]):
    import harness


class ParityHarnessTests(unittest.TestCase):
    def test_unknown_filter_fails_at_cli(self):
        completed = subprocess.run(
            [sys.executable, str(PARITY / "run.py"), sys.executable, "__missing_parity_case__"],
            capture_output=True, text=True, timeout=15,
        )
        self.assertNotEqual(completed.returncode, 0)
        self.assertIn("no parity cases", (completed.stdout + completed.stderr).lower())

    def compare_children(self, timed_out=(), known=None):
        original_run = harness.run
        execute = subprocess.run
        case = harness.Case("controlled", [["status"]], programs=(), known=known)

        def run_child(case, command, home, server, extra):
            side = "python" if extra else "rust"
            source = "import time; time.sleep(10)" if side in timed_out else "print('ok')"
            return original_run(case, [sys.executable, "-c", source], home, server, extra)

        def with_short_timeout(*args, **kwargs):
            return execute(*args, **{**kwargs, "timeout": 0.5})

        output = io.StringIO()
        with patch.object(harness, "run", side_effect=run_child), patch.object(
            harness.subprocess, "run", side_effect=with_short_timeout
        ), contextlib.redirect_stdout(output):
            result = harness.main([case], "unused", jobs=1)
        return result, output.getvalue()

    def test_equal_completed_children_pass(self):
        result, output = self.compare_children()
        self.assertEqual(result, 0, output)
        self.assertIn("1 of 1 cases match", output)

    def test_a_repeated_request_does_not_hide_a_missing_one(self):
        first, second = (("GET", path, [("accept", "*/*")], "") for path in ("/usage", "/profile"))
        side = lambda *requests: {"outputs": [], "files": {}, "requests": sorted(requests)}
        case = harness.Case("requests", [])
        self.assertEqual(harness.differences(case, side(first, first, second), side(second, first, first)), [])
        found = harness.differences(case, side(first, first, second), side(first, second, second))
        self.assertEqual(len(found), 2)
        self.assertIn("only from python, 1x", found[0])
        self.assertIn("/usage", found[0])
        self.assertIn("only from rust, 1x", found[1])
        self.assertIn("/profile", found[1])

    def test_the_line_of_a_broken_history_is_compared(self):
        case = harness.Case("export", [["history", "--export", "json"]])
        side = lambda error: {"outputs": [(2, "", error)], "files": {}, "requests": []}
        old = side("Error: Malformed quota history at line 4\n")
        self.assertEqual(harness.differences(case, old, side("Malformed quota history at line 4\n")), [])
        for error in ("", "Malformed quota history\n", "Malformed quota history at line 9\n"):
            self.assertEqual(len(harness.differences(case, old, side(error))), 1)

    def test_double_timeout_fails_even_for_known_difference(self):
        result, output = self.compare_children(("python", "rust"), known="expected output difference")
        self.assertEqual(result, 1, output)
        for text in ("controlled", "status", "timeout", "python", "rust"):
            self.assertIn(text, output.lower())

    def test_each_single_timeout_fails(self):
        for side in ("python", "rust"):
            with self.subTest(side=side):
                result, output = self.compare_children((side,))
                self.assertEqual(result, 1, output)
                self.assertIn("timeout", output.lower())
                self.assertIn(side, output.lower())
