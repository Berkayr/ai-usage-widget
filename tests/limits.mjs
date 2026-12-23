import { test } from 'node:test';
import assert from 'node:assert/strict';
import { expiryCountdown, expiryLevel, nextExpiryLevelChange, limitKey, applyLimits, normalizeLimitVisibility, providerPools, resetCreditExpiryList, resetCreditKey, soonestResetCreditExpiry, visibleLimitMeters } from '../app/src/limits.js';
import { orderedProviders, featuredProvider } from '../app/src/provider-layout.js';
import { widgetProviders } from '../app/src/sizing.js';
import { providerIndex } from '../app/src/themes/shared/identity.js';
import { aggregateHistory } from '../app/src/history.js';
import { createRenderer } from '../app/src/themes/shared/render.js';
import { renderRound } from '../app/src/themes/shared/round.js';
import { limitsMarkup } from '../app/src/themes/shared/all-limits.js';
import { allLimitsSnapshot } from '../docs/tools/all-limits-fixture.mjs';

function deepFreeze(value) {
  if (!value || typeof value !== 'object') return value;
  Object.freeze(value);
  for (const child of Object.values(value)) deepFreeze(child);
  return value;
}

const makeSnapshot = () => deepFreeze([
  {
    id: 'claude',
    label: 'Claude Code',
    plan: 'Synthetic Pro',
    state: 'OK',
    stale: false,
    captured_at: '2026-11-01T11:58:00Z',
    windows: [
      { id: 'five_hour', label: '5 hour', kind: 'session', used_percent: 30 },
      { id: 'seven_day', label: '7 day', kind: 'weekly', used_percent: 55 },
      { id: 'claude-extra', label: 'Extra preview', kind: 'other', used_percent: 18, hidden_by_default: true },
      { id: 'limit-weekly_scoped-fable', label: 'Fable · weekly', kind: 'weekly', used_percent: 42, hidden_by_default: true, pool: { id: 'fable', label: 'Fable' } },
    ],
    meters: [{ id: 'm1', label: 'Balance', unit: 'USD', remaining: 10 }],
    history: {
      scope: 'local',
      daily: [{ date: '2026-11-01', tokens: 250000 }],
    },
  },
  {
    id: 'gemini',
    label: 'Google Gemini',
    plan: 'Synthetic Advanced',
    state: 'STALE',
    stale: true,
    captured_at: '2026-11-01T11:45:00Z',
    windows: [
      { id: 'gemini-5h', label: 'Gemini Models · 5h', kind: 'session', used_percent: 12 },
      { id: 'gemini-weekly', label: 'Gemini Models · weekly', kind: 'weekly', used_percent: 28 },
      { id: '3p-5h', label: 'Claude and GPT models · 5h', kind: 'session', used_percent: 19, hidden_by_default: true, pool: { id: 'claude-and-gpt-models', label: 'Claude and GPT models' } },
      { id: '3p-weekly', label: 'Claude and GPT models · weekly', kind: 'weekly', used_percent: 64, hidden_by_default: true, pool: { id: 'claude-and-gpt-models', label: 'Claude and GPT models' } },
      { id: 'null-3p', label: 'Claude and GPT models · reserve', kind: 'other', used_percent: null, hidden_by_default: true, pool: { id: 'claude-and-gpt-models', label: 'Claude and GPT models' } },
    ],
    meters: [],
  },
  {
    id: 'deepseek',
    label: 'DeepSeek API',
    plan: null,
    state: 'AUTH_REQUIRED',
    stale: false,
    windows: [],
    meters: [],
  },
]);

test('limitKey normalizes missing pool to main and uses pool id', () => {
  assert.equal(limitKey('gemini', { id: 'gemini-5h' }), 'gemini/main');
  assert.equal(limitKey('gemini', {}), 'gemini/main');
  assert.equal(limitKey('gemini', null), 'gemini/main');
  assert.equal(limitKey('gemini', { pool: { id: 'claude-and-gpt-models', label: 'Claude and GPT models' } }), 'gemini/claude-and-gpt-models');
  assert.equal(limitKey('claude', { pool: { id: 'fable', label: 'Fable' } }), 'claude/fable');
});

test('automatic defaults never mutate input and keep hidden pools/extra windows hidden', () => {
  const input = makeSnapshot();
  const result = applyLimits(input, {});
  assert.deepEqual(result.map(p => p.id), ['claude', 'gemini', 'deepseek']);
  assert.deepEqual(result[0].windows.map(w => w.id), ['five_hour', 'seven_day']);
  assert.deepEqual(result[1].windows.map(w => w.id), ['gemini-5h', 'gemini-weekly']);
  assert.deepEqual(result[2].windows, []);
});

test('malformed snapshot windows leave valid quota visible in Settings and the widget', () => {
  const session = { id: 'session', used_percent: 0 };
  const extra = { id: 'extra', used_percent: 45, pool: { id: 'extra', label: 'Extra' } };
  const provider = deepFreeze({
    id: 'gemini',
    windows: [null, session, 'obsolete', [], extra],
  });
  assert.deepEqual(providerPools(provider).map(pool => pool.windows), [[session], [extra]]);
  assert.deepEqual(applyLimits([provider])[0].windows, [session, extra]);
  assert.deepEqual(
    applyLimits([provider], { separatePools: true }).map(card => card.windows),
    [[session], [extra]],
  );
});

test('unknown pool appears automatically when visible by default or when showExtraWindows is on', () => {
  const providers = deepFreeze([{
    id: 'gemini',
    label: 'Google Gemini',
    state: 'OK',
    windows: [
      { id: 'gm-5h', label: '5h', kind: 'session', used_percent: 10 },
      { id: 'quantum-hidden', label: 'Quantum · weekly', kind: 'weekly', used_percent: 45, hidden_by_default: true, pool: { id: 'quantum', label: 'Quantum' } },
      { id: 'open-pool', label: 'Open · weekly', kind: 'weekly', used_percent: 22, pool: { id: 'open-tier', label: 'Open tier' } },
    ],
  }]);
  const autoOff = applyLimits(providers, { showExtraWindows: false });
  assert.deepEqual(autoOff[0].windows.map(w => w.id), ['gm-5h', 'open-pool']);

  const everythingOn = applyLimits(providers, { showExtraWindows: true });
  assert.deepEqual(everythingOn[0].windows.map(w => w.id), ['gm-5h', 'quantum-hidden', 'open-pool']);
  assert.equal(everythingOn[0].windows[1].hidden_by_default, undefined);

  const explicitHideWins = applyLimits(providers, { showExtraWindows: true, limitVisibility: { 'gemini/quantum': false } });
  assert.deepEqual(explicitHideWins[0].windows.map(w => w.id), ['gm-5h', 'open-pool']);
});

test('only-Antigravity-everything shows chosen Gemini pools with hidden_by_default cleared while keeping Claude extras hidden', () => {
  const input = makeSnapshot();
  const result = applyLimits(input, {
    showExtraWindows: false,
    limitVisibility: { 'gemini/claude-and-gpt-models': true },
  });
  assert.deepEqual(result[0].windows.map(w => w.id), ['five_hour', 'seven_day']);
  assert.deepEqual(result[1].windows.map(w => w.id), ['gemini-5h', 'gemini-weekly', '3p-5h', '3p-weekly']);
  assert.ok(result[1].windows.every(w => !w.hidden_by_default));
});

test('everything-on reveals main extra windows and non-main pools while keeping null used_percent hidden', () => {
  const input = deepFreeze([
    ...makeSnapshot().slice(0, 2),
    {
      id: 'codex',
      label: 'Codex',
      state: 'OK',
      windows: [
        { id: 'primary', label: '5 hour', kind: 'session', used_percent: 14 },
        { id: 'credits', label: 'Credits', kind: 'other', used_percent: null, hidden_by_default: true },
      ],
    },
  ]);
  const result = applyLimits(input, { showExtraWindows: true });
  assert.deepEqual(result[0].windows.map(w => w.id), ['five_hour', 'seven_day', 'claude-extra', 'limit-weekly_scoped-fable']);
  assert.deepEqual(result[1].windows.map(w => w.id), ['gemini-5h', 'gemini-weekly', '3p-5h', '3p-weekly']);
  assert.deepEqual(result[2].windows.map(w => w.id), ['primary']);
});

test('main hidden keeps only non-main pool or omits base card only when separate cards exist, and never drops error providers', () => {
  const input = makeSnapshot();
  const combined = applyLimits(input, {
    limitVisibility: { 'gemini/main': false, 'gemini/claude-and-gpt-models': true },
    separatePools: false,
  });
  assert.deepEqual(combined.map(p => p.id), ['claude', 'gemini', 'deepseek']);
  assert.deepEqual(combined[1].windows.map(w => w.id), ['3p-5h', '3p-weekly']);

  const separated = applyLimits(input, {
    limitVisibility: { 'gemini/main': false, 'gemini/claude-and-gpt-models': true, 'deepseek/main': false },
    separatePools: true,
  });
  assert.deepEqual(separated.map(p => p.id), ['claude', 'gemini~claude-and-gpt-models', 'deepseek']);
  const derived = separated[1];
  assert.equal(derived.baseId, 'gemini');
  assert.equal(derived.label, 'Claude and GPT models');
  assert.equal(derived.state, 'STALE');
  assert.equal(derived.stale, true);
  assert.equal(derived.plan, 'Synthetic Advanced');
  assert.equal(derived.captured_at, '2026-11-01T11:45:00Z');
  assert.deepEqual(derived.windows.map(w => w.label), ['5h', 'weekly']);
  assert.deepEqual(derived.meters, []);
  assert.equal(derived.history, undefined);

  const mainHiddenWithoutSeparate = applyLimits(input, {
    limitVisibility: { 'gemini/main': false },
    separatePools: true,
  });
  assert.deepEqual(mainHiddenWithoutSeparate.map(p => p.id), ['claude', 'gemini', 'deepseek']);
  assert.deepEqual(mainHiddenWithoutSeparate[1].windows, []);
});

test('separatePools places derived cards right after base and integrates with order, featured, round selection, and identity', () => {
  const input = makeSnapshot();
  const settings = {
    showExtraWindows: true,
    separatePools: true,
    providerOrder: ['gemini', 'claude', 'deepseek'],
  };
  const limited = applyLimits(input, settings);
  assert.deepEqual(limited.map(p => p.id), ['claude', 'claude~fable', 'gemini', 'gemini~claude-and-gpt-models', 'deepseek']);
  assert.equal(limited[1].history, undefined);
  assert.deepEqual(limited[1].meters, []);
  assert.equal(limited[0].meters.length, 1);

  const ordered = orderedProviders(limited, settings);
  assert.deepEqual(ordered.map(p => p.id), ['gemini', 'gemini~claude-and-gpt-models', 'claude', 'claude~fable', 'deepseek']);
  assert.equal(featuredProvider(ordered, { featuredProvider: 'auto' }).id, 'gemini~claude-and-gpt-models');
  assert.equal(featuredProvider(ordered, { featuredProvider: 'claude~fable' }).id, 'claude~fable');
  assert.deepEqual(widgetProviders(ordered, ['claude~fable', 'gemini~claude-and-gpt-models']).map(p => p.id), ['gemini~claude-and-gpt-models', 'claude~fable']);
  assert.equal(providerIndex(ordered[1], 9), providerIndex({ id: 'gemini' }, 0));
  assert.equal(providerIndex(ordered[3], 9), providerIndex({ id: 'claude' }, 0));
});

test('history totals stay on original providers even when separatePools is on or main pool is hidden', () => {
  const now = new Date('2026-11-01T12:00:00Z');
  const input = makeSnapshot();
  const baseline = aggregateHistory(input, 7, now);

  const withSeparate = applyLimits(input, { showExtraWindows: true, separatePools: true });
  assert.deepEqual(aggregateHistory(withSeparate, 7, now).daily.map(d => d.tokens), baseline.daily.map(d => d.tokens));

  const mainHidden = applyLimits(input, {
    limitVisibility: { 'claude/main': false, 'claude/fable': true },
    separatePools: true,
  });
  assert.deepEqual(mainHidden.map(p => p.id), ['claude~fable', 'gemini', 'deepseek']);
  assert.equal(mainHidden[0].history, undefined);
  // Passing original providers to history preserves totals when base card is omitted.
  const preserved = aggregateHistory(input, 7, now);
  assert.equal(preserved.daily.at(-1).tokens, 250000);
});

test('limit visibility accepts only bounded, boolean entries and counts valid settings toward its cap', () => {
  assert.deepEqual(normalizeLimitVisibility({ 'gemini/main': false, 'claude/fable': true, bad: 'yes', n: 1, nil: null, '': true }), {
    'gemini/main': false,
    'claude/fable': true,
  });
  const longKey = 'claude/' + 'a'.repeat(121);
  const valid = Object.fromEntries(Array.from({length:255}, (_, i) => [`claude/pool-${i}`, i % 2 === 0]));
  assert.deepEqual(normalizeLimitVisibility({
    [`${longKey}a`]:true, 'claude/pool\n':true, [longKey]:false, ...valid, 'claude/overflow':true,
  }), {[longKey]:false, ...valid});
  assert.deepEqual(normalizeLimitVisibility([true, false]), {});
});

test('ring and round renderers list more than four windows without dropping limits', () => {
  globalThis.document = { documentElement: { dataset: { dotCount: '20', shape: 'landscape' } }, querySelector: () => ({ clientWidth: 340 }) };
  globalThis.getComputedStyle = () => ({ fontSize: '16px' });
  const fiveWindows = applyLimits([{
    id: 'gemini',
    label: 'Google Gemini',
    state: 'OK',
    windows: [
      { id: 'w1', label: '5h', kind: 'session', used_percent: 10 },
      { id: 'w2', label: 'weekly', kind: 'weekly', used_percent: 20 },
      { id: 'w3', label: 'Pool A · 5h', kind: 'session', used_percent: 31, hidden_by_default: true, pool: { id: 'pool-a', label: 'Pool A' } },
      { id: 'w4', label: 'Pool A · weekly', kind: 'weekly', used_percent: 41, hidden_by_default: true, pool: { id: 'pool-a', label: 'Pool A' } },
      { id: 'w5', label: 'Pool B · weekly', kind: 'weekly', used_percent: 52, hidden_by_default: true, pool: { id: 'pool-b', label: 'Pool B' } },
    ],
  }], { showExtraWindows: true, separatePools: false });

  const ringRoot = { innerHTML: '' };
  createRenderer('circular-rings')(ringRoot, { providers: fiveWindows }, { showExtraWindows: true });
  assert.equal((ringRoot.innerHTML.match(/class="ring-track"/g) || []).length, 4);
  assert.equal((ringRoot.innerHTML.match(/class="quota-window"/g) || []).length, 5);
  assert.match(ringRoot.innerHTML, /Pool B · Weekly 52%/);

  const circleRoot = { innerHTML: '' };
  renderRound(circleRoot, { providers: fiveWindows }, { shape: 'circle', theme: 'circular-rings', featuredProvider: 'gemini', colorMode: 'calm' });
  assert.equal((circleRoot.innerHTML.match(/class="dial-track"/g) || []).length, 4);
  assert.match(circleRoot.innerHTML, /class="dial-weekly">Weekly 20%</);
});

test('disabled all limits renders identical bytes with legacy or projected snapshots', () => {
  globalThis.document ??= {documentElement: {dataset: {dotCount: '20'}}, querySelector: () => ({clientWidth: 340})};
  globalThis.getComputedStyle ??= () => ({fontSize: '16px'});
  const providers = makeSnapshot();
  const projected = providers.map(provider => ({
    ...provider,
    limit_meters: [{id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits', remaining: 0, primary: false}],
  }));
  for (const shape of ['portrait', 'landscape', 'square', 'strip', 'circle', 'pill']) {
    document.documentElement.dataset.shape = shape;
    const markup = (records, settings) => {
      const root = {innerHTML: ''};
      const snapshot = {providers: applyLimits(records, settings)};
      if (shape === 'circle' || shape === 'pill') renderRound(root, snapshot, {shape, theme: 'system'});
      else createRenderer('system')(root, snapshot, settings);
      return Buffer.from(root.innerHTML);
    };
    assert.deepEqual(markup(projected, {showExtraWindows: false}), markup(providers, {}), shape);
  }
});

test('all limits reads projected extras once, honors Hide and Show, and falls back to v1 arrays', () => {
  const [claude, gemini] = makeSnapshot();
  const credits = {id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits', remaining: 0, primary: false};
  const projected = [{...claude, limit_meters: [credits]}, {...gemini, limit_meters: [null]}];
  const labels = (providers, settings) => visibleLimitMeters(providers, settings)
    .flatMap(g => g.pools.flatMap(p => p.meters.map(m => m.label)));
  assert.deepEqual(labels(projected, {showExtraWindows: true, limitVisibility: {'claude/main': false}}),
    ['Gemini Models · 5h', 'Gemini Models · weekly', 'Claude and GPT models · 5h', 'Claude and GPT models · weekly']);
  assert.deepEqual(labels(projected, {showExtraWindows: false, limitVisibility: {'claude/main': true},
    shape: 'circle', widgetProviders: ['claude']}), ['Reset credits']);
  const settings = {shape: 'pill', showExtraWindows: true, separatePools: true, widgetProviders: ['claude~fable']};
  assert.deepEqual(labels([claude], settings), ['Fable · weekly']);
  assert.deepEqual(labels([claude], {...settings, hiddenProviders: ['claude~fable']}), []);
  assert.equal(visibleLimitMeters(projected, {showExtraWindows: true})[0].pools[0].meters[0].remaining, 0);
});

test('portrait all limits follows the main cards after switching from circle', () => {
  const [claude] = makeSnapshot();
  const providers = [claude, {id: 'codex', state: 'OK', windows: [
    {id: 'primary', label: '5 hour', kind: 'session', used_percent: 20},
  ]}];
  const circle = {shape: 'circle', widgetProviders: ['claude'], showExtraWindows: true};
  const panelIds = settings => visibleLimitMeters(providers, settings).map(group => group.provider.id);
  assert.deepEqual(panelIds(circle), ['claude']);

  const portrait = {...circle, shape: 'portrait'};
  const cards = orderedProviders(applyLimits(providers, {...portrait, showExtraWindows: false}), portrait);
  assert.deepEqual(cards.map(provider => provider.id), ['claude', 'codex']);
  assert.deepEqual(panelIds(portrait), cards.map(provider => provider.id));
});

test('the All limits preview preserves Codex reset times in projected meters', () => {
  const now = Date.parse('2026-11-30T10:00:00Z');
  const codex = allLimitsSnapshot(now).providers.find(provider => provider.id === 'codex');
  const meters = codex.limit_meters.filter(meter => meter.unit === '%');
  assert.equal(meters.length, codex.windows.length);
  for (const window of codex.windows) {
    const expected = new Date(now + window.resets_in_minutes * 60000).toISOString();
    assert.equal(window.resets_at, expected, window.id);
    assert.equal(meters.find(meter => meter.source_window_id === window.id)?.resets_at, expected, window.id);
  }
  const groups = visibleLimitMeters([codex], {showExtraWindows: true});
  const html = limitsMarkup(groups, now);
  assert.ok(html.includes('<strong>5-hour</strong>'));
  assert.match(html, /<time datetime="[^"]+" title="[^"]+">3h 28m<\/time>/);
  assert.doesNotMatch(html, /Reset time unavailable/);
});

test('Codex reset credits show an exact count and the next reported expiry', () => {
  const now = Date.parse('2026-11-30T10:00:00Z');
  const first = '2026-12-01T10:00:00.000Z', second = '2026-12-02T10:00:00.000Z';
  const codex = {id: 'codex', label: 'OpenAI Codex', state: 'OK',
    windows: [{id: 'primary', label: '5 hour', used_percent: 20}]};
  const credit = {id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits',
    remaining: 3, primary: false, expires_at: first, credit_expiries: [second, first, null, 'invalid']};
  const markup = (record, time = now, overrides = {}) => limitsMarkup(
    visibleLimitMeters([record], {showExtraWindows: true, ...overrides}), time);
  const reported = {...codex, limit_meters: [credit]};
  assert.match(markup(reported), /<h3>OpenAI Codex<\/h3>.*<strong>Reset credits: 3<\/strong>/);
  assert.match(markup(reported), new RegExp(`datetime="${first}">Next reported expiry`));
  assert.doesNotMatch(markup(reported), /3 credits remaining/);
  assert.doesNotMatch(markup(reported), /all-limits-grant/);
  assert.ok(markup(reported, Date.parse(first)).includes(`datetime="${second}"`));
  assert.doesNotMatch(markup(reported, Date.parse(second)), /Next reported expiry/);
  assert.ok(markup({...codex, limit_meters: [{...credit, credit_expiries: undefined}]}).includes(`datetime="${first}"`));
  assert.match(markup({...codex, limit_meters: [{...credit, remaining: 0, expires_at: null, credit_expiries: []}]}),
    /<strong>Reset credits: 0<\/strong>/);
  assert.doesNotMatch(markup(codex), /Reset credits/);
  assert.doesNotMatch(markup(reported, now, {limitVisibility: {'codex/main': false}}), /Reset credits/);
});

test('Claude reset grants render grant sub-lines with escaped labels and leave Codex unchanged', () => {
  const now = Date.parse('2026-12-06T10:00:00Z');
  const ends1 = '2026-12-10T22:00:00+00:00', ends2 = '2027-03-09T07:59:00+00:00';
  const claude = {
    id: 'claude', label: 'Claude Code', state: 'OK',
    windows: [{id: 'five_hour', label: '5 hour', used_percent: 25}],
    limit_meters: [{
      id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits',
      remaining: 1, primary: false,
      expires_at: ends2, credit_expiries: [ends2],
      grants: [
        {label: 'One full limit reset (November 2026)', left: 0, total: 1, ends_at: ends1, usable_now: false},
        {label: 'New <launch> reset', left: 1, total: 1, ends_at: ends2, usable_now: true},
      ],
    }],
  };
  const html = limitsMarkup(visibleLimitMeters([claude], {showExtraWindows: true}), now);
  assert.match(html, /<h3>Claude Code<\/h3>.*<strong>Reset credits: 1<\/strong>/);
  assert.match(html, /<span class="all-limits-grant">One full limit reset \(November 2026\) · 0\/1 · until /);
  assert.match(html, /<span class="all-limits-grant">New &lt;launch&gt; reset · 1\/1 · until /);
  assert.doesNotMatch(html, /<launch>/);
});

test('the reset-credit card badges preserve zero and yield to a provider status', () => {
  const codex = {id: 'codex', state: 'OK', windows: []};
  const claude = {id: 'claude', state: 'OK', windows: []};
  const markup = (record, resetCredits) => {
    const root = {innerHTML: ''};
    createRenderer('system')(root, {providers: [record]}, {resetCredits});
    return root.innerHTML;
  };
  assert.match(markup(codex, 0), /class="plan reset-credit-badge">Reset credits: 0<\/span>/);
  assert.doesNotMatch(markup(codex), /reset-credit-badge/);
  assert.doesNotMatch(markup({...codex, state: 'STALE'}, 3), /reset-credit-badge/);
  assert.doesNotMatch(markup({...codex, id: 'claude'}, 3), /reset-credit-badge/);
  assert.match(markup(claude, {claude: 1, codex: 3}), /class="plan reset-credit-badge">Reset credits: 1<\/span>/);
  assert.match(markup(codex, {claude: 1, codex: 3}), /class="plan reset-credit-badge">Reset credits: 3<\/span>/);
  assert.match(markup(claude, {claude: 0}), /class="plan reset-credit-badge">Reset credits: 0<\/span>/);
  assert.doesNotMatch(markup({...claude, state: 'STALE'}, {claude: 1}), /reset-credit-badge/);
  assert.match(markup({...codex, id: 'gemini'}, {gemini: 2}), /class="plan reset-credit-badge">Reset credits: 2<\/span>/);
  assert.doesNotMatch(markup({...codex, id: 'gemini'}, 3), /reset-credit-badge/);
});

test('expiryLevel classifies boundaries for danger (<7d), warn (<14d), normal (>=14d), and past', () => {
  const now = Date.parse('2026-12-06T00:00:00Z');
  const hour = 3600 * 1000;
  const day = 24 * hour;
  const iso = ms => new Date(now + ms).toISOString();
  assert.equal(expiryLevel(iso(6 * day + 23 * hour), now), 'danger');
  assert.equal(expiryLevel(iso(7 * day), now), 'warn');
  assert.equal(expiryLevel(iso(13 * day + 23 * hour), now), 'warn');
  assert.equal(expiryLevel(iso(14 * day), now), null);
  assert.equal(expiryLevel(iso(-1000), now), null);
  assert.equal(expiryLevel(iso(0), now), null);
  assert.equal(expiryLevel(null, now), null);
  assert.equal(expiryLevel('invalid', now), null);
  assert.equal(expiryCountdown(iso(9 * day + 2 * hour), now), 'expires in 9d');
  assert.equal(expiryCountdown(iso(3 * day + 4 * hour), now), 'expires in 3d 4h');
});

test('resetCreditExpiryList groups equal grants and lists only the nearest plus expiries within 14 days', () => {
  const now = Date.parse('2026-12-06T00:00:00Z');
  const day = 24 * 3600 * 1000;
  const at = days => new Date(now + days * day).toISOString();
  const meter = dates => ({remaining: dates.length, credit_expiries: dates});
  assert.deepEqual(resetCreditExpiryList(meter([at(6), at(20)]), now), [
    {at: at(6), count: 1, level: 'danger'},
  ]);
  assert.deepEqual(resetCreditExpiryList(meter([at(2), at(9), at(40)]), now), [
    {at: at(2), count: 1, level: 'danger'}, {at: at(9), count: 1, level: 'warn'},
  ]);
  assert.deepEqual(resetCreditExpiryList({expires_at: at(2), credit_expiries: [at(2)]}, now), [
    {at: at(2), count: 1, level: 'danger'},
  ]);
  assert.deepEqual(resetCreditExpiryList({grants: [
    {left: 1, ends_at: at(93)}, {left: 1, ends_at: at(93)}, {left: 0, ends_at: at(2)},
  ]}, now), [{at: at(93), count: 2, level: null}]);
  assert.deepEqual(resetCreditExpiryList(meter([at(-1), at(0)]), now), []);
});

test('reset credit expiries sum active rights sharing an instant', () => {
  const now = Date.parse('2026-12-06T00:00:00Z');
  const at = '2026-12-11T00:00:00Z';
  const meter = {grants: [
    {left: 2, ends_at: at, paused: false, usable_now: false},
    {left: 1, ends_at: '2026-12-11T01:00:00+01:00', paused: false},
    {left: 0, ends_at: at, paused: false},
  ]};
  assert.deepEqual(resetCreditExpiryList(meter, now), [{at, count: 3, level: 'danger'}]);
});

test('paused grants do not set the earliest expiry or add to grouped counts', () => {
  const now = Date.parse('2026-12-06T00:00:00Z');
  const active = {left: 1, ends_at: '2026-12-15T00:00:00Z', usable_now: false};
  const paused = {left: 2, ends_at: '2026-12-08T00:00:00Z', paused: true};
  const meter = {grants: [paused, active, {...paused, ends_at: active.ends_at}]};
  assert.equal(soonestResetCreditExpiry(meter, now), active.ends_at);
  assert.deepEqual(resetCreditExpiryList(meter, now), [{at: active.ends_at, count: 1, level: 'warn'}]);
  assert.equal(soonestResetCreditExpiry({grants: [paused]}, now), null);
  assert.deepEqual(resetCreditExpiryList({grants: [paused]}, now), []);
});

test('render.js badge carries data-expiry for 5-day (danger) and 10-day (warn) grants', () => {
  const now = Date.parse('2026-12-06T00:00:00Z');
  const day = 24 * 3600 * 1000;
  const fiveDays = new Date(now + 5 * day).toISOString();
  const tenDays = new Date(now + 10 * day).toISOString();
  const twentyDays = new Date(now + 20 * day).toISOString();
  const makeClaude = grants => ({
    id: 'claude', state: 'OK', windows: [],
    limit_meters: [{
      id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits',
      remaining: 1, primary: false, grants,
    }],
  });
  const render = (record, resetCredits) => {
    const root = {innerHTML: ''};
    createRenderer('system')(root, {providers: [record]}, {resetCredits, now});
    return root.innerHTML;
  };
  const claude5 = makeClaude([
    {label: 'Used grant', left: 0, total: 1, ends_at: new Date(now + day).toISOString(), usable_now: false},
    {label: 'Active 5d', left: 1, total: 1, ends_at: fiveDays, usable_now: true},
  ]);
  const claude10 = makeClaude([
    {label: 'Active 10d', left: 1, total: 1, ends_at: tenDays, usable_now: true},
  ]);
  const claude20 = makeClaude([
    {label: 'Active 20d', left: 1, total: 1, ends_at: twentyDays, usable_now: true},
  ]);
  assert.match(
    render(claude5, {claude: {remaining: 1, expiresAt: soonestResetCreditExpiry(claude5.limit_meters[0], now)}}),
    /class="plan reset-credit-badge" data-expiry="danger">Reset credits: 1<\/span>/,
  );
  assert.match(
    render(claude10, {claude: {remaining: 1, expiresAt: soonestResetCreditExpiry(claude10.limit_meters[0], now)}}),
    /class="plan reset-credit-badge" data-expiry="warn">Reset credits: 1<\/span>/,
  );
  assert.match(
    render(claude20, {claude: {remaining: 1, expiresAt: soonestResetCreditExpiry(claude20.limit_meters[0], now)}}),
    /class="plan reset-credit-badge">Reset credits: 1<\/span>/,
  );
  const codex5 = {
    id: 'codex', state: 'OK', windows: [],
    limit_meters: [{
      id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits',
      remaining: 2, primary: false, expires_at: fiveDays, credit_expiries: [fiveDays, tenDays],
    }],
  };
  assert.match(
    render(codex5, {codex: {remaining: 2, expiresAt: soonestResetCreditExpiry(codex5.limit_meters[0], now)}}),
    /class="plan reset-credit-badge" data-expiry="danger">Reset credits: 2<\/span>/,
  );
});

test('all-limits colours meter row and each grant line by its own ends_at', () => {
  const now = Date.parse('2026-12-06T00:00:00Z');
  const day = 24 * 3600 * 1000;
  const in5d = new Date(now + 5 * day).toISOString();
  const in10d = new Date(now + 10 * day).toISOString();
  const in30d = new Date(now + 30 * day).toISOString();
  const claude = {
    id: 'claude', label: 'Claude Code', state: 'OK',
    windows: [{id: 'five_hour', label: '5 hour', used_percent: 25}],
    limit_meters: [{
      id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits',
      remaining: 3, primary: false, expires_at: in5d, credit_expiries: [in5d, in10d, in30d],
      grants: [
        {label: 'Danger grant', left: 1, total: 1, ends_at: in5d, usable_now: true},
        {label: 'Warn grant', left: 1, total: 1, ends_at: in10d, usable_now: true},
        {label: 'Normal grant', left: 1, total: 1, ends_at: in30d, usable_now: true},
      ],
    }],
  };
  const html = limitsMarkup(visibleLimitMeters([claude], {showExtraWindows: true}), now);
  assert.match(html, /class="all-limits-row-top" data-expiry="danger"><strong>Reset credits: 3<\/strong>/);
  assert.match(html, /class="all-limits-grant" data-expiry="danger">Danger grant · 1\/1 · until .* \(expires in 5d\)<\/span>/);
  assert.match(html, /class="all-limits-grant" data-expiry="warn">Warn grant · 1\/1 · until .* \(expires in 10d\)<\/span>/);
  assert.match(html, /class="all-limits-grant">Normal grant · 1\/1 · until .* \(expires in 30d\)<\/span>/);
});

test('reset-credit card line renders only for Show across card shapes, Hide suppresses badge and line', () => {
  const now = Date.parse('2026-12-06T00:00:00Z');
  const day = 24 * 3600 * 1000;
  const in9d = new Date(now + 9 * day + 2 * 3600 * 1000).toISOString();
  const in3d4h = new Date(now + 3 * day + 4 * 3600 * 1000).toISOString();
  const claude = {
    id: 'claude', label: 'Claude Code', state: 'OK', windows: [],
    limit_meters: [{
      id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits',
      remaining: 1, primary: false, expires_at: in9d,
      grants: [{label: 'Promo', left: 1, total: 1, ends_at: in9d, usable_now: true}],
    }],
  };
  const codex = {
    id: 'codex', label: 'OpenAI Codex', state: 'OK', windows: [],
    limit_meters: [{
      id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits',
      remaining: 2, primary: false, expires_at: in3d4h, credit_expiries: [in3d4h],
    }],
  };
  const render = (provider, settings, resetCredits) => {
    const root = {innerHTML: ''};
    createRenderer('system')(root, {providers: [provider]}, {settings, resetCredits, now});
    return root.innerHTML;
  };
  // Automatic: badge only, no bottom line.
  const autoHtml = render(claude, {shape: 'portrait', limitVisibility: {}}, {claude: {remaining: 1, expiresAt: in9d}});
  assert.match(autoHtml, /reset-credit-badge" data-expiry="warn"/);
  assert.doesNotMatch(autoHtml, /reset-credit-line/);

  // Show: compact bottom line rendered in portrait, landscape, square; skipped in circle/pill.
  for (const shape of ['portrait', 'landscape', 'square']) {
    const claudeShow = render(claude, {shape, limitVisibility: {[resetCreditKey('claude')]: true}});
    assert.match(claudeShow, /<div class="reset-credit-line">Reset credits 1 · expires in <span data-expiry="warn" data-credit-expiry-at="\d+" data-credit-count="1">9d<\/span><\/div>/, shape);
    const codexShow = render(codex, {shape, limitVisibility: {[resetCreditKey('codex')]: true}});
    assert.match(codexShow, /<div class="reset-credit-line">Reset credits 2 · expires in <span data-expiry="danger" data-credit-expiry-at="\d+" data-credit-count="1">3d 4h<\/span><\/div>/, shape);
  }
  for (const shape of ['circle', 'pill']) {
    const roundShow = render(claude, {shape, limitVisibility: {[resetCreditKey('claude')]: true}});
    assert.doesNotMatch(roundShow, /reset-credit-line/, shape);
  }

  // Hide: neither badge nor line rendered.
  const hideHtml = render(
    claude,
    {shape: 'portrait', limitVisibility: {[resetCreditKey('claude')]: false}},
    {claude: {remaining: 1, expiresAt: in9d}},
  );
  assert.doesNotMatch(hideHtml, /reset-credit-badge/);
  assert.doesNotMatch(hideHtml, /reset-credit-line/);
});

test('reset-credit line lists each near expiry with its own colour and groups duplicates', () => {
  const now = Date.parse('2026-12-06T00:00:00Z');
  const at = days => new Date(now + days * 24 * 3600 * 1000).toISOString();
  const codex = {
    id: 'codex', state: 'OK', windows: [], limit_meters: [{
      id: 'meter/main/reset-credits', remaining: 4, credit_expiries: [at(2), at(2), at(9), at(40)],
    }],
  };
  const root = {innerHTML: ''};
  const changes = [];
  createRenderer('system')(root, {providers: [codex]}, {
    settings: {shape: 'portrait', limitVisibility: {[resetCreditKey('codex')]: true}},
    now, onCreditChange: next => changes.push(next),
  });
  assert.match(root.innerHTML, /Reset credits 4 · <span data-expiry="danger" data-credit-expiry-at="\d+" data-credit-count="2">2× 2d<\/span> · <span data-expiry="warn" data-credit-expiry-at="\d+" data-credit-count="1">9d<\/span>/);
  assert.deepEqual(changes, [Date.parse(at(2)), Date.parse(at(2)) + 1, Date.parse(at(26)) + 1]);
});

test('reset-credit badges wake only at their severity boundaries or expiry', () => {
  const day = 86_400_000;
  const expires = 30 * day;
  assert.equal(nextExpiryLevelChange(expires, 0), 16 * day + 1);
  assert.equal(nextExpiryLevelChange(expires, 16 * day + 1), 23 * day + 1);
  assert.equal(nextExpiryLevelChange(expires, 23 * day + 1), expires);
  assert.equal(nextExpiryLevelChange(expires, expires), Infinity);
  assert.equal(nextExpiryLevelChange(null, 0), Infinity);
});
