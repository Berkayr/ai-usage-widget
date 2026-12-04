import test from 'node:test';
import assert from 'node:assert/strict';
import {countdown, dots, pctOf, severity, shortWindowLabel} from '../app/src/themes/dot-matrix/render.js';
import {execFileSync} from 'node:child_process';
import {colorContrast, defaultProviderColors, providerColors, providerIndex} from '../app/src/themes/shared/identity.js';

test('quota percentages preserve unknown data and clamp finite observations', () => {
  assert.equal(pctOf({used_percent:-0.5}), 0);
  assert.equal(pctOf({used_percent:50.5}), 50.5);
  assert.equal(pctOf({used_percent:100.5}), 100);
  assert.equal(pctOf(undefined), null);
  for (const used_percent of [null, '50', NaN, Infinity]) {
    assert.equal(pctOf({used_percent}), null);
  }
});

test('severity switches at 50% and 80% and dots preserve tiny or estimated usage', () => {
  assert.deepEqual([0, 49.9, 50, 79.9, 80, 100].map(severity),
    ['normal', 'normal', 'warning', 'warning', 'danger', 'danger']);
  assert.doesNotMatch(dots(0, {}, 10), /class="on/);
  assert.equal((dots(0.1, {}, 10).match(/class="on /g) || []).length, 1);
  const estimated = dots(80, {estimated:true}, 10);
  assert.match(estimated, /aria-label="~80% used"/);
  assert.equal((estimated.match(/class="on /g) || []).length, 8);
  assert.match(estimated, /class="on threshold" data-severity="danger"/);
  assert.match(dots(null, {}, 10), /aria-label="Usage unknown"/);
});

test('reset countdown distinguishes pending refresh from day, hour and minute labels', t => {
  const now = Date.parse('2026-11-30T23:30:00Z');
  t.mock.method(Date, 'now', () => now);
  const after = minutes => new Date(now + minutes * 60_000).toISOString();
  assert.equal(countdown('invalid date'), 'RESET UNKNOWN');
  assert.equal(countdown(after(0)), 'Awaiting refresh');
  assert.equal(countdown(after(61)), '1h 1m');
  assert.equal(countdown(after(1439)), '23h 59m');
  assert.equal(countdown(after(1440)), '1d 0h');
  assert.equal(countdown(after(1561)), '1d 2h');
});

test('local reset time follows the time zone, calendar day and locale', () => {
  const module = new URL('../app/src/themes/dot-matrix/render.js', import.meta.url);
  const labels = (zone, locale, now, dates) => JSON.parse(execFileSync(process.execPath,
    ['--input-type=module', '-e', `
      import {resetLabel} from ${JSON.stringify(module.href)};
      const now = Date.parse(${JSON.stringify(now)});
      console.log(JSON.stringify(${JSON.stringify(dates)}.map(value => resetLabel(value, true, now))));
    `], {env: {...process.env, TZ: zone, LANG: locale, LC_ALL: locale}, encoding: 'utf8'}));
  const now = '2026-12-01T22:30:00Z';
  const dates = ['2026-12-01T23:10:00Z', '2026-12-03T08:00:00Z', now, null, 'invalid'];
  assert.deepEqual(labels('Europe/Warsaw', 'en_GB.UTF-8', now, dates),
    ['resets tomorrow 00:10', 'resets Thu 09:00', 'Awaiting refresh', 'RESET UNKNOWN', 'RESET UNKNOWN']);
  assert.deepEqual(labels('America/New_York', 'en_US.UTF-8', now, dates.slice(0, 1)), ['resets 06:10 PM']);
  assert.deepEqual(labels('Europe/Warsaw', 'en_GB.UTF-8', '2026-03-28T22:45:00Z', ['2026-03-29T01:10:00Z']),
    ['resets tomorrow 03:10']);
});

test('quota labels include a secondary pool only where it needs identification', () => {
  const pool = {id:'flash', label:'Gemini 4 Flash models'};
  assert.equal(shortWindowLabel({kind:'weekly', label:'Gemini 4 Flash models · week', pool}), 'Flash · Weekly');
  assert.equal(shortWindowLabel({kind:'session', label:'5h', pool}), 'Flash · 5-hour');
  assert.equal(shortWindowLabel({kind:'session', label:'5h', pool}, true), '5-hour');
  assert.equal(shortWindowLabel({kind:'other', id:'credits'}), 'credits');
});

test('provider colors stay tied to provider identity and use readable defaults', () => {
  const codex = providerIndex({id:'codex'});
  assert.equal(providerIndex({id:'codex~review'}, 8), codex);
  assert.equal(providerIndex({id:'review', baseId:'codex'}, 8), codex);
  const settings = {providerColors:{claude:'rgb(0,0,0)', codex:'#123ABC'}};
  for (const background of ['#171a20', '#f8f9fc']) {
    const defaults = defaultProviderColors(background);
    assert.equal(defaults.length, 12);
    assert.ok(defaults.every(color => colorContrast(color, background) >= 4.7));
    const expected = defaults.slice();
    expected[codex] = '#123ABC';
    assert.deepEqual(providerColors(settings, background), expected);
  }
  assert.notDeepEqual(defaultProviderColors('#171a20'), defaultProviderColors('#f8f9fc'));
});
