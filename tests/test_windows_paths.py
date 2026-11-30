"""Exercise Windows lookup rules with drive-qualified paths on any host."""
import tempfile
import unittest
from pathlib import Path, PureWindowsPath
from types import SimpleNamespace
from unittest.mock import patch

from quotacore import codex_history, local_history, paths
from quotacore.providers import claude, codex, gemini, jetbrains


class WindowsPath(PureWindowsPath):
    @classmethod
    def home(cls):
        return cls(r"C:\Users\Example User")

    def expanduser(self):
        return self


class WindowsPaths(unittest.TestCase):
    def setUp(self):
        self.env = {"APPDATA": r"R:\Roaming Data", "LOCALAPPDATA": r"L:\Local Data",
                    "COMSPEC": r"C:\Windows\System32\cmd.exe"}
        windows = SimpleNamespace(name="nt", environ=self.env)
        for module in (paths, claude, codex, gemini, jetbrains, codex_history, local_history):
            for name, value in (("os", windows), ("Path", WindowsPath)):
                p = patch.object(module, name, value)
                p.start()
                self.addCleanup(p.stop)

    def assert_jetbrains_quota_location(self, roaming):
        quota = roaming / "JetBrains" / "ExampleIDE" / "options" / "AIAssistantQuotaManager2.xml"
        with tempfile.TemporaryDirectory() as directory:
            def host_path(path):
                return str(Path(directory, path.drive[0], *path.parts[1:]))

            fixture = Path(host_path(quota))
            fixture.parent.mkdir(parents=True)
            fixture.touch()
            with patch.object(WindowsPath, "__fspath__", host_path):
                self.assertEqual(jetbrains.quota_files(), [quota])

    def test_state_config_and_snapshot_locations(self):
        local = WindowsPath(self.env["LOCALAPPDATA"])
        override = WindowsPath(r"D:\Custom State")
        fallback = WindowsPath.home() / "AppData" / "Local" / "quotacore"
        for env, base in ((self.env.copy(), local / "quotacore"),
                          (dict(self.env, QUOTACORE_HOME=str(override)), override), ({}, fallback)):
            with self.subTest(base=base), patch.dict(self.env, env, clear=True), \
                 patch.object(paths, "_read_object", return_value={}) as read:
                paths.load_config()
                read.assert_called_once_with(base / "config.json")
                self.assertEqual(paths.data_path("pace-log.jsonl"), base / "pace-log.jsonl")
                self.assertEqual(gemini.snapshot_path(), base / "gemini-kota.json")
                self.assertEqual(claude._observation_paths(), [base / "claude-observation.json"])

    def test_windows_provider_discovery(self):
        shim = WindowsPath(self.env["APPDATA"]) / "npm" / "codex.cmd"
        agy = WindowsPath(self.env["LOCALAPPDATA"]) / "agy" / "bin" / "agy.exe"
        with patch("shutil.which", return_value=None), patch.object(
                WindowsPath, "is_file", new=lambda path: path in (shim, agy), create=True):
            self.assertEqual(codex._executable(), str(shim))
            self.assertEqual(gemini._agy(), str(agy))
            self.assertEqual(codex._command(str(shim)), f'"{self.env["COMSPEC"]}" /d /s /c ""{shim}" app-server"')
        self.assert_jetbrains_quota_location(WindowsPath(self.env["APPDATA"]))

    def test_claude_credentials_use_profile_directory(self):
        def read_credentials(path, **kwargs):
            self.assertEqual(str(path), r"C:\Users\Example User\.claude\.credentials.json")
            return '{"claudeAiOauth":{"subscriptionType":"fixture"}}'

        with patch.object(WindowsPath, "read_text", new=read_credentials, create=True):
            self.assertEqual(claude._oauth()["subscriptionType"], "fixture")

    def test_empty_comspec_starts_codex_with_default_command_interpreter(self):
        shim = WindowsPath(self.env["APPDATA"]) / "npm" / "codex.cmd"
        with patch.dict(self.env, {"COMSPEC": ""}):
            self.assertEqual(codex._command(str(shim)), f'"cmd.exe" /d /s /c ""{shim}" app-server"')

    def test_discovery_without_appdata_uses_profile_paths(self):
        roaming = WindowsPath.home() / "AppData" / "Roaming"
        shim = roaming / "npm" / "codex.cmd"
        agy = WindowsPath.home() / "AppData" / "Local" / "agy" / "bin" / "agy.exe"

        def installed(path):
            self.assertTrue(path.is_absolute(), str(path))
            return path in (shim, agy)

        for env in ({}, {"APPDATA": "", "LOCALAPPDATA": ""}):
            with self.subTest(env=env), patch.dict(self.env, env, clear=True), \
                 patch("shutil.which", return_value=None), \
                 patch.object(WindowsPath, "is_file", new=installed, create=True):
                self.assertEqual(codex._executable(), str(shim))
                self.assertEqual(gemini._agy(), str(agy))
                self.assert_jetbrains_quota_location(roaming)

    def test_history_roots(self):
        home = WindowsPath.home()
        custom = WindowsPath(r"H:\History Data")
        self.env.update(CODEX_HOME=str(custom), CLAUDE_CONFIG_DIR=str(custom))
        self.assertEqual(list(codex_history._session_roots()),
                         [base / name for base in (custom, home / ".codex")
                          for name in ("sessions", "archived_sessions")])
        scanned = []

        def scan(path, pattern):
            scanned.append((path, pattern))
            return []

        with patch.object(WindowsPath, "rglob", create=True, new=scan):
            local_history.claude_history()
        self.assertEqual(scanned, [(custom / "projects", "*.jsonl")])
        with patch.object(local_history, "_gemini_messages", return_value=[]) as messages:
            local_history.gemini_history()
            self.assertEqual(messages.call_args.args[2], home / ".gemini" / "antigravity-cli" / "conversations")
