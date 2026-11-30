import json
import subprocess
import unittest
from unittest.mock import patch

from quotacore.providers import copilot


class CopilotProviderTests(unittest.TestCase):
    def setUp(self):
        self.enter_patch(copilot, "_gh", return_value="fixture")
        self.cli = self.enter_patch(copilot.subprocess, "run",
                                    return_value=subprocess.CompletedProcess([], 0, stdout="fixture-token\n"))
        self.http = self.enter_patch(copilot, "get_json", return_value=(None, None, None, None))

    def enter_patch(self, module, name, **kwargs):
        patcher = patch.object(module, name, **kwargs)
        self.addCleanup(patcher.stop)
        return patcher.start()

    def read_payload(self, payload):
        self.http.return_value = payload, None, None, None
        return copilot.read()

    def test_undecodable_credential_output_returns_auth_required_without_http(self):
        self.cli.side_effect = UnicodeDecodeError("utf-8", b"\xff", 0, 1, "invalid start byte")
        self.assertEqual(copilot.read()["state"], "AUTH_REQUIRED")
        self.http.assert_not_called()

    def test_malformed_quota_with_login_is_not_reported_as_no_subscription(self):
        for key in ("quota_snapshots", "quotaSnapshots"):
            with self.subTest(key=key):
                record = self.read_payload({"login": "fixture", key: []})
                self.assertEqual(record["state"], "SCHEMA_CHANGED")
                self.assertEqual(record["windows"], [])

    def test_absent_or_null_quota_for_known_account_is_no_subscription(self):
        for payload in ({"login": "fixture"}, {"copilotPlan": "fixture", "quotaSnapshots": None}):
            with self.subTest(payload=payload):
                self.assertEqual(self.read_payload(payload)["state"], "NO_SUBSCRIPTION")

    def test_malformed_reset_is_omitted_from_credit_meter(self):
        record = self.read_payload({"quota_snapshots": {"chat": {
            "percent_remaining": 50, "credits_used": 5, "entitlement": 10,
            "quota_reset_date": {"unexpected": "fixture"},
        }}})
        self.assertEqual(record["state"], "OK")
        self.assertIsNone(record["windows"][0]["resets_at"])
        self.assertIsNone(record["meters"][0]["resets_at"])

    def test_overflowing_credit_difference_does_not_create_invalid_json(self):
        record = self.read_payload({"quota_snapshots": {"chat": {
            "credits_used": -1e308, "entitlement": 1e308,
        }}})
        self.assertEqual(record["state"], "OK")
        self.assertIsNone(record["meters"][0]["remaining"])
        json.dumps(record, allow_nan=False)

    def test_oversize_integer_does_not_prevent_valid_copilot_meter(self):
        record = self.read_payload({"quota_snapshots": {"chat": {
            "percent_remaining": 10**400, "credits_used": 2, "entitlement": 10,
        }}})
        self.assertEqual(record["state"], "OK")
        self.assertEqual(record["meters"][0]["remaining"], 8)

    def test_camel_case_zero_remaining_and_valid_overage_are_preserved(self):
        reset = "2026-10-31T00:00:00Z"
        record = self.read_payload({"copilotPlan": "fixture", "quotaSnapshots": {
            "premiumInteractions": {"percentRemaining": 0, "creditsUsed": 12,
                                    "limit": 10, "quotaResetDate": reset},
        }})
        self.assertEqual(record["plan"], "fixture")
        self.assertEqual(record["windows"][0]["used_percent"], 100)
        self.assertEqual(record["windows"][0]["resets_at"], "2026-10-31T00:00:00+00:00")
        self.assertEqual(record["meters"][0]["remaining"], -2)
        self.assertEqual(record["meters"][0]["resets_at"], reset)

    def test_rate_limit_keeps_a_meter_only_previous_observation(self):
        self.http.return_value = None, "RATE_LIMITED", "Provider rate limited the request", "30"
        prev = {"meters": [{"id": "chat-credits", "remaining": 4}], "captured_at": "fixture"}
        record = copilot.read(prev)
        self.assertEqual(record["state"], "RATE_LIMITED")
        self.assertTrue(record["stale"])
        self.assertIn("Retry-After: 30", record["error"])
        self.assertEqual(record["meters"], prev["meters"])
        self.assertEqual(record["captured_at"], prev["captured_at"])
        self.assertNotIn("stale", prev)

    def test_account_reset_applies_when_quota_has_no_valid_reset(self):
        account_reset = "2026-10-31T00:00:00Z"
        specific_reset = "2026-10-30T00:00:00Z"
        for top_level_field in ("quota_reset_date", "quotaResetDate"):
            with self.subTest(field=top_level_field):
                record = self.read_payload({top_level_field: account_reset, "quota_snapshots": {
                    "premium_interactions": {"percent_remaining": 25, "credits_used": 3,
                                             "entitlement": 4, "quota_reset_date": specific_reset},
                    "chat": {"percent_remaining": 50, "credits_used": 5, "entitlement": 10,
                             "quota_reset_date": None},
                }})
                self.assertEqual(record["state"], "OK")
                self.assertEqual([window["resets_at"] for window in record["windows"]],
                                 ["2026-10-30T00:00:00+00:00", "2026-10-31T00:00:00+00:00"])
                self.assertEqual([meter["resets_at"] for meter in record["meters"]],
                                 [specific_reset, account_reset])
