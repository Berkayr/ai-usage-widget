import unittest
from datetime import datetime, timezone
from unittest.mock import patch
from urllib.parse import parse_qs, urlsplit

from quotacore.providers import openai_admin
from quotacore.schema import meter_record, provider_record


class OpenAIAdminProviderTests(unittest.TestCase):
    def setUp(self):
        key = patch.object(openai_admin, "api_key", return_value="fictional")
        key.start()
        self.addCleanup(key.stop)

    @staticmethod
    def costs(*amounts, **page):
        return {
            "data": [{"results": [{"amount": {"value": amount}} for amount in amounts]}],
            **page,
        }

    def test_invalid_pagination_flag_does_not_publish_partial_month_total(self):
        page = self.costs(4, has_more="true", next_page="next")
        with patch.object(openai_admin, "get_json", return_value=(page, None, None, None)) as http:
            result = openai_admin.read()
        http.assert_called_once()
        self.assertEqual(result["state"], "SCHEMA_CHANGED")
        self.assertEqual(result["meters"], [])

    def test_cursor_without_pagination_flag_does_not_publish_partial_spend(self):
        page = self.costs(4, next_page="next")
        with patch.object(openai_admin, "get_json", return_value=(page, None, None, None)) as http:
            result = openai_admin.read()
        http.assert_called_once()
        self.assertEqual(result["state"], "SCHEMA_CHANGED")
        self.assertEqual(result["meters"], [])

    def test_invalid_unicode_cursor_does_not_escape_provider(self):
        page = self.costs(4, has_more=True, next_page="\ud800")
        with patch.object(openai_admin, "get_json", return_value=(page, None, None, None)) as http:
            result = openai_admin.read()
        http.assert_called_once()
        self.assertEqual(result["state"], "SCHEMA_CHANGED")
        self.assertEqual(result["meters"], [])

    def test_repeated_cursor_does_not_count_a_replayed_page(self):
        first = self.costs(2, has_more=True, next_page="next")
        replayed = self.costs(1, has_more=True, next_page="next")
        last = self.costs(1, has_more=False)
        with patch.object(openai_admin, "get_json", side_effect=[
            (first, None, None, None), (replayed, None, None, None), (last, None, None, None),
        ]) as http:
            result = openai_admin.read()
        self.assertEqual(result["state"], "SOURCE_UNAVAILABLE")
        self.assertEqual(result["meters"], [])
        self.assertEqual(http.call_count, 2)

    def test_overflowing_month_total_is_rejected(self):
        first = self.costs(1e308, has_more=True, next_page="next")
        final = self.costs(1e308, has_more=False)
        with patch.object(openai_admin, "get_json", side_effect=[
            (first, None, None, None), (final, None, None, None),
        ]):
            result = openai_admin.read()
        self.assertEqual(result["state"], "SCHEMA_CHANGED")
        self.assertEqual(result["meters"], [])

    def test_invalid_cost_row_on_later_page_rejects_month_total(self):
        first = self.costs(4, has_more=True, next_page="next")
        invalid_rows = (
            {}, {"amount": {}}, {"amount": "4"}, None,
            *({"amount": {"value": value}} for value in
              (None, "invalid", [], True, "NaN", "Infinity", 10**400)),
        )
        for row in invalid_rows:
            with self.subTest(row=row):
                final = {"data": [{"results": [row]}]}
                with patch.object(openai_admin, "get_json", side_effect=[
                    (first, None, None, None), (final, None, None, None),
                ]):
                    result = openai_admin.read()
                self.assertEqual(result["state"], "SCHEMA_CHANGED")
                self.assertEqual(result["meters"], [])

    def test_missing_or_malformed_results_do_not_publish_partial_spend(self):
        for bucket in (None, {}, {"results": {}}, {"results": None}):
            with self.subTest(bucket=bucket):
                page = self.costs(4)
                page["data"].append(bucket)
                with patch.object(openai_admin, "get_json", return_value=(page, None, None, None)):
                    result = openai_admin.read()
                self.assertEqual(result["state"], "SCHEMA_CHANGED")
                self.assertEqual(result["meters"], [])

    def test_non_usd_currency_on_later_page_rejects_month_total(self):
        first = self.costs(4, has_more=True, next_page="next")
        for currency in ("eur", None, ["usd"], "usd"):
            with self.subTest(currency=currency):
                last = self.costs(3, has_more=False)
                last["data"][0]["results"][0]["amount"]["currency"] = currency
                with patch.object(openai_admin, "get_json", side_effect=[
                    (first, None, None, None), (last, None, None, None),
                ]):
                    result = openai_admin.read()
                if currency == "usd":
                    self.assertEqual(result["state"], "OK")
                    self.assertEqual((result["meters"][0]["used"], result["meters"][0]["unit"]), (7, "USD"))
                else:
                    self.assertEqual(result["state"], "SCHEMA_CHANGED")
                    self.assertEqual(result["meters"], [])

    def test_utc_month_start_and_encoded_cursor_are_preserved_across_pages(self):
        now = datetime(2031, 3, 1, 0, 10, tzinfo=timezone.utc)
        cursor = "next &=+/ż"
        first = self.costs("2.50", 0, has_more=True, next_page=cursor)
        final = self.costs(-0.5, has_more=False)
        with patch.object(openai_admin, "datetime") as clock, \
                patch.object(openai_admin, "get_json", side_effect=[
                    (first, None, None, None), (final, None, None, None),
                ]) as http:
            clock.now.return_value = now
            result = openai_admin.read()
        clock.now.assert_called_once_with(timezone.utc)
        start = str(int(datetime(2031, 3, 1, tzinfo=timezone.utc).timestamp()))
        queries = [parse_qs(urlsplit(call.args[0]).query) for call in http.call_args_list]
        expected = {"start_time": [start], "bucket_width": ["1d"], "limit": ["31"]}
        self.assertEqual(queries, [expected, dict(expected, page=[cursor])])
        self.assertEqual(result["meters"][0]["used"], 2)

    def test_late_http_failure_keeps_only_previous_completed_month_total(self):
        prev = provider_record("openai_admin", "OpenAI API spend", state="OK",
                               captured_at="2031-03-01T00:00:00Z",
                               meters=[meter_record("month-spend", "This month", "USD", used=2)])
        first = self.costs(4, has_more=True, next_page="next")
        with patch.object(openai_admin, "get_json", side_effect=[
            (first, None, None, None), (None, "RATE_LIMITED", "Rate limited", "30"),
        ]):
            result = openai_admin.read(prev)
        self.assertEqual(result, dict(prev, state="RATE_LIMITED", stale=True, error="Rate limited"))
        self.assertEqual(prev["state"], "OK")
        self.assertFalse(prev["stale"])

    def test_empty_month_without_pagination_metadata_is_zero(self):
        for data in ([], [{"results": []}]):
            with self.subTest(data=data), patch.object(
                openai_admin, "get_json", return_value=({"data": data}, None, None, None),
            ):
                result = openai_admin.read()
                self.assertEqual(result["state"], "OK")
                self.assertEqual(result["meters"][0]["used"], 0)
