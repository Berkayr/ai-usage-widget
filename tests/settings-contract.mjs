import test from 'node:test';
import {historyDefaults} from '../app/src/history.js';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {equalSettings,differingKeys} from '../app/src/settings-compare.js';
import {normalizeSize} from '../app/src/sizing.js';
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

async function settingsHandlers({write = value => value, configure = async () => {}} = {}) {
 const source = await readFile(new URL('../app/src/settings-window.js', import.meta.url), 'utf8');
 const handlers = source.slice(source.indexOf('async function save()'), source.indexOf('async function close()'));
 const elements = new Map();
 const element = id => {
  if (!elements.has(id)) elements.set(id, {});
  return elements.get(id);
 };
 const disk = {providers:['claude'], autostart:false, settings:{theme:'system'}};
 const providerDisk = {claude:{reset_grants:false}};
 const errors = [], calls = [], invoked = [], restored = [];
 const invoke = async (command, args) => {
  calls.push(command);
  invoked.push([command, args]);
  if (command === 'configure_providers') {
   await configure();
   disk.providers = args.providers;
  }
  else if (command === 'set_reset_grants') providerDisk.claude.reset_grants = args.enabled;
  else if (command === 'get_provider_config') return {providers: structuredClone(providerDisk)};
  else if (command === 'set_autostart') disk.autostart = args.enabled;
  else if (command === 'save_settings') disk.settings = structuredClone(write(args.settings));
  else if (command === 'load_settings') return structuredClone(disk.settings);
  else if (command === 'refresh_now') return;
  else throw new Error('Unexpected command: ' + command);
 };
 const placementHelpers = source.slice(source.indexOf('function normalizePlacement('), source.indexOf('export const defaults'));
 const exercise = Function('$', 'settingsInvoke', 'error', 'equalSettings', 'differingKeys', 'restored', `
  let saving = false, positionBefore = null, saveFailure = '';
  let rootDraft = {theme:'terminal'}, saved = {theme:'system'};
  let providers = ['codex'], savedProviders = ['claude'];
  let autostart = true, savedAutostart = false;
  let localHistory = {}, savedLocalHistory = {}, draft, selectedWidget = 'main';
  let resetGrants = false, savedResetGrants = false, resetGrantsUnknown = false;
  const sample = false, panel = {}, document = {querySelector:$};
  const providerConfig = {initialized:true, providers:{claude:{reset_grants:false}}};
  const historyProviders = {}, localHistoryUnknown = new Set();
  const resetGrantsChanges = () => Number(resetGrants !== savedResetGrants);
  const changed = () => !equalSettings(rootDraft, saved) ||
     !equalSettings(providers, savedProviders) || autostart !== savedAutostart ||
     resetGrantsChanges() > 0;
  const mark = () => {}, preview = async () => {};
  const restorePreviews = async () => restored.push(structuredClone(rootDraft));
  const effectiveWidget = value => value;
  const renderProviders = () => {}, populateMonitors = () => {}, renderControls = () => {};
  ${placementHelpers}
  ${handlers}
  return {
   save: $('#save').onclick,
   revert: $('#revert').onclick,
   edit: value => { rootDraft = value; },
   setResetGrants: value => { resetGrants = value; },
   resetGrants: () => resetGrants,
   state: () => ({providers, autostart, appearance:rootDraft.theme, dirty:changed()}),
  };
 `)(element, invoke, error => errors.push(error), equalSettings, differingKeys, restored);
 return {...exercise, disk, providerDisk, errors, calls, invoked, restored, element};
}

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
