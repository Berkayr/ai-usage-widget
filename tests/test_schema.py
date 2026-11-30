import json
import unittest
from datetime import datetime, timezone

from quotacore.providers import METADATA
from quotacore.schema import meter_record, provider_record, snapshot, window_record


class SchemaTests(unittest.TestCase):
    def test_unrepresentable_window_percent_stays_unknown(self):
        for value in (float("nan"), float("inf"), float("-inf"), 10 ** 400):
            with self.subTest(value=value):
                window = window_record("weekly", "Weekly", value)
                self.assertIsNone(window["used_percent"])
                self.assertTrue(window["hidden_by_default"])

    def test_meter_with_overflowed_measurements_is_valid_json(self):
        large = 1e308
        meter = meter_record("balance", "Balance", "USD", used=float("nan"), limit=0,
                             remaining=large - (-large))
        payload = snapshot([provider_record("fixture", "Fixture", meters=[meter])])
        published = json.loads(json.dumps(payload, allow_nan=False))["providers"][0]["meters"][0]
        self.assertIsNone(published["used"])
        self.assertEqual(published["limit"], 0)
        self.assertIsNone(published["remaining"])

    def test_snapshot_keeps_provider_order_and_registry_defaults(self):
        providers = [provider_record(provider_id, metadata["label"]) for provider_id, metadata in METADATA.items()]
        providers.append(provider_record("fixture", "Fixture", category="credits", auth="api-key"))
        result = snapshot(providers)
        self.assertEqual(result["schema"], 1)
        self.assertEqual(datetime.fromisoformat(result["generated_at"]).tzinfo, timezone.utc)
        self.assertEqual([record["id"] for record in result["providers"]], [*METADATA, "fixture"])
        for record in result["providers"][:-1]:
            with self.subTest(provider=record["id"]):
                metadata = METADATA[record["id"]]
                self.assertEqual((record["category"], record["auth"]), (metadata["category"], metadata["auth"]))
        self.assertEqual((providers[-1]["category"], providers[-1]["auth"]), ("credits", "api-key"))

    def test_window_preserves_reset_and_raw_label_for_unknown_usage(self):
        reset = "2030-01-01T00:00:00+00:00"
        pool = {"id": "extra", "label": "Secondary"}
        for hidden in (False, True):
            with self.subTest(hidden=hidden):
                result = window_record("extra", "Extra window", None, resets_at=reset,
                                       raw_label="Extra credits", hidden_by_default=hidden, pool=pool)
                self.assertIsNone(result["used_percent"])
                self.assertEqual(result["resets_at"], reset)
                self.assertEqual(result["raw_label"], "Extra credits")
                self.assertEqual(result["pool"], pool)
                self.assertEqual("hidden_by_default" in result, hidden)
