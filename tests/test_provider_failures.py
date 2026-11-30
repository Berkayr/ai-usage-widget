"""Collect fictional accounts together so one failed source cannot hide the next."""
import io
import json
import os
import queue
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch
from urllib.error import HTTPError

from quotacore.__main__ import collect
from quotacore.providers import METADATA, claude, codex, copilot, gemini, jetbrains
from quotacore.schema import iso_now


API_KEYS = tuple(key for key, meta in METADATA.items() if meta["auth"] == "api-key")
QUOTA_XML = """<application><option name="quotaInfo"
    value='{"current":100000,"maximum":400000}'/></application>"""


class ProviderFailures(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        env = patch.dict(os.environ, {"HOME": temp.name, "USERPROFILE": temp.name,
                                      "QUOTACORE_HOME": temp.name}, clear=True)
        env.start()
        self.addCleanup(env.stop)
        self.xml = self.root / "quota.xml"
        self.xml.write_text(QUOTA_XML, encoding="utf-8-sig")
        self.auth = self.root / ".claude" / ".credentials.json"
        self.auth.parent.mkdir()
        self.secrets = self.root / "secrets.json"
        self.cache = self.root / "gemini-kota.json"
        self.cache.write_text(json.dumps({"checked_at": iso_now(), "windows": [{"used_percent": 25}]}))
        self.mock(jetbrains, "quota_files", return_value=[self.xml])
        self.mock(copilot, "_gh", return_value="fixture")
        self.mock(gemini, "_agy", return_value="fixture")
        self.mock(codex, "_executable", return_value="fixture")
        self.run_cli = self.mock(subprocess, "run", side_effect=AssertionError("unexpected CLI call"))
        opener = patch("urllib.request.build_opener")
        self.http = opener.start().return_value.open
        self.addCleanup(opener.stop)
        self.http.side_effect = AssertionError("unexpected HTTP request")
        self.addCleanup(setattr, claude, "RETRY_AFTER", claude.RETRY_AFTER)

    def mock(self, module, name, **kwargs):
        p = patch.object(module, name, **kwargs)
        self.addCleanup(p.stop)
        return p.start()

    def check_collection(self, provider, state, detail=None):
        sibling = "gemini" if provider == "jetbrains" else "jetbrains"
        settings = {key: {"enabled": True, "order": index}
                    for index, key in enumerate((provider, sibling))}
        (self.root / "config.json").write_text(json.dumps({"providers": settings}))
        records = {r["id"]: r for r in collect()["providers"]}
        self.assertEqual(records[sibling]["state"], "OK")
        if sibling == "jetbrains":
            self.assertEqual(records[sibling]["meters"][0]["remaining"], 3)
        else:
            self.assertEqual(records[sibling]["windows"][0]["used_percent"], 25)
        self.assertEqual(records[provider]["state"], state)
        if detail:
            self.assertIn(detail, records[provider]["error"])
        elif state != "OK":
            self.assertTrue(records[provider]["error"])

    def test_key_file_missing_malformed_or_empty(self):
        for contents in (None, "{", ""):
            if contents is not None:
                self.secrets.write_text(contents)
            for provider in API_KEYS:
                with self.subTest(provider=provider, contents=contents):
                    self.check_collection(provider, "AUTH_REQUIRED")
        self.http.assert_not_called()

    def test_claude_missing_malformed_and_expired_credentials(self):
        for contents in (None, "{", json.dumps({"claudeAiOauth": {"accessToken": "fixture", "expiresAt": 1}})):
            if contents is not None:
                self.auth.write_text(contents)
            with self.subTest(contents=contents):
                self.check_collection("claude", "AUTH_REQUIRED", "expired")
        self.http.assert_not_called()

    def test_http_failures_with_bom_credentials(self):
        self.secrets.write_text(json.dumps(dict.fromkeys(API_KEYS, "fixture")), encoding="utf-8-sig")
        self.auth.write_text('{"claudeAiOauth":{"accessToken":"fixture"}}', encoding="utf-8-sig")
        self.run_cli.side_effect = None
        self.run_cli.return_value = subprocess.CompletedProcess([], 0, stdout="fixture")
        for provider in (*API_KEYS, "claude", "copilot"):
            for case, state in ((401, "AUTH_REQUIRED"), (429, "RATE_LIMITED"), (500, "SOURCE_UNAVAILABLE"),
                                ("timeout", "SOURCE_UNAVAILABLE"), ("empty", "SCHEMA_CHANGED"),
                                ("invalid JSON", "SCHEMA_CHANGED")):
                with self.subTest(provider=provider, case=case):
                    self.http.reset_mock()
                    if isinstance(case, int):
                        body = io.BytesIO()
                        err = HTTPError("https://example.invalid", case, "fixture", {"Retry-After": "30"}, body)
                        self.addCleanup(err.close)
                        self.http.side_effect = err
                    elif case == "timeout":
                        self.http.side_effect = TimeoutError()
                    else:
                        self.http.side_effect = None
                        self.http.return_value = io.BytesIO(b"" if case == "empty" else b"{")
                        if provider == "claude":
                            state = "SOURCE_UNAVAILABLE"
                    self.check_collection(provider, state)
                    self.http.assert_called_once()
                    if isinstance(case, int):
                        self.assertTrue(body.closed)

    def test_copilot_cli_has_no_usable_login(self):
        for outcome in (subprocess.CompletedProcess([], 1, stdout=""), subprocess.CompletedProcess([], 0, stdout=""),
                        subprocess.TimeoutExpired("fixture", 10)):
            with self.subTest(outcome=outcome):
                self.run_cli.side_effect = [outcome]
                self.check_collection("copilot", "AUTH_REQUIRED", "login")
        self.http.assert_not_called()

    def test_missing_cli_leaves_other_providers_available(self):
        for provider, module, lookup in (("copilot", copilot, "_gh"), ("codex", codex, "_executable"),
                                         ("gemini", gemini, "_agy")):
            with self.subTest(provider=provider), patch.object(module, lookup, return_value=None):
                self.check_collection(provider, "NOT_INSTALLED")
        self.run_cli.assert_not_called()
        self.http.assert_not_called()

    def test_codex_failed_or_empty_exchange(self):
        for outcome, state in ((queue.Empty(), "SOURCE_UNAVAILABLE"), (({}, None), "SCHEMA_CHANGED")):
            with self.subTest(outcome=outcome), patch.object(codex, "_exchange", side_effect=[outcome]):
                self.check_collection("codex", state)

    def test_codex_app_server_unusable_rate_limit_replies(self):
        replies = [b"", b"{", b'{"id":2,"result":null}']
        for code in (401, 429, 500):
            replies.append(json.dumps({"id": 2, "error": {"code": code}}).encode())
        for reply in replies:
            child = Mock(stdin=io.BytesIO(), stdout=io.BytesIO(reply))
            with self.subTest(reply=reply), patch.object(subprocess, "Popen", return_value=child):
                self.check_collection("codex", "SOURCE_UNAVAILABLE")
                child.wait.assert_called_once()

    def test_gemini_local_snapshot(self):
        self.cache.unlink()
        for contents, state in ((None, "SOURCE_UNAVAILABLE"), ("", "SOURCE_UNAVAILABLE"),
                                ("{", "SOURCE_UNAVAILABLE"),
                                ('{"windows":[{"used_percent":20}],"checked_at":"2000-01-01T00:00:00Z"}',
                                 "SOURCE_UNAVAILABLE"), ('{"windows":[{"used_percent":20}]}', "OK")):
            with self.subTest(contents=contents):
                if contents is not None:
                    self.cache.write_text(contents, encoding="utf-8-sig" if state == "OK" else "utf-8")
                self.check_collection("gemini", state)
        self.run_cli.assert_not_called()

    def test_gemini_failed_refresh_preserves_cache(self):
        before = self.cache.read_bytes()
        for outcome in (subprocess.TimeoutExpired("fixture", 1), subprocess.CompletedProcess([], 1, stdout=""),
                        subprocess.CompletedProcess([], 0, stdout=""), subprocess.CompletedProcess([], 0, stdout="{")):
            with self.subTest(outcome=outcome):
                self.run_cli.side_effect = [outcome]
                self.assertNotEqual(gemini.refresh_gemini(), 0)
                self.assertEqual(self.cache.read_bytes(), before)

    def test_gemini_invalid_capture_time_does_not_make_quota_look_fresh(self):
        raw = {"command": {"data": {"groups": [{"buckets": [{"remaining_fraction": 0.75}]}]}}}
        normalized = {"windows": [{"used_percent": 25}]}
        for payload, field in ((raw, "checked_at"), (normalized, "checked_at"),
                               (normalized, "captured_at")):
            captured = iso_now()
            self.cache.write_text(json.dumps({**payload, field: captured}), encoding="utf-8")
            previous = gemini.read_snapshot()
            self.assertEqual(previous["captured_at"], captured)
            for invalid in ("not a timestamp", "", None):
                with self.subTest(field=field, raw=payload is raw, invalid=invalid):
                    self.cache.write_text(json.dumps({**payload, field: invalid}), encoding="utf-8")
                    self.assertIsNone(gemini.read_snapshot())
                    stale = gemini.read(previous)
                    self.assertEqual(stale["state"], "STALE")
                    self.assertEqual(stale["captured_at"], captured)
                    self.assertEqual(stale["windows"], previous["windows"])
            self.cache.write_text(json.dumps(payload), encoding="utf-8")
            self.assertEqual(gemini.read_snapshot()["windows"][0]["used_percent"], 25)
        self.run_cli.assert_not_called()

    def test_gemini_unusable_duration_preserves_quota(self):
        for duration in ("infm", "1e308h", "-5m"):
            with self.subTest(duration=duration):
                payload = {"command": {"data": {"groups": [{"buckets": [
                    {"id": "opaque", "window": duration, "remaining_fraction": 0.75},
                    {"id": "usual", "window": "5h", "remaining_fraction": 0.5},
                ]}]}}}
                stdout = json.dumps(payload)
                self.cache.write_text(stdout, encoding="utf-8")
                passive = gemini.read_snapshot()
                self.run_cli.side_effect = [subprocess.CompletedProcess([], 0, stdout=stdout)]
                self.assertEqual(gemini.refresh_gemini(), 0)
                for record in (passive, gemini.read_snapshot()):
                    windows = {window["id"]: window for window in record["windows"]}
                    self.assertEqual(windows["opaque"]["used_percent"], 25)
                    self.assertIsNone(windows["opaque"]["window_minutes"])
                    self.assertEqual(windows["opaque"]["kind"], "other")
                    self.assertEqual(windows["usual"]["window_minutes"], 300)

    def test_jetbrains_missing_empty_or_malformed_cache(self):
        self.xml.unlink()
        for contents, state in ((None, "NOT_INSTALLED"), ("", "SCHEMA_CHANGED"),
                                ('<option name="quotaInfo" value="{"/>', "SCHEMA_CHANGED"), (QUOTA_XML, "OK")):
            with self.subTest(contents=contents):
                if contents is not None:
                    self.xml.write_text(contents, encoding="utf-8-sig")
                self.check_collection("jetbrains", state)
