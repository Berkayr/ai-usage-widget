from datetime import datetime, timedelta, timezone
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from quotacore.providers import gemini
from scripts import footprint


class FootprintStreamTests(unittest.TestCase):
    def run_measurement(self, *, stream, enabled=True, collect_again=True, duration=360,
                        collections=(300,), invalid_updates=None):
        start = datetime.now(timezone.utc) - timedelta(hours=2)
        elapsed = 0
        root = None
        collected = []
        captures = []
        child = Mock()
        child.poll.return_value = None

        def collect():
            record = gemini.read_snapshot(root / 'state/gemini-kota.json')
            self.assertIsNotNone(record)
            if enabled:
                self.assertEqual(record['state'], 'OK')
            else:
                record['state'] = 'DISABLED'
            collected.append(record['captured_at'])
            (root / 'state/snapshot.json').write_text(json.dumps({'providers': [record]}))

        def launch(command, *, env, stdout, stderr):
            nonlocal root
            root = Path(env['QUOTACORE_HOME']).parent
            collect()
            stdout.write('snapshot-rendered fictional\n')
            stdout.flush()
            return child

        def sleep(seconds):
            nonlocal elapsed
            assert root is not None
            elapsed += seconds
            path = root / 'state/gemini-kota.json'
            observed = (json.loads(path.read_text())['captured_at'], path.stat().st_ino)
            if not captures or captures[-1] != observed:
                if captures:
                    self.assertNotEqual(captures[-1][1], observed[1])
                captures.append(observed)
            if invalid_updates and elapsed in invalid_updates:
                (root / 'state/snapshot.json').write_text(invalid_updates[elapsed])
            if elapsed in collections and collect_again:
                collect()

        sample = lambda _: {'cpu_usec': elapsed * 2000, 'memory_bytes': 1,
                            'pids_skipped': 0, 'rss_bytes': 1, 'pss_bytes': 1, 'processes': []}
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / 'fictional.AppImage'
            binary.write_bytes(b'Not executed')
            with (
                patch.object(footprint.subprocess, 'Popen', side_effect=launch),
                patch.object(footprint.subprocess, 'run', return_value=SimpleNamespace(stdout='/fake')),
                patch.object(footprint.time, 'monotonic', side_effect=lambda: elapsed),
                patch.object(footprint.time, 'sleep', side_effect=sleep),
                patch.object(footprint, 'datetime', wraps=datetime) as clock,
                patch.object(footprint, 'read_sample', side_effect=sample),
            ):
                clock.now.side_effect = lambda tz: start + timedelta(seconds=elapsed)
                result = footprint.measure(binary, enabled, duration, **({'stream': True} if stream else {}))
        child.wait.assert_called_once_with(timeout=5)
        return result, [capture for capture, _ in captures], collected

    def test_stream_refreshes_input_and_checks_the_collected_capture(self):
        result, captures, collected = self.run_measurement(stream=True)
        self.assertEqual(result['scenario'], 'synthetic Gemini stream')
        self.assertEqual(len(captures), 6)
        self.assertEqual(result['gemini_stream'], {
            'input_updates': 5, 'initial_capture': captures[0], 'collected_capture': collected[-1],
            'observed_advances': 1, 'max_no_advance_seconds': 300,
        })
        self.assertNotEqual(captures[0], collected[-1])
        self.assertEqual(result['budget_failures'], [])

    def test_stream_rejects_an_unchanged_collector_snapshot(self):
        with self.assertRaisesRegex(RuntimeError, 'did not collect updated input'):
            self.run_measurement(stream=True, collect_again=False)

    def test_stream_rejects_collection_that_stopped_before_the_end(self):
        with self.assertRaisesRegex(RuntimeError, 'did not collect updated input'):
            self.run_measurement(stream=True, duration=3600)

    def test_stream_rejects_middle_gap_even_with_fresh_final_snapshot(self):
        with self.assertRaisesRegex(RuntimeError, 'Gemini collection gap'):
            self.run_measurement(stream=True, duration=3600, collections=(300, 3300))

    def test_stream_rejects_late_first_advance(self):
        with self.assertRaisesRegex(RuntimeError, 'Gemini collection gap'):
            self.run_measurement(stream=True, duration=3600, collections=(3300,))

    def test_stream_measures_regular_hour_with_transient_unreadable_snapshot(self):
        result, _, _ = self.run_measurement(
            stream=True, duration=3600, collections=range(300, 3600, 300),
            invalid_updates={295: '{', 595: '[]', 895: '{"providers":[null]}'})
        self.assertEqual(result['gemini_stream']['observed_advances'], 11)
        self.assertEqual(result['gemini_stream']['max_no_advance_seconds'], 300)

    def test_stream_allows_one_sampling_turn_at_collection_gap_limit(self):
        result, _, _ = self.run_measurement(stream=True, duration=600, collections=(365,))
        self.assertEqual(result['gemini_stream']['max_no_advance_seconds'], 365)

    def test_stream_does_not_count_an_unissued_capture_as_progress(self):
        fake = '{"providers":[{"id":"gemini","state":"OK","captured_at":"2099-01-01T00:00:00+00:00"}]}'
        with self.assertRaisesRegex(RuntimeError, 'Gemini collection gap'):
            self.run_measurement(stream=True, duration=600, collections=(370,), invalid_updates={300: fake})

    def test_idle_scenarios_keep_fixed_input_and_existing_budgets(self):
        for enabled, label in ((False, 'all disabled'), (True, 'synthetic passive Gemini')):
            with self.subTest(enabled=enabled):
                result, captures, _ = self.run_measurement(stream=False, enabled=enabled)
                self.assertEqual(result['scenario'], label)
                self.assertEqual(len(captures), 1)
                self.assertNotIn('gemini_stream', result)
                self.assertTrue(any('idle CPU' in failure for failure in result['budget_failures']))
