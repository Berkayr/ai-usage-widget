import unittest
from unittest.mock import patch

from quotacore.providers import moonshot
from quotacore.schema import meter_record, provider_record


class MoonshotProviderTests(unittest.TestCase):
    def setUp(self):
        key = patch.object(moonshot, "api_key", return_value="fictional")
        key.start()
        self.addCleanup(key.stop)

    def test_timeout_preserves_the_previous_balance_and_timestamps(self):
        previous = provider_record(
            "moonshot", "Moonshot / Kimi", state="OK", source="api",
            captured_at="2031-03-02T00:00:00+00:00", last_success_at="2031-03-02T00:00:00+00:00",
            meters=[meter_record("balance", "Available balance", "USD", remaining=4)],
            experimental=True,
        )
        error = "Provider request unavailable"
        with patch.object(moonshot, "get_json", return_value=(None, "SOURCE_UNAVAILABLE", error, None)):
            result = moonshot.read(previous)
        self.assertEqual(result, dict(previous, state="SOURCE_UNAVAILABLE", stale=True, error=error))
        self.assertEqual(previous["state"], "OK")
        self.assertFalse(previous["stale"])

    def test_non_numeric_and_non_finite_balances_do_not_become_zero(self):
        for balance in (True, {}, "NaN", "Infinity", "unknown"):
            with self.subTest(balance=balance):
                data = {"data": {"available_balance": balance}}
                with patch.object(moonshot, "get_json", return_value=(data, None, None, None)):
                    result = moonshot.read()
                self.assertEqual(result["state"], "SCHEMA_CHANGED")
                self.assertEqual(result["meters"], [])

    def test_zero_available_balance_is_valid(self):
        data = {"data": {"available_balance": "0"}}
        with patch.object(moonshot, "get_json", return_value=(data, None, None, None)):
            result = moonshot.read()
        self.assertEqual(result["state"], "OK")
        self.assertEqual(result["meters"], [meter_record("balance", "Available balance", "USD", remaining=0)])

    def test_uses_the_international_balance_field_and_endpoint(self):
        data = {"data": {"available_balance": "8.25", "cash_balance": "2", "voucher_balance": "1"}}
        with patch.object(moonshot, "get_json", return_value=(data, None, None, None)) as http:
            result = moonshot.read()
        http.assert_called_once_with("https://api.moonshot.ai/v1/users/me/balance", "fictional")
        self.assertEqual(result["state"], "OK")
        self.assertEqual(result["meters"], [meter_record("balance", "Available balance", "USD", remaining=8.25)])
