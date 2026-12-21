process.env.TZ = 'UTC';
import assert from 'node:assert/strict';
import test from 'node:test';
import { resetClock } from '../app/src/limits.js';
import { countdown, resetLabel } from '../app/src/themes/dot-matrix/render.js';
import { createRenderer } from '../app/src/themes/shared/render.js';
import { renderRound } from '../app/src/themes/shared/round.js';
import { limitsMarkup } from '../app/src/themes/shared/all-limits.js';
import { updateUsageClock } from '../app/src/widget-clock.js';

globalThis.document ??= {documentElement: {dataset: {dotCount: '20'}}, querySelector: () => ({clientWidth: 340})};
globalThis.getComputedStyle ??= () => ({fontSize: '16px'});
document.documentElement.dataset.shape = 'portrait';

const now = Date.parse('2026-12-07T08:00:10Z'); // Monday
const iso = ms => new Date(ms).toISOString();
const time = ms => new Date(ms).toLocaleTimeString(undefined, {hour: '2-digit', minute: '2-digit'});
const sessionAt = Date.parse('2026-12-07T10:00:00Z');
const weeklyAt = Date.parse('2026-12-08T09:30:00Z');
const snapshot = {providers: [{id: 'claude', state: 'OK', windows: [
  {kind: 'session', used_percent: 36, resets_at: iso(sessionAt)},
  {kind: 'weekly', used_percent: 53, resets_at: iso(weeklyAt)},
]}]};

test('resetClock labels today, tomorrow and later days and rejects past or invalid input', () => {
  assert.equal(resetClock(iso(sessionAt), now), `resets ${time(sessionAt)}`);
  assert.equal(resetClock(iso(weeklyAt), now), `resets tomorrow ${time(weeklyAt)}`);
  const later = Date.parse('2026-12-10T09:30:00Z');
  const label = resetClock(iso(later), now);
  assert.ok(label.endsWith(` ${time(later)}`) && label.startsWith('resets ') && !label.includes('tomorrow'));
  assert.ok(label.includes(new Date(later).toLocaleDateString(undefined, {weekday: 'short'})));
  assert.equal(resetClock(iso(now - 1), now), null);
  assert.equal(resetClock(iso(now), now), null);
  for (const value of ['not a date', '', null, undefined]) assert.equal(resetClock(value, now), null);
});

test('resetLabel falls back to the countdown when the setting is off or the reset passed', () => {
  assert.equal(resetLabel(iso(sessionAt), false, now), countdown(iso(sessionAt), now));
  assert.equal(resetLabel(iso(sessionAt), true, now), `resets ${time(sessionAt)}`);
  assert.equal(resetLabel(iso(now - 1000), true, now), 'Awaiting refresh');
  assert.equal(resetLabel('invalid', true, now), 'RESET UNKNOWN');
});

const resets = html => [...html.matchAll(/class="(?:reset|heading-reset|dial-reset)"[^>]*>([^<]*)</g)].map(match => match[1]);

test('cards, round dials, pills and All limits show the local time only when enabled', () => {
  const draws = {
    card: (root, settings) => createRenderer('system')(root, snapshot, {settings, now}),
    rings: (root, settings) => createRenderer('circular-rings')(root, snapshot, {settings, now}),
    circle: (root, settings) => renderRound(root, snapshot, {shape: 'circle', theme: 'system', featuredProvider: 'claude', ...settings}, now),
    pill: (root, settings) => {
      document.documentElement.dataset.shape = 'pill';
      renderRound(root, snapshot, {shape: 'pill', theme: 'system', ...settings}, now);
      document.documentElement.dataset.shape = 'portrait';
    },
  };
  for (const [name, draw] of Object.entries(draws)) {
    const off = {}, disabled = {}, on = {};
    draw(off, {});
    draw(disabled, {localResetTime: false});
    draw(on, {localResetTime: true});
    assert.equal(off.innerHTML, disabled.innerHTML, `${name}: default matches an explicit false`);
    assert.doesNotMatch(off.innerHTML, /data-reset-local|resets \d|resets tomorrow/, name);
    assert.match(off.innerHTML, /data-reset-at="\d+"[^>]*>1h 59m</, name);
    assert.ok(resets(on.innerHTML).includes(`resets ${time(sessionAt)}`), `${name}: ${resets(on.innerHTML)}`);
    assert.match(on.innerHTML, /data-reset-at="\d+" data-reset-local/, name);
    assert.doesNotMatch(resets(on.innerHTML).join('|'), /1h 59m/, name);
  }
  const card = {};
  createRenderer('system')(card, snapshot, {settings: {localResetTime: true}, now});
  assert.ok(resets(card.innerHTML).includes(`resets tomorrow ${time(weeklyAt)}`));

  const groups = [{provider: {id: 'claude', label: 'Claude', state: 'OK'}, pools: [{id: 'main', label: 'Claude', meters: [
    {id: 'meter/main/session', label: '5-hour', unit: '%', used: 36, resets_at: iso(sessionAt)}]}]}];
  assert.match(limitsMarkup(groups, now), />1h 59m<\/time>/);
  assert.match(limitsMarkup(groups, now, false), />1h 59m<\/time>/);
  assert.match(limitsMarkup(groups, now, true), new RegExp(`>resets ${time(sessionAt)}</time>`));
});

// Fake DOM nodes for the data-reset-at elements of a rendered card.
function clockRoot(html) {
  const elements = [...html.matchAll(/data-reset-at="(\d+)"( data-reset-local)?[^>]*>([^<]*)</g)].map(([, at, local, text]) => ({
    dataset: {resetAt: at}, title: '', firstChild: {data: text, get length() { return this.data.length; }},
    hasAttribute: name => name === 'data-reset-local' && Boolean(local),
  }));
  return {elements, querySelectorAll: selector => selector.includes('data-reset-at') ? elements : []};
}
const labels = root => root.elements.map(element => element.firstChild.data);

test('the in-place clock keeps local labels and rolls them over at midnight and at the reset', () => {
  const html = {};
  createRenderer('system')(html, snapshot, {settings: {localResetTime: true}, now});
  const local = clockRoot(html.innerHTML);
  assert.equal(local.elements.length, 3); // heading and two rows
  const first = updateUsageClock(local, now + 60_000, true);
  assert.ok(labels(local).every(text => text.startsWith('resets ')), labels(local).join('|'));
  assert.equal(first.next, Date.parse('2026-12-07T10:00:00Z'), 'wakes at the reset, not every minute');

  // After midnight the weekly reset is "today" and loses its prefix.
  const afterMidnight = Date.parse('2026-12-08T00:00:30Z');
  updateUsageClock(local, afterMidnight, true);
  assert.equal(labels(local)[2], `resets ${time(weeklyAt)}`);
  assert.equal(labels(local)[0], 'Awaiting refresh');
  assert.equal(updateUsageClock(local, afterMidnight, false).next, weeklyAt);

  // Past the reset the label becomes the standard fallback.
  updateUsageClock(local, weeklyAt + 1000, true);
  assert.deepEqual(new Set(labels(local)), new Set(['Awaiting refresh']));
});

test('before midnight the next wake-up is the day rollover', () => {
  const html = {};
  createRenderer('system')(html, snapshot, {settings: {localResetTime: true}, now: sessionAt + 3_600_000});
  const next = updateUsageClock(clockRoot(html.innerHTML), sessionAt + 3_600_000, false).next;
  assert.equal(next, Date.parse('2026-12-08T00:00:00Z'));
});

test('the in-place clock still counts down when the setting is off', () => {
  const html = {};
  createRenderer('system')(html, snapshot, {settings: {}, now});
  const off = clockRoot(html.innerHTML);
  assert.equal(off.elements.some(element => element.hasAttribute('data-reset-local')), false);
  const {next} = updateUsageClock(off, now + 60_000, true);
  assert.ok(labels(off).includes('1h 58m'));
  assert.ok(next < sessionAt, 'countdowns keep waking every minute');
});
