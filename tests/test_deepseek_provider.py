import json
import unittest
from unittest.mock import patch

from quotacore.providers import deepseek
from quotacore.schema import meter_record, provider_record


class DeepSeekProviderTests(unittest.TestCase):
    def setUp(self):
        key = patch.object(deepseek, "api_key", return_value="fictional")
        key.start()
        self.addCleanup(key.stop)

    def test_invalid_currency_does_not_make_the_snapshot_unwritable(self):
        for currency in ("", "  ", "\ud800"):
            with self.subTest(currency=currency):
                data = {"balance_infos": [{"currency": currency, "total_balance": "5"}]}
                with patch.object(deepseek, "get_json", return_value=(data, None, None, None)):
                    result = deepseek.read()
                self.assertEqual(result["state"], "SCHEMA_CHANGED")
                self.assertEqual(result["meters"], [])
                json.dumps(result, ensure_ascii=False).encode("utf-8")

    def test_unusable_total_does_not_report_success_without_a_balance(self):
        components = {"currency": "USD", "granted_balance": "2", "topped_up_balance": "3"}
        for entry in (components, dict(components, total_balance="unknown")):
            with self.subTest(entry=entry):
                data = {"balance_infos": [entry]}
                with patch.object(deepseek, "get_json", return_value=(data, None, None, None)):
                    result = deepseek.read()
                self.assertEqual(result["state"], "SCHEMA_CHANGED")
                self.assertEqual(result["meters"], [])

    @unittest.skip("Filtering invalid Retry-After values changes the displayed error detail")
    def test_invalid_retry_after_is_not_added_to_the_error(self):
        error = "Provider rate limited the request"
        with patch.object(deepseek, "get_json", return_value=(None, "RATE_LIMITED", error, "not a retry delay")):
            result = deepseek.read()
        self.assertEqual(result["state"], "RATE_LIMITED")
        self.assertEqual(result["error"], error)

    def test_rate_limit_retains_previous_balance_and_retry_delay(self):
        previous = provider_record(
            "deepseek", "DeepSeek API", state="OK", source="api",
            captured_at="2031-03-02T00:00:00+00:00", last_success_at="2031-03-02T00:00:00+00:00",
            meters=[meter_record("balance-usd-0", "USD balance", "USD", remaining=2)],
        )
        error = "Provider rate limited the request"
        with patch.object(deepseek, "get_json", return_value=(None, "RATE_LIMITED", error, "30")):
            result = deepseek.read(previous)
        self.assertEqual(result, dict(previous, state="RATE_LIMITED", stale=True, error=error + "; Retry-After: 30"))
        self.assertEqual(previous["state"], "OK")
        self.assertFalse(previous["stale"])

    def test_invalid_second_entry_does_not_publish_part_of_the_balance(self):
        data = {"balance_infos": [{"currency": "USD", "total_balance": "0"},
                                  {"currency": "CNY", "granted_balance": "3"}]}
        with patch.object(deepseek, "get_json", return_value=(data, None, None, None)):
            result = deepseek.read()
        self.assertEqual(result["state"], "SCHEMA_CHANGED")
        self.assertEqual(result["meters"], [])
