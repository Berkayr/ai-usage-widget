import io
import json
import os
import tempfile
import unittest
from datetime import datetime, timezone
from http.client import IncompleteRead
from pathlib import Path
from unittest import mock

from quotacore.providers import common


class ProviderCommonTests(unittest.TestCase):
    def test_overflowing_numbers_remain_unknown(self):
        huge = 10 ** 400
        self.assertIsNone(common.make_window("amount", "Amount", huge)["used_percent"])

    def test_infinite_duration_remains_unknown_without_losing_usage(self):
        window = common.make_window("session", "Session", 42, minutes=float("inf"))
        self.assertIsNone(window["window_minutes"])
        self.assertEqual(window["used_percent"], 42)

    def test_blank_environment_value_falls_back_to_saved_key(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "secrets.json").write_text('{"sample": "saved-key"}', encoding="utf-8-sig")
            with mock.patch.object(common, "config_dir", return_value=root):
                for variable, expected in (("", "saved-key"), (" \t", "saved-key"), (" env-key ", "env-key")):
                    with self.subTest(variable=variable), mock.patch.dict(os.environ, SAMPLE_API_KEY=variable):
                        self.assertEqual(common.api_key("sample", "SAMPLE_API_KEY"), expected)

    def test_decoder_recursion_error_is_classified_like_invalid_json(self):
        body = io.BytesIO(b'{"fixture": "value"}')
        with (mock.patch("urllib.request.build_opener") as opener,
              mock.patch.object(json, "loads", side_effect=RecursionError())):
            opener.return_value.open.return_value = body
            self.assertEqual(common.get_json("https://example.invalid", "fixture")[0:2], (None, "SCHEMA_CHANGED"))
        self.assertTrue(body.closed)

    def test_incomplete_response_is_unavailable_even_if_partial_data_is_valid_json(self):
        with mock.patch("urllib.request.build_opener") as opener:
            response = opener.return_value.open.return_value
            response.__enter__.return_value.read.side_effect = IncompleteRead(b'{"quota":42}', 10)
            self.assertEqual(common.get_json("https://example.invalid", "fixture")[0:2], (None, "SOURCE_UNAVAILABLE"))
        response.__exit__.assert_called_once()

    def test_key_store_decoder_failure_is_treated_as_missing(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "secrets.json").write_text("{}", encoding="utf-8")
            with (mock.patch.object(common, "config_dir", return_value=root),
                  mock.patch.dict(os.environ, SAMPLE_API_KEY=""),
                  mock.patch.object(json, "loads", side_effect=RecursionError())):
                self.assertIsNone(common.api_key("sample", "SAMPLE_API_KEY"))

    def test_estimates_valid_expired_windows_despite_malformed_entries(self):
        expired = {"id": "expired", "resets_at": "2030-01-01T02:00:00+02:00", "used_percent": 60}
        boundary = {"id": "boundary", "resets_at": "2030-01-01T01:00:00", "used_percent": 30}
        record = {"windows": [None, expired, boundary]}
        result = common.estimate_expired_windows(record, datetime(2030, 1, 1, 1, tzinfo=timezone.utc))
        self.assertEqual(result["windows"], [dict(expired, used_percent=0, estimated=True), boundary])
        self.assertEqual(record["windows"][1]["used_percent"], 60)

    def test_recent_history_with_a_private_model_label_is_recomputed(self):
        stamp = datetime.now(timezone.utc).isoformat()
        history = {"computed_at": stamp, "models": [{"model": "provider/model@20261101"}]}
        self.assertTrue(common.history_is_fresh(history))
        history["models"].append({"model": "fixture@example.invalid"})
        self.assertFalse(common.history_is_fresh(history))


if __name__ == "__main__":
    unittest.main()
