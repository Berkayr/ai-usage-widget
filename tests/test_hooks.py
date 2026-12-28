import io
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from quotacore import hooks
from quotacore.providers import gemini


class HookTests(unittest.TestCase):
    def test_chain_forwards_original_bytes(self):
        command = [sys.executable, "-c", "import sys; sys.stdout.buffer.write(sys.stdin.buffer.read())"]
        for raw in (b'{\r\n"label": "caf\xc3\xa9"\r\n}\r\n', b"invalid utf-8: \xff\r\n"):
            with self.subTest(raw=raw):
                stdout = io.BytesIO()
                with io.TextIOWrapper(io.BytesIO(raw), encoding="utf-8", errors="surrogateescape") as stdin:
                    with mock.patch("sys.stdin", stdin), mock.patch("sys.stdout", mock.Mock(buffer=stdout)):
                        code = hooks.run_hook("claude", command)
                self.assertEqual(code, 0)
                self.assertEqual(stdout.getvalue(), raw)

    def test_input_limit_counts_original_bytes_before_chaining(self):
        limit = 1024 * 1024
        for raw, expected_code in ((b"\r\n" * (limit // 2), 0), (b"\r\n" * (limit // 2) + b" ", 125)):
            with self.subTest(size=len(raw)), \
                 io.TextIOWrapper(io.BytesIO(raw), encoding="utf-8") as stdin, \
                 mock.patch("sys.stdin", stdin), \
                 mock.patch.object(hooks, "_chain", return_value=(0, b"")) as chain:
                self.assertEqual(hooks.run_hook("claude", ["fixture"]), expected_code)
                self.assertEqual(chain.call_count, int(expected_code == 0))

    def test_exact_stdout_limit_preserves_output_and_chain_exit_status(self):
        script = "import sys; sys.stdout.buffer.write(b'x' * (64 * 1024)); sys.exit(7)"
        code, output = hooks._chain([sys.executable, "-c", script], "")
        self.assertEqual(code, 7)
        self.assertEqual(output, b"x" * (64 * 1024))

    def test_chain_closes_stdin_after_write_failure(self):
        with mock.patch.object(subprocess, "Popen") as popen:
            process = popen.return_value
            process.stdin = mock.Mock(spec=io.BufferedWriter)
            process.stdin.write.side_effect = BrokenPipeError
            process.stdout.read.side_effect = [b"finished", b""]
            process.wait.return_value = 7
            with mock.patch.object(hooks, "os", SimpleNamespace(name="nt")):
                self.assertEqual(hooks._chain(["fixture"], "payload"), (7, b"finished"))
            process.stdin.close.assert_called_once_with()

    def test_chain_reaps_child_when_pipe_worker_cannot_start(self):
        real_start = threading.Thread.start
        for failing_worker in (0, 1):
            starts = iter(range(2))

            def start(thread):
                if next(starts) == failing_worker:
                    raise RuntimeError("fixture thread startup failure")
                real_start(thread)

            with self.subTest(failing_worker=failing_worker), \
                 mock.patch.object(hooks, "os", SimpleNamespace(name="nt")), \
                 mock.patch.object(subprocess, "Popen") as popen, \
                 mock.patch.object(threading.Thread, "start", autospec=True, side_effect=start):
                process = popen.return_value
                process.stdout.read.return_value = b""
                with self.assertRaisesRegex(RuntimeError, "fixture thread startup failure"):
                    hooks._chain(["fixture"], "payload")
                process.kill.assert_called_once_with()
                process.wait.assert_called_once()
                process.stdout.close.assert_called_once_with()
                process.stdin.close.assert_called_once_with()

    def test_claude_observation_keeps_valid_usage_with_invalid_reset(self):
        invalid_resets = (float("nan"), float("inf"), -(10 ** 400), 1e30, True, "1900000000")
        for reset in invalid_resets:
            payload = {"rate_limits": {
                "five_hour": {"used_percentage": 10, "resets_at": reset},
                "seven_day": {"used_percentage": 25, "resets_at": 1900000000},
            }}
            with self.subTest(reset=reset), tempfile.TemporaryDirectory() as root, \
                 mock.patch.dict(os.environ, {"QUOTACORE_HOME": root}), \
                 mock.patch("sys.stdin", io.StringIO(json.dumps(payload))):
                self.assertEqual(hooks.run_hook("claude"), 0)
                raw = hooks.data_path("claude-observation.json").read_text(encoding="utf-8")
                observation = json.loads(raw)
                self.assertNotIn("five_reset", observation)
                self.assertEqual(observation["five"], 10)
                self.assertEqual(observation["seven"], 25)
                self.assertEqual(observation["seven_reset"], 1900000000)

    def test_legacy_agy_hook_updates_snapshot_at_configured_path(self):
        payload = {"plan_tier": "Example tier", "quota": {
            "fixture": {"remaining_fraction": 0.75, "window": "5h"},
            "unmeasured": {"remaining_fraction": None},
        }}
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "custom" / "gemini.json"
            with mock.patch.dict(os.environ, {"QUOTACORE_HOME": root, "QUOTACORE_GEMINI_SNAPSHOT": str(path)}), \
                 mock.patch("sys.stdin", io.StringIO(json.dumps(payload))):
                self.assertEqual(hooks.run_hook("agy"), 0)
                result = gemini.read_snapshot()
                self.assertIsNotNone(result)
                self.assertEqual(result["plan"], "Example tier")
                self.assertEqual([(window["id"], window["used_percent"]) for window in result["windows"]],
                                 [("fixture", 25.0)])
                self.assertFalse(hooks.data_path("gemini-kota.json").exists())

    def test_current_agy_hook_matches_grouped_usage(self):
        quota = {
            "3p-5h": {"remaining_fraction": 1},
            "3p-weekly": {"remaining_fraction": 1},
            "gemini-5h": {"remaining_fraction": 1, "reset_time": "2030-01-01T19:32:25Z", "reset_in_seconds": 17999},
            "gemini-weekly": {"remaining_fraction": 0.8, "reset_time": "2030-01-06T00:46:17Z", "reset_in_seconds": 468831},
        }
        payload = {"version": "1.6.1", "product": "antigravity", "plan_tier": "Example tier", "quota": quota}
        groups = [
            {"name": name, "buckets": [
                {"id": f"{prefix}-{duration}", "window": duration, **quota[f"{prefix}-{duration}"]}
                for duration in ("weekly", "5h")
            ]}
            for prefix, name in (("gemini", "Gemini Models"), ("3p", "Claude and GPT models"))
        ]
        expected, plan = gemini.windows_from_usage({"command": {"data": {"groups": groups, "plan_tier": "Example tier"}}})
        result = hooks._agy(payload)
        self.assertEqual(result["windows"], expected)
        self.assertEqual(result["plan"], plan)

        quota["unknown"] = {"remaining_fraction": 0.75}
        quota["legacy"] = {"remaining_fraction": 0.5, "window": "2h"}
        windows = {window["id"]: window for window in hooks._agy(payload)["windows"]}
        self.assertEqual(windows["unknown"]["used_percent"], 25)
        self.assertEqual(windows["unknown"]["kind"], "other")
        self.assertEqual(windows["unknown"]["label"], "Gemini · unknown")
        self.assertEqual(windows["unknown"]["pool"], {"id": "main", "label": "Gemini"})
        self.assertEqual(windows["legacy"]["window_minutes"], 120)
        self.assertEqual(windows["legacy"]["pool"]["id"], "main")

    @unittest.skip("The normalized output limit and oversized-input policy need a compatibility decision")
    def test_agy_normalization_bounds_published_snapshot_size(self):
        group = {"name": "x" * 8192, "buckets": [
            {"id": f"fixture-{index}", "remaining_fraction": 0.75, "window": "5h"}
            for index in range(128)
        ]}
        raw = json.dumps({"command": {"data": {"groups": [group]}}})
        limit = 1024 * 1024
        self.assertLess(len(raw.encode("utf-8")), limit)

        with mock.patch("sys.stdin", io.StringIO(raw)), \
             mock.patch.object(hooks, "snapshot_path", return_value=Path("fictional.json")), \
             mock.patch.object(hooks, "write_snapshot") as write:
            self.assertEqual(hooks.run_hook("agy"), 0)
        for call in write.call_args_list:
            self.assertLessEqual(len(json.dumps(call.args[1], ensure_ascii=False).encode("utf-8")), limit)

    def test_agy_bad_plan_text_does_not_discard_usable_quota(self):
        payload = {"plan_tier": "\ud800", "quota": {
            "fixture": {"remaining_fraction": 0.75, "window": "5h"},
        }}
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "gemini.json"
            with mock.patch.dict(os.environ, {"QUOTACORE_GEMINI_SNAPSHOT": str(path)}), \
                 mock.patch("sys.stdin", io.StringIO(json.dumps(payload))):
                self.assertEqual(hooks.run_hook("agy"), 0)
                result = gemini.read_snapshot()
                self.assertIsNotNone(result)
                self.assertEqual(result["windows"][0]["used_percent"], 25.0)
                self.assertIsNone(result["plan"])

    def test_delayed_older_claude_observation_keeps_newer_snapshot(self):
        older_captured = threading.Event()
        release_older = threading.Event()
        parse = hooks._claude

        def read(_size):
            percent = 10 if threading.current_thread() is older else 20
            return json.dumps({"rate_limits": {"five_hour": {"used_percentage": percent}}})

        def capture(payload):
            result = parse(payload)
            result["epoch"] = result["five"]
            if threading.current_thread() is older:
                older_captured.set()
                if not release_older.wait(timeout=2):
                    return None
            return result

        older = threading.Thread(target=hooks.run_hook, args=("claude",))
        with tempfile.TemporaryDirectory() as root, \
             mock.patch.dict(os.environ, {"QUOTACORE_HOME": root}), \
             mock.patch("sys.stdin", SimpleNamespace(read=read)), \
             mock.patch.object(hooks, "_claude", side_effect=capture):
            older.start()
            try:
                self.assertTrue(older_captured.wait(timeout=2))
                self.assertEqual(hooks.run_hook("claude"), 0)
            finally:
                release_older.set()
                older.join(timeout=2)
            self.assertFalse(older.is_alive())
            raw = hooks.data_path("claude-observation.json").read_text(encoding="utf-8")
            self.assertEqual(json.loads(raw)["five"], 20)

    def test_claude_observation_replaces_unusable_previous_snapshot(self):
        payload = {"rate_limits": {"five_hour": {"used_percentage": 0}}}
        for previous in (b"\xff", b"{", b'{"epoch": 1e30, "five": 10}'):
            with self.subTest(previous=previous), tempfile.TemporaryDirectory() as root, \
                 mock.patch.dict(os.environ, {"QUOTACORE_HOME": root}), \
                 mock.patch("sys.stdin", io.StringIO(json.dumps(payload))):
                path = hooks.data_path("claude-observation.json")
                path.write_bytes(previous)
                self.assertEqual(hooks.run_hook("claude"), 0)
                self.assertEqual(json.loads(path.read_text(encoding="utf-8"))["five"], 0)

    def observe(self, before, reading, *, age=30, snapshot=None):
        """The stored observation after one status line reported (percent, minutes to reset) per window."""
        now = time.time()
        fields = lambda windows: {name: value for key, (used, minutes) in windows.items()
                                  for name, value in ((key, used), (key + "_reset", round(now) + minutes * 60))}
        names = {"five": "five_hour", "seven": "seven_day"}
        payload = {"rate_limits": {names[key]: {"used_percentage": used, "resets_at": round(now) + minutes * 60}
                                   for key, (used, minutes) in reading.items()}}
        with tempfile.TemporaryDirectory() as root, mock.patch.dict(os.environ, {"QUOTACORE_HOME": root}), \
             mock.patch("sys.stdin", io.StringIO(json.dumps(payload))):
            path = hooks.data_path("claude-observation.json")
            path.write_text(json.dumps({"epoch": now - age, **fields(before)}))
            if snapshot:
                source, used, live_age = snapshot
                used = used if isinstance(used, dict) else dict.fromkeys(before, used)
                hooks.data_path("snapshot.json").write_text(json.dumps({"providers": [{
                    "id": "claude", "source": source, "captured_at": hooks.timestamp(now - live_age),
                    "windows": [{"id": names[key], "used_percent": used[key], "resets_at": hooks.timestamp(round(now) + minutes * 60)}
                                for key, (_, minutes) in before.items() if key in used]}]}))
            self.assertEqual(hooks.run_hook("claude"), 0)
            stored = json.loads(path.read_text(encoding="utf-8"))
            return {key: stored[key] for key in names if key in stored}

    def test_idle_sessions_do_not_replace_a_newer_claude_reading(self):
        fresh = {"five": (24, 60), "seven": (42, 4000)}
        for stale in ({"seven": (34, 4000)}, {"seven": (31, 4000)}, {"five": (20, 60), "seven": (42, 4000)},
                      {"five": (90, -30), "seven": (42, 4000)}, {"five": (90, 20), "seven": (42, 4000)}):
            with self.subTest(stale=stale):
                self.assertEqual(self.observe(fresh, stale), {"five": 24, "seven": 42})

    def test_newer_claude_readings_are_stored(self):
        fresh = {"five": (24, 60), "seven": (42, 4000)}
        for reading in ({"five": (24, 60), "seven": (43, 4000)}, {"five": (0, 300), "seven": (42, 4000)},
                        {"five": (1, 300), "seven": (3, 10000)}, {"five": (25, 60), "seven": (2, 9000)}):
            with self.subTest(reading=reading):
                self.assertEqual(self.observe(fresh, reading), {key: used for key, (used, _) in reading.items()})
        self.assertEqual(self.observe({"five": (24, -1), "seven": (42, 4000)}, {"seven": (42, 4000)}), {"seven": 42})

    def test_a_held_claude_reading_gives_way_to_a_real_drop(self):
        fresh, lower = {"five": (24, 60), "seven": (42, 4000)}, {"five": (24, 60), "seven": (5, 4000)}
        held, dropped = {"five": 24, "seven": 42}, {"five": 24, "seven": 5}
        self.assertEqual(self.observe(fresh, lower, age=46 * 60), dropped)
        # A live reading taken after the held one settles which of the two is current.
        self.assertEqual(self.observe(fresh, lower, snapshot=("oauth-usage", 5, 10)), dropped)
        self.assertEqual(self.observe(fresh, lower, snapshot=("oauth-usage", 5, 300)), held)
        self.assertEqual(self.observe(fresh, lower, snapshot=("statusline", 5, 10)), held)
        self.assertEqual(self.observe(fresh, lower, snapshot=("oauth-usage", 41.6, 10)), held)

    def test_a_confirmed_drop_does_not_lower_the_other_window(self):
        fresh, lower = {"five": (24, 60), "seven": (42, 4000)}, {"five": (20, 60), "seven": (5, 4000)}
        for api, stored in (({"five": 24, "seven": 42}, {"five": 24, "seven": 42}),
                            ({"five": 20, "seven": 5}, {"five": 20, "seven": 5}),
                            ({"five": 24, "seven": 5}, {"five": 24, "seven": 5}),
                            ({"five": 20, "seven": 42}, {"five": 20, "seven": 42}),
                            ({"seven": 5}, {"five": 24, "seven": 5})):
            with self.subTest(api=api):
                self.assertEqual(self.observe(fresh, lower, snapshot=("oauth-usage", api, 10)), stored)

    @unittest.skip("Changing the hook exit status for an unlaunchable chain needs a CLI contract decision")
    def test_missing_chain_program_reports_failure(self):
        with mock.patch("sys.stdin", io.StringIO("{}")), \
             mock.patch.object(subprocess, "Popen", side_effect=FileNotFoundError):
            self.assertNotEqual(hooks.run_hook("claude", ["missing-fixture"]), 0)
