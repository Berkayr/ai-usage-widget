import csv
import io
import json
import os
import subprocess
import sys
import time
import unittest
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from quotacore import __main__ as cli
from quotacore.forecast import SAMPLE_FILE, append_samples, read_daily_quota
from quotacore.quota_history import FIELDS, SOURCE, export_history, local_day, summarize


def row(day, peak, provider="claude", window="five", count=1):
    return dict(zip(FIELDS, (day.isoformat(), provider, window, peak, count, SOURCE)))


class SummaryTests(unittest.TestCase):
    def test_measured_days_only_and_highest_window_per_day(self):
        today = date(2026, 12, 2)
        sunday = today - timedelta(days=3)
        rows = [row(today, 0), row(sunday, 80), row(sunday, 42, window="seven_day"),
                row(today - timedelta(days=13), 40), row(today - timedelta(days=14), 99)]
        result = summarize(rows, today)
        self.assertEqual(result["average"], 40)
        self.assertEqual(result["peak"], {"date": sunday.isoformat(), "used_percent": 80})
        self.assertEqual(result["today"], 0)
        self.assertEqual((result["this_week"], result["last_week"]), (0, 80))
        self.assertEqual((result["this_week_days"], result["last_week_days"]), (1, 1))
        self.assertEqual(len(result["daily_peaks"]), 14)
        self.assertIsNone(result["daily_peaks"][1]["used_percent"])

    def test_streak_ends_today_or_yesterday_and_best_spans_older_days(self):
        today = date(2026, 12, 10)
        rows = [row(today - timedelta(days=i), 10) for i in [1, 2, 6, 7, 8]]
        for added, current, best, latest in [
            ([], 2, 3, None), ([row(today, 0)], 2, 3, 0), ([row(today, 30)], 3, 3, 30),
        ]:
            with self.subTest(latest=latest):
                summary = summarize(rows + added, today)
                self.assertEqual(summary["current_streak"], current)
                self.assertEqual(summary["best_streak"], best)
                self.assertEqual(summary["today"], latest)
        self.assertEqual(summarize(rows, today + timedelta(days=1))["current_streak"], 0)

    def test_two_measured_days_minimum_and_missing_previous_week(self):
        monday = date(2026, 11, 30)
        tuesday = monday + timedelta(days=1)
        self.assertIsNone(summarize([], tuesday))
        self.assertIsNone(summarize([row(tuesday, 20)], tuesday))
        result = summarize([row(monday, 62), row(tuesday, 64)], tuesday)
        self.assertEqual(result["this_week"], 63)
        self.assertIsNone(result["last_week"])
        self.assertEqual((result["this_week_days"], result["last_week_days"]), (2, 0))

    @unittest.skipUnless(hasattr(time, "tzset"), "tzset unavailable")
    def test_local_midnight_and_repeated_hour_on_dst_day(self):
        original = os.environ.get("TZ")
        try:
            os.environ["TZ"] = "Europe/Warsaw"
            time.tzset()
            stamps = ["2026-10-24T21:59:00+00:00", "2026-10-24T22:00:00+00:00",
                      "2026-10-25T00:30:00+00:00", "2026-10-25T01:30:00+00:00",
                      "2026-10-25T22:59:00+00:00", "2026-10-25T23:00:00+00:00"]
            dates = [local_day(datetime.fromisoformat(stamp).timestamp()) for stamp in stamps]
            self.assertEqual([day.day for day in dates], [24, 25, 25, 25, 25, 26])
            result = summarize([row(day, 30) for day in dates], dates[-1])
            self.assertEqual(result["current_streak"], 3)
        finally:
            if original is None:
                os.environ.pop("TZ", None)
            else:
                os.environ["TZ"] = original
            time.tzset()


class ExportTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        home = patch.dict(os.environ, QUOTACORE_HOME=folder.name)
        home.start()
        self.addCleanup(home.stop)
        self.root = Path(folder.name)
        self.now = datetime.now().astimezone()
        self.today = self.now.date()

    def run_cli(self, *args, check=True):
        return subprocess.run([sys.executable, "-m", "quotacore", "history", *args],
                              capture_output=True, check=check)

    def save_legacy_samples(self, observations):
        lines = []
        for stamp, provider, window, used in observations:
            lines.append(json.dumps({"t": stamp.timestamp(), "p": provider, "w": window, "u": used,
                                     "r": self.now.isoformat(), "account": "owner@example.test",
                                     "text": "private conversation"}))
        (self.root / SAMPLE_FILE).write_text("\n".join(lines) + "\n")

    def test_private_export_hides_normalized_organization_keys(self):
        self.save_legacy_samples([(self.now, "gemini", "fictionalteam/model", 65),
                                  (self.now, "gemini", "otherteam/model", 75)])
        settings = self.root / "private.json"
        settings.write_text('{"privacy":{"hide_account":true}}')
        public = json.loads(self.run_cli("--export", "json").stdout)
        self.assertIn("fictionalteam/model", {row["window"] for row in public})
        with patch.dict(os.environ, AI_USAGE_DESKTOP_SETTINGS=str(settings)):
            hidden = self.run_cli("--export", "json").stdout
            csv_data = self.run_cli("--export", "csv").stdout
        for data in (hidden, csv_data):
            self.assertNotIn(b"fictionalteam", data)
            self.assertNotIn(b"otherteam", data)
        keys = {row["window"] for row in json.loads(hidden)}
        self.assertEqual(len(keys), 2)
        self.assertEqual(keys, {row["window"] for row in csv.DictReader(io.StringIO(csv_data.decode()))})

    def test_legacy_samples_export_filters_ranges_and_private_fields(self):
        earlier = self.now - timedelta(days=2)
        self.save_legacy_samples([(self.now, "claude", "five_hour", 60),
                                  (self.now, "claude", "five", 45),
                                  (self.now, "codex", "primary", 0),
                                  (self.now, "claude", "owner@example.test", 99),
                                  (earlier, "claude", "five_hour", 30)])
        result = self.run_cli("--export", "json", "--days", "1")
        self.assertEqual(json.loads(result.stdout), [row(self.today, 0, "codex", "primary"),
                                                     row(self.today, 60, count=2)])
        self.assertNotIn(b"owner@example.test", result.stdout)
        self.assertNotIn(b"private conversation", result.stdout)
        csv_data = self.run_cli("--export", "csv", "--provider", "claude").stdout
        self.assertTrue(csv_data.endswith(b"\r\n"))
        self.assertNotIn(b"\n", csv_data.replace(b"\r\n", b""))
        csv_rows = list(csv.reader(io.StringIO(csv_data.decode(), newline="")))
        self.assertEqual(csv_rows, [list(FIELDS),
                                     [str(item) for item in row(self.today, 60, count=2).values()],
                                     [str(item) for item in row(earlier.date(), 30).values()]])

    def test_export_uses_atomic_private_file_and_empty_history(self):
        self.assertEqual(self.run_cli("--export", "json").stdout, b"[]\n")
        self.assertEqual(self.run_cli("--export", "csv").stdout, (",".join(FIELDS) + "\r\n").encode())
        path = self.root / "some folder" / "usage.json"
        path.parent.mkdir()
        path.write_text("before")
        path.chmod(0o644)
        self.assertEqual(self.run_cli("--export", "json", "--out", str(path)).stdout, b"")
        self.assertEqual(path.read_bytes(), b"[]\n")
        if os.name != "nt":
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        self.assertEqual(list(path.parent.iterdir()), [path])
        self.assertEqual(self.run_cli("--export", "csv", "--days", "0", check=False).returncode, 2)

    def test_export_rejects_malformed_source_without_publishing(self):
        source = self.root / SAMPLE_FILE
        self.save_legacy_samples([(self.now, "claude", "five", 42)])
        valid = source.read_bytes()
        for bad in (b'{"fictional-broken"\n', b"\xff\n", b"[]\n"):
            for prefix in (b"", valid):
                original = prefix + bad
                source.write_bytes(original)
                for fmt in ("csv", "json"):
                    with self.subTest(bad=bad, partial=bool(prefix), fmt=fmt):
                        existing = self.root / f"existing.{fmt}"
                        existing.write_bytes(b"previous export")
                        new = self.root / f"new.{fmt}"
                        new.unlink(missing_ok=True)
                        for target in ((), ("--out", str(existing)), ("--out", str(new))):
                            result = self.run_cli("--export", fmt, *target, check=False)
                            self.assertEqual((result.returncode, result.stdout), (2, b""))
                            self.assertIn(b"Malformed quota history at line ", result.stderr)
                            self.assertNotIn(b"fictional-broken", result.stderr)
                        self.assertEqual(existing.read_bytes(), b"previous export")
                        self.assertFalse(new.exists())
                        self.assertEqual(source.read_bytes(), original)

    def test_summary_still_uses_valid_neighbor_after_malformed_line(self):
        day = self.now - timedelta(days=1)
        self.save_legacy_samples([(self.now, "claude", "five", 42), (day, "claude", "five", 20)])
        source = self.root / SAMPLE_FILE
        expected = self.run_cli("--summary").stdout
        self.assertEqual(json.loads(expected)["claude"]["today"], 42)
        source.write_bytes(b"{bad\n" + source.read_bytes())
        self.assertEqual(self.run_cli("--summary").stdout, expected)

    def test_export_accepts_empty_source_and_blank_lines_between_rows(self):
        source = self.root / SAMPLE_FILE
        source.write_bytes(b"")
        self.assertEqual(self.run_cli("--export", "json").stdout, b"[]\n")
        self.save_legacy_samples([(self.now, "claude", "five", 42)])
        source.write_bytes(b" \r\n" + source.read_bytes() + b"\n")
        self.assertEqual(json.loads(self.run_cli("--export", "json").stdout), [row(self.today, 42)])

    def test_csv_quotes_and_neutralizes_each_formula_prefix(self):
        windows = ['=SUM(A1,A2)', '+1', '-1', '@"formula"']
        payload = export_history([row(self.today, 20, window=window) for window in windows], "csv")
        cells = list(csv.DictReader(io.StringIO(payload.decode(), newline="")))
        self.assertEqual([cell["window"] for cell in cells], ["'" + window for window in windows])

    def test_export_keeps_distinct_gemini_limits_with_the_same_window_id(self):
        from quotacore.providers.gemini import windows_from_usage

        windows, _ = windows_from_usage({"command": {"data": {"groups": [{"buckets": [
            {"id": "shared", "window": "5h", "remaining_fraction": 0.5},
            {"id": "shared", "window": "1d", "remaining_fraction": 0.2},
        ]}]}}})
        provider = {"id": "gemini", "state": "OK", "captured_at": self.now.isoformat(), "windows": windows}
        append_samples([provider], self.now)
        results = json.loads(self.run_cli("--export", "json").stdout)
        self.assertEqual(len({entry["window"] for entry in results}), 2)
        self.assertEqual({(entry["peak_used_percent"], entry["samples_count"]) for entry in results},
                         {(50, 1), (80, 1)})

    def test_purge_removes_snapshot_summary_and_cached_refresh_cannot_restore_it(self):
        cached = {"generated_at": self.now.isoformat(), "providers": [{
            "id": "gemini", "state": "STALE", "captured_at": self.now.isoformat(),
            "quota_history": {"today": 80}, "windows": [],
        }]}
        path = self.root / "snapshot.json"
        path.write_text(json.dumps(cached))
        self.assertEqual(cli.main(["pace", "--purge"]), 0)
        self.assertNotIn("quota_history", json.loads(path.read_text())["providers"][0])
        updated = cli.store_snapshot(cached)
        self.assertNotIn("quota_history", updated["providers"][0])

    def test_rollups_survive_raw_pruning_and_match_snapshot_summary(self):
        old = self.now - timedelta(days=13)
        hidden = {"id": "weekly", "pool": {"id": "extras"}, "used_percent": 63, "hidden_by_default": True}
        provider = {"id": "claude", "state": "OK", "windows": [hidden]}
        append_samples([provider], old)
        append_samples([provider], old + timedelta(seconds=1))
        with patch.object(cli, "datetime", wraps=datetime) as clock:
            clock.now.return_value = self.now
            snapshot = cli.store_snapshot({"providers": [provider]})
        expected = [row(self.today, 63, window="extras/weekly"),
                    row(old.date(), 63, window="extras/weekly")]
        self.assertEqual(read_daily_quota(self.now), expected)
        self.assertEqual(json.loads(self.run_cli("--summary").stdout)["claude"],
                         snapshot["providers"][0]["quota_history"])
        self.assertEqual(cli.main(["pace", "--purge"]), 0)
        self.assertEqual(read_daily_quota(self.now), [])
