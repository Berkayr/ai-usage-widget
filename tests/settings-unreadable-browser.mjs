// Synthetic browser coverage; no native app, credentials or user files are read.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {paletteTokens} from '../app/src/user-palettes.js';
import {browser} from './helpers/browser.mjs';

const colors = Object.fromEntries(paletteTokens.map(key => [key, '#abc']));
const palette = (id, name = id) => ({id, name, dark:{...colors}, light:{...colors}});

// Like the native side: unreadable entries are reported by name, and leave the file only when asked.
function fakeNative() {
  const callbacks = new Map();
  let next = 0, {settings, unreadable} = JSON.parse(new URLSearchParams(location.search).get('saved'));
  const native = window.__FAKE_NATIVE__ = {previews:[], saves:[]};
  const invoke = async (cmd, args = {}) => {
    if (cmd === 'load_settings') return {...structuredClone(settings), ...Object.keys(unreadable).length ? {loadErrors:unreadable} : {}};
    if (cmd === 'preview_settings') { native.previews.push(structuredClone(args.settings)); return; }
    if (cmd === 'save_settings') {
      const {discardUnreadable = [], ...rest} = structuredClone(args.settings);
      native.saves.push(structuredClone(args.settings));
      settings = rest;
      unreadable = Object.fromEntries(Object.entries(unreadable).filter(([key]) => !discardUnreadable.includes(key)));
      return;
    }
    if (cmd === 'get_snapshot') return {snapshot:{providers:[{id:'claude', state:'OK'}]}};
    if (cmd === 'get_provider_config') return {initialized:true, providers:{claude:{enabled:true}}, disclosures:{}, detected:{claude:true}};
    if (cmd === 'get_webhook_status') return {saved:false};
    if (cmd === 'get_autostart') return false;
    if (cmd === 'get_desktop_info') return {platform:'linux', layerShell:true};
    if (cmd === 'get_placement_monitors') return {layerShell:true, monitors:[{name:'Synthetic display', width:1920, height:1080, primary:true}], widgetWidth:340, widgetHeight:600};
    if (cmd === 'get_runtime_diagnostics') return {paths:{python_version:'3.x', runtime_source:'native'}};
    if (cmd === 'get_queue') return {counts:{}, next_at:null, jobs:[]};
    if (cmd === 'plugin:event|listen') return args.handler;
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener() {}};
  window.__TAURI_INTERNALS__ = {
    metadata:{currentWindow:{label:'settings'}, currentWebview:{label:'settings'}},
    transformCallback: callback => { callbacks.set(++next, callback); return next; },
    invoke,
  };
}

test('Settings keeps and reports saved entries that it cannot read', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(${fakeNative})()`});
  const open = saved => b.navigate('/?settings&saved=' + encodeURIComponent(JSON.stringify(saved)), 'window.__SETTINGS_READY__');
  const run = work => b.evaluate(`(async () => {
    const $ = selector => document.querySelector(selector), native = window.__FAKE_NATIVE__;
    const wait = () => new Promise(resolve => setTimeout(resolve, 80));
    const click = async (text, root = document) => {
      [...root.querySelectorAll('button')].find(button => button.textContent === text).click();
      await wait();
    };
    const save = async () => { $('#save').click(); await wait(); return native.saves.at(-1); };
    return (${work})({$, native, wait, click, save});
  })()`);
  const screenshot = async name => {
    const folder = process.env.SETTINGS_SCREENSHOTS;
    if (!folder) return;
    await mkdir(folder, {recursive:true});
    const {data} = await b.cdp('Page.captureScreenshot', {format:'png'});
    await writeFile(join(folder, name), Buffer.from(data, 'base64'));
  };

  await t.test('changing the palettes keeps the one that only the window rejects', async () => {
    const odd = palette('user-odd', '\ufeff');
    await open({settings:{theme:'system', palette:'default', userPalettes:[odd, palette('user-good')]}, unreadable:{}});
    const saved = await run(async ({$, click, save}) => {
      $('[data-category=colors]').click();
      await click('New palette');
      const created = (await save()).userPalettes;
      $('#palette-tools textarea').value = JSON.stringify([{...created[0], id:'user-imported', name:'Imported'}]);
      await click('Import');
      const imported = (await save()).userPalettes;
      await click('Delete');
      await click('Delete palette');
      return [created, imported, (await save()).userPalettes].map(list => list.map(p => p.id));
    });
    assert.deepEqual(saved[0].filter(id => ['user-odd', 'user-good'].includes(id)), ['user-good', 'user-odd']);
    assert.equal(saved[0].length, 3);
    assert.deepEqual(saved[1].at(-2), 'user-imported');
    assert.equal(saved[1].length, 4);
    assert.deepEqual(saved[2], saved[0]);
  });

  await t.test('an unreadable palette stays reported until the user deletes it', async () => {
    await open({settings:{theme:'system', palette:'user-ocean', userPalettes:[palette('user-good')]}, unreadable:{userPalettes:'Ocean (Missing palette color accent)'}});
    const before = await run(async ({$, click, save}) => {
      const status = $('#status').textContent;
      $('[data-category=colors]').click();
      $('#appearance').value = 'light';
      $('#appearance').dispatchEvent(new Event('change'));
      const {palette, discardUnreadable} = await save();
      await click('New palette');
      await save();
      return {status, palette, discardUnreadable, state:$('#status').dataset.state, notice:$('[data-unreadable=userPalettes]').innerText};
    });
    assert.match(before.status, /^Could not read these saved settings: palettes\./);
    assert.equal(before.palette, 'user-ocean');
    assert.equal(before.discardUnreadable, undefined);
    assert.equal(before.state, 'success');
    assert.match(before.notice, /These saved palettes could not be read: Ocean \(Missing palette color accent\)\. They stay in the settings file until you delete them\./);
    await screenshot('unreadable-palette.png');
    const after = await run(async ({$, native, click, save}) => {
      const notice = $('[data-unreadable=userPalettes]'), saves = native.saves.length;
      await click('Delete unreadable palettes', notice);
      await click('Keep', notice);
      const kept = $('#save').disabled;
      await click('Delete unreadable palettes', notice);
      await click('Delete permanently', notice);
      const pending = notice.innerText;
      $('#revert').click();
      await new Promise(resolve => setTimeout(resolve, 80));
      const reverted = notice.innerText;
      await click('Delete unreadable palettes', notice);
      await click('Delete permanently', notice);
      const {discardUnreadable, userPalettes} = await save();
      return {kept, pending, reverted, discardUnreadable, palettes:userPalettes.length, saves:native.saves.length - saves,
        state:$('#status').dataset.state, hidden:notice.hidden, disabled:$('#save').disabled};
    });
    assert.equal(after.kept, true);
    assert.match(after.pending, /will be deleted when you save/);
    assert.match(after.reverted, /could not be read/);
    assert.deepEqual({...after, pending:0, reverted:0}, {kept:true, pending:0, reverted:0, discardUnreadable:['userPalettes'], palettes:2,
      saves:1, state:'success', hidden:true, disabled:true});
  });

  await t.test('an unrelated save keeps an unknown theme and reports unreadable widgets and fields', async () => {
    await open({settings:{theme:'neon', palette:'default'}, unreadable:{widgets:'Side (invalid widget overrides)', shape:'unknown variant'}});
    const kept = await run(async ({$, save}) => {
      const status = $('#status').textContent;
      $('#show-forecast').click();
      const {theme} = await save();
      return {status, theme, notice:$('[data-unreadable=widgets]').innerText};
    });
    assert.match(kept.status, /widgets, shape, theme neon\. They stay in the file until you change or delete them\./);
    assert.equal(kept.theme, 'neon');
    assert.match(kept.notice, /These saved widgets could not be read: Side \(invalid widget overrides\)/);
    await screenshot('unreadable-widget.png');
    const deleted = await run(async ({$, click, save}) => {
      const notice = $('[data-unreadable=widgets]');
      await click('Delete unreadable widgets', notice);
      await click('Delete permanently', notice);
      const {discardUnreadable} = await save();
      return {discardUnreadable, hidden:notice.hidden, state:$('#status').dataset.state};
    });
    assert.deepEqual(deleted, {discardUnreadable:['widgets'], hidden:true, state:'success'});
  });
});
