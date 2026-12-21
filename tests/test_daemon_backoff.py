import tempfile
import unittest
from unittest import mock
from quotacore import __main__ as cli
from quotacore.schema import provider_record


class DaemonBackoffTests(unittest.TestCase):
    def run_daemon(self, rounds, interval=300):
        """Run one loop per state map and return the providers each loop left alone."""
        clock, sleeps, skipped = [1000.0], [], []

        def write(*, skip):
            skipped.append(set(skip))
            states = rounds[len(skipped) - 1]
            return {"providers": [{"id": key, "state": states.get(key, "OK")} for key in cli.PROVIDERS]}

        def sleep(delay):
            sleeps.append(delay)
            clock[0] += delay
            if len(sleeps) == len(rounds):
                raise KeyboardInterrupt

        with mock.patch.object(cli, "write_snapshot", side_effect=write), \
             mock.patch.object(cli.time, "monotonic", side_effect=lambda: clock[0]), \
             mock.patch.object(cli.time, "sleep", side_effect=sleep):
            cli.daemon(interval)
        self.assertEqual(sleeps, [interval] * len(rounds))
        return skipped

    def test_failing_provider_waits_alone(self):
        down = {"codex": "SOURCE_UNAVAILABLE"}
        # Waits of 30, 60 and 120 seconds after the reads at 0, 30 and 90 seconds.
        self.assertEqual(self.run_daemon([down] * 8, interval=30),
                         [set(), set(), {"codex"}, set(), {"codex"}, {"codex"}, {"codex"}, set()])

    def test_success_or_disabled_clears_the_wait(self):
        down = {"codex": "SOURCE_UNAVAILABLE"}
        for state in ("OK", "DISABLED"):
            with self.subTest(state=state):
                self.assertEqual(self.run_daemon([down, down, {}, {"codex": state}, down, {}], interval=30),
                                 [set(), set(), {"codex"}, set(), set(), set()])

    def test_skipped_provider_keeps_its_previous_record(self):
        previous = provider_record("codex", "Codex", state="SOURCE_UNAVAILABLE", error="offline")
        config = {"initialized": True, "providers": {key: {"enabled": key == "codex"} for key in cli.PROVIDERS}}
        with tempfile.TemporaryDirectory() as home, mock.patch.dict("os.environ", {"QUOTACORE_HOME": home}), \
             mock.patch.object(cli, "load_config", return_value=config), \
             mock.patch.object(cli, "_read_snapshot", return_value={"providers": [previous]}), \
             mock.patch.object(cli.PROVIDERS["codex"], "read", side_effect=AssertionError("asked while waiting")):
            records = {row["id"]: row for row in cli.collect({"codex"})["providers"]}
        self.assertEqual((records["codex"]["state"], records["codex"]["error"]), ("SOURCE_UNAVAILABLE", "offline"))


if __name__ == "__main__":
    unittest.main()
