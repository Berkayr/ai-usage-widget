import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest.mock import patch

from quotacore import __main__ as cli
from quotacore import hooks, statusline
from quotacore.forecast import read_daily_quota, read_samples
from quotacore.paths import atomic_json

NOW = datetime(2030, 1, 8, tzinfo=timezone.utc)


def window(wid, kind, used, minutes, **extra):
    return {"id": wid, "kind": kind, "used_percent": used,
            "resets_at": (NOW + timedelta(minutes=minutes)).isoformat(), **extra}


class StatuslineTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        env = patch.dict(os.environ, QUOTACORE_HOME=temp.name, COLUMNS="", XDG_CONFIG_HOME=temp.name)
        env.start()
        self.addCleanup(env.stop)
        os.environ.pop("NO_COLOR", None)
        for module in (hooks, statusline):
            clock = patch.object(module, "datetime", wraps=datetime)
            clock.start().now.return_value = NOW
            self.addCleanup(clock.stop)
        self.session = window("five_hour", "session", 38, 229)
        self.week = window("seven_day", "weekly", 72, 4000)
        self.live = {"model": {"display_name": "Sonnet"},
                     "context_window": {"used_percentage": 54},
                     "rate_limits": {"five_hour": {"used_percentage": 61,
                                                    "resets_at": (NOW + timedelta(minutes=125)).timestamp()}}}
        self.providers = [
            {"id": "claude", "state": "OK", "windows": [self.session, self.week]},
            {"id": "codex", "state": "OK", "windows": [window("f", "session", 12, 150)]},
            {"id": "gemini", "state": "OK", "windows": [window("daily", "daily", 40, 50)]},
            {"id": "copilot", "state": "DISABLED", "windows": [window("s", "session", 23, 140)]},
            {"id": "jetbrains", "state": "OK", "windows": [window("s", "session", 23, 140, hidden_by_default=True)]},
        ]
        self.snapshot()

    def snapshot(self):
        atomic_json(self.root / "snapshot.json", {"providers": self.providers, "generated_at": NOW.isoformat()})

    def run_cli(self, command, *args, payload=None):
        raw = json.dumps(payload) if isinstance(payload, dict) else payload or ""
        stdout = io.StringIO()
        with patch("sys.stdin", io.StringIO(raw)), redirect_stdout(stdout), \
             patch.object(cli, "collect", side_effect=AssertionError("network")):
            code = cli.main([command, *args])
        self.assertEqual(code, 0)
        return stdout.getvalue().strip()

    def render(self, *args, payload=None):
        return self.run_cli("statusline", *args, payload=payload)

    def test_live_quota_wins_per_window_and_writes_hook_observation_and_sample(self):
        output = self.render("--no-color", payload=self.live)
        self.assertIn("CL 61% 2h05", output)
        self.assertIn("W 72%", output)
        self.assertNotIn("CL 38%", output)
        observed = json.loads((self.root / "claude-observation.json").read_text())
        self.assertEqual(observed, hooks._claude(self.live))
        record, = read_samples(NOW)
        self.assertEqual((record["p"], record["w"], record["u"]), ("claude", "five", 61))

    def test_existing_hook_also_writes_usage_samples(self):
        with patch("sys.stdin", io.StringIO(json.dumps(self.live))):
            self.assertEqual(cli.main(["hook", "claude"]), 0)
        data, = read_samples(NOW)
        self.assertEqual([data["p"], data["w"], data["u"]], ["claude", "five", 61])
        daily, = read_daily_quota(NOW)
        self.assertEqual((daily["window"], daily["peak_used_percent"], daily["samples_count"]), ("five", 61, 1))

    def test_empty_invalid_and_missing_snapshot(self):
        for payload in ("", "bad{", "[1,2]", "{" * 10000):
            with self.subTest(payload=payload[:20]):
                output = self.render("--no-color", payload=payload)
                self.assertIn("CL 38% 3h49", output)
        (self.root / "snapshot.json").unlink()
        self.assertEqual(self.render("--no-color"), "AI Usage")
        self.assertIn("CL 61%", self.render("--no-color", payload=self.live))

    def test_input_limit_and_pipe_timeout(self):
        self.assertIn("CL 38%", self.render("--no-color", payload=" " * (1024 * 1024 + 1)))
        with subprocess.Popen([sys.executable, "-m", "quotacore", "statusline", "--no-color"],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE) as process:
            try:
                self.assertEqual(process.wait(timeout=2), 0)
                self.assertIn(b"CL 38%", process.stdout.read())
            finally:
                if process.poll() is None:
                    process.kill()

    def test_presets_and_flags(self):
        compact = self.render("--preset", "compact", "--no-color", payload=self.live)
        self.assertNotIn("Sonnet", compact)
        self.assertNotIn("Ctx", compact)
        full = self.render("--preset", "full", "--no-color", payload=self.live)
        for expected in ("Sonnet", "CL 61%", "⇡3%", "W 72%", "Ctx 54%", "CX 12% / GM 40%"):
            self.assertIn(expected, full)
        self.assertNotIn("JETBRAINS", full)
        self.assertNotIn("CP", full)
        lines = self.render("--preset", "two-line", "--no-color", payload=self.live).splitlines()
        self.assertEqual(len(lines), 2)
        self.assertIn("Sonnet", lines[0])
        self.assertIn("W 72%", lines[1])
        self.assertEqual(self.render("--segments", "pace,model", "--ascii", "--no-color",
                                     payload=self.live), "+3% | Sonnet")

    def test_widget_visibility_filters_other_provider_windows(self):
        settings = self.root / "ai-usage" / "settings.json"
        atomic_json(settings, {"limitVisibility": {"codex/main": False}})
        # On Windows the widget settings location follows APPDATA.
        with patch.dict(os.environ, APPDATA=str(self.root)):
            self.assertEqual(self.render("--segments", "others", "--no-color"), "GM 40%")

    def test_limits_hidden_in_the_widget_are_hidden_in_the_terminal(self):
        self.providers = self.providers[:3]
        self.snapshot()
        settings = self.root / "display-settings.json"
        cases = (
            # Settings, status --line, statusline, the providers status --json marks.
            ({}, "CL 38% │ CX 12% │ GM 40%", "CL 61% 2h05 · W 72% · Ctx 54% · CX 12% / GM 40%", ()),
            ({"hiddenProviders": ["codex"]}, "CL 38% │ GM 40%", "CL 61% 2h05 · W 72% · Ctx 54% · GM 40%", ("codex",)),
            ({"hiddenProviders": ["codex~main"]}, "CL 38% │ GM 40%", "CL 61% 2h05 · W 72% · Ctx 54% · GM 40%", ("codex",)),
            ({"limitVisibility": {"codex/main": False}}, "CL 38% │ GM 40%", "CL 61% 2h05 · W 72% · Ctx 54% · GM 40%", ("codex",)),
            ({"hiddenProviders": ["claude"]}, "CX 12% │ GM 40%", "Ctx 54% · CX 12% / GM 40%", ("claude",)),
            ({"limitVisibility": {"claude/main": False}}, "CX 12% │ GM 40%", "Ctx 54% · CX 12% / GM 40%", ("claude",)),
            ({"hiddenProviders": ["claude", "codex", "gemini"]}, "AI Usage", "Ctx 54%", ("claude", "codex", "gemini")),
            ({"hiddenProviders": "codex", "limitVisibility": ["codex/main"]}, "CL 38% │ CX 12% │ GM 40%",
             "CL 61% 2h05 · W 72% · Ctx 54% · CX 12% / GM 40%", ()),
        )
        for private in (False, True):
            for choices, line, statusline_text, hidden in cases:
                with self.subTest(choices=choices, private=private), \
                     patch.dict(os.environ, {"AI_USAGE_DESKTOP_SETTINGS": str(settings)}):
                    atomic_json(settings, {**choices, "privacy": {"hide_account": private}})
                    self.assertEqual(self.run_cli("status", "--line"), line)
                    self.assertEqual(self.render("--segments", "session,weekly,context,others", "--no-color",
                                                 payload=self.live), statusline_text)
                    # Scripts still get every row; nothing but the mark is added.
                    rows = json.loads(self.run_cli("status", "--json"))
                    self.assertEqual([row["provider"] for row in rows], ["claude", "claude", "codex", "gemini"])
                    self.assertEqual({row["provider"] for row in rows if row.get("hidden")}, set(hidden))
                    self.assertTrue(all(row["hidden"] is True for row in rows if "hidden" in row))

    def test_hidden_account_names_allow_a_provider_without_an_id(self):
        self.providers = [{**self.providers[0], "id": None}]
        self.snapshot()
        settings = self.root / "display-settings.json"
        settings.write_text('{"privacy":{"hide_account":true}}')
        with patch.dict(os.environ, AI_USAGE_DESKTOP_SETTINGS=str(settings)):
            self.assertIn("38%", self.run_cli("status", "--line"))

    def test_width_drops_low_priority_segments(self):
        args = ("--preset", "full", "--no-color")
        output = self.render(*args, "--width", "20", payload=self.live)
        self.assertLessEqual(len(output), 20)
        self.assertIn("CL 61%", output)
        self.assertNotIn("Sonnet", output)
        with patch.dict(os.environ, COLUMNS="20"):
            self.assertEqual(self.render(*args, payload=self.live), output)

    def test_colors_and_no_color_environment(self):
        self.assertIn("\x1b[32mCL 38%", self.render())
        self.assertIn("\x1b[33mW 72%", self.render())
        live = {"rate_limits": {"five_hour": {"used_percentage": 80}}}
        self.assertIn("\x1b[31mCL 80%", self.render(payload=live))
        with patch.dict(os.environ, NO_COLOR=""):
            self.assertNotIn("\x1b[", self.render())

    def test_config_and_single_invalid_marker(self):
        config = self.root / "statusline.json"
        atomic_json(config, {"preset": "full", "segments": ["model"], "color": False})
        self.assertEqual(self.render(payload=self.live), "Sonnet")
        self.assertIn("W 72%", self.render("--segments", "weekly", payload=self.live))
        for value in ([], {"preset": []}, {"segments": "model"}, {"segments": ["typo"]}, {"color": 0}):
            with self.subTest(value=value):
                atomic_json(config, value)
                output = self.render("--no-color", payload=self.live)
                self.assertEqual(output.count("!cfg"), 1)
                self.assertIn("CL 61%", output)

    def test_the_invalid_marker_never_replaces_quota_data(self):
        for width in range(4, 40):
            args = ("--no-color", "--ascii", "--width", str(width))
            (self.root / "statusline.json").unlink(missing_ok=True)
            valid = self.render(*args, payload=self.live)
            atomic_json(self.root / "statusline.json", {"segments": ["typo"]})
            marked = self.render(*args, payload=self.live)
            with self.subTest(width=width):
                self.assertLessEqual(len(marked), width)
                shown = valid if "%" in valid else ""
                fits = len(shown) + len(" | " if shown else "") + len("!cfg") <= width
                self.assertEqual(marked, " | ".join(filter(None, [shown, "!cfg" if fits else ""])) or valid)

    def test_internal_exception_falls_back_successfully(self):
        with patch.object(statusline, "_render", side_effect=RuntimeError):
            self.assertEqual(self.render(), "AI Usage")

    def test_chain_output_precedes_local_output_and_gets_original_input(self):
        raw = '{\r\n"fixture": true\r\n}'
        command = json.dumps([sys.executable, "-c",
                              "import sys; sys.stdout.buffer.write(sys.stdin.buffer.read())"])
        output = self.render("--chain-cmd", command, "--no-color", payload=raw)
        self.assertTrue(output.startswith(raw + "\nCL 38%"))
        output = self.render("--chain-shell", "echo chained", "--no-color")
        self.assertTrue(output.startswith("chained\nCL 38%"))

    def test_a_failed_chain_keeps_both_lines(self):
        failed = self.render("--chain-shell", "echo chained; exit 7", "--no-color")
        self.assertEqual(failed, self.render("--chain-shell", "echo chained", "--no-color"))
        self.assertTrue(failed.startswith("chained\nCL 38%"))

    def test_fresh_limit_countdown_and_will_last_hidden(self):
        self.assertIn("~1h56m", self.render("--no-color"))
        sample = {"t": (NOW - timedelta(minutes=20)).timestamp(), "p": "claude",
                  "w": "five", "u": 22.1, "r": self.session["resets_at"]}
        (self.root / "usage-samples.jsonl").write_text(json.dumps(sample) + "\n", encoding="utf-8")
        self.assertEqual(self.render("--no-color"), "CL 38% 3h49 · ~1h18m · W 72%")
        self.providers[0]["windows"] = [{**self.session, "used_percent": 10}]
        self.snapshot()
        self.assertEqual(self.render("--segments", "session,limit", "--no-color"), "CL 10% 3h49")

    def test_weekly_limit_stays_with_its_window_in_all_presets(self):
        payload = {"rate_limits": {
            "five_hour": {"used_percentage": 30, "resets_at": (NOW + timedelta(hours=3)).timestamp()},
            "seven_day": {"used_percentage": 60, "resets_at": (NOW + timedelta(days=4)).timestamp()},
        }}
        args = ("--no-color",)
        self.assertEqual(self.render(*args, payload=payload), "CL 30% 3h00 · W 60% ~2d00h")
        self.assertIn("W 60% ~2d00h", self.render(*args, "--preset", "full", payload=payload))
        lines = self.render(*args, "--preset", "two-line", payload=payload).splitlines()
        self.assertNotIn("~2d00h", lines[0])
        self.assertTrue(lines[1].startswith("W 60% ~2d00h"))
        self.assertEqual(self.render(*args, "--segments", "limit", payload=payload), "W ~2d00h")
        self.assertEqual(self.render(*args, "--segments", "limit,weekly", "--width", "10",
                                     payload=payload), "W ~2d00h")

    def test_scoped_limit_uses_pool_label_and_status_countdown_uses_days(self):
        forecast = {"will_last": False, "minutes_to_limit": 3840}
        self.providers[0]["windows"] = [
            window("seven_day_opus", "weekly", 60, 5760, pool={"id": "opus", "label": "Opus"},
                   forecast=forecast),
        ]
        self.snapshot()
        self.assertEqual(self.render("--no-color", "--segments", "limit"), "Opus ~2d00h")
        self.assertEqual(self.render("--no-color"), "Opus 60% ~2d00h")
        self.assertIn("CL Opus 60% ~2d16h", self.run_cli("status", "--line"))

    def test_forecast_and_reset_day_boundary(self):
        for minutes, countdown, forecast in ((1439, "23h59", "~23h59m"), (1440, "1d00h", "~1d00h")):
            with self.subTest(minutes=minutes):
                payload = {"rate_limits": {"five_hour": {
                    "used_percentage": 0, "resets_at": (NOW + timedelta(minutes=minutes)).timestamp(),
                }}}
                self.assertEqual(self.render("--no-color", "--segments", "session", payload=payload),
                                 f"CL 0% {countdown}")
                self.session["forecast"] = {"will_last": False, "minutes_to_limit": minutes}
                self.session["resets_at"] = (NOW + timedelta(days=2)).isoformat()
                self.snapshot()
                self.assertIn(f"CL 38% {forecast}", self.run_cli("status", "--line"))

    def test_rolled_gemini_is_estimated_zero_and_has_no_forecast(self):
        for minutes in (-60, 0):
            with self.subTest(minutes=minutes):
                self.providers = [{"id": "gemini", "state": "OK", "windows": [
                    window("gemini-5h", "session", 48, minutes,
                           forecast={"will_last": False, "minutes_to_limit": 40}),
                ]}]
                self.snapshot()
                self.assertEqual(self.render("--segments", "others", "--no-color"), "GM ~0%")
                self.assertEqual(self.run_cli("status", "--line"), "GM ~0%")
                row, = json.loads(self.run_cli("status", "--json"))
                self.assertEqual(row["used"], 0)
                self.assertIsNone(row["forecast"])

    def test_rolled_claude_stdin_does_not_show_old_percent_or_forecast(self):
        payload = {"rate_limits": {"five_hour": {"used_percentage": 90, "resets_at": NOW.timestamp()}}}
        self.assertEqual(self.render("--segments", "session,limit", "--no-color", payload=payload),
                         "CL ~0% Reset due · W ~1d15h")

    def test_status_line_and_json_read_only(self):
        exhaustion = {"will_last": False, "exhausts_at": (NOW + timedelta(minutes=78)).isoformat()}
        self.session["forecast"] = exhaustion
        self.snapshot()
        before = (self.root / "snapshot.json").stat().st_mtime_ns
        output = self.run_cli("status", "--line")
        self.assertIn("CL 38% ~1h18m │ CX 12% │ GM 40%", output)
        self.assertNotIn("CP", output)
        rows = json.loads(self.run_cli("status", "--json"))
        self.assertEqual(rows[0], {"provider": "claude", "window": "five_hour", "used": 38,
                                   "resets_at": self.session["resets_at"], "forecast": exhaustion})
        self.assertEqual([row["provider"] for row in rows], ["claude", "claude", "codex", "gemini"])
        self.assertEqual((self.root / "snapshot.json").stat().st_mtime_ns, before)
        self.assertFalse((self.root / "usage-samples.jsonl").exists())

    def test_old_snapshot_keeps_usage_and_hides_forecasts(self):
        self.session["forecast"] = {"will_last": False, "minutes_to_limit": 20}
        for age, shown in ((600, True), (601, False), (0, True)):
            with self.subTest(age=age):
                atomic_json(self.root / "snapshot.json", {
                    "providers": self.providers, "generated_at": (NOW - timedelta(seconds=age)).isoformat()})
                line = self.run_cli("status", "--line")
                self.assertIn("CL 38%", line)
                self.assertEqual("~20m" in line, shown)
                self.assertEqual(json.loads(self.run_cli("status", "--json"))[0]["forecast"] is not None, shown)
                self.assertEqual("~" in self.render("--no-color", "--segments", "limit"), shown)

    def test_stored_forecast_expires_with_its_measurement(self):
        def ago(seconds):
            return (NOW - timedelta(seconds=seconds)).isoformat()

        for computed, captured, shown in (
                (ago(600), None, True), (ago(601), None, False), (None, ago(601), False),
                (ago(0), ago(601), True), ("broken", ago(0), False), (ago(-1), None, False),
                (None, None, True)):
            with self.subTest(computed=computed, captured=captured):
                forecast = {"will_last": False, "minutes_to_limit": 20}
                if computed is not None:
                    forecast["computed_at"] = computed
                self.session.pop("captured_at", None)
                if captured is not None:
                    self.session["captured_at"] = captured
                self.session["forecast"] = forecast
                self.snapshot()
                line = self.run_cli("status", "--line")
                self.assertIn("CL 38%", line)
                self.assertEqual("~20m" in line, shown)
                self.assertEqual(json.loads(self.run_cli("status", "--json"))[0]["forecast"] is not None, shown)
                if captured is not None and not shown and computed is None:
                    self.assertNotIn("~20m", self.render("--no-color", "--segments", "limit"))

    def test_status_privacy_hides_account_in_json_and_line(self):
        email = "fictional-owner@example.invalid"
        self.providers[0]["account"] = {"name": "Fictional Owner", "email": email,
                                        "organization": "Fictional Org"}
        self.session["id"] = email
        self.session["pool"] = {"id": "custom", "label": email}
        self.session["forecast"] = {"will_last": False, "exhausts_at": (NOW + timedelta(minutes=78)).isoformat()}
        self.providers = self.providers[:1]
        self.providers[0]["windows"] = [self.session]
        self.snapshot()
        settings = self.root / "display-settings.json"
        with patch.dict(os.environ, {"AI_USAGE_DESKTOP_SETTINGS": str(settings)}):
            self.assertIn(email, self.run_cli("status", "--json"))
            self.assertIn(email, self.run_cli("status", "--line"))
            settings.write_text('{"privacy":{"hide_account":true}}', encoding="utf-8")
            output = self.run_cli("status", "--json")
            self.assertNotIn(email, output)
            self.assertIsNone(json.loads(output)[0]["account"])
            line = self.run_cli("status", "--line")
            self.assertNotIn(email, line)
            self.assertIn("Account 1", line)

    def test_pace_privacy_hides_plan_labels_and_derived_window_ids(self):
        provider = self.providers[0]
        provider.update(label="FictionalTeam", plan="FictionalTeam Enterprise")
        self.session.update(id="fictionalteam-session", label="FictionalTeam quota")
        self.providers = [provider]
        provider["windows"] = [self.session]
        self.snapshot()
        settings = self.root / "display-settings.json"
        settings.write_text('{"privacy":{"hide_account":true}}')
        with patch.dict(os.environ, AI_USAGE_DESKTOP_SETTINGS=str(settings)):
            for mode in ([], ["--json"]):
                output = self.run_cli("pace", "--from-file", str(self.root / "snapshot.json"), *mode)
                self.assertNotIn("fictionalteam", output.lower())
            self.assertFalse((self.root / "pace-log.jsonl").exists())
        self.assertFalse((self.root / "pace-state.json").exists())
        value = json.loads((self.root / "snapshot.json").read_bytes())
        with patch.object(cli, "collect", return_value=value), redirect_stdout(io.StringIO()), \
             patch.dict(os.environ, AI_USAGE_DESKTOP_SETTINGS=str(settings)):
            self.assertEqual(cli.main(["pace", "--json"]), 0)
        self.assertIn("fictionalteam", (self.root / "pace-log.jsonl").read_text())

    def test_pace_replay_preserves_live_history_and_hysteresis(self):
        def snapshot(used, reset_minutes=5040):
            quota = window("weekly", "weekly", used, reset_minutes, window_minutes=10080)
            return {"providers": [{"id": "codex", "state": "OK", "windows": [quota]}]}

        def live(value):
            stdout = io.StringIO()
            with patch.object(cli, "collect", return_value=value), redirect_stdout(stdout):
                self.assertEqual(cli.main(["pace", "--json"]), 0)
            return json.loads(stdout.getvalue())["providers"][0]["profile"]

        with patch.object(cli, "datetime", wraps=datetime) as clock:
            clock.now.return_value = NOW
            for options in (None, [], ["--no-log"]):
                with self.subTest(options=options), tempfile.TemporaryDirectory(dir=self.root) as directory, \
                     patch.dict(os.environ, QUOTACORE_HOME=directory):
                    root = Path(directory)
                    state, log = root / "pace-state.json", root / "pace-log.jsonl"
                    self.assertEqual(live(snapshot(20)), "SPARE")
                    before = state.read_bytes(), log.read_bytes()
                    if options is not None:
                        replay = root / "replay.json"
                        replay.write_text(json.dumps(snapshot(99, 5760)), encoding="utf-8")
                        report = json.loads(self.run_cli("pace", "--json", "--from-file", str(replay), *options))
                        self.assertEqual(report["providers"][0]["profile"], "SAVE")
                    after = state.read_bytes(), log.read_bytes()
                    self.assertEqual(live(snapshot(35)), "SPARE")
                    self.assertEqual(after, before)
                    self.assertEqual(live(snapshot(99, 5760)), "SAVE")
                    self.assertEqual(json.loads(state.read_bytes())["profiles"]["codex"], "SAVE")
                    events = [json.loads(line)["event"] for line in log.read_bytes().splitlines()]
                    self.assertEqual(events.count("reset"), 1)

    def test_pace_rejects_replay_with_purge_without_deleting_state(self):
        state = self.root / "pace-state.json"
        state.write_bytes(b"{}")
        with patch("sys.stderr", new_callable=io.StringIO), self.assertRaises(SystemExit) as caught:
            cli.main(["pace", "--from-file", str(self.root / "snapshot.json"), "--purge"])
        self.assertEqual(caught.exception.code, 2)
        self.assertEqual(state.read_bytes(), b"{}")

    def test_pace_json_uses_samples(self):
        snapshot_path = self.root / "snapshot.json"
        stamp = (NOW - timedelta(minutes=20)).timestamp()
        sample = {"t": stamp, "p": "claude", "w": "five", "u": 28, "r": self.session["resets_at"]}
        (self.root / "usage-samples.jsonl").write_text(json.dumps(sample) + "\n", encoding="utf-8")
        with patch.object(cli, "datetime", wraps=datetime) as mocked:
            mocked.now.return_value = NOW
            report = json.loads(self.run_cli("pace", "--from-file", str(snapshot_path), "--json", "--no-log"))
        window = report["providers"][0]["windows"][0]
        self.assertEqual(window["forecast"]["method"], "recent")
        self.assertEqual(window["forecast"]["minutes_to_limit"], 124)
