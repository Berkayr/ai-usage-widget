"""Provider failure fixtures with no external requests or real account state."""

import io
import json
import os
import subprocess
import tempfile
import unittest
from contextlib import ExitStack
from pathlib import Path
from unittest.mock import Mock, patch
from urllib.error import HTTPError, URLError

from quotacore.providers import PROVIDERS, claude, codex, copilot, gemini, jetbrains
from quotacore.providers.common import estimate_expired_windows, make_window
from quotacore.schema import meter_record, provider_record, window_record

STAMP = "2030-01-01T00:00:00+00:00"
CONFIG = {"providers": {"codex": {}}}
API_BAD_SHAPES = {
    "copilot": {"login": "fixture", "quota_snapshots": "invalid"},
    "openrouter": {"data": {"different": 2}},
    "deepseek": {"balance_infos": [{"currency": "USD", "granted_balance": "0"}]},
    "zai": {"data": {"limits": [{"usage": 0, "currentValue": 0}]}},
    "moonshot": {"data": {"available_balance": None}},
    "siliconflow": {"data": {"totalBalance": "not a balance"}},
    "openai_admin": {"data": [{"results": [{"amount": {"value": None}}]}], "has_more": False},
    "anthropic_admin": {"data": [{"results": [{"amount": None}]}], "has_more": False},
}


def previous(pid):
    return provider_record(pid, PROVIDERS[pid].META["label"], state="OK", source="fixture",
                           captured_at=STAMP, last_success_at=STAMP,
                           windows=[window_record("session", "Session", 51)],
                           meters=[meter_record("balance", "Balance", "USD", remaining=7)])


class FailureAssertions(unittest.TestCase):
    def check_failure(self, record, state, prior=None):
        self.assertEqual(record["state"], state)
        self.assertEqual(record["stale"], prior is not None)
        self.assertEqual(record["captured_at"], prior["captured_at"] if prior else None)
        self.assertEqual(record["last_success_at"], prior["last_success_at"] if prior else None)
        for field in ("windows", "meters"):
            self.assertEqual(record[field], prior[field] if prior else [])
        self.assertNotIn("fictional-secret", repr(record))


class HTTPAdapterFailures(FailureAssertions):
    def read(self, pid, replies, prior=None):
        module = PROVIDERS[pid]
        with ExitStack() as stack:
            if pid == "claude":
                home = stack.enter_context(tempfile.TemporaryDirectory())
                stack.enter_context(patch.dict(os.environ, {"QUOTACORE_HOME": home}))
                stack.enter_context(patch("quotacore.paths.load_config", return_value=CONFIG))
                stack.enter_context(patch.object(module, "detect", return_value=True))
                stack.enter_context(patch.object(module, "_oauth", return_value={"accessToken": "fictional-secret"}))
                for name in ("_read_observation", "_read_cache"):
                    stack.enter_context(patch.object(module, name, return_value=(None, None)))
            elif pid == "copilot":
                stack.enter_context(patch.object(module, "_gh", return_value="gh-fixture"))
                finished = Mock(returncode=0, stdout="fictional-secret\n")
                stack.enter_context(patch.object(module.subprocess, "run", return_value=finished))
            else:
                stack.enter_context(patch.object(module, "api_key", return_value="fictional-secret"))
            opener = stack.enter_context(patch("urllib.request.build_opener"))
            opener.return_value.open.side_effect = [
                reply if isinstance(reply, Exception) else io.BytesIO(reply) for reply in replies
            ]
            return module.read(prior)

    def test_auth_rate_limit_offline_and_invalid_json(self):
        for pid in ("claude", *API_BAD_SHAPES):
            for reply, state in (
                (HTTPError("https://fixture.invalid", 401, "fictional-secret", {}, None), "AUTH_REQUIRED"),
                (HTTPError("https://fixture.invalid", 429, "fictional-secret", {"Retry-After": "40"}, None), "RATE_LIMITED"),
                (URLError("fictional-secret"), "SOURCE_UNAVAILABLE"),
                (b'{"not-valid-json":', "SCHEMA_CHANGED"),
            ):
                for prior in (None, previous(pid)):
                    with self.subTest(pid=pid, state=state, cached=bool(prior)):
                        expected = "STALE" if pid == "claude" and prior and state in (
                            "SOURCE_UNAVAILABLE", "SCHEMA_CHANGED"
                        ) else state
                        self.check_failure(self.read(pid, [reply], prior), expected, prior)

    def test_structural_errors_keep_the_last_good_data(self):
        for pid, body in API_BAD_SHAPES.items():
            with self.subTest(pid=pid):
                prior = previous(pid)
                self.check_failure(self.read(pid, [json.dumps(body).encode()], prior), "SCHEMA_CHANGED", prior)
        body = b'{"five_hour":{"utilization":null},"error":{"message":"changed"}}'
        self.check_failure(self.read("claude", [body]), "SCHEMA_CHANGED")

    def test_body_error_envelopes_are_not_zero_balances(self):
        for pid in ("zai", "moonshot", "siliconflow"):
            for code, state in ((401, "AUTH_REQUIRED"), (429, "RATE_LIMITED")):
                body = json.dumps({"success": False, "code": code, "message": "fictional-secret"}).encode()
                with self.subTest(pid=pid, code=code):
                    self.check_failure(self.read(pid, [body]), state)

    def test_optional_openrouter_credits_failure_keeps_reported_key_usage(self):
        denied = HTTPError("https://fixture.invalid", 401, "fixture", {}, None)
        result = self.read("openrouter", [b'{"data":{"usage":0}}', denied])
        self.assertEqual(result["state"], "OK")
        self.assertEqual(result["meters"][0]["used"], 0)
        self.assertEqual(len(result["meters"]), 1)
        prior = previous("openrouter")
        result = self.read("openrouter", [b'{"data":{"usage":null}}', denied], prior)
        self.check_failure(result, "AUTH_REQUIRED", prior)

    def test_valid_cost_reports_with_no_results_are_zero(self):
        for pid in ("openai_admin", "anthropic_admin"):
            for body in (b'{"data":[],"has_more":false}', b'{"data":[{"results":[]}],"has_more":false}'):
                with self.subTest(pid=pid, body=body):
                    result = self.read(pid, [body])
                    self.assertEqual(result["state"], "OK")
                    self.assertEqual(result["meters"][0]["used"], 0)

    def test_missing_cost_results_and_failed_later_pages_are_not_partial_totals(self):
        for pid, amount in (("openai_admin", {"value": "2.50"}), ("anthropic_admin", "250")):
            prior = previous(pid)
            first = json.dumps({"data": [{"results": [{"amount": amount}]}],
                                "has_more": True, "next_page": "fixture-page"}).encode()
            for second, state in ((b'{"data":[{}],"has_more":false}', "SCHEMA_CHANGED"),
                                  (b'{"data":[]}', "SCHEMA_CHANGED"),
                                  (URLError("fixture offline"), "SOURCE_UNAVAILABLE")):
                with self.subTest(pid=pid, state=state):
                    self.check_failure(self.read(pid, [first, second], prior), state, prior)

    def test_reported_zero_usage_and_balance_are_preserved(self):
        claude_zero = self.read("claude", [b'{"five_hour":{"utilization":0}}'])
        self.assertEqual(claude_zero["state"], "OK")
        self.assertEqual(claude_zero["windows"][0]["used_percent"], 0)
        deepseek_zero = self.read("deepseek", [b'{"balance_infos":[{"currency":"USD","total_balance":"0"}]}'])
        self.assertEqual(deepseek_zero["state"], "OK")
        self.assertEqual(deepseek_zero["meters"][0]["remaining"], 0)

    def test_copilot_token_command_timeout_is_a_source_failure(self):
        prior = previous("copilot")
        with patch.object(copilot, "_gh", return_value="gh-fixture"), \
             patch.object(copilot.subprocess, "run", side_effect=subprocess.TimeoutExpired("gh-fixture", 10)), \
             patch.object(copilot, "get_json") as get_json:
            self.check_failure(copilot.read(prior), "SOURCE_UNAVAILABLE", prior)
        get_json.assert_not_called()

    def test_copilot_invalid_cli_text_is_a_schema_failure(self):
        prior = previous("copilot")
        invalid_text = UnicodeDecodeError("utf-8", b"\xff", 0, 1, "invalid start byte")
        with patch.object(copilot, "_gh", return_value="gh-fixture"), \
             patch.object(copilot.subprocess, "run", side_effect=invalid_text), \
             patch.object(copilot, "get_json") as get_json:
            self.check_failure(copilot.read(prior), "SCHEMA_CHANGED", prior)
        get_json.assert_not_called()


class CodexFailures(FailureAssertions):
    def test_quota_rpc_error_or_unreadable_output_preserves_cache(self):
        cases = (
            ('{"id":2,"error":{"code":401,"message":"fictional-secret"}}\n', "AUTH_REQUIRED"),
            ('{"id":2,"error":{"code":429,"message":"fictional-secret"}}\n', "RATE_LIMITED"),
            ('{"id":2,"error":{"code":-32000,"message":"fictional-secret"}}\n', "STALE"),
            ('{"id":2,"error":[]}\n', "SCHEMA_CHANGED"),
            ("{broken json\n", "SCHEMA_CHANGED"),
            ('{"id":2,"result":[]}\n', "SCHEMA_CHANGED"),
            ('{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":null}}}}\n', "SCHEMA_CHANGED"),
        )
        prior = previous("codex")
        for output, state in cases:
            with self.subTest(state=state, output=output):
                process = Mock(stdin=io.BytesIO(), stdout=io.BytesIO(output.encode("utf-8")))
                with patch.object(codex, "_executable", return_value="codex-fixture"), \
                     patch.object(codex.subprocess, "Popen", return_value=process), \
                     patch.object(codex, "load_config", return_value=CONFIG):
                    self.check_failure(codex.read(prior), state, prior)
                process.kill.assert_called_once()

    def test_cli_launch_error_without_cache_is_unavailable(self):
        with patch.object(codex, "_executable", return_value="codex-fixture"), \
             patch.object(codex.subprocess, "Popen", side_effect=OSError("fixture")), \
             patch.object(codex, "load_config", return_value=CONFIG):
            self.check_failure(codex.read(), "SOURCE_UNAVAILABLE")


class LocalQuotaFailures(FailureAssertions):
    def test_gemini_cache_missing_expired_or_malformed(self):
        with tempfile.TemporaryDirectory() as home:
            path = Path(home) / "agy-quota.json"
            with patch.object(gemini, "snapshot_path", return_value=path), \
                 patch.object(gemini, "detect", return_value=True), \
                 patch("quotacore.paths.load_config", return_value=CONFIG), \
                 patch.object(gemini.subprocess, "run") as launch:
                self.check_failure(gemini.read(), "SOURCE_UNAVAILABLE")
                prior = previous("gemini")
                path.write_text('{"windows":[{"used_percent":0}]}', encoding="utf-8")
                current = gemini.read()
                self.assertEqual(current["state"], "OK")
                self.assertEqual(current["windows"][0]["used_percent"], 0)
                os.utime(path, (1, 1))
                self.check_failure(gemini.read(prior), "STALE", prior)
                for data in ("broken", '{"windows":[{"used_percent":null}]}',
                             '{"checked_at":"invalid","windows":[{"used_percent":5}]}'):
                    path.write_text(data, encoding="utf-8")
                    self.check_failure(gemini.read(prior), "SCHEMA_CHANGED", prior)
                launch.assert_not_called()

    def test_gemini_failed_refresh_keeps_the_quota_file(self):
        with tempfile.TemporaryDirectory() as home:
            path = Path(home) / "agy-quota.json"
            path.write_text("fixture", encoding="utf-8")
            with patch.object(gemini, "snapshot_path", return_value=path), \
                 patch.object(gemini, "_agy", return_value="agy-fixture"), \
                 patch.object(gemini.subprocess, "run") as launch:
                broken = Mock(returncode=0, stdout="{broken")
                bad_fraction = Mock(returncode=0, stdout='{"command":{"data":{"groups":[{"buckets":[{"remaining_fraction":2}]}]}}}')
                launch.side_effect = [subprocess.TimeoutExpired("agy-fixture", 45), broken, bad_fraction]
                for _ in range(3):
                    self.assertNotEqual(gemini.refresh_gemini(), 0)
                    self.assertEqual(path.read_text(encoding="utf-8"), "fixture")

    def test_jetbrains_handles_disappearing_or_invalid_file(self):
        prior = previous("jetbrains")
        with tempfile.TemporaryDirectory() as home:
            path = Path(home) / "quota.xml"
            with patch.object(jetbrains, "quota_files", return_value=[]):
                self.check_failure(jetbrains.read(), "NOT_INSTALLED")
                self.check_failure(jetbrains.read(prior), "SOURCE_UNAVAILABLE", prior)
            with patch.object(jetbrains, "quota_files", return_value=[path]):
                self.check_failure(jetbrains.read(prior), "SOURCE_UNAVAILABLE", prior)
                path.write_text("<broken", encoding="utf-8")
                self.check_failure(jetbrains.read(prior), "SCHEMA_CHANGED", prior)

    def test_claude_local_cache_marks_the_original_capture_as_stale(self):
        cached = {"windows": previous("claude")["windows"], "captured_at": STAMP}
        with patch.object(claude, "detect", return_value=True), patch.object(claude, "_oauth", return_value={}), \
             patch.object(claude, "_live", return_value=(None, "AUTH_REQUIRED", "fixture rejected")), \
             patch.object(claude, "_read_observation", return_value=(None, None)), \
             patch.object(claude, "_read_cache", return_value=(cached, "cache")), \
             patch("quotacore.paths.load_config", return_value=CONFIG):
            record = claude.read()
        self.assertEqual((record["state"], record["source"]), ("AUTH_REQUIRED", "cache"))
        self.assertTrue(record["stale"])
        self.assertEqual(record["windows"], cached["windows"])
        self.assertEqual(record["last_success_at"], STAMP)

    def test_expired_window_without_a_measurement_remains_unknown(self):
        window = make_window("session", "Session", -1, "2000-01-01T00:00:00Z")
        record = estimate_expired_windows({"windows": [window]})
        self.assertIsNone(record["windows"][0]["used_percent"])
        self.assertNotIn("estimated", record["windows"][0])
