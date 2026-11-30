import json
import unittest
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Barrier
from unittest.mock import Mock, patch

from quotacore.history import MAX_BYTES, append_history


NOW = datetime(2030, 1, 31, tzinfo=timezone.utc)
STAMP = "2030-01-31T00:00:00Z"


class HistoryTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / "pace-log.jsonl"
        clock = patch("quotacore.history.time.time", return_value=NOW.timestamp())
        clock.start()
        self.addCleanup(clock.stop)

    def records(self):
        return [json.loads(line) for line in self.path.read_bytes().splitlines()]

    def append(self, event):
        append_history(self.path, [{"generated_at": STAMP, "event": event}])

    def test_empty_history_accepts_the_first_record(self):
        with self.subTest(history="missing"):
            self.append("first")
            self.assertEqual(self.records(), [{"generated_at": STAMP, "event": "first"}])
        with self.subTest(history="empty file"):
            self.path.write_bytes(b"")
            self.append("first")
            self.assertEqual(self.records(), [{"generated_at": STAMP, "event": "first"}])

    def test_bad_rows_are_removed_and_legacy_timestamps_are_retained(self):
        rows = [
            {"at": "2030-01-01T00:00:00Z", "event": "at cutoff"},
            {"timestamp": "2030-01-30T20:00:00-03:00", "event": "legacy timestamp"},
            {"generated_at": "2029-12-31T23:59:59Z", "event": "expired"},
            {"generated_at": "yesterday", "event": "invalid timestamp"},
            {"event": "no timestamp"},
            ["wrong", "shape"],
        ]
        self.path.write_bytes(
            b"\r\n".join(json.dumps(row).encode() for row in rows) + b"\r\n{broken\n"
        )
        self.append("new")
        self.assertEqual(self.records(), [*rows[:2], {"generated_at": STAMP, "event": "new"}])

    def test_invalid_utf8_row_does_not_block_other_rows(self):
        before = {"generated_at": STAMP, "event": "before"}
        after = {"generated_at": STAMP, "event": "after"}
        corrupt = json.dumps({"generated_at": STAMP, "event": "bad-byte"}).encode()
        corrupt = corrupt.replace(b"bad-byte", b"\xff")
        self.path.write_bytes(
            b"\n".join((json.dumps(before).encode(), corrupt, json.dumps(after).encode()))
        )
        self.append("new")
        self.assertEqual(self.records(), [before, after, {"generated_at": STAMP, "event": "new"}])

    def test_platform_timestamp_error_does_not_block_append(self):
        self.append("old")
        invalid_stamp = "0001-01-01T00:00:00"
        invalid_row = json.dumps({"generated_at": invalid_stamp, "event": "invalid"})
        with self.path.open("ab") as handle:
            handle.write((invalid_row + "\n").encode())

        unsupported = Mock()
        unsupported.timestamp.side_effect = OSError("timestamp outside the platform range")

        with patch("quotacore.history.datetime") as clock:
            clock.fromisoformat.side_effect = lambda stamp: (
                unsupported if stamp == invalid_stamp else datetime.fromisoformat(stamp)
            )
            self.append("new")
        self.assertEqual([row["event"] for row in self.records()], ["old", "new"])

    def test_unicode_separator_inside_json_is_preserved(self):
        event = "line\u2028separator"
        self.append(event)
        self.append("new")
        self.assertEqual([row["event"] for row in self.records()], [event, "new"])

    def test_unencodable_new_row_does_not_block_other_entries(self):
        self.append("old")
        append_history(self.path, [
            {"generated_at": STAMP, "event": "before"},
            {"generated_at": STAMP, "event": "\ud800"},
            {"generated_at": STAMP, "event": "café"},
        ])
        self.assertEqual([row["event"] for row in self.records()], ["old", "before", "café"])

    def test_oversize_existing_file_is_replaced_without_retaining_its_rows(self):
        row = json.dumps({"generated_at": STAMP, "event": "old", "padding": "x" * 4096})
        data = (row + "\n").encode()
        self.path.write_bytes(data * (MAX_BYTES // len(data) + 1))
        self.append("new")
        self.assertEqual(self.records(), [{"generated_at": STAMP, "event": "new"}])

    def test_size_cap_keeps_newest_complete_rows_by_utf8_bytes(self):
        rows = [{"generated_at": STAMP, "event": index, "padding": "é" * 1024}
                for index in range(600)]
        append_history(self.path, rows)
        retained = self.records()
        self.assertLess(len(retained), len(rows))
        self.assertEqual(retained, rows[-len(retained):])
        size = self.path.stat().st_size
        self.assertLessEqual(size, MAX_BYTES)
        next_row = json.dumps(
            rows[-len(retained) - 1], ensure_ascii=False, separators=(",", ":")
        )
        self.assertGreater(size + len(next_row.encode("utf-8")) + 1, MAX_BYTES)

    def test_simultaneous_first_appends_keep_every_batch_in_order(self):
        workers = 4
        ready = Barrier(workers)

        def write_batch(worker):
            ready.wait(timeout=5)
            append_history(self.path, [
                {"generated_at": STAMP, "worker": worker, "sequence": index}
                for index in range(3)
            ])

        with ThreadPoolExecutor(max_workers=workers) as pool:
            list(pool.map(write_batch, range(workers)))
        ids = [(row["worker"], row["sequence"]) for row in self.records()]
        self.assertCountEqual(ids, [(worker, index) for worker in range(workers) for index in range(3)])
        self.assertEqual(
            [ids[start:start + 3] for start in range(0, len(ids), 3)],
            [[(worker, index) for index in range(3)] for worker, _ in ids[::3]],
        )

    def test_over_nested_row_is_removed_without_dropping_other_rows(self):
        self.append("old")
        malformed = '{"nested":[]}'
        with self.path.open("ab") as handle:
            handle.write((malformed + "\n").encode())
        loads = json.loads

        def decode(line):
            if line == malformed:
                raise RecursionError
            return loads(line)

        with patch("quotacore.history.json.loads", side_effect=decode):
            self.append("new")
        self.assertEqual([row["event"] for row in self.records()], ["old", "new"])

    def test_oversize_new_row_does_not_displace_records_that_fit(self):
        self.append("old")
        append_history(self.path, [
            {"generated_at": STAMP, "event": "new"},
            {"generated_at": STAMP, "event": "oversize", "padding": "x" * MAX_BYTES},
        ])
        self.assertEqual([row["event"] for row in self.records()], ["old", "new"])

    def test_serialization_failure_preserves_previous_contents_and_allows_retry(self):
        self.append("old")
        before = self.path.read_bytes()
        with self.assertRaises(TypeError):
            append_history(self.path, [{"event": "bad", "unsupported": object()}])
        self.assertEqual(self.path.read_bytes(), before)
        self.append("next")
        self.assertEqual([row["event"] for row in self.records()], ["old", "next"])
