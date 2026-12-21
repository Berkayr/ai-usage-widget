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

    def test_export_cannot_replace_its_sample_log(self):
        source = self.root / SAMPLE_FILE
        self.save_legacy_samples([(self.now, "claude", "five", 42)])
        original = source.read_bytes()
        for fmt in ("csv", "json"):
            with self.subTest(fmt=fmt):
                source.write_bytes(original)
                result = self.run_cli("--export", fmt, "--out", str(source), check=False)
                self.assertEqual(source.read_bytes(), original)
                self.assertEqual((result.returncode, result.stdout), (2, b""))
                self.assertIn(b"output path is the quota history source", result.stderr)
                self.assertEqual(json.loads(self.run_cli("--export", "json").stdout),
                                 [row(self.today, 42)])

    @unittest.skipIf(os.name == "nt", "symlink creation may require elevated privileges")
    def test_export_rejects_sample_log_through_aliased_directory(self):
        source = self.root / SAMPLE_FILE
        self.save_legacy_samples([(self.now, "claude", "five", 42)])
        original = source.read_bytes()
        alias = self.root / "alias"
        alias.symlink_to(self.root, target_is_directory=True)
        result = self.run_cli("--export", "json", "--out", str(alias / SAMPLE_FILE), check=False)
        self.assertEqual(source.read_bytes(), original)
        self.assertEqual((result.returncode, result.stdout), (2, b""))
        self.assertIn(b"output path is the quota history source", result.stderr)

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

    def test_export_rejects_malformed_objects_but_ignores_out_of_range_records(self):
        source = self.root / SAMPLE_FILE
        self.save_legacy_samples([(self.now, "claude", "five", 42),
                                  (self.now - timedelta(days=181), "claude", "five", 99)])
        expired = row(self.today - timedelta(days=181), 77)
        valid = source.read_bytes() + json.dumps(expired).encode() + b"\n"
        source.write_bytes(valid)
        self.assertEqual(json.loads(self.run_cli("--export", "json").stdout), [row(self.today, 42)])
        for bad in ({}, {"t": self.now.timestamp(), "p": "claude", "w": "five", "u": "9",
                         "r": self.now.isoformat()}, {**row(self.today, 42), "samples_count": True},
                    {**row(self.today, 42), "date": "2026-02-31"}):
            for fmt in ("csv", "json"):
                with self.subTest(bad=bad, fmt=fmt):
                    original = valid + json.dumps(bad).encode() + b"\n"
                    source.write_bytes(original)
                    target = self.root / f"existing.{fmt}"
                    target.write_bytes(b"previous export")
                    result = self.run_cli("--export", fmt, "--out", str(target), check=False)
                    self.assertEqual((result.returncode, result.stdout), (2, b""))
                    self.assertIn(b"Malformed quota history at line 4", result.stderr)
                    self.assertEqual(target.read_bytes(), b"previous export")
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

    def write_captured_quota(self, capture, used, *, hidden=False):
        window = {"id": "five", "used_percent": used,
                  "resets_at": (self.now + timedelta(hours=2)).isoformat()}
        if hidden:
            window["hidden_by_default"] = True
        provider = {"id": "claude", "state": "OK", "captured_at": capture.isoformat(),
                    "windows": [window]}
        with patch.object(cli, "datetime", wraps=datetime) as clock:
            clock.now.return_value = self.now
            return cli.store_snapshot({"generated_at": self.now.isoformat(),
                                       "providers": [provider]})["providers"][0]

    def test_late_capture_updates_daily_peak_without_replacing_current_quota(self):
        # Noon on the previous local day keeps both observations in one day in CI.
        self.now = self.now.replace(hour=12, minute=0, second=0, microsecond=0) - timedelta(days=1)
        earlier = self.now - timedelta(minutes=10)
        newer = self.now - timedelta(minutes=5)
        observations = {"A": (earlier, 82), "B": (newer, 35)}
        for order, expected in [("AB", (82, 2)), ("BA", (82, 2)), ("ABA", (82, 2)),
                                ("BAA", (82, 2)), ("B", (35, 1))]:
            with self.subTest(order=order), TemporaryDirectory() as home:
                with patch.dict(os.environ, QUOTACORE_HOME=home):
                    provider = self.write_captured_quota(earlier - timedelta(days=1), 30)
                    for key in order:
                        provider = self.write_captured_quota(*observations[key])
                    self.assertEqual(provider["windows"][0]["used_percent"], 35)
                    self.assertEqual(provider["quota_history"]["today"], expected[0])
                    disk = json.loads((Path(home) / "snapshot.json").read_text())
                    self.assertEqual(disk["providers"][0], provider)
                    json_rows = json.loads(self.run_cli("--export", "json").stdout)
                    csv_rows = list(csv.DictReader(io.StringIO(self.run_cli("--export", "csv").stdout.decode())))
                    self.assertEqual(json_rows[0], row(self.now.date(), expected[0], count=expected[1]))
                    self.assertEqual(csv_rows[0], {key: str(value) for key, value in json_rows[0].items()})

    def test_rollup_keeps_replay_guard_when_raw_captures_are_pruned(self):
        self.now = self.now.replace(hour=12, minute=0, second=0, microsecond=0)
        earlier, newer = self.now - timedelta(seconds=30), self.now
        self.write_captured_quota(newer, 35, hidden=True)
        self.now += timedelta(minutes=2)
        append_samples([], self.now)
        source = self.root / SAMPLE_FILE
        self.assertTrue(all("date" in json.loads(line) for line in source.read_text().splitlines()))
        self.write_captured_quota(earlier, 82, hidden=True)
        self.write_captured_quota(earlier, 82, hidden=True)
        self.write_captured_quota(newer, 99, hidden=True)
        result = read_daily_quota(self.now)[0]
        self.assertEqual((result["peak_used_percent"], result["samples_count"]), (82, 2))

    @unittest.skipUnless(hasattr(time, "tzset"), "needs time.tzset")
    def test_time_zone_change_does_not_store_a_pruned_capture_on_a_second_date(self):
        self.addCleanup(time.tzset)
        with patch.dict(os.environ, {"TZ": "UTC"}):
            time.tzset()
            captured = datetime(2026, 12, 11, 23, 20, tzinfo=timezone.utc)
            self.now = captured + timedelta(minutes=50)
            self.write_captured_quota(captured, 80, hidden=True)
            self.now = captured + timedelta(days=9)
            append_samples([], self.now)
            os.environ["TZ"] = "Europe/Warsaw"
            time.tzset()
            self.write_captured_quota(captured, 80, hidden=True)
            rows = read_daily_quota(self.now)
            self.assertEqual([(item["date"], item["samples_count"]) for item in rows], [("2026-12-11", 1)])
            self.write_captured_quota(captured + timedelta(minutes=1), 40, hidden=True)
            rows = read_daily_quota(self.now)
            self.assertEqual([(item["date"], item["samples_count"]) for item in rows],
                             [("2026-12-12", 1), ("2026-12-11", 1)])

    def test_old_rollup_without_capture_tail_does_not_count_uncertain_replays(self):
        self.now = self.now.replace(hour=12, minute=0, second=0, microsecond=0)
        source = self.root / SAMPLE_FILE
        old = {**row(self.now.date(), 42, count=3),
               "last_capture": (self.now - timedelta(minutes=5)).timestamp()}
        source.write_text(json.dumps(old) + "\n")
        self.write_captured_quota(self.now, 35)
        self.write_captured_quota(self.now - timedelta(minutes=7), 99)
        self.write_captured_quota(self.now - timedelta(minutes=3), 82)
        result = read_daily_quota(self.now)[0]
        self.assertEqual((result["peak_used_percent"], result["samples_count"]), (82, 5))

    def test_capture_tail_floor_rejects_replay_after_window_fills(self):
        from quotacore.quota_history import CAPTURE_TAIL_SIZE

        self.now = self.now.replace(hour=12, minute=0, second=0, microsecond=0)
        first = self.now - timedelta(minutes=5)
        for offset in range(CAPTURE_TAIL_SIZE + 1):
            self.write_captured_quota(first + timedelta(seconds=offset * 2), 35, hidden=True)
        self.write_captured_quota(first, 99, hidden=True)
        self.write_captured_quota(first + timedelta(seconds=1), 82, hidden=True)
        result = read_daily_quota(self.now)[0]
        self.assertEqual((result["peak_used_percent"], result["samples_count"]), (82, CAPTURE_TAIL_SIZE + 2))

    def test_late_capture_at_the_age_limit_counts_but_older_capture_does_not(self):
        from quotacore.forecast import RECENT_AGE

        self.now = self.now.replace(hour=12, minute=0, second=0, microsecond=0)
        limit = self.now - timedelta(seconds=RECENT_AGE)
        self.write_captured_quota(self.now, 35)
        self.write_captured_quota(limit - timedelta(seconds=1), 99)
        self.write_captured_quota(limit, 82)
        result = read_daily_quota(self.now)[0]
        self.assertEqual((result["peak_used_percent"], result["samples_count"]), (82, 2))

    def test_raw_history_backfill_counts_more_samples_than_the_replay_tail_holds(self):
        from quotacore.quota_history import CAPTURE_TAIL_SIZE

        self.now = self.now.replace(hour=12, minute=0, second=0, microsecond=0)
        count = CAPTURE_TAIL_SIZE + 2
        raw = [{"t": (self.now - timedelta(seconds=offset)).timestamp(), "p": "claude",
                "w": "five", "u": offset, "r": self.now.isoformat(), "captured": True}
               for offset in range(count)]
        (self.root / SAMPLE_FILE).write_text("\n".join(map(json.dumps, raw)) + "\n")
        for persist in (False, True):
            if persist:
                append_samples([], self.now)
            result = read_daily_quota(self.now)[0]
            self.assertEqual((result["peak_used_percent"], result["samples_count"]), (count - 1, count))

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
