import test from 'node:test';
import assert from 'node:assert/strict';
import {countdown, dots, pctOf, resetClockAttribute, resetLabel, severity, shortWindowLabel} from '../app/src/themes/dot-matrix/render.js';
import {colorContrast, defaultProviderColors, providerColors, providerIndex} from '../app/src/themes/shared/identity.js';
import {updateUsageClock} from '../app/src/widget-clock.js';

test('an elapsed local reset no longer schedules clock ticks', () => {
  const at = Date.parse('2026-12-08T00:30:00Z');
  const element = {dataset:{resetAt:String(at), resetLocal:''}, firstChild:{data:'00:30', length:5}, setAttribute(key, value) { this[key] = value; }};
  const root = {querySelectorAll: selector => selector.includes('data-reset-at') ? [element] : []};
  assert.equal(updateUsageClock(root, at, true).next, Infinity);
  assert.equal(element.firstChild.data, 'Awaiting refresh');
  assert.equal(element.title, 'Awaiting refresh');
  assert.equal(element['aria-label'], 'Awaiting refresh');
});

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

test('local reset labels name the day only when it is not today', () => {
  const now = new Date(2026, 11, 7, 20, 0);
  const label = (...reset) => resetLabel(new Date(...reset).toISOString(), now.getTime(), true);
  const time = (hour, minute) => new Date(2026, 11, 7, hour, minute)
    .toLocaleTimeString([], {hour: 'numeric', minute: '2-digit'});
  const day = (date, options) => new Date(2026, 11, date).toLocaleDateString([], options);
  assert.equal(label(2026, 11, 7, 23, 59), time(23, 59));
  assert.equal(label(2026, 11, 8, 0, 0), `${day(8, {weekday: 'short'})} ${time(0, 0)}`);
  assert.equal(label(2026, 11, 13, 23, 59), `${day(13, {weekday: 'short'})} ${time(23, 59)}`);
  assert.equal(label(2026, 11, 14, 9, 5), `${day(14, {month: 'short', day: 'numeric'})} ${time(9, 5)}`);
  assert.equal(label(2026, 11, 7, 20, 0), 'Awaiting refresh');
  for (const value of [null, undefined, 'invalid date']) assert.equal(resetLabel(value, now.getTime(), true), 'RESET UNKNOWN');
  assert.equal(resetLabel(new Date(2026, 11, 7, 21, 5), now.getTime()), '1h 5m');
});

test('local reset explanations distinguish the repeated hour in Warsaw', t => {
  const previous = process.env.TZ;
  t.after(() => { if (previous === undefined) delete process.env.TZ; else process.env.TZ = previous; });
  process.env.TZ = 'Europe/Warsaw';
  const now = Date.parse('2026-10-25T00:00:00Z');
  const first = Date.parse('2026-10-25T00:30:00Z');
  const second = Date.parse('2026-10-25T01:30:00Z');
  assert.equal(resetLabel(first, now, true), resetLabel(second, now, true));
  assert.match(resetClockAttribute(first, now, true), /title="[^"]*GMT\+2"/);
  assert.match(resetClockAttribute(second, now, true), /title="[^"]*GMT\+1"/);
  assert.doesNotMatch(resetClockAttribute(first, now, false), /title=/);
  assert.equal(resetLabel(first, now, false), '0h 30m');
  assert.equal(resetLabel(second, now, false), '1h 30m');
});
