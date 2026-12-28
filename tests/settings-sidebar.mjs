// Synthetic browser coverage; no native app, credentials or user files are read.
import assert from 'node:assert/strict';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {auditSettings} from '../docs/tools/settings-contrast-audit.mjs';
import {browser} from './helpers/browser.mjs';

const {version} = JSON.parse(await readFile(new URL('../app/package.json', import.meta.url), 'utf8'));

test('Settings sidebar browser behavior', async t => {
  const screenshots = process.env.SETTINGS_SCREENSHOTS;
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source:`(() => {
    const callbacks = new Map(), events = new Map();
    let next = 0, disk = {theme:'system', palette:'default'};
    const state = window.__FAKE_NATIVE__ = {calls:[], previews:[], saves:[], hidden:0, fail:null, mismatch:false, historyPermission:false,codexHistory:false,geminiHistory:false};
    state.emit = async event => {for (const [id, name] of events) if (name === event) await callbacks.get(id)({event, id, payload:{}});};
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener:(_, id) => events.delete(id)};
    window.__TAURI_INTERNALS__ = {
      metadata:{currentWindow:{label:'settings'},currentWebview:{label:'settings'}},
      transformCallback:callback => {const id = ++next; callbacks.set(id, callback); return id;},
      invoke:async (cmd, args = {}) => {
        state.calls.push(cmd);
        if (cmd === 'get_provider_config' && state.providerConfigWait) {
          await state.providerConfigWait;
        }
        if (cmd === state.fail) throw Error('Synthetic failure: ' + cmd);
        if (cmd === 'load_settings') {const value = structuredClone(disk); if (state.mismatch) delete value.fineTune; return value;}
        if (cmd === 'get_queue') return {
          counts:{pending:1,running:1,finished:1},next_at:'2026-11-30T18:00:00Z',
          jobs:[{id:state.queueTestId ?? 'a1137c3316284493901fc044916995c8',provider:'codex',state:'pending',result:null,exit_code:null,next_at:'2026-11-30T18:00:00Z'},
            {id:'03fd8eec09d2459f93bee81782861ef9',provider:'claude',state:'running',result:null,exit_code:null,next_at:null},
            {id:'27127fc12a204c42a7458167d5204f2c',provider:'claude',state:'finished',result:'failed',exit_code:7,next_at:null}]
        };
        if (cmd === 'get_webhook_status') return {saved:!!state.webhookUrl};
        if (cmd === 'save_webhook_url') {state.webhookUrl = args.url; return {saved:!!state.webhookUrl};}
        if (cmd === 'send_test_notification') return;
        if (cmd === 'get_snapshot') return {snapshot:{providers:['claude','codex'].map(id => ({id,state:'OK'}))}};
        if (cmd === 'export_history') {
          (state.exports ??= []).push(args.format);
          return args.format === 'csv' ? null : {path:'/fixture/chosen.json'};
        }
        if (cmd === 'get_provider_config') return {initialized:true,providers:{claude:{enabled:true,local_history:state.historyPermission},codex:{enabled:true,local_history:state.codexHistory},gemini:{enabled:false,local_history:state.geminiHistory}},disclosures:{claude:'Synthetic quota metadata',codex:'Synthetic quota metadata'},detected:{}};
        if (cmd === 'set_local_history') {state[{claude:'historyPermission',codex:'codexHistory',gemini:'geminiHistory'}[args.provider]]=args.enabled;return;}
        if (cmd === 'get_autostart') return false;
        if (cmd === 'get_desktop_info') {
          const platform = new URLSearchParams(location.search).get('desktop') ?? 'linux';
          if (platform === 'error') throw Error('Synthetic desktop lookup failure');
          return {platform,layerShell:platform === 'linux'};
        }
        if (cmd === 'get_placement_monitors') return {layerShell:true,monitors:[{name:'Synthetic display',width:1920,height:1080,primary:true}],widgetWidth:340,widgetHeight:600};
        if (cmd === 'get_runtime_diagnostics') return {paths:{python_version:'3.x',runtime_source:disk.nativeCollector === false ? 'system' : 'native'}};
        if (cmd === 'preview_settings') {await new Promise(r => setTimeout(r,5)); state.previews.push(structuredClone(args.settings)); return;}
        if (cmd === 'save_settings') {disk = structuredClone(args.settings); state.saves.push(disk); return;}
        if (cmd === 'open_project_page') { (state.projectPages ??= []).push(args.page); return; }
        if (['configure_providers','set_autostart','refresh_now','plugin:window|set_title'].includes(cmd)) return;
        if (cmd === 'finish_settings') {state.hidden++; return;}
        if (cmd === 'plugin:event|listen') {events.set(args.handler,args.event); return args.handler;}
        if (cmd === 'plugin:event|unlisten') {events.delete(args.eventId); return;}
        throw Error('Unexpected synthetic IPC: ' + cmd);
      }
    };
  })()`});
  await b.navigate('/?settings', 'window.__SETTINGS_READY__');
  await b.evaluate(`(async () => {
    const $ = id => document.querySelector(id), native = window.__FAKE_NATIVE__;
    const check = (v, s) => {if (!v) throw Error(s);};
    const wait = () => new Promise(resolve => setTimeout(resolve, 50));
    check(!native.calls.includes('open_project_page'), 'Settings never opens GitHub on load');
    $('[data-category=about]').click();
    check($('#app-version').textContent === ${JSON.stringify(version)}, 'About shows the app version');
    $('[data-project-page=home]').click();
    $('[data-project-page=issues]').click();
    await wait();
    check(native.projectPages.join() === 'home,issues', 'About opens only the requested project page');
    native.fail = 'open_project_page';
    $('[data-project-page=issues]').click(); await wait();
    check($('#project-page-status').textContent.includes('Could not open GitHub'), 'Opening failure is visible');
    native.fail = null;
    $('[data-category=providers]').click();
    check($('.provider-choices').textContent.includes('Install Codex CLI (codex) and sign in.'), 'Missing CLI gets setup guidance');
    const set = (id, value, event = 'change') => {
      $(id).value = value;
      $(id).dispatchEvent(new Event(event));
    };
    $('[data-category=notifications]').click();
    check([...$('#category-notifications').querySelectorAll('input[type=checkbox]')].every(el => !el.checked),
      'Notification controls default off');
    $('#notify-test').click(); await wait();
    check(native.calls.includes('send_test_notification') && $('#notify-test-status').textContent === 'Desktop test sent.',
      'Test works with the master toggle off');
    const url = 'https://example.test/fictional-secret';
    set('#webhook-url', url, 'input');
    check(!$('#save').disabled && !native.webhookUrl, 'URL remains a draft');
    $('#revert').click();
    check($('#webhook-url').value === '' && $('#save').disabled, 'Revert discards URL');
    $('#notify-enabled').click(); $('#notify-threshold').click(); $('#webhook-enabled').click();
    set('#notify-thresholds', '95, 75, 100, 95');
    set('#notify-quiet-start', '23:00'); set('#notify-quiet-end', '07:00');
    set('#webhook-format', 'discord'); set('#webhook-url', url, 'input');
    await wait();
    check(!JSON.stringify(native.previews).includes(url), 'Preview never contains URL');
    $('#save').click(); await wait();
    const settings = native.saves.at(-1).notifications;
    check(settings.enabled && settings.threshold && settings.thresholds.join() === '75,95,100' &&
      settings.quiet_start === '23:00' && settings.quiet_end === '07:00' &&
      settings.webhook.enabled && settings.webhook.format === 'discord', 'Saved notification rules');
    check(!JSON.stringify(native.saves).includes(url) && native.webhookUrl === url && $('#webhook-status').textContent === 'Saved',
      'Only the private URL command receives the URL');
    await native.emit('settings-reopened');
    check($('#webhook-url').value === '' && $('#webhook-status').textContent === 'Saved', 'Reopen shows URL presence only');
    $('#webhook-remove').click(); $('#save').click(); await wait();
    check(!native.webhookUrl && $('#webhook-status').textContent === 'No URL saved', 'Remove saved URL');
    $('[data-category=general]').click();
  })()`);
  await b.navigate('/?settings', 'window.__SETTINGS_READY__');
  console.log(await b.evaluate(`(async () => {
    const $ = s => document.querySelector(s), check = (v, s) => {if (!v) throw Error(s);};
    const native = window.__FAKE_NATIVE__;
    const wait = async () => {
      await new Promise(resolve => setTimeout(resolve, 30));
      for (let attempt = 0; $('#settings').inert && attempt < 100; attempt++)
        await new Promise(resolve => setTimeout(resolve, 20));
      check(!$('#settings').inert, 'Settings operation settled');
    };
    const visible = () => [...document.querySelectorAll('[data-category]')].filter(t => !t.hidden);
    check($('#status').dataset.state === 'clean', 'Initialization: ' + $('#status').textContent);
    const taskbarHint = [...document.querySelectorAll('.setting-copy')]
      .filter(copy => copy.querySelector('small').textContent === 'Include this provider in the taskbar strip.')
      .map(copy => copy.closest('label').querySelector('input,select'));
    check(taskbarHint.length > 0 && taskbarHint.every(input => input?.dataset.taskbarProvider),
      'Taskbar provider text on other rows: ' + taskbarHint.filter(input => !input?.dataset.taskbarProvider).map(input => input?.id).join());
    check(visible().map(t => t.dataset.category).join() === 'general,quote,theme,colors,shape-size,display,providers,notifications,history,queue,about', 'Linux categories');
    check(!document.querySelector('[data-category=appearance]'), 'Appearance category removed');
    const kids = id => [...$(id).children].filter(el => !el.classList.contains('widget-reset'));
    check(kids('#category-shape-size')[1].classList.contains('shape-picker'), 'Shape is the first Shape & Size control');
    check(kids('#category-shape-size')[2].id === 'widget-provider-choices', 'Circle/pill provider choices follow Shape');
    check(kids('#category-display')[0].tagName === 'H1' && kids('#category-display')[1].id === 'monitor-map', 'Monitor map is the first Display control');
    check(!$('#category-general').hidden, 'Default category');
    const allLimits = $('#show-extra-windows');
    check(!allLimits.checked && allLimits.closest('label').textContent.includes('Show all limits'), 'All limits defaults off');
    allLimits.click(); await wait();
    check(native.previews.at(-1).showExtraWindows === true && !native.saves.length, 'All limits previews before Save');
    $('#save').click(); await wait();
    check(native.saves.at(-1).showExtraWindows === true, 'All limits retains the legacy setting key');
    await native.emit('settings-reopened');
    check(allLimits.checked, 'Previously saved true reopens enabled');
    allLimits.click(); $('#revert').click(); await wait();
    check(allLimits.checked && native.previews.at(-1).showExtraWindows === true, 'Discard restores saved All limits');
    allLimits.click(); $('#save').click(); await wait();
    check(native.saves.at(-1).showExtraWindows === false && $('#status').dataset.state === 'success', 'Save turns All limits off');
    await native.emit('settings-reopened');
    check(!allLimits.checked && $('#status').dataset.state === 'clean', 'Reopen starts clean with All limits off');
    for (const [id, group, key] of [
      ['hide-account', 'privacy', 'hide_account'],
      ['status-badge-enabled', 'status_badge', 'enabled']
    ]) {
      const input = $('#' + id);
      check(!input.checked && input.closest('#category-general'), id + ' defaults off in General');
      input.click(); await wait();
      check(native.previews.at(-1)[group][key] === true, id + ' previews live');
      input.click(); await wait();
      check(native.previews.at(-1)[group][key] === false, id + ' previews turning off');
    }
    const forecastToggles = [['show-forecast','showForecast',true], ['show-pace-marker','showPaceMarker',true], ['show-pace-delta','showPaceDelta',false],
      ['local-reset-time','localResetTime',false]];
    for (const [id, key, initial] of forecastToggles) {
      const input = $('#' + id);
      check(input.checked === initial && input.closest('#category-general'), key + ' default in Widget content');
      input.click(); await wait();
      check(native.previews.at(-1)[key] === !initial, key + ' previews live');
    }
    $('#save').click(); await wait();
    check(forecastToggles.every(([, key, initial]) => native.saves.at(-1)[key] === !initial), 'Save persists forecast controls');
    for (const [id] of forecastToggles) $('#' + id).click();
    $('#revert').click(); await wait();
    check(forecastToggles.every(([id, key, initial]) => $('#' + id).checked === !initial && native.previews.at(-1)[key] === !initial), 'Revert restores saved forecast controls and preview');
    const tray = $('#tray-enabled'), trayProvider = $('#tray-provider'), trayStyle = $('#tray-style'), trayOnly = $('#tray-hide-widget');
    check(!tray.checked && trayOnly.disabled, 'Tray defaults off and tray-only depends on it');
    tray.click();
    trayProvider.value = 'codex'; trayProvider.dispatchEvent(new Event('change'));
    trayStyle.value = 'ring'; trayStyle.dispatchEvent(new Event('change'));
    trayOnly.click(); await wait();
    check(JSON.stringify(native.previews.at(-1).tray) === JSON.stringify({enabled:true,provider:'codex',style:'ring',hide_widget:true}),
      'Tray changes preview together');
    $('#save').click(); await wait();
    await native.emit('settings-reopened');
    check(native.saves.at(-1).tray.hide_widget && tray.checked && trayProvider.value === 'codex' && trayStyle.value === 'ring' && trayOnly.checked,
      'Tray settings survive Save and reopening');
    tray.click(); await wait();
    check(trayOnly.disabled && !trayOnly.checked && !native.previews.at(-1).tray.hide_widget, 'Turning tray off clears tray-only');
    $('#revert').click(); await wait();
    check(tray.checked && trayOnly.checked && native.previews.at(-1).tray.hide_widget, 'Revert restores saved tray settings');
    check($('#category-quote label input')?.id === 'quote-enabled', 'Quote tab starts with the enable switch');
    check($('#history-explanation').textContent.includes('History data stays on this computer'), 'History privacy explanation');
    $('[data-category=general]').focus();
    document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowDown',bubbles:true}));
    check(document.activeElement.dataset.category === 'quote' && !$('#category-quote').hidden, 'Down selects and focuses Quote');
    document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowUp',bubbles:true}));
    check(document.activeElement.dataset.category === 'general', 'Up selects and focuses');
    document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'End',bubbles:true}));
    check(document.activeElement.dataset.category === 'about', 'End skips hidden Taskbar');
    check(visible().filter(t => t.tabIndex === 0).length === 1, 'Roving tab stop');
    $('[data-category=queue]').click();await wait();
    check($('#queue-status').textContent === 'Pending 1 · Running 1 · Finished 1', 'Queue counts');
    check($('#queue-next').textContent.includes('Next estimated eligibility'), 'Queue estimate');
    check($('#queue-jobs').children.length === 3 && $('#queue-jobs').textContent.includes('Exit code 7'), 'Queue rows and exit code');
    native.queueTestId='<img src=x onerror=window.queueInjected=true>';$('#queue-refresh').click();await wait();
    check($('#queue-jobs').textContent.includes(native.queueTestId) && !$('#queue-jobs img') && !window.queueInjected, 'Queue metadata renders as text');
    delete native.queueTestId;
    check($('#status').dataset.state === 'clean', 'Viewing queue leaves settings clean');
    native.fail='get_queue';$('#queue-refresh').click();await wait();
    check($('#queue-status').textContent.includes('Queue unavailable') && !$('#queue-jobs').children.length, 'Queue read failure');
    native.fail=null;$('#queue-refresh').click();await wait();
    check($('#queue-jobs').children.length === 3, 'Queue refresh recovers');
    $('#quote-enabled').click();
    $('[data-shape=pill]').click();
    check($('#quote-enabled').disabled && !$('#quote-enabled').checked && !$('#quote-pill-note').hidden, 'Pill disables quote settings');
    $('[data-shape=portrait]').click();
    check(!$('#quote-enabled').disabled && $('#quote-enabled').checked && $('#quote-pill-note').hidden, 'Portrait restores quote preference');
    $('#revert').click();await wait();
    $('[data-category=history]').click();
    const csv = $('[data-export-format=csv]'), json = $('[data-export-format=json]');
    const exportScope = 'Exports all saved daily quota peaks across providers and dates.';
    check($('#category-history').textContent.includes(exportScope), 'Export scope is shown before choosing a file');
    csv.click();await wait();
    check(native.exports.at(-1) === 'csv' && !csv.disabled && !json.disabled &&
      $('#category-history').textContent.includes('Export canceled.') && $('#category-history').textContent.includes(exportScope), 'Export cancel has no saved path');
    json.click();await wait();
    check(native.exports.at(-1) === 'json' && $('#category-history').textContent.includes('Saved to /fixture/chosen.json'), 'Export reports the selected destination');
    const layout=$('#history-panel-layout'),historyMode=$('#history-mode');
    check(layout.disabled,'Panel layout disabled outside side panel');
    historyMode.value='panel';historyMode.dispatchEvent(new Event('change'));await wait();
    layout.value='single';layout.dispatchEvent(new Event('change'));await wait();
    check(!layout.disabled && $('#history-preview').dataset.layout==='single','Panel layout draft and preview');
    $('#revert').click();await wait();
    check(historyMode.value==='card' && layout.value==='stacked' && layout.disabled,'Panel layout Revert');
    historyMode.value='panel';historyMode.dispatchEvent(new Event('change'));
    layout.value='single';layout.dispatchEvent(new Event('change'));$('#save').click();await wait();
    check(native.saves.at(-1).historyPanelLayout==='single' && $('#save').disabled,'Panel layout verified Save');
    $('#local-history').click();await wait();
    check(!native.calls.includes('set_local_history'), 'Log permission stays draft');
    $('#revert').click();check(!$('#local-history').checked,'Revert log permission');
    $('#local-history').click();native.fail='set_local_history';$('#save').click();await wait();
    check($('#status').dataset.state==='failure' && !$('#save').disabled,'Permission failure stays retryable');
    native.fail=null;$('#save').click();await wait();
    check($('#save').disabled && $('#local-history').checked,'Verified log permission Save');
    $('#local-history').click();$('#save').click();await wait();
    check($('#save').disabled && !$('#local-history').checked,'Disable log permission');
    check($('#runtime-diagnostics').textContent === 'Built-in collector 3.x','About names the collector in use');
    $('#native-collector').click(); await wait();
    check($('#runtime-diagnostics').textContent === 'Built-in collector 3.x','An unsaved choice is not in use');
    $('#save').click(); await wait();
    check($('#runtime-diagnostics').textContent === 'Python 3.x (system)','About follows a saved choice');
    $('#native-collector').click(); $('#save').click(); await wait();
    check($('#runtime-diagnostics').textContent === 'Built-in collector 3.x','About follows the way back');
    $('#local-history-gemini').click();$('#save').click();await wait();
    check($('#save').disabled && native.geminiHistory && !native.historyPermission,'Antigravity permission is separate');
    $('#local-history-gemini').click();$('#save').click();await wait();
    check(!native.geminiHistory && !$('#local-history-gemini').checked,'Disable Antigravity permission');
    const codexLogs = $('#local-history-codex');
    check(!codexLogs.checked && codexLogs.labels[0].querySelector('strong').textContent==='Read Codex session logs','Codex permission defaults off');
    codexLogs.click();await wait();
    check(!native.codexHistory,'Codex permission stays draft');
    $('#revert').click();check(!codexLogs.checked,'Revert Codex permission');
    codexLogs.click();$('#save').click();await wait();
    check($('#save').disabled && native.codexHistory && !native.historyPermission && !native.geminiHistory,'Codex permission is saved separately');
    codexLogs.click();$('#save').click();await wait();
    check(!native.codexHistory && !codexLogs.checked,'Disable Codex permission');
    $('#local-history').click();$('#quote-enabled').click();native.fail='save_settings';$('#save').click();await wait();
    check(native.historyPermission && $('#status').textContent.includes('Provider permission saved'),'Permission remains enabled after later Save failure');
    $('#revert').click();await wait();
    check($('#local-history').checked === native.historyPermission && !$('#quote-enabled').checked,'Revert reflects persisted enabled permission');
    $('#local-history').click();$('#quote-enabled').click();$('#save').click();await wait();
    check(!native.historyPermission && $('#status').textContent.includes('Provider permission saved'),'Permission remains disabled after later Save failure');
    $('#revert').click();await wait();
    check($('#local-history').checked === native.historyPermission,'Revert reflects persisted disabled permission');
    native.fail=null;
    native.saves.length=0;
    $('[data-category=theme]').click();
    native.calls.length = 0;
    $('#quote-enabled').click(); $('#start-at-login').click();
    $('[data-theme=dot-matrix]').click();
    $('#provider-settings input').click();
    check(/^[1-9][0-9]* unsaved changes$/.test($('#status').textContent), 'Counted dirty status');
    await wait();
    check(native.previews.at(-1).theme === 'dot-matrix' && native.previews.at(-1).quoteEnabled, 'Immediate widget preview');
    check(!native.calls.some(c => ['save_settings','configure_providers','set_autostart'].includes(c)), 'No persistent effects before Save');
    $('#revert').click(); await wait();
    check(native.previews.at(-1).theme === 'system' && !native.previews.at(-1).quoteEnabled, 'Revert restores widget');
    check($('#save').disabled && !$('#quote-enabled').checked && !$('#start-at-login').checked, 'Revert restores every draft');
    $('#place').click();
    $('#map-widget').dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowLeft',bubbles:true}));
    $('#save-position').click();
    check(native.saves.length === 0 && !native.calls.includes('begin_placement') && !$('#save').disabled, 'Map placement previews without starting native placement or writing disk');
    $('#revert').click();
    $('#scale').value = 120; $('#scale').dispatchEvent(new Event('input'));
    await native.emit('tauri://close-requested');
    check(!$('#close-prompt').hidden, 'Unsaved close prompt');
    $('#close-cancel').click(); check($('#close-prompt').hidden, 'Cancel close');
    native.fail = 'save_settings'; $('#save').click(); await wait();
    check($('#status').dataset.state === 'failure' && !$('#save').disabled, 'IPC failure remains retryable');
    native.fail = null; native.mismatch = true; $('#save').click(); await wait();
    check($('#status').textContent.includes('fineTune'), 'Read-back detects a dropped serde field');
    native.mismatch = false; $('#save').click(); await wait();
    check($('#save').disabled && $('#status').textContent.startsWith('✓ Saved at'), 'Verified Save');
    check(native.saves.at(-1).fineTune === 120, 'Saved scale');
    check(native.previews.at(-1).fineTune === 120, 'Saved draft remains previewed');
    $('#scale').value = 125; $('#scale').dispatchEvent(new Event('input'));
    await native.emit('tauri://close-requested'); $('#close-discard').click(); await wait();
    check(native.hidden === 1 && native.previews.at(-1).fineTune === 120, 'Discard restores widget before closing');
    await native.emit('settings-reopened');
    check($('#scale').value === '120' && $('#save').disabled, 'Reopen restores saved settings');
    $('[data-category=providers]').click();
    $('[data-layout-provider=codex] button').click();
    $('#featured-provider').value = 'codex'; $('#featured-provider').dispatchEvent(new Event('change'));
    $('#save').click(); await wait();
    check(native.saves.at(-1).providerOrder[0] === 'codex' && native.saves.at(-1).featuredProvider === 'codex', 'Provider layout Save');
    $('[data-category=colors]').click();
    const paletteButton = name => [...document.querySelectorAll('#palette-tools button')].find(b => b.textContent === name);
    paletteButton('New palette').click();
    check(!$('#save').disabled, 'Palette creation is a draft');
    $('#save').click(); await wait();
    check(native.saves.at(-1).userPalettes.length === 1 && $('#save').disabled, 'Palette verified Save');
    const name = $('[data-palette-name]'); name.value = 'Unsaved'; name.dispatchEvent(new Event('input'));
    $('#revert').click(); check($('[data-palette-name]').value !== 'Unsaved', 'Palette edit Revert');
    paletteButton('Delete').click(); paletteButton('Delete palette').click();
    $('#save').click(); await wait();
    check(native.saves.at(-1).userPalettes.length === 0 && $('#save').disabled, 'Last palette deletion Save');
    let resumeConfig;
    native.providerConfigWait = new Promise(resolve => {resumeConfig = resolve;});
    native.fail = 'get_provider_config';
    const reopening = native.emit('settings-reopened');
    check($('#status').dataset.state === 'loading' && $('#save').disabled && $('#settings').inert, 'Provider settings pending');
    resumeConfig();
    await reopening;
    check($('#provider-settings').textContent.includes('Provider settings unavailable') && !$('#provider-settings input'), 'Failed read shows an error without editable provider choices');
    check($('#local-history').disabled && $('#local-history').indeterminate, 'Failed read keeps history consent unknown');
    const callsBeforeSave = native.calls.length;
    $('#quote-enabled').click();
    $('#save').click(); await wait();
    check(native.saves.at(-1).quoteEnabled && $('#save').disabled, 'Other settings remain saveable');
    check(!native.calls.slice(callsBeforeSave).some(c => ['configure_providers','set_local_history'].includes(c)), 'An unrelated Save preserves unknown permissions');
    native.fail = null;
    delete native.providerConfigWait;
    await native.emit('settings-reopened');
    check($('#provider-settings input') && !$('#local-history').disabled && !$('#local-history').indeterminate, 'Reopen recovers provider and history controls');
    return 'PASS: keyboard, Save/Revert, live preview without persistence, placement draft, errors, serde read-back, close/reopen, provider layout and user palettes';
  })()`));
  if (screenshots) {
    await b.evaluate(`document.querySelector('[data-category=queue]').click()`);
    await b.evaluate(`new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))`);
    await mkdir(screenshots, {recursive:true});
    const {data} = await b.cdp('Page.captureScreenshot',{format:'png'});
    await writeFile(join(screenshots, 'queue.png'), Buffer.from(data, 'base64'));
  }
  for (const platform of ['error','windows','macos','linux']) {
    await b.evaluate(`localStorage.setItem('settings-category','queue')`);
    await b.navigate('/?settings&desktop=' + platform, 'window.__SETTINGS_READY__');
    const state = await b.evaluate(`({
      queue: document.querySelector('[data-category=queue]').hidden,
      panel: document.querySelector('#category-queue').hidden,
      taskbar: document.querySelector('[data-category=taskbar]').hidden,
      loaded: window.__FAKE_NATIVE__.calls.includes('get_queue')
    })`);
    const linux = platform === 'linux';
    assert.deepEqual(state, {queue:!linux,panel:!linux,taskbar:platform !== 'windows',loaded:linux}, platform);
  }
  await b.navigate('/?settings&sample&platform=macos', 'window.__SETTINGS_READY__');
  assert.equal(await b.evaluate(`document.querySelector('[data-category=queue]').hidden`), true, 'Queue hidden in macOS sample');
  await b.evaluate(`localStorage.setItem('settings-category','appearance')`);
  await b.navigate('/?settings&sample', 'window.__SETTINGS_READY__');
  assert.equal(await b.evaluate(`document.querySelector('[aria-selected=true]').dataset.category`), 'theme', 'Legacy appearance category maps to Theme');
  const bindings = Object.keys(Function('return (' + (await readFile(new URL('../app/src/settings-window.js',import.meta.url),'utf8')).match(/export const bindings = ([\s\S]*?);/)[1] + ')')());
  assert.equal(await b.evaluate(`(${JSON.stringify(bindings)}).every(id => document.getElementById(id))`), true, 'All original binding IDs exist');
  assert.equal(await b.evaluate(`document.querySelector('#category-history').querySelectorAll('input,select').length`), 10);
  assert.equal(await b.evaluate(`/coming soon/i.test(document.querySelector('#category-history').textContent)`), false);
  assert.equal(await b.evaluate(`document.querySelectorAll('#settings>section').length`), 12);
  const destinations = {
    general:['start-at-login','show-extra-windows','autostart-status'],
    quote:['quote-enabled','quote-mode','quote-position','quote-navigation'],
    theme:['theme-picker','dot-count','reactor-motion'],
    colors:['palette','palette-grid','palette-tools','appearance','color-mode','accent','background','widget-opacity','background-opacity','accent-edge'],
    'shape-size':['scale','size-mode','fit-screen','reset-fine-tune','fit-height','match-physical-size','fit-fraction','fit-fine-tune','widget-provider-choices'],
    display:['reserved-top','reserved-bottom','position','place','lock-position','monitor-map','map-widget','placement-monitor','snap','disconnected','fallback-monitor','save-position','cancel-position','linux-layer','linux-margin','linux-monitor'],
    providers:['provider-settings','provider-order','featured-provider','featured-position','provider-colors'],
    notifications:['notify-enabled','notify-test','webhook-url','webhook-status'],
    queue:['queue-refresh','queue-status','queue-next','queue-jobs'],
    taskbar:['taskbar-enabled','taskbar-style','taskbar-theme','taskbar-window','taskbar-bars'],
    about:['runtime-diagnostics','native-collector','app-version','data-folder']
  };
  assert.deepEqual(await b.evaluate(`Object.entries(${JSON.stringify(destinations)}).flatMap(([category, ids]) => ids.filter(id => !document.getElementById(id)?.closest('#category-' + category)))`), [], 'Control destination inventory');
  assert.equal(await b.evaluate(`new Set([...document.querySelectorAll('[id]')].map(el => el.id)).size === document.querySelectorAll('[id]').length`), true, 'Unique IDs');

  let combinations = 0;
  for (const scheme of ['light','dark']) {
    await b.cdp('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:scheme}]});
    for (const platform of ['linux','windows']) {
      await b.navigate('/?settings&sample&platform=' + platform, 'window.__SETTINGS_READY__');
      assert.equal(await b.evaluate(`document.querySelector('[data-category=taskbar]').hidden`), platform !== 'windows');
      assert.equal(await b.evaluate(`document.querySelector('[data-category=queue]').hidden`), platform !== 'linux', 'Queue only in Linux sample');
      for (const width of [900,559,400]) {
        await b.cdp('Emulation.setDeviceMetricsOverride',{width,height:width === 900 ? 680 : 480,deviceScaleFactor:1,mobile:false});
        await b.evaluate(`new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))`);
        const result = await b.evaluate(`(() => {
          const tabs = [...document.querySelectorAll('[data-category]')].filter(t => !t.hidden);
          for (const tab of tabs) {
            tab.click();
            const content = document.querySelector('.settings-content');
            if (content.scrollWidth > content.clientWidth + 1 || document.documentElement.scrollWidth > innerWidth) throw Error('Overflow: ' + tab.dataset.category + ' at ' + innerWidth);
            const nav = document.querySelector('[role=tablist]'), navRect = nav.getBoundingClientRect(), tabRect = tab.getBoundingClientRect();
            if (innerWidth < 560 && (tabRect.left < navRect.left || tabRect.right > navRect.right)) throw Error('Active tab is not fully visible: ' + tab.dataset.category);
            if (tab.scrollWidth > tab.clientWidth + 1) throw Error('Tab label is clipped: ' + tab.dataset.category);
            if (innerWidth < 560 && tab.dataset.category === 'display' && document.querySelector('#monitor-map').getBoundingClientRect().height > 161) throw Error('Narrow monitor map is too tall');
            if (innerWidth < 560 && tab.dataset.category === 'providers') {
              const color = document.querySelector('[data-provider-color=claude]'), reset = color.nextElementSibling;
              if (Math.abs(color.getBoundingClientRect().top - reset.getBoundingClientRect().top) > 2) throw Error('Provider color controls do not share a row');
            }
          }
          if (innerWidth < 560 && document.querySelector('[role=tablist]').scrollWidth <= document.querySelector('[role=tablist]').clientWidth) throw Error('Narrow category tabs are not scrollable');
          return document.querySelector('[role=tablist]').getAttribute('aria-orientation');
        })()`);
        assert.equal(result, width < 560 ? 'horizontal' : 'vertical');
        combinations++;
        if (screenshots && platform === 'windows' && width !== 559) {
          await mkdir(screenshots,{recursive:true});
          for (const category of ['general','quote','theme','colors','shape-size','display','providers','notifications','history','taskbar','about']) {
            await b.evaluate(`document.querySelector('[data-category=${category}]').click();document.querySelector('.settings-content').scrollTop=0`);
            const png = await b.cdp('Page.captureScreenshot',{format:'png'});
            await writeFile(screenshots + '/' + category + '-' + scheme + '-' + width + '.png',Buffer.from(png.data,'base64'));
            const details = category === 'colors' ? ['palette-grid'] : category === 'providers' ? ['provider-colors'] : category === 'shape-size' ? ['scale'] : category === 'display' ? ['place'] : [];
            for (const id of details) {
                await b.evaluate(`document.getElementById('${id}').scrollIntoView({block:'center'})`);
                const detail = await b.cdp('Page.captureScreenshot',{format:'png'});
                await writeFile(screenshots + '/detail-' + id + '-' + scheme + '-' + width + '.png',Buffer.from(detail.data,'base64'));
            }
          }
        }
      }
    }
  }
  console.log(await b.evaluate(`(() => {
    const $ = s => document.querySelector(s);
    $('[data-category=theme]').click();
    const themes = [...document.querySelectorAll('[data-theme]')];
    for (const theme of themes) {
      theme.click();
      if ($('#status').dataset.state === 'failure' || theme.getAttribute('aria-pressed') !== 'true') throw Error('Theme controls: ' + theme.dataset.theme);
      if (getComputedStyle($('.setting-copy')).fontFamily !== 'system-ui, sans-serif') throw Error('System font');
    }
    return 'PASS: settings remain available across ' + themes.length + ' themes';
  })()`));
  assert.equal(await b.evaluate(`document.querySelectorAll('input[type=checkbox]:not([role=switch])').length`), 0, 'Every boolean uses a switch');
  assert.equal(await b.evaluate(`document.querySelectorAll('[data-category] svg').length`), 12, 'Consistent menu SVGs');
  assert.equal(await b.evaluate(`document.querySelectorAll('fieldset:not(.settings-group)').length`), 0, 'Every group has a separate card');
  const contrast = await auditSettings(b);
  assert.deepEqual(contrast.failures, [], 'Chrome text contrast');
  console.log('PASS: twelve categories, original bindings, platform visibility, History and Queue controls, storage, ' + combinations + ' responsive combinations, light/dark contrast');
});

test('First-run provider setup explains missing tools and keeps collection opt-in', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `
    window.__QUOTA_DOCS_FIXTURE__ = {
      settings: {theme: 'system'},
      snapshot: {providers: []},
      providerConfig: {
        initialized: false,
        providers: {codex: {enabled: false}, claude: {enabled: false}},
        disclosures: {codex: 'Fictional CLI source', claude: 'Fictional local source'},
        detected: {},
      },
    };
  `});
  await b.navigate('/?sample=a1', 'window.__QUOTA_DOCS_READY__');
  const state = await b.evaluate(`(() => {
    const onboarding = document.querySelector('#provider-onboarding');
    return {visible: !onboarding.hidden, text: onboarding.textContent,
      checked: onboarding.querySelectorAll('input:checked').length};
  })()`);
  assert.equal(state.visible, true);
  assert.equal(state.checked, 0);
  assert.match(state.text, /add providers later in Settings → Providers/);
  assert.match(state.text, /Install Codex CLI \(codex\) and sign in/);
  assert.match(state.text, /Set up Claude Code \(claude\) and sign in/);
  await b.evaluate(`document.querySelector('#provider-onboarding button').click()`);
  assert.deepEqual(await b.evaluate('window.__QUOTA_DOCS_PROVIDER_SELECTION__'), []);
});
