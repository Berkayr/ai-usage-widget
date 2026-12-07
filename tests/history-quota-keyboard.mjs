import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdtemp, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import test from 'node:test';
import {pathToFileURL} from 'node:url';

// A source-only fixture runs the real history renderer and styles without a Vite build.
test('Daily quota peaks are a single keyboard stop in panel and card modes', {timeout: 30_000}, async t => {
  const dir = await mkdtemp(join(tmpdir(), 'history-quota-'));
  const page = join(dir, 'index.html');
  const src = name => new URL(`../app/src/${name}`, import.meta.url).href;
  await writeFile(page, `<!doctype html><meta charset="utf-8">
    <link rel="stylesheet" href="${src('history.css')}">
    <div id="widget" class="widget" style="width:250px;zoom:.697;--textPrimary:#222"><button id="gear">Settings</button><div id="providers"></div></div>
    <script type="module">
      import * as history from ${JSON.stringify(src('history.js'))};
      const widget = document.querySelector('#widget'), root = document.querySelector('#providers');
      const now = new Date(2026, 11, 6, 12);
      const provider = {id:'claude', label:'Claude', quota_history:{
        as_of:'2026-12-06', average:32, today:64, current_streak:1, best_streak:1,
        daily_peaks:[{date:'2026-12-06',used_percent:64},{date:'2026-12-05',used_percent:null},{date:'2026-12-04',used_percent:0}]}};
      window.draw = mode => {
        const retained = history.focusedQuotaPeak?.(widget);
        root.innerHTML = '<div class="provider-card">Claude</div>';
        history.mountHistory(widget, root, [provider], {
          historyEnabled:true, historyMode:mode, historyPanelLayout:'single', historyPanelOpen:true
        }, {open:'claude'}, () => draw(mode), () => {}, now, [provider], undefined, retained);
      };
      draw('panel');
    </script>`);
  const chrome = spawn(process.env.CHROME_BIN || '/opt/google/chrome/chrome', [
    '--headless', ...(process.env.CHROME_NO_SANDBOX === '1' ? ['--no-sandbox'] : []),
    '--disable-gpu', '--disable-dev-shm-usage', '--disable-background-networking',
    '--allow-file-access-from-files', '--remote-debugging-pipe', `--user-data-dir=${dir}/profile`, 'about:blank',
  ], {stdio:['ignore','ignore','ignore','pipe','pipe']});
  const pending = new Map();
  let seq = 0, buf = '', session;
  const invalidate = error => {
    for (const {reject} of pending.values()) reject(error);
    pending.clear();
  };
  chrome.on('error', invalidate);
  chrome.on('exit', code => invalidate(Error(`Chrome exited: ${code}`)));
  t.after(async () => {
    if (chrome.pid && chrome.exitCode === null && chrome.signalCode === null) {
      const closed = once(chrome, 'exit');
      chrome.kill('SIGKILL');
      await closed;
    }
    await rm(dir, {recursive:true, force:true, maxRetries:5, retryDelay:100});
  });
  chrome.stdio[4].setEncoding('utf8').on('data', chunk => {
    buf += chunk;
    for (let end; (end = buf.indexOf('\0')) >= 0;) {
      const message = JSON.parse(buf.slice(0, end));
      buf = buf.slice(end + 1);
      const request = pending.get(message.id);
      if (!request) continue;
      pending.delete(message.id);
      if (message.error) request.reject(Error(message.error.message));
      else request.resolve(message.result);
    }
  });
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++seq;
    pending.set(id, {resolve, reject});
    chrome.stdio[3].write(JSON.stringify({id, method, params, sessionId:session}) + '\0', error => {
      if (error) invalidate(error);
    });
  });
  const read = async expression => {
    const result = await send('Runtime.evaluate', {expression, returnByValue:true});
    assert.equal(result.exceptionDetails, undefined, JSON.stringify(result.exceptionDetails));
    return result.result.value;
  };
  const key = async (key, windowsVirtualKeyCode, modifiers = 0) => {
    for (const type of ['keyDown','keyUp']) await send('Input.dispatchKeyEvent', {type, key, code:key, windowsVirtualKeyCode, modifiers});
  };
  const {targetId} = await send('Target.createTarget', {url:'about:blank'});
  ({sessionId:session} = await send('Target.attachToTarget', {targetId, flatten:true}));
  await send('Page.navigate', {url:pathToFileURL(page).href});
  for (let i = 0; i < 80 && !await read('Boolean(document.querySelector(".history-quota-peaks li"))'); i++) {
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  await send('Page.bringToFront');
  const visible = () => read(`(() => {
    const label = document.querySelector('.history-quota-selection');
    return label?.getBoundingClientRect().height > 0 ? label.textContent : null;
  })()`);
  for (const mode of ['panel','card']) await t.test(mode, async () => {
    await read(`(() => { draw('${mode}');
      const chart = document.querySelector('.history-quota');
      for (const id of ['before','after']) document.querySelector('#' + id)?.remove();
      chart.insertAdjacentHTML('beforebegin','<button id="before">Before</button>');
      chart.insertAdjacentHTML('afterend','<button id="after">After</button>');
      document.querySelector('#before').focus(); })()`);
    assert.equal(await read(`document.querySelectorAll('.history-quota-peaks [tabindex="0"]').length`), 1);
    assert.equal(await visible(), null, 'the compact chart does not display a detail when unfocused');
    await key('Tab', 9);
    assert.equal(await visible(), '2026-12-06: 64%');
    assert.equal(await read(`getComputedStyle(document.activeElement).outlineStyle`), 'solid');
    assert.equal(await read(`new Set([...document.querySelectorAll('.history-quota-peaks li')].map(e => e.getBoundingClientRect().bottom)).size`), 1);
    await key('ArrowLeft', 37);
    assert.equal(await visible(), '2026-12-05: No data');
    await key('ArrowLeft', 37);
    assert.equal(await visible(), '2026-12-04: 0%');
    await key('End', 35);
    assert.equal(await visible(), '2026-12-06: 64%');
    await key('Home', 36);
    assert.equal(await visible(), '2026-12-04: 0%');
    await key('ArrowRight', 39);
    assert.equal(await visible(), '2026-12-05: No data');
    await key('Tab', 9);
    assert.equal(await read('document.activeElement.id'), 'after');
    await key('Tab', 9, 8);
    assert.equal(await visible(), '2026-12-05: No data');
    await key('Tab', 9, 8);
    assert.equal(await read('document.activeElement.id'), 'before');
    await key('Tab', 9);
    await read(`document.querySelector('#widget').before(document.querySelector('#before'));
      document.querySelector('#widget').after(document.querySelector('#after')); draw('${mode}');`);
    assert.equal(await visible(), '2026-12-05: No data', 'redraw restores the focused day');
    await read(`document.querySelector('#after').focus(); draw('${mode}');`);
    assert.equal(await read('document.activeElement.id'), 'after', 'redraw does not steal outside focus');
  });
});
