// Capture the widget in an isolated Brave profile with a fixed, fictional snapshot.
import {execFile} from 'node:child_process';
import {mkdtemp, readFile, rename, rm, stat, writeFile} from 'node:fs/promises';
import {basename, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {browser} from '../../tests/helpers/browser.mjs';
import {compressPng} from './png.mjs';

const run = promisify(execFile);
const root = fileURLToPath(new URL('../..', import.meta.url));
process.chdir(root);
process.env.CHROME_BIN ??= '/opt/brave-origin-bin/brave';
const output = resolve('docs/screenshots');
const snapshot = JSON.parse(await readFile('docs/tools/fixtures/quotas.json', 'utf8'));
snapshot.providers = snapshot.providers.slice(0, 2);
const now = Date.parse(snapshot.generated_at);
const day = 86_400_000;
for (const [index, provider] of snapshot.providers.entries()) {
  provider.history = {
    scope: index ? 'account' : 'local',
    daily: Array.from({length: 30}, (_, i) => ({
      date: new Date(now - (29 - i) * day).toISOString().slice(0, 10),
      tokens: (3 + ((i * 13 + index * 7) % 17)) * (index ? 72_000 : 115_000),
    })),
  };
}
const [claude, codex] = snapshot.providers;
const creditSnapshot = {...snapshot, providers: [{...codex, limit_meters: [{
  id: 'meter/main/reset-credits', label: 'Reset credits', unit: 'credits', remaining: 3,
  primary: false, credit_expiries: [3, 10, 25].map(days => new Date(now + days * day).toISOString()),
}]}]};
const themes = [
  ['dot-matrix', 'Dot Matrix', 'dark'],
  ['liquid-glass', 'Clear Glass', 'dark'],
  ['retro-lcd', 'Retro LCD', 'light'],
  ['pastel', 'Pastel Pink', 'light'],
  ['terminal', 'Terminal', 'dark'],
  ['crisp', 'Crisp', 'light'],
];
const wide = {width: 860, height: 500};
const tile = {width: 370, height: 340};
const basics = {
  colorMode: 'vivid', shape: 'portrait', sizeMode: 'fixed', scale: 85,
  fitHeight: true, quoteEnabled: false, showExtraWindows: false,
  historyEnabled: false, historyMode: 'panel', historyPanelLayout: 'single',
  historyPanelOpen: false, position: 'Top left', featuredProvider: 'none',
  background: null, widgetOpacity: 100, backgroundOpacity: 100, limitVisibility: {},
};

const temporary = await mkdtemp(resolve(output, '.capture-'));
let b;
const generated = [];
async function png(name) {
  const {data} = await b.cdp('Page.captureScreenshot', {format: 'png'});
  const path = resolve(temporary, name + '.png');
  await writeFile(path, compressPng(Buffer.from(data, 'base64')));
  return path;
}

async function scene({theme, title, appearance, subtitle, note = 'Fictional data',
  data = snapshot, history = false, credits = false, layout = 'wide', width, height, backdrop}) {
  await b.cdp('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  await b.evaluate(`(async () => {
    const demo = window.__AI_USAGE_DEMO__;
    const settings = ${JSON.stringify({
      ...basics, theme, appearance, historyEnabled: history,
      ...(theme === 'dot-matrix' ? {palette: 'ember'} : {}),
      ...(theme === 'liquid-glass' ? {widgetOpacity: 100, backgroundOpacity: 60} : {}),
      ...(credits ? {scale: 100, limitVisibility: {'codex/reset-credits': true}} : {}),
    })};
    await demo.setSettings(settings);
    await demo.setSnapshot(${JSON.stringify(data)});
    const caption = document.querySelector('#showcase-caption');
    document.body.dataset.showcase = ${JSON.stringify(layout)};
    // Light themes can sit on the dark backdrop so the README gallery and demo read as one surface.
    document.body.dataset.showcaseMode = ${JSON.stringify(backdrop ?? appearance)};
    document.body.dataset.showcaseCredits = String(${credits});
    caption.querySelector('h1').textContent = ${JSON.stringify(title)};
    caption.querySelector('p').textContent = ${JSON.stringify(subtitle ?? '')};
    caption.querySelector('small').textContent = ${JSON.stringify(note)};
    if (${history}) document.querySelector('.history-toggle').click();
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    await document.fonts.ready;
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const bounds = document.querySelector('#widget').getBoundingClientRect();
    if (bounds.left < 0 || bounds.right > innerWidth || bounds.top < 0 || bounds.bottom > innerHeight)
      throw Error('Widget outside capture: ' + JSON.stringify(bounds));
    if (document.documentElement.dataset.theme !== settings.theme ||
        document.querySelectorAll('.provider-card').length !== ${data.providers.length})
      throw Error('Capture did not render the requested theme and providers');
    if (${history}) {
      const days = document.querySelectorAll('.history-day-chart button');
      if (!days.length) throw Error('History panel did not open with a daily chart');
      days[days.length - 4].click();
      if (document.querySelector('.history-day-details').hidden) throw Error('Missing day breakdown');
    }
    if (${credits} && !['danger', 'warn'].every(level =>
        document.querySelector('.reset-credit-line [data-expiry=' + level + ']')))
      throw Error('Color-coded credit expiry line did not render');
  })()`);
}

async function still(name, options) {
  await scene(options);
  await png(name);
  generated.push(name + '.png');
}

try {
  b = await browser();
  await b.cdp('Network.enable');
  await b.cdp('Network.setBlockedURLs', {urls: ['https://*']});
  await b.cdp('Emulation.setTimezoneOverride', {timezoneId: 'UTC'});
  await b.cdp('Emulation.setLocaleOverride', {locale: 'en-US'});
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `
    const RealDate = Date;
    window.Date = class extends RealDate {
      constructor(...args) { super(...(args.length ? args : [${now}])); }
      static now() { return ${now}; }
    };
  `});
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  await b.evaluate(`(() => {
    const style = document.createElement('style');
    style.textContent = ${JSON.stringify(`
      body[data-showcase] {
        background: radial-gradient(ellipse at 86% 18%, #58616d, transparent 64%),
                    linear-gradient(145deg, #30363c, #1d232b);
        color: #f5f6f7;
      }
      body[data-showcase-mode=light] {
        background: radial-gradient(ellipse at 86% 18%, #faf6f0, transparent 65%),
                    linear-gradient(145deg, #c0c6ce, #dce1e6);
        color: #21262d;
      }
      /* Gallery tiles share one flat backdrop so the montage has no seams. */
      body[data-showcase=tile][data-showcase-mode=dark] { background: #262c33; }
      body[data-showcase] #app {
        position: absolute; top: 50%; left: 7%; transform: translateY(-50%);
        width: 310px; max-width: none; height: auto; margin: 0; container-type: inline-size;
        filter: drop-shadow(0 10px 20px #0003);
      }
      body[data-showcase-credits=true] #app { width: 360px; }
      #showcase-caption {
        position: absolute; top: 50%; right: 7%; width: 34%; transform: translateY(-50%);
        font-family: system-ui, sans-serif;
      }
      #showcase-caption h1 { font-size: 34px; line-height: 1.12; margin: 0; letter-spacing: -.025em; }
      #showcase-caption p { font-size: 16px; line-height: 1.45; margin: 10px 0; }
      #showcase-caption small { font-size: 12px; opacity: .8; }
      body[data-showcase=tile] #app { top: 43%; left: 50%; transform: translate(-50%, -50%); }
      body[data-showcase=tile] #showcase-caption {
        width: 100%; top: auto; right: 0; bottom: 13px; transform: none; text-align: center;
      }
      body[data-showcase=tile] #showcase-caption h1 { font-size: 16px; }
      body[data-showcase=panel] #app { left: 50%; top: 44%; transform: translate(-50%, -50%) scale(.75); }
      body[data-showcase=panel] #showcase-caption {
        width: 100%; top: auto; right: 0; bottom: 18px; transform: none; text-align: center;
      }
      body[data-showcase=panel] #showcase-caption h1 { font-size: 19px; }
      body[data-showcase=social] #app { left: 64%; }
      body[data-showcase=social] #showcase-caption { left: 8%; right: auto; width: 47%; }
      body[data-showcase=social] #showcase-caption h1 { font-size: 62px; }
      body[data-showcase=social] #showcase-caption p { font-size: 22px; }
    `)};
    document.head.append(style);
    const caption = document.createElement('div');
    caption.id = 'showcase-caption';
    caption.innerHTML = '<h1></h1><p></p><small></small>';
    document.body.append(caption);
  })()`);

  const frames = [];
  for (const [theme, title, appearance] of themes) {
    await scene({...wide, theme, title, appearance, backdrop: 'dark', subtitle: 'Quotas and reset times on the desktop'});
    frames.push(await png(theme));
    await scene({...tile, theme, title, appearance, backdrop: 'dark', note: '', layout: 'tile', data: {...snapshot, providers: [claude]}});
    await png('tile-' + theme);
  }
  await run('magick', ['montage', ...themes.map(([theme]) => resolve(temporary, 'tile-' + theme + '.png')),
    '-tile', '3x2', '-geometry', '+0+0', resolve(temporary, 'themes.png')]);
  generated.push('themes.png');

  const panel = {...wide, theme: 'liquid-glass', title: 'Usage history', layout: 'panel', history: true};
  await still('history', {...panel, appearance: 'dark'});
  await still('history-light', {...panel, appearance: 'light'});
  frames.push(resolve(temporary, 'history.png'));

  await still('reset-credits', {...wide, theme: 'crisp', title: 'Reset credits', appearance: 'dark',
    credits: true, data: creditSnapshot, subtitle: 'See when each credit expires'});
  frames.push(resolve(temporary, 'reset-credits.png'));

  for (const appearance of ['dark', 'light']) {
    await still('hero-' + appearance, {...wide, theme: 'dot-matrix', title: 'AI Usage',
      subtitle: 'AI coding quotas and resets at a glance', appearance});
    await scene({...wide, width: 420, theme: 'liquid-glass', title: 'Clear Glass',
      layout: 'panel', appearance});
    await png('glass-' + appearance);
  }
  await run('magick', [resolve(temporary, 'glass-dark.png'), resolve(temporary, 'glass-light.png'),
    '+append', '-define', 'png:exclude-chunks=date,time', resolve(temporary, 'glass.png')]);
  generated.push('glass.png');
  await still('social-preview', {width: 1280, height: 640, theme: 'liquid-glass', appearance: 'dark',
    title: 'AI Usage — your AI coding limits on the desktop', subtitle: 'Windows and Linux', layout: 'social'});

  await b.cdp('Emulation.setDeviceMetricsOverride', {width: 980, height: 740, deviceScaleFactor: 1, mobile: false});
  await b.cdp('Emulation.setEmulatedMedia', {features: [{name: 'prefers-color-scheme', value: 'dark'}]});
  await b.navigate('/?sample=a1&settings', 'window.__SETTINGS_READY__');
  await b.evaluate(`(async () => {
    document.querySelector('[data-category=theme]').click();
    await document.fonts.ready;
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  })()`);
  await png('settings-dark');
  generated.push('settings-dark.png');

  const durations = [1.12, 1.12, 1.12, 1.12, 1.12, 1.12, 2.04, 1.52];
  const list = frames.map((frame, i) => `file '${basename(frame)}'\nduration ${durations[i]}`)
    .join('\n');
  await writeFile(resolve(temporary, 'frames.txt'), list + `\nfile '${basename(frames.at(-1))}'\n`);
  await run('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-threads', '2', '-f', 'concat', '-i', resolve(temporary, 'frames.txt'), '-c:v', 'libwebp_anim', '-quality', '87',
    '-loop', '0', '-fps_mode', 'vfr', '-an', resolve(temporary, 'demo.webp')]);
  if ((await stat(resolve(temporary, 'demo.webp'))).size > 3_000_000) throw Error('Demo exceeds 3 MB');
  for (const name of ['demo.webp', ...generated]) {
    const destination = resolve(output, name);
    await rename(resolve(temporary, name), destination);
    console.log(`${name} (${(await stat(destination)).size} bytes)`);
  }
} finally {
  try { await b?.close(); }
  finally { await rm(temporary, {recursive: true, force: true}); }
}
