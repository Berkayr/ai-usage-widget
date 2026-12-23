import test from 'node:test';
import assert from 'node:assert/strict';
import {handleTrayKey, observeTrayHeight, renderTrayPopup} from '../app/src/tray-popup.js';
import {resetExplanation, resetLabel} from '../app/src/themes/dot-matrix/render.js';

const now = Date.parse('2026-12-02T18:34:00Z');
const fixture = () => ({
  generated_at: '2026-12-02T18:34:00Z',
  providers: [
    {id: 'claude', label: 'Claude', plan: 'Pro', state: 'OK', captured_at: '2026-12-02T18:34:00Z', windows: [
      {id: 'session', kind: 'session', used_percent: 38, resets_at: '2026-12-02T22:23:00Z'},
      {id: 'weekly', kind: 'weekly', used_percent: 61},
      {id: 'extra', label: 'Extra usage', kind: 'other', used_percent: 11, hidden_by_default: true},
      {id: 'model', label: 'Weekly', kind: 'weekly', used_percent: 8, pool: {id: 'model', label: 'Model pool'}}
    ]},
    {id: 'codex', label: 'Codex', state: 'OK', captured_at: '2026-12-02T18:34:00Z', windows: [{kind: 'session', used_percent: 12}]},
    {id: 'gemini', label: 'Gemini', state: 'DISABLED'}
  ]
});

test('primary provider shows its session, reset, freshness and optional forecast', () => {
  const snapshot = fixture();
  const render = () => renderTrayPopup(snapshot, {}, undefined, now);
  const html = render();
  assert.match(html, /<h1[^>]*>Claude<\/h1>/);
  assert.match(html, /Pro/);
  assert.match(html, /38% used/);
  assert.match(html, /Current session/);
  assert.match(html, /3h 49m left/);
  assert.match(html, /Resets at /);
  assert.match(html, /Live · /);
  assert.doesNotMatch(html, /tray-forecast/);
  for (const [forecast, expected] of [
    [{will_last: false, minutes_to_limit: 78}, true],
    [{will_last: true, minutes_to_limit: 78}, false],
    [{will_last: false, minutes_to_limit: null}, false],
    [{will_last: false, minutes_to_limit: -1}, false],
    [{will_last: false, minutes_to_limit: '78'}, false],
    [{minutes_to_limit: 78}, false]
  ]) {
    snapshot.providers[0].windows[0].forecast = forecast;
    assert.equal(render().includes('Limit in ~1h 18m'), expected);
  }
});

test('tray shows the local reset day for primary, secondary and other provider limits', () => {
  const snapshot = fixture();
  const weekly = '2026-12-08T22:23:00Z';
  snapshot.providers[0].windows[1].resets_at = weekly;
  snapshot.providers[1].windows[0].resets_at = weekly;
  const expected = `Resets at ${resetLabel(weekly, now, true)}`;
  const explanation = resetExplanation(weekly, now);
  const defaults = renderTrayPopup(snapshot, {}, 'claude', now);
  assert.ok(defaults.includes('6d 3h left'));
  assert.ok(defaults.includes(expected)); // Other provider's primary window.
  const local = renderTrayPopup(snapshot, {localResetTime:true}, 'claude', now);
  assert.equal(local.split(expected).length - 1, 2);
  assert.equal(local.split(`title="${explanation}"`).length - 1, 2);
  assert.doesNotMatch(local, /6d 3h left/);
  const primary = renderTrayPopup(snapshot, {localResetTime:true}, 'codex', now);
  assert.ok(primary.includes(expected));
  assert.ok(primary.includes(`title="${explanation}"`));
});

test('tray uses local time for a visible non-quota meter with a reset', () => {
  const snapshot = fixture();
  const resets_at = '2026-12-08T22:23:00Z';
  snapshot.providers[0].meters = [{id:'requests', label:'Requests', unit:'requests', used:10,
    remaining:90, limit:100, resets_at}];
  const local = renderTrayPopup(snapshot, {localResetTime:true}, 'claude', now);
  assert.ok(local.includes('Requests'));
  assert.ok(local.includes(`Resets at ${resetLabel(resets_at, now, true)}`));
  assert.ok(local.includes(`aria-label="${resetExplanation(resets_at, now)}"`));
  snapshot.providers[0].stale = true;
  const cached = renderTrayPopup(snapshot, {localResetTime:true}, 'claude', now);
  assert.match(cached, /Requests[\s\S]*?<small>Cached/);
  assert.doesNotMatch(cached, /6d 3h left/);
});

test('tray stops advertising a past reset time while awaiting refreshed data', () => {
  const snapshot = fixture();
  const window = snapshot.providers[0].windows[0];
  window.resets_at = new Date(now).toISOString();
  const html = renderTrayPopup(snapshot, {localResetTime:true}, 'claude', now);
  assert.match(html, /Awaiting refresh/);
  assert.doesNotMatch(html, /Resets at /);
  assert.match(html, /Cached/);
});

test('stale, unavailable and unknown numbers are never rendered as actual zero', () => {
  for (const [state, stale, number, minutes, footer] of [
    ['OK', true, 0, 0, 'Cached'],
    ['STALE', false, 0, 0, 'Cached'],
    ['OK', false, 0, 11, 'Cached'],
    ['AUTH_REQUIRED', false, 0, 0, 'Sign-in needed'],
    ['OK', false, null, 0, 'Live']
  ]) {
    const snapshot = fixture();
    Object.assign(snapshot.providers[0], {state, stale});
    snapshot.providers[0].windows[0].used_percent = number;
    const html = renderTrayPopup(snapshot, {}, 'claude', now + minutes * 60000);
    assert.match(html, /aria-label="Usage unknown"/);
    assert.doesNotMatch(html, /[>"]0%/);
    assert.match(html, new RegExp(footer));
  }
  const snapshot = fixture();
  snapshot.providers[0].windows[0].used_percent = 0;
  assert.match(renderTrayPopup(snapshot, {}, 'claude', now), /0% used/);
  assert.match(renderTrayPopup(null, {}, undefined, now), /No provider readings/);
});

test('provider buttons switch the primary and respect provider and pool visibility', () => {
  const snapshot = fixture();
  const initial = renderTrayPopup(snapshot, {}, undefined, now);
  assert.match(initial, /<button[^>]*data-provider="codex"/);
  assert.match(initial, /Model pool · weekly/i);
  assert.doesNotMatch(initial, /Gemini|Extra usage/);
  const switched = renderTrayPopup(snapshot, {}, 'codex', now);
  assert.match(switched, /<h1[^>]*>Codex<\/h1>/);
  assert.match(switched, /12% used/);
  assert.match(switched, /<button[^>]*data-provider="claude"/);
  assert.match(renderTrayPopup(snapshot, {tray:{provider:'codex'}}, undefined, now), /<h1[^>]*>Codex<\/h1>/);
  const filtered = renderTrayPopup(snapshot, {hiddenProviders:['codex'], limitVisibility:{'claude/model':false}, showExtraWindows:true}, undefined, now);
  assert.doesNotMatch(filtered, /Codex|Model pool/);
  assert.match(filtered, /Extra usage/);
});

test('auto prefers fresh Claude over cached Gemini even when the snapshot is recent', () => {
  const generated_at = '2026-12-02T19:07:00Z';
  const claude = {id: 'claude', label: 'Claude', state: 'OK', last_success_at: generated_at,
    windows: [{kind: 'session', used_percent: 21, resets_at: '2026-12-02T22:23:00Z'}]};
  const gemini = {id: 'gemini', label: 'Gemini', state: 'OK', stale: false, captured_at: '2026-12-02T00:03:00Z',
    windows: [{kind: 'session', used_percent: 48, resets_at: '2026-12-02T05:03:00Z'}]};
  const snapshot = {generated_at, providers: [gemini, claude]};
  const render = selected => renderTrayPopup(snapshot, {tray: {provider: 'auto'}}, selected, Date.parse(generated_at));

  assert.match(render(), /<h1[^>]*>Claude<\/h1>/);
  assert.match(render(), /21% used/);
  assert.match(render(), /data-provider="gemini">[\s\S]*?Gemini<small>Cached · 19h ago<\/small>/);
  assert.doesNotMatch(render(), /48%/);
  const selected = render('gemini');
  assert.match(selected, /<h1[^>]*>Gemini<\/h1>/);
  assert.match(selected, /<footer>Cached · 19h ago<\/footer>/);
  assert.match(selected, /Awaiting refresh/);
  assert.doesNotMatch(selected, /48%/);

  gemini.windows[0].resets_at = '2026-12-02T22:23:00Z';
  assert.match(render(), /<h1[^>]*>Claude<\/h1>/);
  delete claude.last_success_at;
  assert.match(render(), /<h1[^>]*>Gemini<\/h1>/);
  assert.match(render('claude'), /<footer>Cached<\/footer>/);
  claude.last_success_at = generated_at;
  gemini.captured_at = generated_at;
  gemini.windows[0].resets_at = generated_at;
  assert.match(render(), /<h1[^>]*>Claude<\/h1>/);
  assert.match(render('gemini'), /<footer>Cached · just now<\/footer>/);
  claude.windows[0].used_percent = null;
  assert.match(render(), /<h1[^>]*>Claude<\/h1>/);
});

test('sparkline needs 14-day history data and follows the History setting', () => {
  const snapshot = fixture();
  const render = settings => renderTrayPopup(snapshot, settings, undefined, now);
  assert.doesNotMatch(render(), /14-day token history/);
  snapshot.providers[0].history = {scope:'account', daily:[{date:'2020-01-01', tokens:304}]};
  assert.doesNotMatch(render(), /14-day token history/);
  snapshot.providers[0].history.daily.push({date:'2026-12-02', tokens:42});
  assert.match(render(), /14-day token history/);
  assert.doesNotMatch(render({historyEnabled:false}), /14-day token history/);
});

test('Escape closes and respects an already handled event', () => {
  let prevented = 0;
  let closed = 0;
  const close = () => closed++;
  for (const event of [{key:'Tab'}, {key:'Enter'}, {key:' '}, {key:'Escape', defaultPrevented:true}, {key:'Escape'}]) {
    handleTrayKey({...event, preventDefault: () => prevented++}, close);
  }
  assert.deepEqual([prevented, closed], [1, 1]);
});

test('Settings renders the widget gear with its accessible button label', () => {
  const html = renderTrayPopup(fixture(), {}, undefined, now);
  assert.match(html, /data-action="settings" aria-label="Settings"[^>]*>\s*<span aria-hidden="true">⚙\uFE0E<\/span>/u);
});

test('tray requests the natural height and updates it when provider rows change', () => {
  const calls = [];
  let observer;
  class MockResizeObserver {
    constructor(update) { this.update = update; observer = this; }
    disconnect() { this.parts = []; }
    observe(part) { this.parts.push(part); }
  }
  const watch = observeTrayHeight(async (...args) => { calls.push(args); }, assert.fail, MockResizeObserver);
  const box = height => ({getBoundingClientRect: () => ({height})});
  const panel = (height, visibleRows, allRows) => ({
    ...box(height),
    querySelector: selector => ({'.tray-content': box(visibleRows), '.tray-rows': box(allRows)})[selector]
  });
  watch(panel(260, 173, 225.4));
  observer.update();
  observer.update();
  watch(panel(313, 226, 528));
  assert.equal(observer.parts.length, 3);
  observer.update();
  watch(panel(248, 161, 161));
  observer.update();
  assert.deepEqual(calls, [
    ['resize_popup', {height: 313}],
    ['resize_popup', {height: 615}],
    ['resize_popup', {height: 248}]
  ]);
});

test('tray treats stale and future-dated quota rows as cached', () => {
  const snapshot = fixture();
  const provider = snapshot.providers[0];
  Object.assign(provider.windows[2], {used_percent:94, stale:true, captured_at:new Date(now - 90 * 60000).toISOString()});
  const settings = {showExtraWindows:true};
  const render = () => renderTrayPopup(snapshot, settings, 'claude', now);
  assert.match(render(), /Extra usage[\s\S]*?Cached · 1h ago/);
  assert.doesNotMatch(render(), /94% used/);
  for (const target of [provider.windows[0], provider, snapshot]) {
    const field = target === snapshot ? 'generated_at' : 'captured_at';
    const original = target[field];
    target[field] = new Date(now + 60000).toISOString();
    assert.doesNotMatch(render(), /<footer>Live/);
    if (original === undefined) delete target[field];
    else target[field] = original;
  }
});

test('tray counts down to the forecast time and follows Show time to limit', () => {
  const snapshot = fixture();
  snapshot.providers[0].windows[0].forecast = {will_last:false, minutes_to_limit:6,
    computed_at:new Date(now).toISOString(), exhausts_at:new Date(now + 6 * 60000).toISOString()};
  assert.match(renderTrayPopup(snapshot, {}, 'claude', now), /Limit in ~6m/);
  assert.match(renderTrayPopup(snapshot, {}, 'claude', now + 5 * 60000), /Limit in ~1m/);
  assert.doesNotMatch(renderTrayPopup(snapshot, {showForecast:false}, 'claude', now), /Limit in/);
});

test('tray automatically switches when the configured provider needs sign-in', () => {
  const snapshot = fixture();
  snapshot.providers[0].state = 'AUTH_REQUIRED';
  const settings = {tray:{provider:'claude'}};
  assert.match(renderTrayPopup(snapshot, settings, undefined, now), /<h1[^>]*>Codex<\/h1>/);
  assert.match(renderTrayPopup(snapshot, settings, 'claude', now), /Sign-in needed/);
});
