import io
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import unittest
from contextlib import redirect_stderr, redirect_stdout
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest.mock import patch

from quotacore import __main__ as cli
from quotacore import panel
from quotacore.paths import atomic_json

NOW = datetime(2030, 1, 8, tzinfo=timezone.utc)
ROOT = Path(__file__).resolve().parents[1]


def window(wid, kind, label, used, minutes, now=NOW, **extra):
    return {"id": wid, "kind": kind, "label": label, "used_percent": used,
            "resets_at": (now + timedelta(minutes=minutes)).isoformat(), **extra}


class PanelTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        env = patch.dict(os.environ, QUOTACORE_HOME=temp.name, XDG_CONFIG_HOME=temp.name)
        env.start()
        self.addCleanup(env.stop)
        forecast = {"will_last": False, "exhausts_at": (NOW + timedelta(minutes=78)).isoformat()}
        self.providers = [
            {"id": "claude", "label": "Claude Code", "plan": "Pro", "state": "OK", "windows": [
                window("five_hour", "session", "5 hour", 38, 229, forecast=forecast),
                window("seven_day", "weekly", "7 day", 85, 4000),
                window("extra", "other", "Hidden extra", 11, 90, hidden_by_default=True)]},
            {"id": "gemini", "label": "Google Gemini", "state": "OK", "windows": [
                window("gm", "weekly", "Gemini weekly", 12, 90),
                window("other", "weekly", "Partner pool", 64, 90, pool={"id": "partner", "label": "Partner"})]},
        ]

    def panel(self, **options):
        atomic_json(self.root / "snapshot.json", {"providers": self.providers, "generated_at": NOW.isoformat()})
        return panel.render_panel(now=NOW, **{"color": False, **options})

    def settings(self, **values):
        with patch.object(panel, "desktop_settings", return_value=values):
            return self.panel()

    def test_every_visible_window_has_usage_reset_and_forecast(self):
        text = self.panel()
        self.assertIn("Claude Code · Pro\n", text)
        self.assertRegex(text, r"5 hour +█{8}░{12} +38%  resets 3h49 · limit in ~1h18m")
        self.assertRegex(text, r"7 day +█{17}░{3} +85%  resets 2d18h\n")
        self.assertNotIn("Hidden extra", text)

    def test_local_reset_setting_is_read_from_disk(self):
        atomic_json(self.root / "settings.json", {"localResetTime": True})
        reset = (NOW + timedelta(minutes=229)).astimezone()
        future = (NOW + timedelta(minutes=4000)).astimezone()
        today = NOW.astimezone().date()
        expected = reset.strftime("%H:%M %z" if reset.date() == today else "%Y-%m-%d %H:%M %z")
        for width in (24, 40, 100):
            text = self.panel(width=width)
            self.assertIn(expected, " ".join(text.split()))
            self.assertIn(future.strftime("%Y-%m-%d %H:%M %z"), " ".join(text.split()))
            self.assertIn("limit in ~1h18m", text)
            for line in text.splitlines():
                self.assertLessEqual(panel._cells(line), width)
        atomic_json(self.root / "settings.json", {"localResetTime": False})
        self.assertIn("resets 3h49", self.panel())

    @unittest.skipUnless(hasattr(time, "tzset"), "requires POSIX timezone switching")
    def test_local_reset_times_disambiguate_repeated_hour_and_expiry(self):
        self.addCleanup(time.tzset)
        with patch.dict(os.environ, TZ="Europe/Warsaw"):
            time.tzset()
            now = datetime(2030, 10, 26, 23, 0, tzinfo=timezone.utc)
            self.providers = [{"id": "claude", "state": "OK", "windows": [
                window("first", "session", "First", 10, 90, now),
                window("second", "weekly", "Second", 20, 150, now),
                window("past", "other", "Past", 30, -1, now),
                {**window("unknown", "other", "Unknown", 40, 90, now), "resets_at": "invalid"},
            ]}]
            atomic_json(self.root / "snapshot.json", {"providers": self.providers, "generated_at": now.isoformat()})
            atomic_json(self.root / "settings.json", {"localResetTime": True})
            result = panel.render_panel(now=now, color=False)
            self.assertIn("resets 02:30 +0200", result)
            self.assertIn("resets 02:30 +0100", result)
            self.assertIn("awaiting refresh", result)
            self.assertNotIn("invalid", result)
            elapsed = panel.render_panel(now=now + timedelta(minutes=90), color=False)
            self.assertNotIn("02:30 +0200", elapsed)
            self.assertIn("02:30 +0100", elapsed)

    def test_hidden_pools_stay_hidden(self):
        self.assertIn("Partner pool", self.panel())
        text = self.settings(limitVisibility={"gemini/partner": False})
        self.assertNotIn("Partner pool", text)
        self.assertIn("Gemini weekly", text)

    def test_hidden_providers_stay_hidden(self):
        for private in (False, True):
            with self.subTest(private=private):
                privacy = {"hide_account": private}
                text = self.settings(hiddenProviders=["claude"], privacy=privacy)
                self.assertNotIn("Claude Code", text)
                self.assertIn("Google Gemini", text)
                self.assertNotIn("64%", self.settings(hiddenProviders=["gemini~partner"], privacy=privacy))
                self.assertIn("Every provider is hidden", self.settings(hiddenProviders=["claude", "gemini"], privacy=privacy))

    def test_an_empty_panel_names_the_reason(self):
        for provider in self.providers:
            provider["state"] = "DISABLED"
        self.assertEqual(self.panel(), "No provider is enabled. Enable one in AI Usage: Settings, Providers")
        self.providers = []
        self.assertIn("No quota data yet", self.panel())

    def test_explicit_extra_pool_visibility_and_hidden_balance(self):
        self.providers[1]["windows"][1]["hidden_by_default"] = True
        self.providers.append({"id": "openrouter", "state": "OK", "windows": [],
                               "meters": [{"id": "balance", "label": "Credit balance", "unit": "USD", "remaining": 12.48}]})
        text = self.settings(limitVisibility={"gemini/partner": True, "openrouter/main": False})
        self.assertIn("Partner pool", text)
        self.assertNotIn("Credit balance", text)

    def test_meter_id_fallback_cannot_emit_terminal_control_codes(self):
        self.providers = [{"id": "openrouter", "state": "OK", "windows": [],
                           "meters": [{"id": "\x1b[2J", "unit": "USD", "remaining": 12.48}]}]
        self.assertNotIn("\x1b", self.panel())

    def test_privacy_mode_hides_names_and_still_honours_pool_choices(self):
        self.providers.append({"id": "team-secret", "label": "Secret Org", "plan": "Secret plan", "state": "OK",
                               "windows": [window("s", "session", "Secret window", 5, 60)]})
        text = self.settings(limitVisibility={"gemini/partner": False}, privacy={"hide_account": True})
        self.assertNotIn("Secret", text)
        self.assertNotIn("Pro", text)
        self.assertNotIn("64%", text)
        self.assertIn("Claude Code", text)

    def test_unknown_usage_is_never_drawn_as_zero(self):
        self.providers = [
            {"id": "claude", "label": "Claude Code", "state": "AUTH_REQUIRED", "windows": [
                window("five_hour", "session", "5 hour", 38, 229)]},
            {"id": "codex", "label": "OpenAI Codex", "state": "OK", "windows": [
                window("primary", "session", "5 hour", None, 60)]},
            {"id": "copilot", "label": "GitHub Copilot", "state": "NOT_INSTALLED", "windows": []}]
        text = self.panel()
        self.assertIn("Claude Code · Sign-in needed", text)
        self.assertIn("OpenAI Codex · No visible limits", text)
        self.assertNotIn("%", text)
        self.assertNotIn("Copilot", text)

    def test_cached_and_reset_windows_are_marked(self):
        self.providers = [{"id": "codex", "label": "OpenAI Codex", "state": "STALE", "stale": True,
                           "captured_at": (NOW - timedelta(minutes=42)).isoformat(),
                           "windows": [window("primary", "session", "5 hour", 70, -3)]}]
        text = self.panel()
        self.assertIn("OpenAI Codex · cached 42m ago", text)
        self.assertRegex(text, r"~0%  awaiting refresh")

    def test_only_the_limits_a_partial_reading_left_out_are_marked(self):
        partner = self.providers[1]["windows"][1]
        partner.update(stale=True, captured_at=(NOW - timedelta(minutes=4)).isoformat())
        text = self.panel()
        self.assertRegex(text, r"Partner pool .* 64%  resets 1h30 · cached 4m ago")
        self.assertEqual(text.count("cached"), 1)
        del partner["captured_at"]
        self.assertRegex(self.panel(), r"(?m)64%  resets 1h30 · cached$")
        self.providers[1].update(state="STALE", stale=True)
        self.assertEqual(self.panel().count("cached"), 1)

    def test_balance_only_accounts_show_the_amount(self):
        self.providers = [{"id": "openrouter", "label": "OpenRouter", "state": "OK", "windows": [],
                           "meters": [{"id": "balance", "label": "Credit balance", "unit": "USD", "remaining": 12.48}]}]
        self.assertRegex(self.panel(), r"Credit balance +12\.48 USD remaining")
        self.assertIn("12.48 USD", self.panel(width=16))

    def test_credits_without_a_percentage_stay_beside_percentage_quotas(self):
        premium = window("premium", "monthly", "Premium", 25, 90)
        chat = {"id": "chat-credits", "label": "Chat", "unit": "credits", "used": 4, "limit": 10, "remaining": 6}
        self.providers = [{"id": "copilot", "label": "GitHub Copilot", "state": "OK", "windows": [premium],
                           "meters": [{"id": "premium-credits", "label": "Premium", "unit": "credits", "used": 25,
                                       "limit": 100}, chat]}]
        text = self.panel()
        self.assertRegex(text, r"Premium .* 25%")
        self.assertRegex(text, r"Chat +4 credits of 10 credits used")
        self.assertEqual(text.count("Premium"), 1)
        self.assertNotIn("Chat", self.settings(limitVisibility={"copilot/main": False}))
        self.providers[0]["windows"].append(window("chat", "monthly", "Chat", 40, 90))
        text = self.panel()
        self.assertEqual((text.count("Premium"), text.count("Chat")), (1, 1))
        self.assertIn("40%", text)

    def test_bars_keep_started_and_unfinished_quotas_distinct(self):
        for used, filled in ((0, 0), (.4, 1), (50, 10), (99.6, 19), (100, 20)):
            with self.subTest(used=used):
                self.assertEqual(panel._bar(used, 20, True).count("#"), filled)

    def test_lines_fit_every_width(self):
        self.providers[0]["label"] = "Claude 使用量 with a very long account label"
        for width in range(1, 100):
            for line in self.panel(width=width).split("\n"):
                self.assertLessEqual(panel._cells(line), width, (width, line))
            if width >= 5:
                self.assertIn("38%", self.panel(width=width))

    def test_narrow_terminals_keep_the_whole_forecast(self):
        text = self.panel(width=40)
        self.assertRegex(text, r"38%\n +resets 3h49\n +limit in ~1h18m\n")

    def test_color_and_ascii_are_optional(self):
        self.assertIn("\x1b[31m", self.panel(color=True))
        self.assertNotIn("\x1b", self.panel())
        self.providers[1]["windows"][0]["label"] = "Gemini Models · weekly"
        for width in (0, 24):
            self.assertTrue(self.panel(ascii_only=True, width=width).isascii())

    def test_control_characters_never_reach_the_terminal(self):
        self.providers[0]["label"] = "Claude\x1b[2J\nCode"
        self.providers[0]["windows"][0]["label"] = "5\x1b]0;x\x07 hour"
        self.assertNotRegex(self.panel(), r"[\x00-\x09\x0b-\x1f\x7f]")

    def test_missing_snapshot_explains_the_next_step(self):
        self.assertIn("quotacore write", panel.render_panel(color=False, now=NOW))
        self.assertTrue(panel.render_panel(color=False, ascii_only=True, width=20, now=NOW).isascii())

    def test_cli_prints_the_panel_without_collecting(self):
        self.panel()
        stdout = io.StringIO()
        with redirect_stdout(stdout), patch.object(cli, "collect", side_effect=AssertionError("network")):
            self.assertEqual(cli.main(["status", "--panel", "--width", "60"]), 0)
        self.assertIn("Claude Code", stdout.getvalue())
        self.assertNotIn("\x1b", stdout.getvalue())

    def test_watch_refuses_a_pipe(self):
        errors = io.StringIO()
        with redirect_stdout(io.StringIO()), redirect_stderr(errors):
            self.assertEqual(cli.main(["status", "--watch"]), 2)
        self.assertIn("--panel", errors.getvalue())

    def test_panel_and_watch_can_be_combined(self):
        with patch.object(panel, "watch_panel", return_value=0) as watch:
            self.assertEqual(cli.main(["status", "--panel", "--watch", "3"]), 0)
        watch.assert_called_once_with(3, no_color=False, ascii_only=False, width=None)

    def test_watch_can_page_through_more_rows_than_fit(self):
        output = io.StringIO()
        with redirect_stdout(output), patch.object(output, "isatty", return_value=True), \
                patch.object(sys.stdin, "isatty", return_value=False), \
                patch.object(panel, "get_terminal_size", return_value=os.terminal_size((40, 5))), \
                patch.object(panel, "render_panel", return_value="First\nSecond\nThird\nFourth\nFifth\nSixth"), \
                patch.object(panel, "_wait", side_effect=["j", "k", "q"]):
            self.assertEqual(panel.watch_panel(1), 0)
        frames = output.getvalue().split("\x1b[H")[1:]
        self.assertEqual(len(frames), 3)
        self.assertIn("First", frames[0])
        self.assertNotIn("Sixth", frames[0])
        self.assertIn("Sixth", frames[1])
        self.assertIn("First", frames[2])

    def test_later_pages_repeat_the_provider_they_continue(self):
        for provider in self.providers:
            provider["windows"] = [window(f"w{n}", "other", f"{provider['id']} {n}", 10 + n, 90) for n in range(4)]
        output = io.StringIO()
        atomic_json(self.root / "snapshot.json", {"providers": self.providers, "generated_at": NOW.isoformat()})
        with redirect_stdout(output), patch.object(output, "isatty", return_value=True), \
                patch.object(sys.stdin, "isatty", return_value=False), \
                patch.object(panel, "get_terminal_size", return_value=os.terminal_size((72, 5))), \
                patch.object(panel, "_wait", side_effect=["j", "j", "j", "q"]):
            self.assertEqual(panel.watch_panel(1, no_color=True), 0)
        frames = [re.sub(r"\x1b\[[^a-zA-Z]*[a-zA-Z]", "", part).split("\r\n") for part in output.getvalue().split("\x1b[H")[1:]]
        # Lines: Claude title, four quotas, blank, Gemini title, four quotas; three fit on a page.
        self.assertEqual(frames[1][0], "Claude Code | Pro")
        self.assertIn("claude 2", frames[1][1])
        self.assertEqual(frames[2][0], "Google Gemini")
        self.assertEqual(frames[3][0], "Google Gemini")
        self.assertIn("gemini 2", frames[3][1])
        for frame in frames:
            self.assertLessEqual(len(frame), 5)
            self.assertEqual(len([line for line in frame if line in ("Claude Code | Pro", "Google Gemini")]), 1)

    def test_watch_rechecks_age_and_reset_on_each_redraw(self):
        path = self.root / "snapshot.json"
        snapshot = {"providers": self.providers, "generated_at": NOW.isoformat()}
        atomic_json(path, snapshot)
        old_bytes, old_mtime = path.read_bytes(), path.stat().st_mtime_ns
        times = [NOW + timedelta(seconds=age) for age in (599, 600, 601, 229 * 60, 230 * 60)]

        def advance(_):
            if clock.now.call_count == 4:
                self.assertEqual((path.read_bytes(), path.stat().st_mtime_ns), (old_bytes, old_mtime))
                snapshot["generated_at"] = times[-1].isoformat()
                snapshot["providers"][0]["windows"][0] = window(
                    "five_hour", "session", "5 hour", 18, 200, times[-1],
                    forecast={"will_last": False, "exhausts_at": (times[-1] + timedelta(minutes=40)).isoformat()})
                atomic_json(path, snapshot)
            return "q" if clock.now.call_count == 5 else None

        output = io.StringIO()
        with redirect_stdout(output), patch.object(output, "isatty", return_value=True), \
                patch.object(sys.stdin, "isatty", return_value=False), \
                patch.object(panel, "get_terminal_size", return_value=os.terminal_size((100, 30))), \
                patch.object(panel, "datetime") as clock, patch.object(panel, "_wait", side_effect=advance):
            clock.now.side_effect = times
            clock.fromisoformat.side_effect = datetime.fromisoformat
            self.assertEqual(cli.main(["status", "--panel", "--watch", "1", "--no-color"]), 0)
        frames = output.getvalue().split("\x1b[H")[1:]
        self.assertEqual(len(frames), 5)
        for frame in frames[:2]:
            self.assertIn("38%", frame)
            self.assertIn("limit in", frame)
        self.assertIn("38%", frames[2])
        self.assertNotIn("limit in", frames[2])
        self.assertIn("~0%  awaiting refresh", frames[3])
        self.assertNotIn("limit in", frames[3])
        self.assertIn("18%", frames[4])
        self.assertIn("limit in ~40m", frames[4])

    @unittest.skipIf(os.name == "nt", "needs a pseudo terminal")
    def test_watch_restores_the_terminal_when_terminated(self):
        import pty
        import signal
        import termios

        self.panel()
        master, slave = pty.openpty()
        self.addCleanup(os.close, master)
        self.addCleanup(os.close, slave)
        before = termios.tcgetattr(slave)
        process = subprocess.Popen([sys.executable, "-m", "quotacore", "status", "--watch", "30"], cwd=ROOT,
                                   stdin=slave, stdout=slave, stderr=slave, env={**os.environ, "TERM": "xterm"})
        self.addCleanup(process.wait)
        self.addCleanup(process.kill)
        seen = b""
        while b"q closes" not in seen:
            seen += os.read(master, 65536)
        process.send_signal(signal.SIGTERM)
        self.assertEqual(process.wait(timeout=5), 128 + signal.SIGTERM)
        self.assertEqual(termios.tcgetattr(slave), before)
        self.assertIn(b"\x1b[?25h\x1b[?1049l", os.read(master, 65536))

    @unittest.skipIf(os.name == "nt", "needs a pseudo terminal")
    def test_watch_redraws_new_data_and_restores_the_terminal(self):
        import fcntl
        import pty
        import select
        import struct
        import termios

        now = datetime.now(timezone.utc)

        def write(used):
            atomic_json(self.root / "snapshot.json", {"generated_at": now.isoformat(), "providers": [
                {"id": "claude", "label": "Claude Code", "state": "OK",
                 "windows": [window("five_hour", "session", "5 hour", used, 200, now)]}]})

        def read_until(pattern):
            seen, deadline = "", time.monotonic() + 15
            while time.monotonic() < deadline:
                if select.select([master], [], [], .1)[0]:
                    try:
                        seen += os.read(master, 65536).decode("utf-8", "replace")
                    except OSError:
                        break
                if re.search(pattern, seen):
                    return seen
            self.fail(f"{pattern!r} not in {seen!r}")

        write(21)
        master, slave = pty.openpty()
        self.addCleanup(os.close, master)
        before = termios.tcgetattr(slave)
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        # A size left in the environment from before a resize is ignored.
        process = subprocess.Popen([sys.executable, "-m", "quotacore", "status", "--watch", "1"], cwd=ROOT,
                                   stdin=slave, stdout=slave, stderr=slave,
                                   env={**os.environ, "TERM": "xterm", "COLUMNS": "9", "LINES": "3"})
        try:
            first = read_until("q closes")
            self.assertIn("\x1b[?1049h", first)
            self.assertIn("Claude Code", first)
            self.assertIn("21%", first)
            atomic_json(self.root / "settings.json", {"localResetTime": True})
            write(22)
            reset = (now + timedelta(minutes=200)).astimezone().strftime("%H:%M %z")
            read_until(r"(?s)22%.*" + re.escape(reset))
            atomic_json(self.root / "settings.json", {"localResetTime": False})
            read_until(r"resets \d+h\d+")
            os.write(master, b"\x1b[B")
            read_until("q closes")
            os.write(master, b"jq")
            read_until(r"\x1b\[\?1049l")
            self.assertEqual(process.wait(timeout=5), 0)
            self.assertEqual(termios.tcgetattr(slave), before)
        finally:
            process.kill()
            process.wait()
            os.close(slave)


if __name__ == "__main__":
    unittest.main()
