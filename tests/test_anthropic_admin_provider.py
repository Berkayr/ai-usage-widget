import unittest
from datetime import datetime, timezone
from unittest.mock import patch
from urllib.parse import parse_qs, urlsplit

from quotacore.providers import anthropic_admin
from quotacore.schema import meter_record, provider_record


class AnthropicAdminProviderTests(unittest.TestCase):
    def setUp(self):
        key = patch.object(anthropic_admin, "api_key", return_value="fictional")
        key.start()
        self.addCleanup(key.stop)

    @staticmethod
    def costs(*amounts, **page):
        return {
            "data": [{"results": [{"amount": amount} for amount in amounts]}],
            **page,
        }

    def test_invalid_pagination_flag_does_not_publish_partial_spend(self):
        for flag in ("true", None, 1):
            with self.subTest(flag=flag):
                page = self.costs("125", has_more=flag, next_page="next")
                with patch.object(anthropic_admin, "get_json", return_value=(page, None, None, None)) as http:
                    result = anthropic_admin.read()
                http.assert_called_once()
                self.assertEqual(result["state"], "SCHEMA_CHANGED")
                self.assertEqual(result["meters"], [])

    def test_cursor_without_pagination_flag_does_not_publish_partial_spend(self):
        page = self.costs("125", next_page="next")
        with patch.object(anthropic_admin, "get_json", return_value=(page, None, None, None)) as http:
            result = anthropic_admin.read()
        http.assert_called_once()
        self.assertEqual(result["state"], "SCHEMA_CHANGED")
        self.assertEqual(result["meters"], [])

    def test_invalid_unicode_cursor_does_not_escape_provider(self):
        page = self.costs("125", has_more=True, next_page="\ud800")
        with patch.object(anthropic_admin, "get_json", return_value=(page, None, None, None)) as http:
            result = anthropic_admin.read()
        http.assert_called_once()
        self.assertEqual(result["state"], "SCHEMA_CHANGED")
        self.assertEqual(result["meters"], [])

    def test_overflowing_bucket_sum_is_rejected(self):
        page = self.costs("1e308", "1e308")
        with patch.object(anthropic_admin, "get_json", return_value=(page, None, None, None)):
            result = anthropic_admin.read()
        self.assertEqual(result["state"], "SCHEMA_CHANGED")
        self.assertEqual(result["meters"], [])

    def test_invalid_amount_on_later_page_rejects_month_total(self):
        first = self.costs("125", has_more=True, next_page="next")
        invalid_rows = (
            {},
            *({"amount": amount} for amount in
              (None, "invalid", [], True, "NaN", "Infinity", 10**400)),
        )
        for row in invalid_rows:
            with self.subTest(row=row):
                final = {"data": [{"results": [row]}]}
                with patch.object(anthropic_admin, "get_json", side_effect=[
                    (first, None, None, None), (final, None, None, None),
                ]):
                    result = anthropic_admin.read()
                self.assertEqual(result["state"], "SCHEMA_CHANGED")
                self.assertEqual(result["meters"], [])

    def test_malformed_bucket_or_results_do_not_publish_partial_spend(self):
        for bucket in (None, {}, {"results": {}}, {"results": [None]}, {"results": None}):
            with self.subTest(bucket=bucket):
                page = self.costs("125")
                page["data"].append(bucket)
                with patch.object(anthropic_admin, "get_json", return_value=(page, None, None, None)):
                    result = anthropic_admin.read()
                self.assertEqual(result["state"], "SCHEMA_CHANGED")
                self.assertEqual(result["meters"], [])

    def test_non_usd_currency_on_later_page_rejects_month_total(self):
        first = self.costs("125", has_more=True, next_page="next")
        for currency in ("EUR", None, ["USD"], "USD"):
            with self.subTest(currency=currency):
                last = self.costs("75", has_more=False)
                last["data"][0]["results"][0]["currency"] = currency
                with patch.object(anthropic_admin, "get_json", side_effect=[
                    (first, None, None, None), (last, None, None, None),
                ]):
                    result = anthropic_admin.read()
                if currency == "USD":
                    self.assertEqual(result["state"], "OK")
                    self.assertEqual((result["meters"][0]["used"], result["meters"][0]["unit"]), (2, "USD"))
                else:
                    self.assertEqual(result["state"], "SCHEMA_CHANGED")
                    self.assertEqual(result["meters"], [])

    def test_repeated_cursor_does_not_count_a_replayed_page(self):
        first = self.costs("125", has_more=True, next_page="next")
        second = self.costs("100", has_more=True, next_page="next")
        final = self.costs("100", has_more=False)
        with patch.object(anthropic_admin, "get_json", side_effect=[
            (first, None, None, None), (second, None, None, None), (final, None, None, None),
        ]) as http:
            result = anthropic_admin.read()
        self.assertEqual(result["state"], "SCHEMA_CHANGED")
        self.assertEqual(result["meters"], [])
        self.assertEqual(http.call_count, 2)

    def test_fifth_page_must_finish_the_monthly_report(self):
        first_four = [
            self.costs("100", has_more=True, next_page=f"page-{number}")
            for number in range(2, 6)
        ]
        for has_more in (False, True):
            with self.subTest(has_more=has_more):
                fifth = self.costs("100", has_more=has_more, next_page="page-6")
                replies = [*first_four, fifth, self.costs("100")]
                with patch.object(anthropic_admin, "get_json", side_effect=[
                    (page, None, None, None) for page in replies
                ]) as http:
                    result = anthropic_admin.read()
                self.assertEqual(http.call_count, 5)
                if has_more:
                    self.assertEqual(result["state"], "SOURCE_UNAVAILABLE")
                    self.assertEqual(result["meters"], [])
                else:
                    self.assertEqual(result["state"], "OK")
                    self.assertEqual(result["meters"][0]["used"], 5)

    def test_utc_month_start_and_encoded_cursor_are_preserved_across_pages(self):
        cursor = "next &=+/ż"
        first = self.costs("125", 0, has_more=True, next_page=cursor)
        final = self.costs("-25", has_more=False)
        with patch.object(anthropic_admin, "datetime") as clock, patch.object(
            anthropic_admin, "get_json",
            side_effect=[(first, None, None, None), (final, None, None, None)],
        ) as http:
            clock.now.return_value = datetime(2031, 3, 1, 0, 10, tzinfo=timezone.utc)
            result = anthropic_admin.read()
        clock.now.assert_called_once_with(timezone.utc)
        expected = {"starting_at": ["2031-03-01T00:00:00Z"], "bucket_width": ["1d"], "limit": ["31"]}
        queries = [parse_qs(urlsplit(call.args[0]).query) for call in http.call_args_list]
        self.assertEqual(queries, [expected, dict(expected, page=[cursor])])
        for call in http.call_args_list:
            self.assertEqual(urlsplit(call.args[0]).netloc, "api.anthropic.com")
            self.assertEqual(call.kwargs["headers"], {"x-api-key": "fictional", "anthropic-version": "2023-06-01"})
        self.assertEqual(result["state"], "OK")
        self.assertEqual(result["meters"][0]["used"], 1)

    def test_late_http_failure_preserves_the_previous_completed_total(self):
        previous = provider_record(
            "anthropic_admin", "Anthropic API spend", state="OK", source="api",
            captured_at="2031-03-02T00:00:00+00:00", last_success_at="2031-03-02T00:00:00+00:00",
            meters=[meter_record("month-spend", "This month", "USD", used=7)],
            experimental=True,
        )
        first = self.costs("125", has_more=True, next_page="next")
        with patch.object(anthropic_admin, "get_json", side_effect=[
            (first, None, None, None), (None, "RATE_LIMITED", "Rate limited", "30"),
        ]):
            result = anthropic_admin.read(previous)
        self.assertEqual(result, dict(previous, state="RATE_LIMITED", stale=True, error="Rate limited"))
        self.assertEqual(previous["state"], "OK")
        self.assertFalse(previous["stale"])

    def test_empty_month_is_zero(self):
        for data in ([], [{"results": []}]):
            with self.subTest(data=data), patch.object(
                anthropic_admin, "get_json", return_value=({"data": data, "has_more": False}, None, None, None),
            ):
                result = anthropic_admin.read()
                self.assertEqual(result["state"], "OK")
                self.assertEqual(result["meters"][0]["used"], 0)

    def test_slow_pages_stop_before_the_desktop_collection_limit(self):
        first = self.costs("125", has_more=True, next_page="next")
        with (patch.object(anthropic_admin, "api_key", return_value="fictional-key"),
              patch.object(anthropic_admin, "get_json", return_value=(first, None, None, None)) as request,
              patch("quotacore.providers.costs.time.monotonic", side_effect=[0, 0, 21])):
            result = anthropic_admin.read()
        self.assertEqual(result["state"], "SOURCE_UNAVAILABLE")
        self.assertEqual(request.call_count, 1)
