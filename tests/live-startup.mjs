import test from 'node:test';
import assert from 'node:assert/strict';
import {createProviderLoader, nextSnapshotAgeChange, providerClockSkew, snapshotOld, startupFailure, usableSnapshot} from '../app/src/live-startup.js';

test('snapshot age only schedules a deadline for a freshness change', () => {
  const now = Date.parse('2026-12-07T08:00:00Z');
  const at = offset => new Date(now + offset).toISOString();
  const fresh = {generated_at: at(0), providers: [{id: 'claude', state: 'OK', captured_at: at(630_000)}]};
  assert.equal(nextSnapshotAgeChange(fresh, now), now + 30_000);
  assert.equal(nextSnapshotAgeChange(fresh, now + 30_000), now + 600_001);
  assert.equal(nextSnapshotAgeChange(fresh, now + 600_001), Infinity);
  assert.equal(nextSnapshotAgeChange({...fresh, generated_at: at(660_000)}, now), now + 60_000);
  assert.equal(nextSnapshotAgeChange(null, now), Infinity);
});

async function injectedFailure(load, snapshot = null) {
  try {
    await load();
    assert.fail('injected startup failure did not reject');
  } catch (error) {
    return startupFailure(error, snapshot);
  }
}

test('live startup failures show persistent error state without sample data', async () => {
  const settingsFailure = await injectedFailure(() => Promise.reject(new Error('settings unavailable')));
  const snapshotFailure = await injectedFailure(async () => {
    await Promise.resolve({});
    throw new Error('snapshot unavailable');
  });
  for (const failure of [settingsFailure, snapshotFailure]) {
    assert.equal(failure.snapshot, null);
    assert.equal(failure.noData, true);
    assert.match(failure.message, /Unable to load quota data/);
  }
});

test('a prior real snapshot survives startup failure', async () => {
  const previous = {generated_at: '2026-11-06T10:00:00Z', providers: [{id: 'fixture-real'}]};
  const failure = await injectedFailure(() => Promise.reject(new Error('startup failed')), previous);
  assert.equal(failure.snapshot, previous);
  assert.equal(failure.noData, false);
});

const snapshot = {generated_at: '2026-11-06T10:00:00Z', providers: [{id: 'codex'}]};

test('malformed snapshots show no data and far-future snapshots are stale', () => {
  for (const broken of [{}, [], {providers: null}, {providers: {}}, {providers: [null, {id: 'codex'}]}]) {
    assert.equal(usableSnapshot(broken), null);
  }
  const now = Date.parse(snapshot.generated_at);
  const available = {...snapshot, providers: [{id: 'codex', state: 'DISABLED'}]};
  assert.equal(usableSnapshot(available), available);
  assert.equal(snapshotOld(available, now), false);
  assert.equal(snapshotOld(available, now + 660_000), true);
  assert.equal(snapshotOld(available, now - 660_000), true);
  assert.equal(snapshotOld({...available, generated_at: 'invalid'}, now), true);
  assert.equal(providerClockSkew({captured_at: available.generated_at}, now), false);
  assert.equal(providerClockSkew({captured_at: available.generated_at}, now - 660_000), true);
  assert.equal(providerClockSkew({last_success_at: available.generated_at}, now - 660_000), true);
});

function element() {
  return {
    hidden: true, children: [], textContent: '',
    replaceChildren(...children) { this.children = children; },
  };
}

function startWidget(loadConfig, {initial = snapshot, mount = () => {}, apply = () => {}} = {}) {
  const onboarding = element(), providers = element(), configError = element(), loading = element();
  providers.hidden = false;
  const state = {snapshot: initial};
  function render() {
    state.rendered = providers.hidden || !onboarding.hidden ? null : state.snapshot;
    state.noData = providers.hidden ? false : !state.snapshot;
  }
  const loadProviders = createProviderLoader({
    onboarding, providers, configError, loading, createElement: element,
    invoke: async command => { if (command === 'get_provider_config') return loadConfig(); },
    mountProviders: mount, applySettings() { apply(); render(); }, redraw: render,
    showToast() {}, isDisposed: () => false,
  });
  const ready = loadProviders();
  return {ready, state, onboarding, providers, configError, loading, loadProviders,
    accept(next) { state.snapshot = next; render(); }};
}

test('only an explicitly uninitialized config opens onboarding after loading', async () => {
  for (const initialized of [true, false, undefined]) {
    let resolveConfig;
    const configReply = new Promise(resolve => { resolveConfig = resolve; });
    const mounted = [];
    const {ready, state, onboarding, providers, loading, accept} = startWidget(
      () => configReply, {mount: (_, config) => mounted.push(config)});
    const next = {...snapshot, generated_at: '2026-11-06T10:05:00Z'};
    accept(next);
    assert.equal(state.rendered, next);
    assert.equal(providers.hidden, false);
    assert.equal(onboarding.hidden, true);
    assert.equal(loading.textContent, 'Loading provider settings…');

    resolveConfig({initialized});
    await ready;
    assert.equal(loading.textContent, '');
    assert.equal(onboarding.hidden, initialized !== false);
    assert.equal(state.rendered, initialized === false ? null : next);
    assert.deepEqual(mounted, initialized === false ? [{initialized}] : []);
  }
});

test('provider config failure keeps real snapshots visible and retry restores normal startup', async () => {
  let available = false;
  const {ready, state, onboarding, configError, loading, accept} = startWidget(async () => {
    if (!available) throw new Error('collector timed out');
    return {initialized: true};
  });
  await ready;
  assert.equal(loading.textContent, '');
  assert.equal(state.rendered, snapshot);
  assert.equal(onboarding.hidden, true);
  assert.equal(configError.hidden, false);
  assert.match(configError.children[0].textContent, /Unable to load provider settings: .*collector timed out/);

  const next = {...snapshot, generated_at: '2026-11-06T10:05:00Z'};
  accept(next);
  assert.equal(state.rendered, next);
  assert.equal(configError.hidden, false);

  available = true;
  assert.equal(configError.children[1].textContent, 'Retry');
  await configError.children[1].onclick();
  assert.equal(configError.hidden, true);
  assert.equal(state.rendered, next);
});

test('provider config failure with no snapshot keeps real no-data state and allows consent on retry', async () => {
  let available = false;
  const config = {initialized: false};
  const mounted = [];
  const {ready, state, onboarding, providers, configError} = startWidget(async () => {
    if (!available) throw new Error('collector timed out');
    return config;
  }, {initial: null, mount: (_, value) => mounted.push(value)});
  await ready;
  assert.equal(state.rendered, null);
  assert.equal(state.noData, true);
  assert.equal(providers.hidden, false);
  assert.equal(configError.hidden, false);
  available = true;
  await configError.children[1].onclick();
  assert.equal(configError.hidden, true);
  assert.equal(providers.hidden, true);
  assert.equal(onboarding.hidden, false);
  assert.deepEqual(mounted, [config]);
});

test('a received config keeps consent visible when mounting or applying settings fails', async () => {
  for (const failure of ['mount', 'apply']) {
    const fail = () => { throw new Error(failure + ' failed'); };
    const {ready, state, onboarding, providers, configError} = startWidget(
      async () => ({initialized: false}),
      {mount: failure === 'mount' ? fail : () => {}, apply: failure === 'apply' ? fail : () => {}},
    );
    await ready;
    assert.match(configError.children[0].textContent,
      new RegExp('Provider settings loaded but could not be applied: .*' + failure + ' failed'));
    assert.equal(configError.hidden, false);
    assert.equal(onboarding.hidden, false);
    assert.equal(providers.hidden, true);
    assert.equal(state.rendered, null);
  }
});

test('a failed config reload preserves the last confirmed consent screen', async () => {
  let available = true;
  const {ready, state, onboarding, providers, configError, accept, loadProviders} = startWidget(async () => {
    if (!available) throw new Error('collector timed out');
    return {initialized: false};
  });
  await ready;
  available = false;
  await loadProviders();
  accept({...snapshot, generated_at: '2026-11-06T10:05:00Z'});
  assert.equal(state.rendered, null);
  assert.equal(onboarding.hidden, false);
  assert.equal(providers.hidden, true);
  assert.equal(configError.hidden, false);
});
