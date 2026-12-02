import io
import json
import os
import stat
import signal
import subprocess
import sys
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
from quotacore.schema import meter_record, window_record


class SchemaTests(unittest.TestCase):
    def test_invalid_window_percent_stays_unknown(self):
        for raw in (float("nan"), float("inf"), float("-inf"), 10**400, True):
            with self.subTest(raw=raw):
                window = window_record("primary", "Session", raw)
                self.assertIsNone(window["used_percent"])
                self.assertTrue(window["hidden_by_default"])
                reset = "2030-01-01T12:00:00+00:00"
                window = window_record("primary", "Session", raw, resets_at=reset)
                self.assertEqual(window["resets_at"], reset)
                self.assertNotIn("hidden_by_default", window)

    def test_invalid_meter_measurements_preserve_zero_and_serialize(self):
        for invalid in (float("nan"), 1e308 - (-1e308), 10**400):
            with self.subTest(invalid=invalid):
                meter = meter_record("balance", "Balance", "USD", used=0,
                                     limit=invalid, remaining=invalid)
                payload = json.loads(json.dumps(meter, allow_nan=False))
                self.assertEqual(payload["used"], 0)
                self.assertIsNone(payload["limit"])
                self.assertIsNone(payload["remaining"])
        exact = 2**53 + 1
        self.assertEqual(meter_record("balance", "Balance", "USD", remaining=exact)["remaining"], exact)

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
        chain.assert_called_once_with(command, raw.encode("utf-8"), shell=False)
        self.assertEqual(output.getvalue(), "statusline\n")

    def test_chain_receives_original_stdin_bytes(self):
        command = [sys.executable, "-c", "import sys; sys.stdout.buffer.write(sys.stdin.buffer.read())"]
        path = hooks.data_path("claude-observation.json")
        for raw in (
            '{"rate_limits":{"five_hour":{"used_percentage":42}},"note":"é"}\r\n'.encode("utf-8"),
            b'{"malformed":"\xff"}\r\n',
        ):
            with self.subTest(raw=raw), io.TextIOWrapper(io.BytesIO(raw), encoding="utf-8") as stdin:
                path.unlink(missing_ok=True)
                captured = io.BytesIO()
                with io.TextIOWrapper(captured, encoding="utf-8") as stdout:
                    with patch("sys.stdin", stdin), redirect_stdout(stdout):
                        self.assertEqual(hooks.run_hook("claude", command), 0)
                    self.assertEqual(captured.getvalue(), raw)
                if b"\xff" in raw:
                    self.assertFalse(path.exists())
                else:
                    self.assertEqual(json.loads(path.read_text(encoding="utf-8"))["five"], 42)

    def test_stdin_limit_counts_original_bytes_before_chaining(self):
        limit = 1024 * 1024
        raw = b"{}\r\n" + b" " * (limit - 4)
        for payload, code in ((raw, 0), (raw + b" ", 125)):
            with self.subTest(size=len(payload)), io.TextIOWrapper(io.BytesIO(payload), encoding="utf-8") as stdin:
                with (patch("sys.stdin", stdin), redirect_stdout(io.StringIO()),
                      patch.object(hooks, "_chain", return_value=(0, b"")) as chain):
                    self.assertEqual(hooks.run_hook("claude", ["fixture"]), code)
                if code == 0:
                    chain.assert_called_once()
                    self.assertTrue(chain.call_args.args[1] == raw, "Boundary payload changed")
                else:
                    chain.assert_not_called()

    def test_chain_closes_stdin_when_write_fails(self):
        class BrokenPipe(io.BytesIO):
            def write(self, _data):
                raise BrokenPipeError

        with (patch.object(subprocess, "Popen") as popen,
              patch.object(hooks.os, "killpg", create=True)):
            process = popen.return_value
            process.stdin = BrokenPipe()
            process.stdout = io.BytesIO(b"statusline\n")
            process.wait.return_value = 7
            self.assertEqual(hooks._chain(["fixture"], "input"), (7, b"statusline\n"))
            self.assertTrue(process.stdin.closed)

    def test_chain_reaps_child_when_pipe_worker_cannot_start(self):
        real_start = hooks.threading.Thread.start
        for failed_worker in (0, 1):
            with self.subTest(failed_worker=failed_worker):
                workers = []

                def start(worker):
                    workers.append(worker)
                    if len(workers) - 1 == failed_worker:
                        raise RuntimeError("worker start failed")
                    real_start(worker)

                with (
                    patch.object(subprocess, "Popen") as popen,
                    patch.object(hooks.threading.Thread, "start", autospec=True, side_effect=start),
                    patch.object(hooks.os, "killpg", create=True) as kill_group,
                ):
                    process = popen.return_value
                    process.stdin = io.BytesIO()
                    process.stdout = io.BytesIO()
                    with self.assertRaisesRegex(RuntimeError, "worker start failed"):
                        hooks._chain(["fictional-statusline"], "")
                    if os.name == "nt":
                        process.kill.assert_called_once_with()
                    else:
                        kill_group.assert_called_once_with(process.pid, signal.SIGKILL)
                    process.wait.assert_called_once()
                    self.assertTrue(process.stdin.closed)
                    self.assertTrue(process.stdout.closed)
                    self.assertFalse(any(worker.is_alive() for worker in workers))
