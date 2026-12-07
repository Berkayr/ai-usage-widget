// Compose the store images from the real frontend and a fixed, fictional snapshot.
import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdir, mkdtemp, readFile, rename, rm, stat, writeFile} from 'node:fs/promises';
import {resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {browser} from '../../tests/helpers/browser.mjs';
import {RESET_CREDIT_METER_ID} from '../../app/src/limits.js';
import {compressPng} from './png.mjs';

const run = promisify(execFile);
process.chdir(fileURLToPath(new URL('../..', import.meta.url)));
const output = resolve('docs/store');
const read = path => readFile(path, 'utf8');
const fixture = JSON.parse(await read('docs/tools/fixtures/quotas.json'));
const now = Date.parse(fixture.generated_at);
const day = 86_400_000;
const dateAt = days => new Date(now + days * day).toISOString();
const snapshot = {
  ...fixture,
  providers: fixture.providers.map(({plan, ...provider}) => ({
    ...provider, captured_at: fixture.generated_at,
    windows: provider.windows.filter(window => !window.hidden_by_default).map(window =>
      provider.id === 'gemini' && window.kind === 'session' ? {...window, used_percent: 86} : window),
  })),
};
const [claude, codex] = snapshot.providers;
const only = (...providers) => ({...snapshot, providers});
const logo = Buffer.from(await read('docs/assets/logo.svg')).toString('base64');
const daily = Array.from({length: 30}, (_, i) => ({
  date: dateAt(i - 29).slice(0, 10),
  tokens: (3 + ((i * 13 + 7) % 17)) * 115_000,
}));
const history = only({
  ...claude,
  history: {scope: 'local', daily},
  quota_history: {
    as_of: daily.at(-1).date, average: 60, today: 34,
    peak: {date: daily.at(-3).date, used_percent: 91},
    this_week: 64, last_week: 56, current_streak: 14, best_streak: 14,
    daily_peaks: [34, 73, 91, 65, 53, 80, 52, 48, 77, 51, 42, 68, 61, 43]
      .map((used_percent, i) => ({date: daily.at(-1 - i).date, used_percent})),
  },
}, codex);
const credits = only({...codex, limit_meters: [{
  id: RESET_CREDIT_METER_ID, label: 'Reset credits', unit: 'credits', remaining: 2,
  primary: false, credit_expiries: [3, 10].map(dateAt),
}]});

const defaults = {
  appearance: 'dark', colorMode: 'vivid', shape: 'portrait',
  sizeMode: 'fixed', scale: 100, fitHeight: true, quoteEnabled: false,
  showExtraWindows: false, historyEnabled: false, historyMode: 'panel',
  historyPanelLayout: 'single', historyPanelOpen: false, position: 'Top left',
  featuredProvider: 'none', status_badge: {enabled: false},
};
const ember = {theme: 'dot-matrix', palette: 'ember'};
const glass = {theme: 'liquid-glass', palette: 'neutral', backgroundOpacity: 83};
const widget = (title, key, zoom, width = 340) => frame(title, key, width, 760, zoom);
function frame(title, key, width, height, zoom) {
  const view = {settings: 'settings&sample=a1', tray: 'tray-popup'}[key] ?? 'sample=a1';
  return `<div class="capture" style="--width:${width}px;--height:${height}px;--zoom:${zoom}">
    <iframe title="${title}" data-view="${key}" src="/?${view}&store=${key}"
      width="${width}" height="${height}"></iframe></div>`;
}
const widgetScenes = {
  hero: [{...ember, scale: 90}, snapshot],
  'dot-matrix': [ember, only(claude)],
  'liquid-glass': [glass, only(claude)],
  'retro-lcd': [{theme: 'retro-lcd', palette: 'amber-cell', appearance: 'light'}, only(claude)],
  pastel: [{theme: 'pastel', appearance: 'light'}, only(claude)],
  history: [{...glass, historyEnabled: true, historyPanelOpen: true}, history],
  credits: [{theme: 'crisp', palette: 'harbor', limitVisibility: {'codex/reset-credits': true}}, credits],
  desktop: [glass, only(claude, codex)],
  social: [ember, only(claude)],
};

const themeSamples = [
  ['Dot Matrix', 'dot-matrix'], ['Clear Glass', 'liquid-glass'],
  ['Retro LCD', 'retro-lcd'], ['Pastel Pink', 'pastel'],
];
const editor = `<section class="editor window" aria-label="Fictional code editor">
  <header class="window-title">workspace <span>–</span> quota-window.ts</header>
  <div class="editor-workspace">
    <aside><b>Files</b><div class="active-file">quota-window.ts</div><div>quota-window.test.ts</div><div>README.md</div></aside>
    <div><div class="editor-tab">quota-window.ts</div>
      <pre><code><i>// Find the next scheduled reset.</i>

<b>type</b> <em>QuotaWindow</em> = {
  resetAt: <em>Date</em>
  usedPercent: <em>number</em>
}

<b>export function</b> <em>nextReset</em>(
  windows: QuotaWindow[],
  now = <b>new</b> <em>Date</em>(),
) {
  <b>return</b> windows
    .<em>filter</em>(({ resetAt }) <b>=&gt;</b> resetAt &gt; now)
    .<em>sort</em>((a, b) <b>=&gt;</b> +a.resetAt - +b.resetAt)[<strong>0</strong>]
}</code></pre></div>
  </div>
  <footer class="editor-status">TypeScript <span>UTF-8</span></footer>
</section>`;

function panel() {
  const cells = snapshot.providers.map((provider, i) => {
    const {used_percent: usage} = provider.windows[0];
    return `<span class="panel-reading" style="--used:${usage}%"
      data-level="${usage >= 80 ? 'high' : usage >= 50 ? 'medium' : 'normal'}">
      ${['CL', 'CX', 'GM'][i]} <b>${usage}%</b><i></i></span>`;
  });
  return `<section class="plasma-panel" aria-label="Illustrated KDE Plasma panel">
    <span class="launcher" aria-hidden="true">▦</span><div class="panel-readings">${cells.join('')}</div>
    <span class="panel-tray" aria-label="AI Usage tray icon"><img src="data:image/svg+xml;base64,${logo}" alt=""></span>
    <time>12:00</time></section>`;
}
const value = 'AI coding quotas and reset times on your desktop.';
const scenes = [
  ['hero', 'AI Usage', value, editor + widget('Three-provider quota widget', 'hero', 1.03)],
  ['themes', 'Make it yours', 'Choose from 17 themes with light and dark appearances.',
    themeSamples.map(([title, key]) => `<figure>${widget(title, key, 1.38, 294)}<figcaption>${title}</figcaption></figure>`).join('')],
  ['history', 'Look back at your usage', 'Compare daily token totals and quota peaks in Clear Glass.',
    widget('Clear Glass usage history and quota peaks', 'history', 1.20, 880)],
  ['reset-credits', 'See when credits expire', 'Check remaining Codex reset credits and upcoming expiries.',
    widget('Codex card with two reset credits', 'credits', 1.55) +
    `<dl class="credit-key">
      <div class="danger"><dt>Under 7 days</dt><dd>Expires soon</dd></div>
      <div class="warning"><dt>7 to under 14 days</dt><dd>Upcoming expiry</dd></div>
    </dl>`],
  ['desktop-integration', 'Keep quotas close', 'The AI Usage tray popup opens above the illustrated KDE Plasma 6 panel.',
    widget('AI Usage desktop widget', 'desktop', 1.05) +
    `<div class="tray-window window"><header class="window-title">AI Usage tray popup</header>
      ${frame('AI Usage tray popup', 'tray', 350, 520, 1.18)}</div>${panel()}`],
  ['settings', 'Tune your widget', 'Preview themes and adjust the widget from Settings.',
    `<div class="window"><header class="window-title">AI Usage Settings</header>
      ${frame('AI Usage Settings', 'settings', 1240, 652, 1)}</div>`],
  ['social-preview', 'AI Usage', value, widget('Quota widget', 'social', 1.14)],
];

const font = (await readFile('app/src/fonts/inter-variable.woff2')).toString('base64');
const css = await read('docs/tools/store-scenes.css');
function composition([name, title, caption, body]) {
  const mark = name === 'hero' || name === 'social-preview'
    ? `<img src="data:image/svg+xml;base64,${logo}" alt="">` : '';
  return `<!doctype html><html lang="en"><meta charset="utf-8"><title>${name}</title>
    <style>@font-face{font-family:Inter;src:url(data:font/woff2;base64,${font}) format('woff2');font-weight:100 900}${css}</style>
    <main class="${name}"><header class="caption"><div>${mark}<h1>${title}</h1></div><p>${caption}</p></header>
    <div class="stage">${body}</div></main></html>`;
}

async function prepareFrame(frame, variants, defaults) {
  const view = frame.dataset.view;
  const win = frame.contentWindow;
  const render = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  const ready = () => view === 'settings' ? win.__SETTINGS_READY__ :
    view === 'tray' ? win.document.documentElement.dataset.theme === 'dot-matrix' : win.__AI_USAGE_DEMO__;
  for (let attempt = 0; attempt < 150 && !ready(); attempt++) {
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  invariant(ready(), 'Sample did not finish loading');
  const doc = win.document;
  if (view === 'settings') {
    doc.querySelector('[data-category=theme]').click();
  } else if (view !== 'tray') {
    const [settings, snapshot] = variants[view];
    const sceneStyle = {
      'liquid-glass': `#app {background:
        radial-gradient(ellipse at 4% 12%, #889cb5, transparent 62%),
        radial-gradient(ellipse at 99% 78%, #496a86, transparent 63%), #26303e}`,
      history: '.history-panel .history-quota-peaks {height:7.5rem}',
    }[view];
    if (sceneStyle) {
      // The glass samples its own document, and chart styling is local to the capture.
      const style = doc.createElement('style');
      style.textContent = sceneStyle;
      doc.head.append(style);
    }
    await win.__AI_USAGE_DEMO__.setSettings({...defaults, ...settings});
    await win.__AI_USAGE_DEMO__.setSnapshot(snapshot);
    invariant(doc.documentElement.dataset.theme === settings.theme, 'Wrong theme');
    invariant(doc.querySelectorAll('.provider-card').length === snapshot.providers.length,
      'Wrong number of provider cards');
    invariant(!doc.querySelector('.provider-card .empty-window'), 'Empty provider card');
    const countdowns = [...doc.querySelectorAll('.quota-window .reset')];
    invariant(countdowns.length && countdowns.every(el => el.textContent.trim()), 'Missing countdown');
  }
  await doc.fonts.ready;
  await render();

  const surface = doc.querySelector({settings: '.settings-shell', tray: '.tray-panel'}[view] ?? '#widget');
  const box = surface.getBoundingClientRect();
  const width = Math.ceil(box.right);
  const height = Math.ceil(box.bottom);
  invariant(width <= frame.width && height <= frame.height, `Surface clipped at ${width} × ${height}`);
  frame.style.width = `${width}px`;
  frame.style.height = `${height}px`;
  frame.style.borderRadius = win.getComputedStyle(surface).borderRadius;
  frame.parentElement.style.setProperty('--width', `${width}px`);
  frame.parentElement.style.setProperty('--height', `${height}px`);
  await render();
  if (view === 'history') {
    const body = doc.querySelector('.history-panel .history-body');
    invariant(body?.querySelector('.history-quota-peaks')?.children.length === 14, 'Missing daily peaks');
    invariant(body?.querySelectorAll('.history-days .history-bar').length >= 7, 'Missing token chart');
    invariant(body.scrollHeight <= body.clientHeight + 1,
      `History details clipped (${body.scrollHeight}px in ${body.clientHeight}px)`);
  }
  if (view === 'credits') {
    for (const level of ['danger', 'warn']) {
      invariant(doc.querySelector(`.reset-credit-line [data-expiry=${level}]`), `Missing ${level} expiry`);
    }
  }
  if (view === 'tray') {
    const body = doc.querySelector('.tray-content');
    invariant(doc.querySelector('.tray-ring b')?.textContent === '34%', 'Missing tray quota');
    invariant(body.scrollHeight <= body.clientHeight + 1, 'Tray details clipped');
  }
  if (view === 'settings') {
    const picker = doc.querySelector('#theme-picker');
    invariant(picker?.children.length && picker.getBoundingClientRect().bottom <
      doc.querySelector('.settings-content').getBoundingClientRect().bottom, 'Settings theme picker clipped');
  }

  function invariant(condition, message) {
    if (!condition) throw Error(view + ': ' + message);
  }
}

async function capture(browser, scene, directory) {
  const [name] = scene;
  const social = name === 'social-preview';
  const [width, height] = social ? [1280, 640] : [1920, 1080];
  await browser.cdp('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  await browser.evaluate(`(() => {
    const base = '<base href="' + location.origin + '/">';
    const meta = '<meta charset="utf-8">';
    const html = ${JSON.stringify(composition(scene))}.replace(meta, meta + base);
    location.href = URL.createObjectURL(new Blob([html], {type: 'text/html;charset=utf-8'}));
  })()`);
  for (let attempt = 0; attempt < 150; attempt++) {
    if (await browser.evaluate(`document.title === ${JSON.stringify(name)} && document.readyState === 'complete'`)) break;
    await delay(50);
  }
  await browser.evaluate(`(async () => {
    if (document.title !== ${JSON.stringify(name)}) throw Error('Composition did not load');
    await document.fonts.ready;
    await Promise.all([...document.querySelectorAll('iframe')].map(frame =>
      (${prepareFrame.toString()})(frame, ${JSON.stringify(widgetScenes)}, ${JSON.stringify(defaults)})));
    const bounds = document.querySelector('.stage').getBoundingClientRect();
    for (const element of document.querySelectorAll('.capture, .window, figure, .plasma-panel')) {
      const r = element.getBoundingClientRect();
      if (r.left < bounds.left || r.top < bounds.top || r.right > bounds.right || r.bottom > bounds.bottom)
        throw Error('Composition clips ' + (element.querySelector('iframe')?.title || element.className) +
          ': ' + JSON.stringify({surface: r.toJSON(), stage: bounds.toJSON()}));
    }
  })()`);
  const {data} = await browser.cdp('Page.captureScreenshot', {format: 'png'});
  const png = compressPng(Buffer.from(data, 'base64'));
  assert.equal(png.readUInt32BE(16), width);
  assert.equal(png.readUInt32BE(20), height);
  assert.ok(png.length < 600_000, `${name} exceeds 600 KB (${png.length} bytes)`);
  await writeFile(resolve(directory, name + '.png'), png);
}

async function init(browser) {
  await browser.cdp('Network.enable');
  await browser.cdp('Network.setBlockedURLs', {urlPatterns: [
    {urlPattern: 'http://127.0.0.1:*', block: false},
    {urlPattern: 'http://*', block: true},
    {urlPattern: 'https://*', block: true},
  ]});
  await browser.cdp('Emulation.setTimezoneOverride', {timezoneId: 'UTC'});
  await browser.cdp('Emulation.setLocaleOverride', {locale: 'en-US'});
  await browser.cdp('Emulation.setEmulatedMedia', {features: [
    {name: 'prefers-color-scheme', value: 'dark'}, {name: 'prefers-reduced-motion', value: 'reduce'},
  ]});
  await browser.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(() => {
    const RealDate = Date;
    window.Date = class extends RealDate {
      constructor(...args) { super(...(args.length ? args : [${now}])); }
      static now() { return ${now}; }
    };
    if (new URLSearchParams(location.search).get('store') !== 'tray') return;
    let callback = 0;
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener() {}};
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => ++callback,
      async invoke(command) {
        if (command === 'get_snapshot') return {snapshot: ${JSON.stringify(snapshot)}};
        if (command === 'get_tray_settings') return ${JSON.stringify({
          ...defaults, ...ember, privacy: {hide_account: true}, tray: {provider: 'claude'},
        })};
        if (command === 'plugin:event|listen') return ++callback;
        if (command === 'resize_popup') return;
        throw Error('Unexpected tray command: ' + command);
      }
    };
  })()`});
  await browser.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
}

async function animate(directory) {
  const frames = scenes.slice(0, -1).map(([name]) => `file '${name}.png'\nduration 2.4`);
  frames.push(`file '${scenes.at(-2)[0]}.png'`);
  await writeFile(resolve(directory, 'frames.txt'), frames.join('\n') + '\n');
  await run('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-threads', '2',
    '-f', 'concat', '-i', resolve(directory, 'frames.txt'), '-vf', 'scale=960:540:flags=lanczos',
    '-c:v', 'libwebp_anim', '-quality', '87', '-loop', '0', '-fps_mode', 'vfr', '-an',
    resolve(directory, 'demo.webp')]);
}

await mkdir(output, {recursive: true});
const temporary = await mkdtemp(resolve(output, '.capture-'));
process.env.CHROME_BIN ??= '/opt/brave-origin-bin/brave';
let b;
try {
  b = await browser();
  await init(b);
  for (const scene of scenes) await capture(b, scene, temporary);
  await animate(temporary);
  for (const name of [...scenes.map(([name]) => name + '.png'), 'demo.webp']) {
    const destination = resolve(output, name);
    await rename(resolve(temporary, name), destination);
    console.log(`${name} (${(await stat(destination)).size} bytes)`);
  }
} finally {
  try { await b?.close(); }
  finally { await rm(temporary, {recursive: true, force: true}); }
}
