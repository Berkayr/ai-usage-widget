import assert from 'node:assert/strict';
import {constants} from 'node:fs';
import {access, readFile} from 'node:fs/promises';
import test from 'node:test';
import {sampleWindow} from '../app/src/sample-window.js';
import {sizePresets} from '../app/src/sizing.js';

const barSelector = '.quota-window :is(.meter,.segments,.dot-bar)';
const labelSelector = '.quota-window :is(.window-top>span,.window-top>b,.reset),.ring-secondary';
const contrastSource = await readFile(new URL('../app/src/text-contrast.js', import.meta.url), 'utf8');
const contrastModule = 'data:text/javascript,' + encodeURIComponent(contrastSource);
const hiddenFill = `${barSelector}::before, ${barSelector} > :is(i.on,.meter > i) {
  background: transparent !important; box-shadow: none !important;
}`;
const usageStates = [30, 65, 90];

async function unavailable() {
  if (!globalThis.WebSocket) return 'WebSocket is unavailable';
  for (const [file, mode, reason] of [
    [process.env.CHROME_BIN || '/opt/google/chrome/chrome', constants.X_OK, 'headless Chrome is unavailable'],
    ['app/node_modules/vite/dist/node/index.js', constants.R_OK, 'Vite is unavailable'],
    ['app/dist/index.html', constants.R_OK, 'build app/ to run browser acceptance'],
  ]) {
    try {
      await access(file, mode);
    } catch (error) {
      if (['ENOENT', 'EACCES', 'ENOTDIR'].includes(error.code)) return reason;
      throw error;
    }
  }
  return false;
}

function readLayout(barSelector, labelSelector) {
  const visible = el => el.checkVisibility({opacityProperty: true, visibilityProperty: true});
  const box = el => {
    const {x, y, width, height} = el.getBoundingClientRect();
    return {x, y, width, height};
  };
  const bars = [...document.querySelectorAll(barSelector)].filter(visible).map(bar => {
    const row = bar.closest('.quota-window');
    const card = bar.closest('.provider-card');
    const track = box(bar);
    const cells = [...bar.querySelectorAll('i.on,.meter>i')].filter(visible).map(box);
    const fill = getComputedStyle(bar, '::before');
    const regions = fill.content === 'none' || fill.display === 'none'
      ? cells : [{...track, width: track.width * parseFloat(bar.style.getPropertyValue('--used')) / 100}];
    return {name: `${card.dataset.provider}/${row.dataset.kind}`,
      state: row.querySelector('[data-severity]').dataset.severity, ...track, regions};
  });
  const labels = [...document.querySelectorAll(labelSelector)].filter(visible).flatMap(el => {
    const range = document.createRange();
    range.selectNodeContents(el);
    const rects = [...range.getClientRects()];
    const clips = [];
    // An intrinsically sized grid item can fit its text and still extend past a clipped ancestor.
    for (let parent = el; parent; parent = parent.parentElement) {
      if (!parent.clientWidth || getComputedStyle(parent).overflowX === 'visible') continue;
      const left = parent.getBoundingClientRect().left + parent.clientLeft;
      const right = left + parent.clientWidth;
      if (rects.some(rect => rect.left < left - 1 || rect.right > right + 1)) clips.push(parent.className);
    }
    if (el.scrollWidth <= el.clientWidth && !clips.length) return [];
    return [{text: el.textContent.trim(), provider: el.closest('.provider-card').dataset.provider,
      width: el.clientWidth, scroll: el.scrollWidth, clips}];
  });
  return {bars, labels, rings: [...document.querySelectorAll('.ring-display')].filter(visible).length};
}

async function screenshotPixels(encoded) {
  const image = new Image();
  image.src = 'data:image/png;base64,' + encoded;
  await image.decode();
  const canvas = document.createElement('canvas');
  canvas.width = image.width;
  canvas.height = image.height;
  const ctx = canvas.getContext('2d');
  ctx.drawImage(image, 0, 0);
  return ctx.getImageData(0, 0, image.width, image.height);
}

function measureContrast(painted, behind, bars, contrast) {
  return bars.map(({name, state, width, height, regions}) => {
    // Sample the painted body of each fill or cell, away from rounded ends and glow.
    const fractions = regions.length > 1 ? [.5] : [.25, .5, .75];
    const ratios = regions.flatMap(region => fractions.flatMap(fraction => {
      if (region.width <= 0 || region.height <= 0) return [];
      const sampleY = Math.floor(region.y + region.height / 2);
      const sampleX = Math.floor(region.x + region.width * fraction);
      if (sampleX < 0 || sampleX >= painted.width || sampleY < 0 || sampleY >= painted.height) return [];
      const offset = (sampleY * painted.width + sampleX) * 4;
      const fill = painted.data.subarray(offset, offset + 3);
      const background = behind.data.subarray(offset, offset + 3);
      return [{ratio: contrast([...fill], [...background]), fill: [...fill], background: [...background]}];
    }));
    ratios.sort((a, b) => a.ratio - b.ratio);
    return {name, state, width, height, paintedPixels: ratios.filter(sample => sample.ratio > 1).length,
      contrast: ratios[0]?.ratio ?? 1, fill: ratios[0]?.fill, background: ratios[0]?.background};
  });
}

async function rasterMeasurements(browser, bars) {
  if (!bars.length) return [];
  const capture = async () => (await browser.cdp('Page.captureScreenshot', {format: 'png', optimizeForSpeed: true})).data;
  const painted = await capture();
  await browser.evaluate(`(() => {
    const style = document.createElement('style');
    style.id = 'test-hide-bar-fill';
    style.textContent = ${JSON.stringify(hiddenFill)};
    document.head.append(style);
  })()`);
  const behind = await capture();
  await browser.evaluate("document.querySelector('#test-hide-bar-fill').remove()");
  return browser.evaluate(`(async () => {
    const {contrast} = await import(${JSON.stringify(contrastModule)});
    const decode = ${screenshotPixels.toString()};
    return (${measureContrast.toString()})(await decode(${JSON.stringify(painted)}),
      await decode(${JSON.stringify(behind)}), ${JSON.stringify(bars)}, contrast);
  })()`);
}

async function checkPreset(browser, settings, snapshots, backdrop, {failures, knownClips}) {
  const {theme, shape, sizePreset} = settings;
  const scene = `${backdrop}/${shape}/${sizePreset}`;
  await browser.evaluate(`__AI_USAGE_DEMO__.setSettings(${JSON.stringify(settings)})`);
  for (const snapshot of snapshots) {
    await browser.evaluate(`__AI_USAGE_DEMO__.setSnapshot(${JSON.stringify(snapshot)})`);
    await browser.evaluate('document.fonts.ready');
    const {bars, labels, rings} = await browser.evaluate(`(${readLayout.toString()})(${JSON.stringify(barSelector)}, ${JSON.stringify(labelSelector)})`);
    assert.ok(bars.length === 6 || (theme === 'circular-rings' && rings === 3),
      `${scene}: each provider has quota bars or rings, got ${bars.length} bars and ${rings} rings`);
    for (const {name, state, width, height, paintedPixels, contrast, fill, background} of await rasterMeasurements(browser, bars)) {
      if (width > 0 && height > 0 && paintedPixels > 0 && contrast >= 3) continue;
      failures.push(`${scene} ${name} ${state} bar: ${width.toFixed(2)}×${height.toFixed(2)} px, ${paintedPixels} painted samples, ${contrast.toFixed(3)}:1 (RGB ${fill} on ${background})`);
    }
    if (shape !== 'landscape' || backdrop !== 'default') continue;
    for (const {text, provider, width, scroll, clips} of labels) {
      const detail = `${scene} ${provider} "${text}": ${scroll}/${width} px${clips.length ? ' clipped by ' + clips.join(', ') : ''}`;
      if (theme === 'circular-rings' && sizePreset === 'Small' && text === 'Awaiting refresh' && scroll - width <= 20)
        knownClips.add(detail);
      else failures.push(detail);
    }
  }
}

function backdrops(theme, appearance) {
  const scenes = [{name: 'default', background: '', widgetOpacity: 100, backgroundOpacity: 100}];
  if (theme !== 'liquid-glass') return scenes;
  // Match the Clear Glass preview sliders and bracket the weakest desktop tint.
  const background = appearance === 'dark' ? '#fff' : '#000';
  return scenes.concat([
    {name: 'preview opacity, adverse desktop', background, widgetOpacity: 75, backgroundOpacity: 65},
    {name: 'zero tint, adverse desktop', background, widgetOpacity: 75, backgroundOpacity: 0},
  ]);
}

test('Quota bars meet 3:1 contrast in light and dark at every preset', {skip: await unavailable()}, async t => {
  const {browser} = await import('../docs/tools/browser-harness.mjs');
  const b = await browser();
  t.after(() => b.close());
  await b.navigate('/?sample', 'window.__AI_USAGE_DEMO__');
  await b.evaluate('__AI_USAGE_DEMO__.setWorkArea([{width:2560,height:2160,scale:1,primary:true}])');

  const sample = JSON.parse(await readFile(new URL('../app/src/sample-snapshot.json', import.meta.url)));
  const now = Date.now();
  // Two rotations put all three severity states on each provider's pair of bars.
  const snapshots = [0, 1].map(rotation => ({
    generated_at: new Date(now).toISOString(),
    providers: sample.providers.slice(0, 3).map((provider, i) => ({
      ...provider,
      windows: provider.windows.filter(window => !window.hidden_by_default).map((window, j) => ({
        ...sampleWindow(window, now),
        used_percent: usageStates[(i + j + 2 * rotation) % usageStates.length],
        resets_at: window.kind === 'weekly' ? null : new Date(now - 60_000).toISOString(),
      })),
    })),
  }));
  const themes = await b.evaluate('__AI_USAGE_DEMO__.themes.map(theme => theme.id)');
  for (const theme of themes) for (const appearance of ['dark', 'light']) {
    await t.test(`${theme}/${appearance}`, async t => {
      const failures = [];
      const knownClips = new Set();
      for (const {name, background, widgetOpacity, backgroundOpacity} of backdrops(theme, appearance)) {
        await b.evaluate(`document.body.style.background = ${JSON.stringify(background)}`);
        for (const [shape, width, height] of [['landscape', 1400, 720], ['portrait', 600, 1500]]) {
          await b.cdp('Emulation.setDeviceMetricsOverride', {
            width, height, screenWidth: 2560, screenHeight: 2160, deviceScaleFactor: 1, mobile: false,
          });
          for (const sizePreset of Object.keys(sizePresets)) {
            const settings = {theme, shape, sizePreset, appearance, widgetOpacity, backgroundOpacity,
              palette: 'default', colorMode: 'calm', sizeMode: 'fixed', fineTune: 100,
              historyEnabled: false, quoteEnabled: false, showPaceMarker: false,
              showPaceDelta: false, showExtraWindows: false};
            await checkPreset(b, settings, snapshots, name, {failures, knownClips});
          }
        }
      }
      for (const clip of knownClips) t.diagnostic(`Existing reset clipping: ${clip}`);
      assert.equal(failures.length, 0, failures.join('\n'));
    });
  }
});
