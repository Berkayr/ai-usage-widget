import json
import os
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest.mock import patch

from quotacore import __main__ as cli
from quotacore import forecast

NOW = datetime(2030, 1, 8, tzinfo=timezone.utc)
PROVIDER = {"id": "claude", "state": "OK", "stale": False}


def window(used=40, *, length=300, remaining=200, wid="five_hour"):
    return {"id": wid, "used_percent": used, "window_minutes": length,
            "resets_at": (NOW + timedelta(minutes=remaining)).isoformat()}


def sample(window_value, used, minutes, **overrides):
    return {"t": (NOW - timedelta(minutes=minutes)).timestamp(),
            "p": "claude", "w": window_value["id"], "u": used, "r": window_value["resets_at"], **overrides}


class CalculationTests(unittest.TestCase):
    def calculate(self, w, *samples, provider=PROVIDER):
        return forecast.calculate_forecast(provider, w, now=NOW, samples=samples)

    def test_recent_rate_uses_earliest_eligible_sample_and_matching_reset(self):
        w = window()
        shifted = (datetime.fromisoformat(w["resets_at"]) + timedelta(seconds=59)).isoformat()
        result = self.calculate(w, sample(w, 39, 10),
                                sample(w, 30, 20, w="five", r=shifted),
                                sample(w, 3, 91), sample(w, 4, 30, p="codex"))
        self.assertEqual(result["method"], "recent")
        self.assertEqual(result["rate_per_hour"], 30)
        self.assertEqual(result["minutes_to_limit"], 120)
        self.assertEqual(result["exhausts_at"], (NOW + timedelta(hours=2)).isoformat())
        self.assertEqual(result["computed_at"], NOW.isoformat())
        self.assertEqual(result["projected_at_reset"], 140)
        self.assertAlmostEqual(result["pace_expected"], 100 / 3)
        self.assertEqual(result["pace_delta"], 6.7)

    def test_window_average_fallback(self):
        w = window()
        for samples in ((), (sample(w, 30, 9.99),), (sample(w, 39.1, 45),),
                        (sample(w, 10, 30, r=(NOW - timedelta(days=1)).isoformat()),)):
            with self.subTest(samples=samples):
                result = self.calculate(w, *samples)
                self.assertEqual(result["method"], "window_avg")
                self.assertEqual(result["minutes_to_limit"], 150)

    def test_will_last_at_or_beyond_reset(self):
        for used in (45, 50):
            w = window(used, remaining=150)
            result = self.calculate(w)
            self.assertTrue(result["will_last"])
            self.assertIsNone(result["minutes_to_limit"])
            self.assertIsNone(result["exhausts_at"])
            self.assertEqual(result["projected_at_reset"], used * 2)

    def test_unavailable_windows(self):
        cases = [(window(), {**PROVIDER, "stale": True}), (window(), {"state": "AUTH_REQUIRED"}),
                 (window(remaining=0), PROVIDER), (window(0), PROVIDER), (window(100), PROVIDER),
                 (window(True), PROVIDER), (window(float("nan")), PROVIDER), (window("40"), PROVIDER),
                 ({**window(), "resets_at": "bad"}, PROVIDER),
                 ({**window(), "hidden_by_default": True}, PROVIDER)]
        for w, provider in cases:
            with self.subTest(window=w, provider=provider):
                self.assertIsNone(self.calculate(w, provider=provider))

    def test_elapsed_thresholds(self):
        self.assertIsNone(self.calculate(window(remaining=286)))
        self.assertIsNotNone(self.calculate(window(remaining=285)))
        short = window(length=120, remaining=111)
        self.assertIsNone(self.calculate(short))
        weekly = window(length=10080, remaining=8641, wid="weekly")
        self.assertIsNone(self.calculate(weekly))
        self.assertEqual(self.calculate(weekly, sample(weekly, 30, 20))["method"], "recent")
        self.assertIsNotNone(self.calculate(window(length=10080, remaining=8640, wid="weekly")))

    def test_thirty_day_cap_and_large_projection(self):
        w = window(40, length=200 * 1440, remaining=160 * 1440)
        result = self.calculate(w)
        self.assertEqual(result["minutes_to_limit"], 30 * 1440)
        self.assertEqual(result["exhausts_at"], (NOW + timedelta(days=30)).isoformat())
        steep = window(80, remaining=280)
        self.assertEqual(self.calculate(steep, sample(steep, 10, 10))["projected_at_reset"], 999)
        self.assertTrue(self.calculate(window(2, length=200 * 1440, remaining=40 * 1440))["will_last"])


class SampleStoreTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.addCleanup(patch.stopall)
        patch.dict(os.environ, QUOTACORE_HOME=self.tmp.name).start()
        self.path = Path(self.tmp.name, forecast.SAMPLE_FILE)

    def samples(self):
        rows = (json.loads(line) for line in self.path.read_text().splitlines())
        return [row for row in rows if "t" in row and not row.get("history_only")]

    def append(self, *windows, now=NOW):
        return forecast.append_samples([{**PROVIDER, "windows": list(windows)}], now)

    def test_capture_is_counted_once_across_days(self):
        captured = NOW - timedelta(days=1, minutes=1)
        w = {**window(80, length=10080, remaining=4 * 1440), "captured_at": captured.isoformat()}
        for now in (captured, NOW, NOW + timedelta(minutes=5)):
            self.append(w, now=now)
        daily = forecast.read_daily_quota(NOW)
        self.assertEqual(len(daily), 1)
        self.assertEqual(daily[0]["date"], forecast.local_day(captured.timestamp()).isoformat())
        self.assertEqual(daily[0]["samples_count"], 1)
        self.assertEqual(self.samples()[0]["t"], captured.timestamp())
        self.assertIsNone(forecast.calculate_forecast(PROVIDER, w, now=NOW))

    def test_forecast_does_not_use_samples_from_another_account(self):
        captured = NOW - timedelta(minutes=20)
        a = {**PROVIDER, "account": {"email": "alice@example.test"}, "captured_at": captured.isoformat()}
        b = {**PROVIDER, "account": {"email": "bob@example.test"}, "captured_at": NOW.isoformat()}
        w = window(80, remaining=180)
        forecast.append_samples([{**a, "windows": [{**w, "used_percent": 20}]}], captured)
        samples = forecast.read_samples(NOW)
        self.assertEqual(forecast.calculate_forecast(b, w, now=NOW, samples=samples)["method"], "window_avg")
        self.assertEqual(forecast.calculate_forecast({**a, "captured_at": NOW.isoformat()},
                                                   w, now=NOW, samples=samples)["method"], "recent")
        self.assertNotIn("alice", self.path.read_text())

    def test_late_writer_keeps_newest_capture_per_provider(self):
        def result(captured, used):
            return {"generated_at": captured.isoformat(), "providers": [
                {**PROVIDER, "captured_at": captured.isoformat(), "windows": [window(used)]}]}

        captured = datetime.now(timezone.utc)
        newer = result(captured, 82)
        older = result(captured - timedelta(seconds=3), 60)
        writer = "from quotacore.__main__ import store_snapshot; import json, sys; store_snapshot(json.load(sys.stdin))"
        for value in (newer, older):
            subprocess.run([sys.executable, "-c", writer], input=json.dumps(value), text=True, check=True)
        published = json.loads(self.path.with_name("snapshot.json").read_text())
        provider, = published["providers"]
        self.assertEqual(provider["captured_at"], captured.isoformat())
        self.assertEqual(provider["windows"][0]["used_percent"], 82)

    def test_new_provider_capture_keeps_a_newer_scoped_row(self):
        def result(captured, row_captured, used):
            return {"generated_at": captured.isoformat(), "providers": [{**PROVIDER,
                "captured_at": captured.isoformat(), "windows": [{
                    **window(used), "captured_at": row_captured.isoformat(),
                    "pool": {"id": "extra", "label": "Extra"}, "stale": True,
                }]}]}

        recent = NOW - timedelta(seconds=2)
        older = NOW - timedelta(minutes=5)
        cli.store_snapshot(result(recent, recent, 82))
        published = cli.store_snapshot(result(NOW, older, 60))["providers"][0]
        self.assertEqual(published["captured_at"], NOW.isoformat())
        self.assertEqual(published["windows"][0]["captured_at"], recent.isoformat())
        self.assertEqual(published["windows"][0]["used_percent"], 82)

    def test_append_filters_and_deduplicates_for_less_than_sixty_seconds(self):
        w = window()
        self.append(w, {**window(wid="hidden"), "hidden_by_default": True},
                    {**window(wid="invalid"), "resets_at": "yesterday"}, window("40", wid="string"))
        if os.name != "nt":
            self.assertEqual(self.path.stat().st_mode & 0o777, 0o600)
        before = self.path.stat().st_mtime_ns
        self.append(w, now=NOW + timedelta(seconds=59))
        self.assertEqual(self.path.stat().st_mtime_ns, before)
        self.append(w, now=NOW + timedelta(seconds=60))
        self.append({**w, "used_percent": 41}, now=NOW + timedelta(seconds=61))
        self.assertEqual([row["u"] for row in self.samples()], [40, 40, 41])

    def test_prunes_age_and_size_and_skips_corrupt_lines(self):
        w = window()
        recent = [sample(w, used, minutes) for used, minutes in ((10, 90), (20, 80), (30, 70))]
        rows = [sample(w, 1, 8 * 1440 + 1), *recent]
        self.path.write_bytes(b"\xff\n{\"truncated\"\n[]\n" + b"\n".join(
            json.dumps(row).encode() for row in rows) + b"\n")
        self.assertEqual(forecast.read_samples(NOW), recent)
        with patch.object(forecast, "MAX_BYTES", 250):
            self.append(w)
            raw = [line for line in self.path.read_bytes().splitlines(keepends=True)
                   if "t" in json.loads(line)]
            self.assertLessEqual(sum(map(len, raw)), 250)
        self.assertEqual([row["u"] for row in self.samples()], [30, 40])

    def test_skips_non_ok_and_stale_providers(self):
        providers = [{**PROVIDER, "windows": [window()], "state": "STALE"},
                     {**PROVIDER, "windows": [window()], "stale": True}]
        forecast.append_samples(providers, NOW)
        self.assertFalse(self.path.exists())

    def test_storage_errors_are_best_effort(self):
        with patch.object(forecast, "atomic_file", side_effect=OSError):
            self.assertIsNone(self.append(window()))
        self.assertFalse(self.path.exists())

    def test_purge_removes_samples_without_collecting(self):
        self.append(window())
        with patch.object(cli, "collect", side_effect=AssertionError("network")):
            self.assertEqual(cli.main(["pace", "--purge"]), 0)
        self.assertFalse(self.path.exists())

    def test_store_snapshot_publishes_forecast_and_samples(self):
        w = window()
        self.append({**w, "used_percent": 30}, now=NOW - timedelta(minutes=20))
        with patch.object(cli, "datetime", wraps=datetime) as clock:
            clock.now.return_value = NOW
            snapshot = cli.store_snapshot({"providers": [{**PROVIDER, "windows": [w]}]})
        expected = forecast.calculate_forecast(PROVIDER, w, now=NOW, samples=[sample(w, 30, 20)])
        self.assertEqual(snapshot["providers"][0]["windows"][0]["forecast"], expected)
        self.assertEqual(json.loads((self.path.parent / "snapshot.json").read_text()), snapshot)
        self.assertEqual([row["u"] for row in self.samples()], [30, 40])

    def test_snapshot_unchanged_when_only_clocks_change(self):
        w = window()
        snap = {"generated_at": NOW.isoformat(), "providers": [{**PROVIDER, "windows": [w]}]}
        clocks = [NOW, NOW + timedelta(seconds=1), NOW + timedelta(seconds=2)]
        base = self.append(w)[0]
        projection = forecast.calculate_forecast(PROVIDER, w, now=NOW)
        with patch.object(cli, "datetime", wraps=datetime) as clock, \
             patch.object(forecast, "calculate_forecast", side_effect=[
                 {**projection, "computed_at": stamp.isoformat()} for stamp in clocks[:2]
             ] + [{**projection, "rate_per_hour": 99, "computed_at": clocks[2].isoformat()}]):
            clock.now.side_effect = clocks
            first = cli.store_snapshot(snap)
            path = Path(self.tmp.name, "snapshot.json")
            before = path.stat()
            self.assertEqual(cli.store_snapshot({**snap, "generated_at": "second"}), first)
            self.assertEqual(path.stat().st_ino, before.st_ino)
            self.assertEqual(path.stat().st_mtime_ns, before.st_mtime_ns)
            cli.store_snapshot({**snap, "generated_at": "third"})
            self.assertNotEqual(path.stat().st_ino, before.st_ino)
        self.assertEqual(self.samples(), [base])
        self.assertNotIn("forecast", w)
