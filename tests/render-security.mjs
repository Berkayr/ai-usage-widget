import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readdir, readFile } from 'node:fs/promises';
import { createRenderer } from '../app/src/themes/shared/render.js';
import { escapeHtml, safeState } from '../app/src/themes/shared/safety.js';
import { visibleLimitMeters } from '../app/src/limits.js';
const attack = '\" data-probe=\"injected\"><img src=x onerror=alert(1)>';
assert.equal(safeState(attack), 'SOURCE_UNAVAILABLE');
assert.equal(safeState('ok'), 'OK');
assert.ok(!escapeHtml(attack).includes('<img'));
// The renderers read the responsive meter setting from the host document.
globalThis.document = { documentElement: { dataset: { dotCount: '20' } }, querySelector: () => ({ clientWidth: 340 }) };
globalThis.getComputedStyle = () => ({ fontSize: '16px' });
// Match the registry's */theme.json discovery; a missing renderer must fail.
const themeRoot = new URL('../app/src/themes/', import.meta.url);
const registered = [];
for (const entry of await readdir(themeRoot, {withFileTypes:true})) {
  if (!entry.isDirectory()) continue;
  try {
    const manifest = JSON.parse(await readFile(new URL(`${entry.name}/theme.json`, themeRoot), 'utf8'));
    registered.push({directory:entry.name, id:manifest.id});
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
  }
}
assert.ok(registered.length > 0, 'Theme registry must not be empty');
let count = 0;
for (const entry of registered) {
  assert.equal(entry.id, entry.directory, 'Manifest ID matches renderer directory');
  const { renderSnapshot } = await import(`../app/src/themes/${entry.directory}/render.js`);
  const root = { innerHTML: '' };
  renderSnapshot(root, {providers:[{
    id:attack, label:attack, state:attack, plan:attack,
    windows:[{id:attack, label:attack, kind:attack, used_percent:50, resets_at:attack}],
    meters:[{label:attack, remaining:1, unit:attack}],
  }]});
  assert.ok(!root.innerHTML.includes('<img'), entry.id);
  assert.ok(!root.innerHTML.includes(' data-probe="injected"'), entry.id);
  assert.match(root.innerHTML, /source_unavailable/);
  assert.match(root.innerHTML, /&lt;img/);
  count++;
}
assert.equal(count, registered.length);
console.log(`${count} theme renderers escape hostile snapshot fields and restrict states`);

test('the segmented meter escapes the theme name inside its class attribute', () => {
  const root = { innerHTML: '' };
  createRenderer('preview "quoted" & <label>')(root, {providers: [
    {id: 'claude', state: 'OK', windows: [{kind: 'session', used_percent: 50}]},
  ]});
  assert.match(root.innerHTML, /class="segments preview &quot;quoted&quot; &amp; &lt;label&gt; "/);
});

const {limitsMarkup} = await import('../app/src/themes/shared/all-limits.js');
const details = limitsMarkup([{provider: {label: attack, state: attack}, pools: [{
  id: 'extra', label: attack, meters: [{label: attack + '\ncontinued', unit: attack, used: 0,
    expires_at: new Date(Date.now() + 60000).toISOString(), stale: true}],
}]}]);
assert.ok(!details.includes('<img'));
assert.match(details, /&lt;img[^\n]+continued/);
assert.match(details, /Next reported expiry/);
assert.match(details, /Stale/);

test('All limits shows compact quota labels, bars and relative resets in legacy and projected snapshots', () => {
  const now = Date.parse('2026-11-30T10:00:00Z');
  const sessionReset = new Date(now + 159 * 60000).toISOString();
  const weeklyReset = new Date(now + 38 * 3600000).toISOString();
  const windows = [
    { id: 'five_hour', label: '5 hour', kind: 'session', used_percent: 0, resets_at: sessionReset },
    { id: 'seven_day', label: '7 day', kind: 'weekly', used_percent: 61, resets_at: weeklyReset },
    { id: 'opus', label: 'Opus · weekly', kind: 'weekly', used_percent: 17, estimated: true,
      hidden_by_default: true, pool: {id: 'opus', label: 'Opus'} },
    { id: 'extra', label: 'Fable', raw_label: 'New quota', kind: 'other', used_percent: null,
      resets_at: sessionReset, hidden_by_default: true, pool: {id: 'fable', label: 'Fable'} },
  ];
  const limit_meters = windows.map(w => ({id: w.id, unit: '%', label: w.raw_label || w.label,
    kind: w.kind, used: w.used_percent, limit: 100, primary: !w.hidden_by_default, pool: w.pool,
    estimated: w.estimated, resets_at: w.resets_at}));
  for (const measurements of [{windows}, {limit_meters}]) {
    const provider = {id: 'claude', label: 'Claude Code', state: 'OK', ...measurements};
    const html = limitsMarkup(visibleLimitMeters([provider], {showExtraWindows: true}), now);
    assert.equal(html.match(/Claude Code/g).length, 1);
    assert.doesNotMatch(html, /<h4>Opus<\/h4>|>5 hour<|>7 day</);
    assert.match(html, /<h4>Fable<\/h4>/);
    assert.match(html, /<strong>5-hour<\/strong><b [^>]+>0%<\/b><\/div><span [^>]+--used:0%/);
    assert.match(html, /<strong>Weekly<\/strong><b [^>]+>61%<\/b><\/div><span [^>]+--used:61%/);
    assert.match(html, /<strong>Opus · weekly<\/strong><b [^>]+>~17%<\/b><\/div><span [^>]+--used:17%/);
    assert.match(html, /<strong>New quota<\/strong><\/div><span [^>]+data-severity="unknown"[^>]+>.*Usage unavailable/);
    assert.match(html, /title="Resets [^"]+">2h 39m<\/time>/);
    assert.match(html, /title="Resets [^"]+">1d 14h<\/time>/);
    assert.doesNotMatch(html, />Resets /);
  }
});
