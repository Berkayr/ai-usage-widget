import io
import json
import os
import tempfile
import unittest
from contextlib import redirect_stdout
from datetime import datetime, timezone
from pathlib import Path
from unittest.mock import patch
from quotacore.bar import report, render
from quotacore.__main__ import main
from quotacore.providers import gemini


class BarTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.env = patch.dict(os.environ, QUOTACORE_HOME=self.temp.name,
                              XDG_CONFIG_HOME=self.temp.name, APPDATA=self.temp.name)
        self.env.start()
        self.addCleanup(self.env.stop)
        self.now = datetime(2030, 1, 1, tzinfo=timezone.utc)
        self.value = {'providers': [{'id': 'claude', 'state': 'OK', 'plan': 'Example', 'windows': [
            {'kind': 'session', 'label': 'Session', 'used_percent': 34, 'resets_at': '2030-01-01T02:41:00Z'},
            {'kind': 'weekly', 'label': 'Weekly', 'used_percent': 85, 'resets_at': None},
            {'kind': 'session', 'label': 'Extra', 'used_percent': 99, 'hidden_by_default': True}]}]}

    def test_session_and_all_window_details(self):
        result = report(self.value, ['claude'], now=self.now)
        self.assertEqual(result['text'], 'CL 34% · 2h41')
        self.assertEqual(result['class'], 'ok')
        self.assertIn('Weekly: 85%', result['tooltip'])
        self.assertEqual(len(result['providers'][0]['windows']), 2)
        self.assertNotIn('Extra', result['tooltip'])
        self.assertIn('Claude: OK', result['tooltip'])
        self.assertEqual(result['providers'][0]['label'], 'Claude')
        self.assertEqual(result['providers'][0]['short'], 'CL')
        self.assertEqual(result['providers'][0]['plan'], 'Example')

    def test_default_providers_follow_snapshot_states(self):
        self.value['providers'] += [
            {'id': 'gemini', 'state': 'OK', 'windows': []},
            {'id': 'codex', 'state': 'STALE', 'windows': []},
            {'id': 'copilot', 'state': 'AUTH_REQUIRED', 'windows': []}]
        (Path(self.temp.name) / 'snapshot.json').write_text(json.dumps(self.value))
        with redirect_stdout(io.StringIO()) as output:
            self.assertEqual(main(['bar', '--format', 'json']), 0)
        self.assertEqual([p['id'] for p in json.loads(output.getvalue())['providers']], ['claude', 'gemini', 'codex'])

    def test_malformed_provider_rows_do_not_hide_valid_rows(self):
        for invalid in ([], {"id": "unknown"}, 42, "", " "):
            with self.subTest(invalid=invalid):
                snapshot = {**self.value, "providers": [
                    {"id": invalid, "state": "OK"}, *self.value["providers"]]}
                result = report(snapshot, now=self.now)
                self.assertEqual([p["id"] for p in result["providers"]], ["claude"])
                self.assertEqual(result["percentage"], 34)
    def test_elapsed_reset_marks_only_that_window_stale(self):
        windows = self.value['providers'][0]['windows']
        windows[0]['resets_at'] = '2029-12-31T23:59:59Z'
        windows[1]['resets_at'] = '2030-01-01T00:00:01Z'
        for show_all in (False, True):
            with self.subTest(show_all_limits=show_all):
                result = report(self.value, ['claude'], now=self.now, show_all_limits=show_all)
                self.assertIn('Session: ~0% · Reset due · stale', result['tooltip'])
                self.assertIn(f"Weekly: 85% · {'Resets in ' if show_all else ''}0h00", result['tooltip'])
                self.assertEqual(result['tooltip'].count('stale'), 1)
                self.assertIn('~0% · Reset due · stale', result['text'])
                self.assertEqual(result['percentage'], 0)
                self.assertEqual(result['class'], 'ok')
                self.assertTrue(result['providers'][0]['windows'][0]['estimated'])

    def test_empty_hidden_and_invalid_windows_are_absent(self):
        self.value['providers'][0]['windows'] += [
            {'label': 'Credits', 'used_percent': None},
            {'label': 'Invalid', 'used_percent': float('nan')},
            {'label': 'Zero', 'kind': 'weekly', 'used_percent': 0}]
        result = report(self.value, ['claude'])
        self.assertEqual([w['label'] for w in result['providers'][0]['windows']], ['Session', 'Weekly', 'Zero'])
        for label in ['Credits', 'Extra', 'Invalid']:
            self.assertNotIn(label, result['tooltip'])
        self.assertIn('Zero: 0%', result['tooltip'])

    def test_weekly_and_both(self):
        self.assertEqual(report(self.value, ['claude'], 'weekly')['percentage'], 85)
        result = report(self.value, ['claude'], 'both')
        self.assertEqual(result['class'], 'crit')
        self.assertIn('S 34%', result['text'])
        self.assertIn('W 85%', result['text'])

    def test_thresholds(self):
        for pct, severity in [(0, 'ok'), (49, 'ok'), (50, 'warn'), (79, 'warn'), (80, 'crit')]:
            self.value['providers'][0]['windows'][0]['used_percent'] = pct
            self.assertEqual(report(self.value, ['claude'])['class'], severity)

    def test_percentage_bounds_match_panel_text_and_severity(self):
        for raw, bounded, severity in ((-5, 0, 'ok'), (0, 0, 'ok'),
                                       (100, 100, 'crit'), (115, 100, 'crit')):
            with self.subTest(raw=raw):
                self.value['providers'][0]['windows'][0]['used_percent'] = raw
                result = report(self.value, ['claude'], now=self.now)
                self.assertEqual(result['percentage'], bounded)
                self.assertEqual(result['class'], severity)
                self.assertIn(f'CL {bounded}%', result['text'])

    def test_huge_snapshot_percentages_are_bounded_in_waybar(self):
        path = Path(self.temp.name) / 'snapshot.json'
        for raw, bounded, severity in ((10**400, 100, 'crit'), (-10**400, 0, 'ok')):
            with self.subTest(severity=severity):
                self.value['providers'][0]['windows'][0]['used_percent'] = raw
                path.write_text(json.dumps(self.value), encoding='utf-8')
                result = json.loads(render('waybar'))
                self.assertEqual((result['percentage'], result['class']), (bounded, severity))
                self.assertIn(f'CL {bounded}%', result['text'])
                self.assertIn('Weekly: 85%', result['tooltip'])

    def test_missing_or_corrupt_snapshot_is_unknown_and_read_only(self):
        path = Path(self.temp.name) / 'snapshot.json'
        self.assertIsNone(json.loads(render('json'))['percentage'])
        self.assertEqual(list(Path(self.temp.name).iterdir()), [])
        for content in ['broken', '[]', '{"providers":null}']:
            path.write_text(content)
            self.assertEqual(render(), 'Quota ?')
            self.assertEqual(path.read_text(), content)

    def test_json_depth_errors_use_existing_panel_fallbacks(self):
        path = Path(self.temp.name) / 'snapshot.json'
        snapshot = json.dumps(self.value)
        unreadable = '[' * 4096 + '0' + ']' * 4096
        loads = json.loads

        def decode(text):
            if text == unreadable:
                raise RecursionError('JSON decoder nesting limit')
            return loads(text)

        with patch('quotacore.bar.json.loads', side_effect=decode):
            with self.subTest(file='snapshot'):
                path.write_text(unreadable, encoding='utf-8')
                self.assertEqual(render(), 'Quota ?')
                self.assertEqual(path.read_text(encoding='utf-8'), unreadable)
            with self.subTest(file='settings'):
                path.write_text(snapshot, encoding='utf-8')
                self.write_settings(unreadable)
                self.assertIn('CL 34%', render())

    def test_malformed_windows_are_unknown(self):
        for windows in [None, 42, "invalid", {"kind": "session"}]:
            self.value['providers'][0]['windows'] = windows
            self.assertIsNone(report(self.value, ['claude'])['percentage'])

    def test_unknown_is_not_zero(self):
        for pct in [None, 'invalid', float('nan'), float('inf'), True]:
            self.value['providers'][0]['windows'][0]['used_percent'] = pct
            result = report(self.value, ['claude'])
            self.assertIsNone(result['percentage'])
            self.assertIn('CL ?', result['text'])

    def test_malformed_provider_ids_do_not_hide_valid_rows(self):
        self.value['providers'][:0] = [{'id': value, 'state': 'OK'}
                                      for value in ([], {}, 42, True, '')]
        (Path(self.temp.name) / 'snapshot.json').write_text(json.dumps(self.value))
        result = json.loads(render('json'))
        self.assertEqual([p['id'] for p in result['providers']], ['claude'])
        self.assertEqual(result['percentage'], 34)

    def test_invalid_unicode_is_replaced_in_every_panel_format(self):
        self.value['providers'][0]['windows'][0]['label'] = 'Séance\ud800'
        self.value['providers'][0]['plan'] = 'Example\udfff'
        self.value['providers'].append({'id': 'legacy\ud800', 'state': 'OK'})
        path = Path(self.temp.name) / 'snapshot.json'
        path.write_text(json.dumps(self.value), encoding='utf-8')
        for format_name in ('json', 'waybar', 'plain', 'polybar', 'i3blocks'):
            with self.subTest(format=format_name):
                with io.TextIOWrapper(io.BytesIO(), encoding='utf-8') as stdout:
                    with redirect_stdout(stdout):
                        self.assertEqual(main(['bar', '--format', format_name]), 0)
                    stdout.flush()
                    output = stdout.buffer.getvalue().decode('utf-8')
                self.assertIn('CL 34%', output)
                if format_name in ('json', 'waybar'):
                    panel = json.loads(output)
                    self.assertIn('Séance\ufffd', panel['tooltip'])
                    self.assertEqual(panel['percentage'], 34)

    def test_large_integer_snapshot_percentage_does_not_overflow(self):
        self.value['providers'][0]['windows'][0]['used_percent'] = 10**400
        (Path(self.temp.name) / 'snapshot.json').write_text(json.dumps(self.value))
        self.assertEqual(json.loads(render('json'))['percentage'], 100)

    def test_nonfinite_legacy_metadata_does_not_make_panel_json_unreadable(self):
        self.value['generated_at'] = [float('inf')]
        self.value['providers'][0]['plan'] = float('nan')
        self.value['providers'][0]['windows'].append({
            'kind': {'legacy': float('-inf')}, 'label': 'Other', 'used_percent': 20,
        })
        self.value['providers'].append({'id': 'codex', 'state': float('nan')})
        (Path(self.temp.name) / 'snapshot.json').write_text(json.dumps(self.value), encoding='utf-8')

        def reject_constant(value):
            self.fail(f"Non-JSON number in panel output: {value}")

        result = json.loads(render('json', ['claude', 'codex']), parse_constant=reject_constant)
        self.assertEqual(result['percentage'], 34)
        self.assertIsNone(result['generated_at'])
        self.assertIsNone(result['providers'][0]['plan'])
        self.assertIsNone(result['providers'][0]['windows'][-1]['kind'])
        self.assertEqual(result['providers'][1]['state'], 'SOURCE_UNAVAILABLE')

    def test_recursion_error_in_snapshot_or_settings_uses_fallback(self):
        snapshot = Path(self.temp.name) / 'snapshot.json'
        snapshot.write_text(json.dumps(self.value))
        with patch('quotacore.bar.json.loads', side_effect=[RecursionError(), {}]):
            self.assertEqual(render(), 'Quota ?')
        self.write_settings('{}')
        with patch('quotacore.bar.json.loads', side_effect=[self.value, RecursionError()]):
            self.assertIn('CL 34%', render())

    def test_unknown_provider_uses_its_label_and_uppercase_id(self):
        self.value['providers'][0].update(id='example', label='Example Provider')
        result = report(self.value, now=self.now)
        self.assertEqual(result['providers'][0]['label'], 'Example Provider')
        self.assertEqual(result['providers'][0]['short'], 'EXAMPLE')
        self.assertEqual(result['text'], 'EXAMPLE 34% · 2h41')

    def test_stale_and_auth_state(self):
        self.value['providers'][0].update(state='STALE', stale=True)
        self.assertIn('[stale]', report(self.value, ['claude'])['text'])
        self.value['providers'][0]['state'] = 'AUTH_REQUIRED'
        self.assertIsNone(report(self.value, ['claude'])['percentage'])

    def test_formats_and_escaping(self):
        self.value['providers'][0]['windows'][0]['label'] = '<b>Session</b>'
        (Path(self.temp.name) / 'snapshot.json').write_text(json.dumps(self.value))
        waybar = json.loads(render('waybar'))
        self.assertEqual(set(waybar), {'text', 'tooltip', 'class', 'percentage'})
        self.assertIn('&lt;b&gt;', waybar['tooltip'])
        self.assertEqual(len(render('i3blocks').splitlines()), 2)
        self.assertIsInstance(json.loads(render('json'))['providers'], list)
        self.assertEqual(render('plain'), render('polybar'))

    def test_invalid_unicode_in_legacy_snapshot_does_not_block_panel_output(self):
        self.value['providers'].append({'id': 'other\ud800', 'state': 'OK', 'windows': []})
        self.value['providers'][0]['windows'][0]['label'] = 'Séance \udfff'
        path = Path(self.temp.name) / 'snapshot.json'
        payload = json.dumps(self.value)
        path.write_text(payload, encoding='utf-8')
        for output_format in ('plain', 'polybar', 'i3blocks', 'json', 'waybar'):
            with self.subTest(output_format=output_format):
                with io.TextIOWrapper(io.BytesIO(), encoding='utf-8') as output:
                    with redirect_stdout(output):
                        self.assertEqual(main(['bar', '--format', output_format]), 0)
                    output.seek(0)
                    rendered = output.read()
                self.assertIn('CL 34%', rendered)
                if output_format in ('json', 'waybar'):
                    result = json.loads(rendered)
                    self.assertEqual(result['percentage'], 34)
                    self.assertIn('Séance \ufffd', result['tooltip'])
        self.assertEqual(path.read_text(encoding='utf-8'), payload)

    def write_settings(self, text):
        path = Path(self.temp.name) / 'ai-usage' / 'settings.json'
        path.parent.mkdir(exist_ok=True)
        path.write_text(text, encoding='utf-8')

    def test_all_limits_tooltip_keeps_compact_values_and_respects_hides(self):
        self.value["providers"][0]["windows"].append({
            "id": "extra-nova", "label": "<Nova>\nweekly", "used_percent": 99,
            "hidden_by_default": True, "pool": {"id": "nova", "label": "Nova"},
        })
        self.value["providers"].append({"id": "openrouter", "state": "OK",
            "meters": [{"id": "balance", "label": "Account credits", "unit": "USD", "remaining": 0}]})
        (Path(self.temp.name) / "snapshot.json").write_text(json.dumps(self.value))
        before = json.loads(render("json"))
        self.write_settings(json.dumps({"showExtraWindows": True}))
        enabled = json.loads(render("json"))
        self.assertEqual({k: enabled[k] for k in enabled if k != "tooltip"},
                         {k: before[k] for k in before if k != "tooltip"})
        self.assertIn("<Nova> weekly: 99%", enabled["tooltip"])
        self.assertIn("&lt;Nova&gt;", json.loads(render("waybar"))["tooltip"])
        self.assertIn("Account credits: 0 USD remaining", enabled["tooltip"])
        self.write_settings(json.dumps({"showExtraWindows": True, "limitVisibility": {
            "claude/nova": False, "openrouter/main": False}}))
        hidden = json.loads(render("json"))
        self.assertEqual(hidden["text"], before["text"])
        self.assertNotIn("Nova", hidden["tooltip"])
        self.assertNotIn("Account credits", hidden["tooltip"])

    def test_a_shown_extra_pool_joins_the_tooltip_only(self):
        self.value["providers"][0]["windows"].append({
            "id": "nova", "kind": "session", "label": "Nova", "used_percent": 0,
            "hidden_by_default": True, "pool": {"id": "nova", "label": "Nova"},
        })
        (Path(self.temp.name) / "snapshot.json").write_text(json.dumps(self.value))
        before = json.loads(render("json"))
        self.assertNotIn("Nova", before["tooltip"])
        for choices, is_shown in (({"claude/nova": True}, True), ({"claude/nova": False}, False)):
            for show_all in (False, True):
                with self.subTest(choices=choices, show_all=show_all):
                    self.write_settings(json.dumps({"limitVisibility": choices, "showExtraWindows": show_all}))
                    after = json.loads(render("json"))
                    self.assertEqual("Nova: 0%" in after["tooltip"], is_shown)
                    self.assertEqual([after[key] for key in ("text", "percentage", "class")],
                                     [before[key] for key in ("text", "percentage", "class")])
        self.write_settings(json.dumps({"limitVisibility": {"claude/nova": True, "claude/main": False}}))
        only_extra = json.loads(render("json", ["claude"]))
        self.assertEqual(only_extra["text"], "Quota ?")
        self.assertIn("Nova: 0%", only_extra["tooltip"])

    def test_private_bar_hides_scoped_text_without_ignoring_pool_visibility(self):
        self.value["providers"][0]["plan"] = "FictionalTeam Enterprise"
        self.value["providers"][0]["windows"].append({
            "id": "fictionalteam-weekly", "kind": "weekly", "label": "FictionalTeam quota", "used_percent": 97,
            "pool": {"id": "fictionalteam", "label": "FictionalTeam"},
        })
        (Path(self.temp.name) / "snapshot.json").write_text(json.dumps(self.value))
        hidden = {"privacy": {"hide_account": True}}
        self.write_settings(json.dumps(hidden))
        output = render("json", window="both")
        self.assertIn("97%", output)
        self.assertNotIn("fictionalteam", output.lower())
        self.write_settings(json.dumps(hidden | {"limitVisibility": {"claude/fictionalteam": False}}))
        self.assertNotIn("97%", render("json", window="both"))

    def test_hidden_pool_is_absent_from_every_format(self):
        self.value['providers'][0]['windows'].append(
            {'kind': 'session', 'label': 'Nova', 'used_percent': 97, 'pool': {'id': ' nova ', 'label': 'Nova'}})
        (Path(self.temp.name) / 'snapshot.json').write_text(json.dumps(self.value))
        for name in ('plain', 'waybar', 'polybar', 'i3blocks', 'json'):
            self.assertIn('97%', render(name), name)
        self.write_settings(json.dumps({'limitVisibility': {'claude/nova': False}}))
        for name in ('plain', 'waybar', 'polybar', 'i3blocks', 'json'):
            output = render(name)
            self.assertIn('34%', output, name)
            self.assertNotIn('97%', output, name)
            self.assertNotIn('Nova', output, name)
        self.assertEqual(json.loads(render('waybar'))['class'], 'ok')
        self.assertEqual(json.loads(render('json'))['percentage'], 34)

    def test_fully_hidden_provider_is_dropped_but_errors_stay(self):
        hidden = {'claude/main': False}
        result = report(self.value, ['claude'], now=self.now, visibility=hidden)
        self.assertEqual((result['providers'], result['percentage'], result['tooltip']), ([], None, ''))
        self.value['providers'][0]['state'] = 'AUTH_REQUIRED'
        result = report(self.value, ['claude'], now=self.now, visibility=hidden)
        self.assertIn('AUTH_REQUIRED', result['tooltip'])

    def test_rate_limited_fully_hidden_provider_keeps_error_without_hidden_window(self):
        snapshot = {'providers': [{'id': 'claude', 'state': 'RATE_LIMITED', 'stale': True, 'windows': [
            {'kind': 'session', 'label': 'Session', 'used_percent': 97, 'pool': {'id': 'main', 'label': 'MainPool'}}]}]}
        (Path(self.temp.name) / 'snapshot.json').write_text(json.dumps(snapshot))
        self.write_settings(json.dumps({'limitVisibility': {'claude/main': False}}))
        raw_json = render('json', ['claude'])
        data = json.loads(raw_json)
        waybar = json.loads(render('waybar', ['claude']))
        self.assertIn('RATE_LIMITED', data['tooltip'])
        self.assertIn('RATE_LIMITED', waybar['tooltip'])
        self.assertEqual([p['state'] for p in data['providers']], ['RATE_LIMITED'])
        self.assertEqual(data['providers'][0]['windows'], [])
        self.assertIsNone(data['percentage'])
        self.assertIsNone(waybar['percentage'])
        self.assertEqual(waybar['class'], 'ok')
        for output in (raw_json, json.dumps(waybar), render('plain', ['claude'])):
            self.assertNotIn('97', output)
            self.assertNotIn('Session', output)
            self.assertNotIn('MainPool', output)

    def test_unusable_visibility_hides_nothing(self):
        (Path(self.temp.name) / 'snapshot.json').write_text(json.dumps(self.value))
        for text in ('{', '[]', 'null', '{}', '{"limitVisibility": [1]}', '{"limitVisibility": {"claude/main": 0, "claude/x": false}}'):
            self.write_settings(text)
            self.assertIn('CL 34%', render('plain'), text)

    def test_cli_uses_snapshot_without_collecting(self):
        with patch('quotacore.__main__.collect', side_effect=AssertionError('must not collect')), redirect_stdout(io.StringIO()) as output:
            self.assertEqual(main(['bar', '--providers', 'codex,claude', '--format', 'json', '--window', 'both']), 0)
        result = json.loads(output.getvalue())
        self.assertEqual([p['id'] for p in result['providers']], ['codex', 'claude'])

    def test_cli_rejects_unknown_provider(self):
        with redirect_stdout(io.StringIO()), patch('sys.stderr', io.StringIO()), self.assertRaises(SystemExit):
            main(['bar', '--providers', 'invalid'])


class GeminiLinuxTests(unittest.TestCase):
    def test_graphical_path_discovery(self):
        with tempfile.TemporaryDirectory() as home:
            path = Path(home) / '.local/bin/agy'
            path.parent.mkdir(parents=True)
            path.write_text('#!/bin/sh\n')
            path.chmod(0o755)
            with patch.object(gemini.shutil, 'which', return_value=None), patch.object(gemini.Path, 'home', return_value=Path(home)):
                self.assertEqual(gemini._agy(), str(path))

    def test_multiline_refresh_roundtrip(self):
        with tempfile.TemporaryDirectory() as home, patch.dict(os.environ, QUOTACORE_HOME=home):
            payload = {'command': {'data': {'groups': [{'buckets': [
                {'id': 'session', 'window': '5h', 'remaining_fraction': .66}]}]}}}
            completed = type('Result', (), {'returncode': 0, 'stdout': json.dumps(payload, indent=2)})()
            with patch.object(gemini, '_agy', return_value='/fixture/agy'), patch.object(gemini.subprocess, 'run', return_value=completed) as run:
                self.assertEqual(gemini.refresh_gemini(), 0)
            self.assertEqual(run.call_args.args[0][1:], ['-p', '/usage', '--output-format', 'json'])
            result = gemini.read_snapshot()
            self.assertAlmostEqual(result['windows'][0]['used_percent'], 34)
            self.assertEqual(result['windows'][0]['window_minutes'], 300)
            self.assertEqual(result['source'], 'agy-usage')

    def test_refresh_failure_preserves_existing_snapshot(self):
        with tempfile.TemporaryDirectory() as home, patch.dict(os.environ, QUOTACORE_HOME=home):
            path = Path(home) / 'gemini-kota.json'
            path.write_text('{"fixture": true}')
            completed = type('Result', (), {'returncode': 1, 'stdout': ''})()
            with patch.object(gemini, '_agy', return_value='agy'), patch.object(gemini.subprocess, 'run', return_value=completed):
                self.assertNotEqual(gemini.refresh_gemini(), 0)
            self.assertEqual(path.read_text(), '{"fixture": true}')
