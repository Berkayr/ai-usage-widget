import assert from 'node:assert/strict';
import test from 'node:test';
import {browser} from './helpers/browser.mjs';

test('theme settings load registered themes and fall back for unknown names', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.navigate('/?sample', 'window.__AI_USAGE_DEMO__');
  const themes = await b.call(async names => {
    const api = window.__AI_USAGE_DEMO__;
    const loaded = [];
    for (const theme of names) {
      await api.setSettings({theme});
      loaded.push(document.documentElement.dataset.theme);
    }
    return loaded;
  }, ['terminal', 'constructor', '__proto__', 'unknown "theme" & <label>', 'dot-matrix']);
  assert.deepEqual(themes, ['terminal', 'system', 'system', 'system', 'dot-matrix']);
});

test('live widget explains first-run, missing provider, and configuration failures', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(() => {
    const query = new URLSearchParams(location.search);
    const scenario = query.get('fixture');
    let callbacks = 0;
    const records = {
      'signed-out': {id:'codex', state:'AUTH_REQUIRED', windows:[]},
      future: {id:'codex', state:'OK', windows:[{id:'five_hour', kind:'session', used_percent:28}],
        captured_at:new Date(Date.now() + 3600000).toISOString()},
    };
    const provider = records[scenario] || {id:'codex', state:'NOT_INSTALLED', windows:[]};
    const providers = scenario === 'mixed'
      ? [provider, {id:'claude', state:'OK', windows:[{kind:'session', used_percent:42}]}]
      : [provider];
    window.__TAURI_INTERNALS__ = {
      metadata:{currentWindow:{label:'main'},currentWebview:{label:'main'}},
      transformCallback:() => ++callbacks,
      invoke: async (cmd, args = {}) => {
        switch (cmd) {
          case 'load_settings': return {theme:'system', shape: query.get('shape') || 'portrait', widgetProviders:['codex','claude']};
          case 'get_monitor_scale': return 1;
          case 'get_desktop_info': return {platform:'linux'};
          case 'get_placement_monitors': return {monitors:[{primary:true,width:1920,height:1080,scale:1}]};
          case 'get_snapshot': return {snapshot: scenario === 'corrupt' || scenario === 'python'
            ? {providers:null} : {generated_at: new Date().toISOString(), providers}};
          case 'get_provider_config':
            if (scenario === 'python') throw 'Python 3.10+ was not found. Install python3 and restart the widget.';
            if (scenario === 'config') throw 'Unable to read provider settings. Check config.json and its permissions.';
            return {initialized:scenario !== 'clean', providers:{codex:{enabled:scenario !== 'clean'},claude:{enabled:scenario === 'mixed'}},
              disclosures:{codex:'Reads quota through the Codex CLI.'}, detected:{}};
          case 'plugin:event|listen': return args.handler;
        }
      }
    };
  })()`});

  await b.navigate('/?fixture=clean', 'document.querySelector("#provider-onboarding button")');
  assert.equal(await b.evaluate('document.querySelector("#provider-onboarding input").checked'), false);
  assert.match(await b.evaluate('document.querySelector("#provider-onboarding").textContent'), /Choose what to track/);

  for (const shape of ['portrait', 'circle', 'pill']) {
    await b.navigate(`/?fixture=missing&shape=${shape}`, 'document.querySelector("#providers")?.childElementCount');
    assert.match(await b.evaluate('document.querySelector("#providers").textContent'), /Setup required/, shape);
    await b.navigate(`/?fixture=mixed&shape=${shape}`, 'document.querySelector("#providers")?.childElementCount');
    const text = await b.evaluate('document.querySelector("#providers").textContent');
    assert.match(text, /Claude.*42%|42%.*Claude/s, shape);
    assert.doesNotMatch(text, /Codex|Setup required/, shape);
  }
  await b.navigate('/?fixture=signed-out', 'document.querySelector("#providers")?.childElementCount');
  assert.match(await b.evaluate('document.querySelector("#providers").textContent'), /Sign-in required/);

  await b.navigate('/?fixture=future', 'document.querySelector("#providers")?.childElementCount');
  assert.equal(await b.evaluate('document.querySelector(".status-badge")?.textContent'), 'STALE');

  await b.navigate('/?fixture=corrupt&shape=circle', 'document.querySelector("#providers")?.childElementCount');
  assert.match(await b.evaluate('document.querySelector("#providers").textContent'), /NO DATA YET/);
  for (const [fixture, message] of [
    ['python', /Python 3\.10\+ was not found/],
    ['config', /Check config\.json and its permissions/],
  ]) {
    await b.navigate(`/?fixture=${fixture}`, 'document.querySelector("#provider-config-error button")');
    assert.match(await b.evaluate('document.querySelector("#provider-config-error").textContent'), message);
    assert.equal(await b.evaluate('document.querySelector("#provider-onboarding").hidden'), true);
  }
});
