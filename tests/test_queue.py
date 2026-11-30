"""Queue acceptance tests with synthetic snapshots and executables."""
import json
import os
import signal
import stat
import subprocess
import sys
import tempfile
import time
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

from quotacore import queue
from quotacore.paths import atomic_json
from quotacore.schema import provider_record, snapshot, window_record


@unittest.skipUnless(sys.platform.startswith("linux"), "Linux command queue")
class QueueTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.env = {**os.environ, "QUOTACORE_HOME": str(self.root)}
        self.prefix = [sys.executable, "-m", "quotacore", "queue"]
        self.jobs_path = self.root / "queue" / "jobs.json"
        self.now = datetime.now(timezone.utc)
        self.output = self.root / "output.json"

    def cli(self, *args, check=True):
        return subprocess.run([*self.prefix, *args], env=self.env, capture_output=True,
                              text=True, timeout=10, check=check)

    def jobs(self, *args):
        return json.loads(self.cli("list", *args).stdout)["jobs"]

    def add(self, *argv, when="percent<80", provider="codex"):
        return self.cli("add", "--provider", provider, "--when", when, "--", *argv).stdout.strip()

    def write_quota(self, session, weekly=17, *, captured=None, session_at=None,
                    weekly_at=None, provider="codex", state="OK"):
        captured = captured or self.now - timedelta(seconds=2)
        session_at = session_at or self.now + timedelta(hours=1)
        weekly_at = weekly_at or self.now + timedelta(days=1)
        windows = [
            window_record("primary", "5 hour", session, session_at.isoformat(), kind="session"),
            window_record("secondary", "7 day", weekly, weekly_at.isoformat(), kind="weekly"),
            window_record("scoped", "7 day", 100, weekly_at.isoformat(), kind="weekly",
                          pool={"id": "scoped", "label": "Scoped"}),
        ]
        atomic_json(self.root / "snapshot.json", snapshot([
            provider_record(provider, provider, state=state, captured_at=captured.isoformat(),
                            windows=windows)
        ]))

    def add_writer(self, *args, **kwargs):
        return self.add(sys.executable, "-c",
                        "import json, pathlib, sys; pathlib.Path(sys.argv[1]).write_text(json.dumps(sys.argv[2:])); sys.exit(7)",
                        str(self.output), *args, **kwargs)

    def test_empty_add_and_remove(self):
        self.assertEqual(self.jobs(), [])
        self.assertFalse(self.jobs_path.parent.exists())
        job_id = self.add_writer("fictional")
        jobs = self.jobs()
        self.assertEqual([(job["id"], job["state"]) for job in jobs], [(job_id, "pending")])
        summary = self.jobs("--summary")[0]
        self.assertNotIn("argv", summary)
        self.assertNotIn("cwd", summary)
        self.cli("remove", job_id)
        self.assertEqual(self.jobs(), [])
        self.assertEqual(self.cli("remove", job_id, check=False).returncode, 1)
        self.assertEqual(self.cli("add", "echo", check=False).returncode, 2)
        for rule in ("percent<0", "percent<101", "percent<1.5", "immediate"):
            self.assertEqual(self.cli("add", "--when", rule, "--", "echo", check=False).returncode, 2)

    def test_uses_xdg_state_directory(self):
        del self.env["QUOTACORE_HOME"]
        self.env["XDG_STATE_HOME"] = str(self.root)
        self.add_writer()
        self.assertTrue((self.root / "quotacore" / "queue" / "jobs.json").is_file())

    def test_private_files_and_insecure_mode(self):
        self.add_writer()
        self.cli("run-due")
        for path in self.jobs_path.parent.iterdir():
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600, path.name)
        self.assertEqual(stat.S_IMODE(self.jobs_path.parent.stat().st_mode), 0o700)
        self.jobs_path.chmod(0o644)
        self.assertIn("Unsafe queue file", self.cli("list", check=False).stderr)
        self.assertIn("Unsafe queue file", self.cli("run-due", check=False).stderr)
        self.assertEqual(stat.S_IMODE(self.jobs_path.stat().st_mode), 0o644)

    def test_foreign_owned_queue_is_rejected_before_read(self):
        self.add_writer()
        info = self.jobs_path.stat()
        foreign = os.stat_result((*info[:4], os.getuid() + 1, *info[5:]))
        with mock.patch.object(os, "fstat", return_value=foreign), self.assertRaises(PermissionError):
            queue.read_jobs(self.jobs_path.parent)

    def test_insecure_state_ancestor_is_rejected(self):
        shared = self.root / "shared"
        shared.mkdir()
        shared.chmod(0o777)
        self.env["QUOTACORE_HOME"] = str(shared / "state")
        self.assertIn("Unsafe queue ancestor", self.cli("add", "--", "echo", check=False).stderr)
        self.assertFalse((shared / "state").exists())

    def test_symlink_and_hardlink_are_rejected(self):
        self.add_writer()
        moved = self.root / "other.json"
        self.jobs_path.rename(moved)
        for link in (self.jobs_path.symlink_to, self.jobs_path.hardlink_to):
            link(moved)
            self.assertEqual(self.cli("list", check=False).returncode, 1)
            self.jobs_path.unlink()

    def test_literal_argv_and_result(self):
        self.write_quota(24, provider="claude")
        marker = self.root / "injected"
        argv = [";", f"$(touch {marker})", "", "two words"]
        self.add_writer(*argv, provider="claude")
        self.cli("run-due")
        self.assertEqual(json.loads(self.output.read_text()), argv)
        self.assertFalse(marker.exists())
        job = self.jobs()[0]
        self.assertEqual((job["state"], job["result"], job["exit_code"]), ("finished", "failed", 7))
        self.output.unlink()
        self.cli("run-due")
        self.assertFalse(self.output.exists())

    def test_capture_success_and_launch_error(self):
        self.write_quota(15)
        self.add(str(self.root / "missing-program"))
        self.add(sys.executable, "-c", "pass")
        self.cli("run-due")
        self.assertEqual([(j["result"], j["exit_code"]) for j in self.jobs()],
                         [("launch-error", None), ("succeeded", 0)])

    def test_rejects_unsafe_working_directory_before_launch(self):
        shared = self.root / "shared"
        shared.mkdir()
        shared.chmod(0o777)
        group_writable = self.root / "group-writable"
        group_writable.mkdir()
        group_writable.chmod(0o770)
        link = self.root / "link"
        link.symlink_to(self.root, target_is_directory=True)
        deleted = self.root / "deleted"
        deleted.mkdir()
        deleted.rmdir()
        regular_file = self.root / "file"
        regular_file.touch()
        foreign = self.root / "foreign"
        foreign.mkdir()
        lstat = os.lstat

        def stat_directory(path):
            info = lstat(path)
            if path == foreign:
                return os.stat_result((*info[:4], os.getuid() + 1, *info[5:]))
            return info

        self.write_quota(15)
        private_argument = "synthetic-private-argument"
        self.add_writer(private_argument)
        saved = self.jobs()
        job_id = saved[0]["id"]
        for cwd in (shared, group_writable, link, f"{link}/", deleted, regular_file, foreign):
            with self.subTest(cwd=cwd):
                queue.save_jobs(self.jobs_path.parent, [{**saved[0], "cwd": str(cwd)}])
                with (mock.patch.dict(os.environ, self.env),
                      mock.patch.object(os, "lstat", side_effect=stat_directory),
                      mock.patch.object(queue.subprocess, "run", return_value=mock.Mock(returncode=0)) as launch,
                      mock.patch.object(sys, "stderr") as stderr):
                    self.assertEqual(queue.run_due(self.jobs_path.parent), 0)
                launch.assert_not_called()
                message = "".join(call.args[0] for call in stderr.write.call_args_list)
                self.assertIn(job_id, message)
                self.assertIn("working directory", message)
                self.assertNotIn(private_argument, message)
                job = self.jobs()[0]
                self.assertEqual((job["state"], job["result"], job["exit_code"]),
                                 ("finished", "launch-error", None))

    def test_percent_waits_for_all_windows_and_fresh_snapshot(self):
        self.add_writer()
        self.cli("run-due")
        self.assertFalse(self.output.exists())
        for session, weekly, options in [
            (20, 80, {}), (80, 20, {}), (None, 20, {}), (20, None, {}),
            (10, 10, {"state": "STALE"}),
            (10, 10, {"captured": self.now - timedelta(minutes=11)}),
            (10, 10, {"session_at": self.now - timedelta(seconds=1)}),
            (10, 10, {"provider": "claude"}),
        ]:
            with self.subTest(session=session, weekly=weekly, options=options):
                self.write_quota(session, weekly, **options)
                self.cli("run-due")
                self.assertFalse(self.output.exists())
        self.write_quota(79, 79)
        self.assertIsNotNone(self.jobs()[0]["next_at"])
        self.cli("run-due")
        self.assertTrue(self.output.exists())

    def test_reset_requires_post_reset_observation(self):
        reset = self.now - timedelta(seconds=10)
        self.write_quota(100, 100, captured=self.now - timedelta(minutes=1),
                         session_at=reset - timedelta(seconds=10), weekly_at=reset)
        self.add_writer(when="reset")
        self.assertEqual(self.jobs()[0]["reset_at"], reset.isoformat())
        self.cli("run-due")
        self.assertFalse(self.output.exists())
        self.write_quota(12, 20, captured=reset - timedelta(seconds=1))
        self.cli("run-due")
        self.assertFalse(self.output.exists())
        self.write_quota(12, 100)
        self.cli("run-due")
        self.assertFalse(self.output.exists())
        self.write_quota(0, 20)
        path = self.root / "snapshot.json"
        value = json.loads(path.read_text())
        value["providers"][0]["windows"][0]["resets_at"] = None
        atomic_json(path, value)
        self.cli("run-due")
        self.assertTrue(self.output.exists())

    def test_reset_arms_from_first_observation_when_missing_at_add(self):
        self.add_writer(when="reset")
        self.assertIsNone(self.jobs()[0]["reset_at"])
        reset = self.now + timedelta(minutes=5)
        self.write_quota(20, session_at=reset)
        self.assertEqual(self.jobs()[0]["next_at"], reset.isoformat())
        self.cli("run-due")
        self.assertEqual(self.jobs()[0]["reset_at"], reset.isoformat())
        self.assertFalse(self.output.exists())

    def test_concurrent_worker_and_interrupted_job(self):
        self.write_quota(30)
        started = self.root / "started"
        release = self.root / "release"
        stopped = self.root / "stopped"
        job_id = self.add(sys.executable, "-c", """
import os, pathlib, sys, time
started, release, stopped = map(pathlib.Path, sys.argv[1:])
started.write_text(str(os.getpid()))
while not release.exists():
    time.sleep(.02)
stopped.touch()
""", str(started), str(release), str(stopped))
        with subprocess.Popen([*self.prefix, "run-due"], env=self.env) as worker:
            try:
                for _ in range(100):
                    if started.exists() and started.stat().st_size:
                        break
                    time.sleep(.02)
                self.assertTrue(started.exists())
                self.assertEqual(self.jobs()[0]["state"], "running")
                self.assertEqual(self.cli("remove", job_id, check=False).returncode, 1)
                self.add_writer()
                self.cli("run-due")
                self.assertFalse(self.output.exists())
                worker.kill()
                worker.wait(timeout=5)
                self.cli("run-due")
                self.assertFalse(self.output.exists())
                self.assertEqual(self.jobs()[0]["state"], "running")
            finally:
                release.touch()
                for _ in range(100):
                    if stopped.exists():
                        break
                    time.sleep(.02)
                else:
                    if started.exists() and started.stat().st_size:
                        os.kill(int(started.read_text()), signal.SIGKILL)
        for _ in range(20):
            self.cli("run-due")
            if self.output.exists():
                break
            time.sleep(.02)
        self.assertTrue(self.output.exists())
        self.assertEqual(self.jobs()[0]["result"], "interrupted")
