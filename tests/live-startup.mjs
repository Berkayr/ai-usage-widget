import test from 'node:test';
import assert from 'node:assert/strict';
import {createProviderLoader, startupFailure} from '../app/src/live-startup.js';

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

function element() {
  return {
    hidden: true, children: [], textContent: '',
    removeAttribute(name) { delete this[name]; },
    replaceChildren(...children) {
      this.children = children;
      for (const child of children) child.remove = () => {
        this.children = this.children.filter(item => item !== child);
      };
    },
  };
}

async function startWidget(loadConfig, {initial = snapshot, mount = () => {}, apply = () => {}} = {}) {
  const onboarding = element(), providers = element(), configError = element();
  onboarding.hidden = false;
  const state = {snapshot: initial};
  function render() {
    state.rendered = providers.hidden || !onboarding.hidden ? null : state.snapshot;
    state.noData = providers.hidden ? false : !state.snapshot;
  }
  const loadProviders = createProviderLoader({
    onboarding, providers, configError, createElement: element,
    invoke: async command => { if (command === 'get_provider_config') return loadConfig(); },
    mountProviders: mount, applySettings() { apply(); render(); }, redraw: render,
    showToast() {}, isDisposed: () => false,
  });
  await loadProviders();
  return {state, onboarding, providers, configError, loadProviders, accept(next) { state.snapshot = next; render(); }};
}

test('provider config failure keeps real snapshots visible and retry restores normal startup', async () => {
  let available = false;
  const {state, onboarding, configError, accept} = await startWidget(async () => {
    if (!available) throw new Error('collector timed out');
    return {initialized: true};
  });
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
  const {state, onboarding, providers, configError} = await startWidget(async () => {
    if (!available) throw new Error('collector timed out');
    return config;
  }, {initial: null, mount: (_, value) => mounted.push(value)});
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
    const {state, onboarding, providers, configError} = await startWidget(
      async () => ({initialized: false}),
      {mount: failure === 'mount' ? fail : () => {}, apply: failure === 'apply' ? fail : () => {}},
    );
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
  const {state, onboarding, providers, configError, accept, loadProviders} = await startWidget(async () => {
    if (!available) throw new Error('collector timed out');
    return {initialized: false};
  });
  available = false;
  await loadProviders();
  accept({...snapshot, generated_at: '2026-11-06T10:05:00Z'});
  assert.equal(state.rendered, null);
  assert.equal(onboarding.hidden, false);
  assert.equal(providers.hidden, true);
  assert.equal(configError.hidden, false);
});
