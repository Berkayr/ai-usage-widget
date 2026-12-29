import test from 'node:test';
import {historyDefaults} from '../app/src/history.js';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {equalSettings,differingKeys} from '../app/src/settings-compare.js';
import {normalizeSize} from '../app/src/sizing.js';
import {expiryCountdown, normalizeLimitVisibility, providerPools, resetCreditKey, resetCreditMeter, soonestResetCreditExpiry} from '../app/src/limits.js';
test('comparison ignores order, null, absent keys and empty objects, preserving arrays',()=>{
 assert.ok(equalSettings({theme:'system',providerColors:{}},{providerPreview:['claude'],theme:'system',accent:null}));
 assert.ok(equalSettings({placement:{xRatio:.5}},{placement:{x_ratio:.5}}));
 assert.ok(!equalSettings({providerOrder:['a','b']},{providerOrder:['b','a']}));
 assert.deepEqual(differingKeys({theme:'system',fineTune:82},{theme:'terminal',fineTune:82}),['theme']);
});
test('every settings binding and default key is covered by full Rust fixture',async()=>{
 const source=await readFile(new URL('../app/src/settings-window.js',import.meta.url),'utf8');
 const fixture=Object.assign({...historyDefaults}, JSON.parse(await readFile(new URL('../docs/tools/fixtures/full-settings.json',import.meta.url),'utf8')));
 for(const name of ['defaults','bindings']) {
  const body=source.match(new RegExp('export const '+name+' = ([\\s\\S]*?);'))[1];
  const obj=Function('historyDefaults','return ('+body+')')(historyDefaults);
  const paths=value=>Object.entries(value).flatMap(([key,child])=>child&&typeof child==='object'&&!Array.isArray(child)?[key,...paths(child).map(path=>key+'.'+path)]:[key]);
  for(const path of name==='bindings'?Object.values(obj):paths(obj)) {
   let value=fixture;for(const key of path.split('.')) {assert.ok(Object.hasOwn(value,key),`${name}: ${path}`);value=value[key];}
  }
 }
 // Dynamic controls write these keys outside the binding table.
 for(const key of ['providerColors','widgetProviders','providerOrder','hiddenProviders','featuredProvider','featuredPosition','reactorMotion','sizePreset','shape','palette']) assert.ok(Object.hasOwn(fixture,key),key);
});
test('size settings repair malformed shapes and clamp fine tuning to the supported range', () => {
 const unsupported = normalizeSize({shape:'unknown', sizePreset:'unknown', scale:'invalid'});
 assert.deepEqual([unsupported.shape, unsupported.sizePreset, unsupported.fineTune, unsupported.scale],
   ['portrait', 'Medium', 100, 100]);
 for (const [fineTune, expected, scale] of [[NaN, 100, 120], [-20, 50, 60], [200, 150, 180]]) {
  const normalized = normalizeSize({shape:'square', sizePreset:'Large', fineTune});
  assert.deepEqual([normalized.shape, normalized.fineTune, normalized.scale], ['square', expected, scale]);
 }
});

async function settingsHandlers({write = value => value, configure = async () => {},
 resetGrants = false, writeResetGrants = value => value, localHistory = false,
 readConfig = value => value} = {}) {
 const source = await readFile(new URL('../app/src/settings-window.js', import.meta.url), 'utf8');
 const handlers = source.slice(source.indexOf('async function save()'), source.indexOf('async function close()'));
 const elements = new Map();
 const element = id => {
  if (!elements.has(id)) elements.set(id, {});
  return elements.get(id);
 };
 const disk = {providers:['claude'], autostart:false, settings:{theme:'system'}};
 const providerDisk = {claude:{reset_grants:resetGrants, local_history:false}};
 const errors = [], calls = [], invoked = [], restored = [];
 const invoke = async (command, args) => {
  calls.push(command);
  invoked.push([command, args]);
  if (command === 'configure_providers') {
   await configure();
   disk.providers = args.providers;
  }
  else if (command === 'set_reset_grants') providerDisk.claude.reset_grants = writeResetGrants(args.enabled);
  else if (command === 'set_local_history') providerDisk[args.provider].local_history = args.enabled;
  else if (command === 'get_provider_config') return {providers: readConfig(structuredClone(providerDisk))};
  else if (command === 'save_webhook_url') return {saved: Boolean(args.url)};
  else if (command === 'set_autostart') disk.autostart = args.enabled;
  else if (command === 'save_settings') disk.settings = structuredClone(write(args.settings));
  else if (command === 'load_settings') return structuredClone(disk.settings);
  else if (command === 'refresh_now') return;
  else throw new Error('Unexpected command: ' + command);
 };
 const placementHelpers = source.slice(source.indexOf('function normalizePlacement('), source.indexOf('export const defaults'));
 const exercise = Function('$', 'settingsInvoke', 'error', 'equalSettings', 'differingKeys', 'restored', 'initial', `
  let saving = false, positionBefore = null, saveFailure = '';
  let rootDraft = {theme:'terminal'}, saved = {theme:'system'};
  let providers = ['codex'], savedProviders = ['claude'];
  let autostart = true, savedAutostart = false;
  let localHistory = {claude:initial.localHistory}, savedLocalHistory = {claude:false}, draft = {}, selectedWidget = 'main';
  let loadErrors = {};
  let resetGrants = initial.resetGrants, savedResetGrants = initial.resetGrants, resetGrantsUnknown = false;
  const sample = false, panel = {}, document = {querySelector:$};
  const paletteTools = {invalid:false, focused:false,
   reset() { this.invalid = false; }, focusInvalid() { this.focused = true; }};
  const providerConfig = {initialized:true, providers:{claude:{reset_grants:false}}};
  const historyProviders = {claude:'claude-local-history'}, localHistoryUnknown = new Set();
  const resetGrantsChanges = () => Number(resetGrants !== savedResetGrants);
  const changed = () => !equalSettings(rootDraft, saved) ||
     !equalSettings(providers, savedProviders) || autostart !== savedAutostart ||
     resetGrantsChanges() > 0 || paletteTools.invalid;
  const mark = () => {}, preview = async () => {}, renderUnreadable = () => {};
  const restorePreviews = async () => restored.push(structuredClone(rootDraft));
  const effectiveWidget = value => value;
  const renderProviders = () => {}, populateMonitors = () => {}, renderControls = () => {};
  ${placementHelpers}
  ${handlers}
  return {
   save: $('#save').onclick,
   revert: $('#revert').onclick,
   paletteTools,
   edit: value => { rootDraft = value; },
   setResetGrants: value => { resetGrants = value; },
   resetGrants: () => resetGrants,
   state: () => ({providers, autostart, appearance:rootDraft.theme, dirty:changed()}),
  };
 `)(id => {
  const el = element(id);
  if (id === '[data-category="colors"]') el.click ??= () => {};
  return el;
 }, invoke, error => errors.push(error), equalSettings, differingKeys, restored, {resetGrants, localHistory});
 return {...exercise, disk, providerDisk, errors, calls, invoked, restored, element};
}

test('invalid palette blocks every settings write before Revert clears the error', async () => {
 const session = await settingsHandlers();
 session.paletteTools.invalid = true;
 assert.equal(await session.save(), false);
 assert.deepEqual(session.calls, []);
 assert.equal(session.paletteTools.focused, true);
 await session.revert();
 assert.equal(session.paletteTools.invalid, false);
 assert.equal(session.state().dirty, false);
});

test('Save verifies the persisted draft and Revert restores it after a later edit', async () => {
 const session = await settingsHandlers({write: value => ({...value, accent:null})});
 assert.equal(await session.save(), true);
 assert.deepEqual(session.calls, ['configure_providers', 'refresh_now', 'set_autostart', 'save_settings', 'load_settings']);
 assert.deepEqual(session.disk.settings, {theme:'terminal', accent:null});
 assert.equal(session.state().dirty, false);
 assert.equal(await session.save(), false);
 session.edit({theme:'crisp'});
 assert.equal(session.state().dirty, true);
 await session.revert();
 assert.deepEqual(session.state(), {providers:['codex'], autostart:true, appearance:'terminal', dirty:false});
 assert.deepEqual(session.restored, [{theme:'terminal'}]);
 assert.equal(session.calls.length, 5);
 assert.deepEqual(session.errors, []);
});

test('a pending provider Save prevents duplicate edits and a failure leaves it retryable', async () => {
 let fail, started;
 const waiting = new Promise((_, reject) => { fail = reject; });
 const configuring = new Promise(resolve => { started = resolve; });
 const session = await settingsHandlers({configure: () => {
  if (!started) return;
  started();
  started = null;
  return waiting;
 }});
 const save = session.save();
 await configuring;
 assert.equal(session.element('.widget-picker').inert, true);
 assert.equal(await session.save(), false);
 await session.revert();
 assert.deepEqual(session.state().providers, ['codex']);
 assert.deepEqual(session.disk.providers, ['claude']);
 assert.deepEqual(session.calls, ['configure_providers']);
 fail(new Error('Synthetic collector timeout'));
 assert.equal(await save, false);
 assert.equal(session.element('.widget-picker').inert, false);
 assert.match(session.errors.at(-1), /Synthetic collector timeout/);
 assert.equal(session.state().dirty, true);
 assert.equal(await session.save(), true);
 assert.deepEqual(session.disk.providers, ['codex']);
});

test('Revert keeps provider and login settings saved before an appearance write failed', async () => {
 const session = await settingsHandlers({write: () => { throw new Error('Synthetic disk write failure'); }});
 assert.equal(await session.save(), false);
 await session.revert();
 assert.deepEqual(session.state(), {providers:['codex'], autostart:true, appearance:'system', dirty:false});
 assert.equal(session.element('#start-at-login').checked, true);
 assert.deepEqual(session.restored, [{theme:'system'}]);
 assert.deepEqual(session.disk, {providers:['codex'], autostart:true, settings:{theme:'system'}});
 const {errors} = session;
 assert.match(errors.at(-1), /Synthetic disk write failure/);
});

test('Save reports a read-back mismatch and leaves the edit dirty', async () => {
 const session = await settingsHandlers({write: () => ({theme:'crisp'})});
 assert.equal(await session.save(), false);
 assert.match(session.errors.at(-1), /Saved settings differ: theme/);
 assert.equal(session.state().appearance, 'terminal');
 assert.equal(session.state().dirty, true);
});

test('Revert previews the settings actually persisted before a read-back mismatch', async () => {
 const session = await settingsHandlers({write: () => ({theme:'crisp'})});
 assert.equal(await session.save(), false);
 await session.revert();
 assert.equal(session.state().appearance, session.disk.settings.theme);
 assert.deepEqual(session.restored, [session.disk.settings]);
 assert.equal(session.state().dirty, false);
 assert.equal(session.calls.filter(command => command === 'save_settings').length, 1);
});

test('Revert uses the Settings placement keys for Main and additional widgets after a read-back mismatch', async () => {
 const session = await settingsHandlers({write: () => ({
  theme:'crisp',
  placement:{x_ratio:.25, y_ratio:.5},
  widgets:[{id:'desk', placement:{monitor:'Monitor', x_ratio:.5, y_ratio:.75}, overrides:{}}],
 })});
 assert.equal(await session.save(), false);
 await session.revert();
 assert.deepEqual(session.restored, [{
  theme:'crisp',
  placement:{xRatio:.25, yRatio:.5},
  widgets:[{id:'desk', placement:{monitor:'Monitor', xRatio:.5, yRatio:.75}, overrides:{}}],
 }]);
});

test('notification settings are opt-in and contain no webhook URL', async () => {
 const source = await readFile(new URL('../app/src/settings-window.js', import.meta.url), 'utf8');
 const body = source.match(/export const defaults = ([\s\S]*?);/)[1];
 const defaults = Function('historyDefaults', 'return (' + body + ')')(historyDefaults);
 const expected = {
  enabled:false, threshold:false, forecast:false, reset:false, use_or_lose:false,
  thresholds:[70, 90, 100], forecast_lead_minutes:30, quiet_start:null, quiet_end:null,
  webhook:{enabled:false, format:'json'}
 };
 const fixture = JSON.parse(await readFile(new URL('../docs/tools/fixtures/full-settings.json', import.meta.url), 'utf8'));
 assert.deepEqual(defaults.notifications, expected);
 assert.deepEqual(fixture.notifications, expected);
});

test('toggling reset grants saves via set_reset_grants and Revert restores the saved value', async () => {
 const session = await settingsHandlers();
 session.setResetGrants(true);
 assert.equal(await session.save(), true);
 assert.deepEqual(
  session.invoked.filter(([command]) => command === 'set_reset_grants'),
  [['set_reset_grants', {enabled: true}]],
 );
 assert.equal(session.providerDisk.claude.reset_grants, true);
 assert.equal(session.resetGrants(), true);
 assert.equal(session.state().dirty, false);
 session.setResetGrants(false);
 assert.equal(session.state().dirty, true);
 await session.revert();
 assert.equal(session.resetGrants(), true);
 assert.equal(session.state().dirty, false);
 assert.equal(session.element('#claude-reset-grants').indeterminate, false);
 assert.deepEqual(session.errors, []);
});

for (const initial of [false, true]) {
 test(`Save reports rejected reset grants change when persistence remains ${initial}`, async () => {
  const session = await settingsHandlers({resetGrants: initial, writeResetGrants: () => initial});
  session.setResetGrants(!initial);
  assert.equal(await session.save(), false);
  assert.ok(session.errors.at(-1).includes(`Reset grants not saved as requested (currently ${initial ? 'enabled' : 'disabled'})`), session.errors.at(-1));
  assert.doesNotMatch(session.errors.at(-1), /permission saved|Reset grants saved/);
  assert.equal(session.providerDisk.claude.reset_grants, initial);
  assert.equal(session.calls.filter(command => command === 'refresh_now').length, 1);
  assert.equal(session.state().dirty, true);
  await session.revert();
  assert.equal(session.resetGrants(), initial);
  assert.equal(session.element('#claude-reset-grants').indeterminate, false);
 });
}

test('Save reports verified local history separately from a rejected reset grants change', async () => {
 const session = await settingsHandlers({localHistory: true, writeResetGrants: () => false});
 session.setResetGrants(true);
 assert.equal(await session.save(), false);
 assert.match(session.errors.at(-1), /Provider permission saved \(local history: claude\)/);
 assert.match(session.errors.at(-1), /Reset grants not saved as requested \(currently disabled\)/);
 assert.equal(session.providerDisk.claude.local_history, true);
});

test('Save does not claim that a mismatched local history permission was saved', async () => {
 const session = await settingsHandlers({localHistory: true, readConfig: () => ({claude:{local_history:false}})});
 assert.equal(await session.save(), false);
 assert.match(session.errors.at(-1), /Local history permission not saved as requested \(claude\)/);
 assert.doesNotMatch(session.errors.at(-1), /Provider permission saved/);
});

test('Save retains verified reset grants and webhook results after an appearance failure', async () => {
 const session = await settingsHandlers({write: () => { throw new Error('Synthetic appearance failure'); }});
 session.setResetGrants(true);
 session.element('#webhook-remove').checked = true;
 assert.equal(await session.save(), false);
 assert.match(session.errors.at(-1), /Webhook URL change saved/);
 assert.match(session.errors.at(-1), /Reset grants saved/);
 assert.match(session.errors.at(-1), /Synthetic appearance failure/);
 await session.revert();
 assert.equal(session.resetGrants(), true);
});

test('Save keeps an absent reset grants readback unverified', async () => {
 const session = await settingsHandlers({readConfig: () => ({claude:{}})});
 session.setResetGrants(true);
 assert.equal(await session.save(), false);
 assert.match(session.errors.at(-1), /permission status could not be verified/);
 assert.doesNotMatch(session.errors.at(-1), /Reset grants saved|currently/);
 assert.equal(session.element('#claude-reset-grants').indeterminate, true);
});

test('renderLimitPools adds a Reset credits row only when the meter exists and round-trips Show/Hide/Automatic', async () => {
 const source = await readFile(new URL('../app/src/settings-window.js', import.meta.url), 'utf8');
 const fnSource = source.slice(source.indexOf('function renderLimitPools()'), source.indexOf('function renderControls()'));
 const makeNode = tag => ({
  tag, className: '', textContent: '', dataset: {}, attrs: {}, options: [], children: [], value: '',
  append(...nodes) { this.children.push(...nodes); },
  replaceChildren(...nodes) { this.children = [...nodes]; },
  setAttribute(k, v) { this.attrs[k] = v; },
  add(opt) { this.options.push(opt); },
 });
 const list = makeNode('div');
 const draft = {limitVisibility: {}};
 const providers = ['claude', 'codex', 'gemini'];
 const snapshotProviders = [
  {
   id: 'claude', label: 'Claude Code', state: 'OK',
   windows: [{id: 'five_hour', label: '5h', kind: 'session', used_percent: 20}],
   limit_meters: [{id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits', remaining: 1, primary: false}],
  },
  {
   id: 'codex', label: 'OpenAI Codex', state: 'OK',
   windows: [{id: 'primary', label: '5h', kind: 'session', used_percent: 10}],
   limit_meters: [{id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits', remaining: 2, primary: false}],
  },
  {
   id: 'gemini', label: 'Google Gemini', state: 'OK',
   windows: [{id: 'g1', label: '5h', kind: 'session', used_percent: 5}],
  },
 ];
 let updates = 0;
 const renderLimitPools = Function(
  '$', 'document', 'Option', 'draft', 'providers', 'snapshotProviders', 'update',
  'displayProviders', 'providerPools', 'normalizeLimitVisibility', 'providerNames',
  'pctOf', 'shortWindowLabel', 'resetCreditMeter', 'resetCreditKey',
  'soonestResetCreditExpiry', 'expiryCountdown',
  `${fnSource}; return renderLimitPools;`,
 )(
  () => list,
  {createElement: makeNode},
  function Option(text, value) { return {text, value}; },
  draft, providers, snapshotProviders, () => { updates++; },
  list => list, providerPools, normalizeLimitVisibility,
  {claude: 'Claude', codex: 'Codex', gemini: 'Gemini'},
  w => w.used_percent ?? null, w => w.label,
  resetCreditMeter, resetCreditKey, soonestResetCreditExpiry, expiryCountdown,
 );

 renderLimitPools();
 const selects = list.children.map(row => row.children[1]);
 const keys = selects.map(s => s.dataset.limitPool);
 assert.deepEqual(keys, ['claude/main', 'claude/reset-credits', 'codex/main', 'codex/reset-credits', 'gemini/main']);
 const claudeRow = list.children[1];
 assert.equal(claudeRow.children[0].children[0].textContent, 'Claude · Reset credits');
 const claudeSelect = claudeRow.children[1];
 assert.equal(claudeSelect.value, 'auto');

 claudeSelect.value = 'show';
 claudeSelect.onchange();
 assert.equal(draft.limitVisibility[resetCreditKey('claude')], true);
 renderLimitPools();
 assert.equal(list.children[1].children[1].value, 'show');

 list.children[1].children[1].value = 'hide';
 list.children[1].children[1].onchange();
 assert.equal(draft.limitVisibility[resetCreditKey('claude')], false);
 renderLimitPools();
 assert.equal(list.children[1].children[1].value, 'hide');

 list.children[1].children[1].value = 'auto';
 list.children[1].children[1].onchange();
 assert.equal(Object.hasOwn(draft.limitVisibility, resetCreditKey('claude')), false);
 renderLimitPools();
 assert.equal(list.children[1].children[1].value, 'auto');
 assert.equal(updates, 3);
});
