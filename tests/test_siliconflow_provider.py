import unittest
from unittest.mock import patch

from quotacore.providers import siliconflow


class SiliconFlowProviderTests(unittest.TestCase):
    def setUp(self):
        key = patch.object(siliconflow, "api_key", return_value="fictional")
        key.start()
        self.addCleanup(key.stop)

    def read_payload(self, payload):
        with patch.object(siliconflow, "get_json", return_value=(payload, None, None, None)):
            return siliconflow.read()

    def test_boolean_response_code_does_not_publish_balance(self):
        record = self.read_payload({"code": False, "data": {"totalBalance": 5}})
        self.assertEqual(record["state"], "SCHEMA_CHANGED")
        self.assertEqual(record["meters"], [])

    def test_explicit_error_code_takes_precedence_over_balance(self):
        record = self.read_payload({"code": 50000, "data": {"totalBalance": 5}})
        self.assertEqual(record["state"], "SCHEMA_CHANGED")
        self.assertEqual(record["meters"], [])

    def test_reported_zero_prefers_total_balance_over_legacy_balance(self):
        record = self.read_payload({"code": 0, "data": {"totalBalance": "0", "balance": "5"}})
        self.assertEqual(record["state"], "OK")
        self.assertEqual(record["meters"][0]["remaining"], 0)
        self.assertEqual(record["meters"][0]["unit"], "CNY")

    def test_rate_limit_preserves_previous_meter_and_timestamps(self):
        previous = self.read_payload({"data": {"totalBalance": "5"}})
        error = "Provider rate limited the request"
        with patch.object(siliconflow, "get_json", return_value=(None, "RATE_LIMITED", error, "30")):
            record = siliconflow.read(previous)
        self.assertEqual(record, dict(previous, state="RATE_LIMITED", stale=True, error=error))
        self.assertEqual(previous["state"], "OK")
        self.assertFalse(previous["stale"])
