import json
import unittest
from copy import deepcopy
from unittest.mock import patch

from quotacore.providers import zai


class ZaiProviderTests(unittest.TestCase):
    def setUp(self):
        key = patch.object(zai, "api_key", return_value="fictional")
        key.start()
        self.addCleanup(key.stop)

    def read_payload(self, payload, previous=None):
        with patch.object(zai, "get_json", return_value=(payload, None, None, None)):
            return zai.read(previous)

    def test_large_usage_ratio_is_clamped_to_full_quota(self):
        record = self.read_payload({"data": {"limits": [
            {"type": "TOKENS_LIMIT", "usage": 0.5, "currentValue": 1e308},
        ]}})
        self.assertEqual(record["state"], "OK")
        self.assertEqual(record["windows"][0]["used_percent"], 100)

    def test_negative_counters_do_not_create_quota_percentages(self):
        record = self.read_payload({"data": {"limits": [
            {"type": "TOKENS_LIMIT", "usage": -10, "currentValue": -5},
            {"type": "TIME_LIMIT", "usage": 10, "currentValue": -5},
            {"type": "zero", "usage": 10, "currentValue": 0},
            {"type": "measured", "usage": -10, "currentValue": -5, "percentage": 42},
        ]}})
        self.assertEqual(record["state"], "OK")
        self.assertEqual([(window["id"], window["used_percent"]) for window in record["windows"]],
                         [("zero", 0), ("measured", 42)])

    def test_out_of_range_millisecond_reset_preserves_usage(self):
        record = self.read_payload({"data": {"limits": [
            {"type": "TOKENS_LIMIT", "percentage": 42, "nextResetTime": 10**400},
        ]}})
        self.assertEqual(record["state"], "OK")
        self.assertEqual(record["windows"][0]["used_percent"], 42)
        self.assertIsNone(record["windows"][0]["resets_at"])

    def test_invalid_window_types_do_not_corrupt_the_snapshot(self):
        for invalid_type in ("\ud800", None, {}, " "):
            with self.subTest(invalid_type=invalid_type):
                record = self.read_payload({"data": {"limits": [
                    {"type": invalid_type, "percentage": 14},
                    {"type": "TOKENS_LIMIT", "percentage": 42},
                ]}})
                json.dumps(record, ensure_ascii=False).encode("utf-8")
                self.assertEqual(record["state"], "OK")
                self.assertEqual([window["id"] for window in record["windows"]], ["session"])

    def test_application_rejection_keeps_previous_windows_without_mutation(self):
        previous = self.read_payload({"data": {"limits": [{"type": "TOKENS_LIMIT", "percentage": 42}]}})
        expected = deepcopy(previous)
        for code, state in ((401, "AUTH_REQUIRED"), (403, "AUTH_REQUIRED"), (500, "SOURCE_UNAVAILABLE")):
            with self.subTest(code=code):
                record = self.read_payload({"success": False, "code": code}, previous)
                self.assertEqual(
                    record, dict(expected, state=state, stale=True, error="Provider rejected the request")
                )
                self.assertEqual(previous, expected)

    def test_missing_and_unusable_limits_report_schema_change(self):
        for data in ({}, {"limits": {}}, {"limits": [None, {"usage": 0, "currentValue": 0}]}):
            with self.subTest(data=data):
                record = self.read_payload({"data": data})
                self.assertEqual(record["state"], "SCHEMA_CHANGED")
                self.assertEqual(record["windows"], [])

    def test_unspecified_type_uses_the_default_window_id(self):
        record = self.read_payload({"data": {"limits": [{"percentage": 0}]}})
        self.assertEqual(record["state"], "OK")
        self.assertEqual(record["windows"][0]["id"], "limit")
        self.assertEqual(record["windows"][0]["used_percent"], 0)
