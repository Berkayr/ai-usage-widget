// Offline captures of the production widget and Settings using fictional quotas.
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fittedGeometry, normalizeSize } from '../../app/src/sizing.js';
import { RESET_CREDIT_METER_ID, visibleLimitMeters } from '../../app/src/limits.js';
import { browser } from './browser-harness.mjs';

const output = 'docs/tools/out/all-limits';
const monitor = { name: 'Synthetic display', width: 1920, height: 1080, scale: 1, primary: true };
const sample = JSON.parse(await readFile(new URL('../../app/src/sample-providers-a1.json', import.meta.url), 'utf8'));

function extraWindow(base, id, poolId, poolLabel, label, used_percent) {
  return { ...base, id, label, used_percent, hidden_by_default: true, pool: { id: poolId, label: poolLabel } };
}

const providers = sample.providers.filter(p => ['claude', 'codex', 'gemini'].includes(p.id)).map(provider => {
  const [session, weekly] = provider.windows;
  let windows = provider.windows;
  if (provider.id === 'claude') windows = [
    session, weekly,
    extraWindow(weekly, 'seven_day_opus', 'opus', 'Opus', 'Opus · weekly', 17),
    extraWindow(weekly, 'seven_day_sonnet', 'sonnet', 'Sonnet', 'Sonnet · weekly', 35)
  ];
  if (provider.id === 'codex') windows = [
    session, weekly,
    extraWindow(session, 'nova-primary', 'nova', 'Nova', 'Nova · 5 hour', 14),
    extraWindow(weekly, 'nova-secondary', 'nova', 'Nova', 'Nova · 7 day', 52)
  ];
  if (provider.id === 'gemini') windows = windows.map(window => window.id.startsWith('claude-')
    ? extraWindow(window, window.id, 'claude-and-gpt-models', 'Claude and GPT models', window.label, window.used_percent)
    : window);
  const record = { id: provider.id, label: provider.label, plan: 'DEMO', state: 'OK', windows };
  if (record.id === 'codex') {
    const [group] = visibleLimitMeters([record], { showExtraWindows: true });
    record.limit_meters = group.pools.flatMap(pool => pool.meters);
    record.limit_meters.push({ id: RESET_CREDIT_METER_ID, label: 'Reset credits', unit: 'credits',
      remaining: 3, primary: false, credit_expiries: [new Date(Date.now() + 86400000).toISOString()] });
  }
  return record;
});
const extraLabels = [
  'Opus · weekly', 'Sonnet · weekly', 'Nova · 5-hour', 'Nova · weekly',
  'Claude and GPT models · weekly', 'Claude and GPT models · 5-hour', 'Reset credits: 3'
];

async function settle() {
  await document.fonts.ready;
  for (let frame = 0; frame < 4; frame++) await new Promise(requestAnimationFrame);
}

function inspectFit(rootSelector) {
  const root = document.querySelector(rootSelector);
  const modal = root.querySelector('dialog.all-limits-panel[open]');
  const content = modal || root;
  const issues = new Set();
  const scroll = [];
  const tolerance = 1;
  const viewport = { left: 0, top: 0, right: innerWidth, bottom: innerHeight };
  const visible = element => element.checkVisibility({ opacityProperty: true, visibilityProperty: true }) &&
    element.getClientRects().length > 0;
  const name = element => element.id ? '#' + element.id : element.localName +
    [...element.classList].map(className => '.' + className).join('');
  const allowedScroll = content.querySelector('.all-limits-list');
  const outsideX = (box, bounds) => box.left < bounds.left - tolerance || box.right > bounds.right + tolerance;
  const outsideY = (box, bounds) => box.top < bounds.top - tolerance || box.bottom > bounds.bottom + tolerance;
  const overlaps = (a, b) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > tolerance &&
    Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > tolerance;
  const bounds = root.getBoundingClientRect();
  if (outsideX(bounds, viewport) || outsideY(bounds, viewport)) issues.add(name(root) + ' extends outside the viewport');

  const containers = modal ? [root, modal] : [root];
  for (const element of [document.documentElement, document.body, ...containers, ...content.querySelectorAll('*')]) {
    if (!visible(element)) continue;
    const style = getComputedStyle(element);
    const x = element.scrollWidth - element.clientWidth;
    const y = element.scrollHeight - element.clientHeight;
    const horizontal = style.overflowX !== 'visible' || element === document.scrollingElement;
    const vertical = style.overflowY !== 'visible' || element === document.scrollingElement;
    if (horizontal && x > tolerance) issues.add(name(element) + ' has horizontal overflow (' + x + ' px)');
    if (!vertical || y <= tolerance) continue;
    const intended = element === allowedScroll && /^(auto|scroll)$/.test(style.overflowY);
    scroll.push({ element: name(element), pixels: y, intended });
    if (!intended) issues.add(name(element) + ' has vertical overflow (' + y + ' px)');
  }
  if (scroll.some(entry => entry.intended)) {
    const previous = allowedScroll.scrollTop;
    allowedScroll.scrollTop = allowedScroll.scrollHeight;
    const listBounds = allowedScroll.getBoundingClientRect();
    const last = [...allowedScroll.querySelectorAll('li')].at(-1);
    if (!last || allowedScroll.scrollHeight - allowedScroll.clientHeight - allowedScroll.scrollTop > tolerance ||
        outsideY(last.getBoundingClientRect(), listBounds)) issues.add('The last limit is unreachable');
    allowedScroll.scrollTop = previous;
  }

  const textBoxes = [];
  const walker = document.createTreeWalker(content, NodeFilter.SHOW_TEXT);
  for (let node; (node = walker.nextNode());) {
    const label = node.textContent.trim();
    if (!label || !visible(node.parentElement)) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    for (const rect of range.getClientRects()) {
      if (!rect.width || !rect.height) continue;
      let { left, right, top, bottom } = rect;
      for (let element = node.parentElement; element; element = element.parentElement) {
        const style = getComputedStyle(element);
        const clip = element.getBoundingClientRect();
        if (style.overflowX !== 'visible') {
          if (outsideX({ left, right }, clip)) issues.add('Clipped horizontally: ' + label + ' (' + name(element) + ')');
          left = Math.max(left, clip.left);
          right = Math.min(right, clip.right);
        }
        if (style.overflowY !== 'visible') {
          if (element !== allowedScroll && outsideY({ top, bottom }, clip))
            issues.add('Clipped vertically: ' + label + ' (' + name(element) + ')');
          top = Math.max(top, clip.top);
          bottom = Math.min(bottom, clip.bottom);
        }
        if (right <= left || bottom <= top || element === content) break;
      }
      if (right <= left || bottom <= top) continue;
      const box = { left, right, top, bottom };
      if (outsideX(box, viewport) || outsideY(box, viewport)) issues.add('Text outside viewport: ' + label);
      for (const other of textBoxes) {
        if (other.node !== node && overlaps(box, other.box)) issues.add('Overlap: ' + other.label + ' / ' + label);
      }
      textBoxes.push({ label, node, box });
    }
  }

  const trigger = root.querySelector('.all-limits-trigger');
  const controls = content.querySelectorAll('.all-limits-trigger, .all-limits-panel, .all-limits-panel button, #show-extra-windows');
  for (const element of modal ? [modal, ...controls] : controls) {
    if (!visible(element)) continue;
    const box = element.getBoundingClientRect();
    if (outsideX(box, bounds) || outsideY(box, bounds)) issues.add(name(element) + ' extends outside ' + name(root));
  }
  if (!modal && trigger && visible(trigger) &&
      overlaps(trigger.getBoundingClientRect(), root.querySelector('#providers').getBoundingClientRect()))
    issues.add('All limits button overlaps the provider area');
  return { issues: [...issues], scroll };
}

await mkdir(output, { recursive: true });
const b = await browser();
const results = [];
const widgetRoot = '#widget';
const audit = selector => b.evaluate(`(${inspectFit})(${JSON.stringify(selector)})`);
const waitForLayout = () => b.evaluate(`(${settle})()`);
const setViewport = (width, height) => b.cdp('Emulation.setDeviceMetricsOverride', {
  width, height, deviceScaleFactor: 1, mobile: false
});

async function capture(name, width, height, { issues, scroll }) {
  const file = name + '.png';
  const fit = issues.length ? 'fail' : 'ok';
  const reason = issues.length ? issues.join(' | ') : scroll.length
    ? 'only the limits list scrolls by design' : 'no scrolling, clipping or overlap';
  const png = await b.cdp('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
  await writeFile(join(output, file), Buffer.from(png.data, 'base64'));
  results.push({ file, width, height, fit, reason, issues, scroll });
  console.log(`${file} fit: ${fit} ${reason}`);
}

try {
  await b.cdp('Network.enable');
  await b.cdp('Network.setBlockedURLs', { urls: ['https://*', 'ws://*', 'wss://*'] });
  await b.cdp('Emulation.setLocaleOverride', { locale: 'en_US' });
  await b.cdp('Emulation.setTimezoneOverride', { timezoneId: 'UTC' });

  for (const [name, sizePreset, fineTune, showExtraWindows] of [
    ['narrow-off', 'Small', 50, false],
    ['narrow-on', 'Small', 50, true],
    ['default-on', 'Medium', 100, true]
  ]) {
    const settings = normalizeSize({
      theme: 'system', shape: 'portrait', sizeMode: 'fixed', sizePreset, fineTune,
      position: 'Top right', fitHeight: true, showExtraWindows, separatePools: false
    });
    const geometry = fittedGeometry(settings, providers.length, monitor);
    const width = Math.round(geometry.width);
    let height = Math.ceil(geometry.height);
    await setViewport(width, height);
    const path = '/?sample=a1&scene=' + name;
    await b.navigate(path, `location.search === ${JSON.stringify(path.slice(1))} && window.__AI_USAGE_DEMO__`);
    await b.evaluate(`(async () => {
      const api = window.__AI_USAGE_DEMO__;
      const now = Date.now();
      const stamp = new Date(now).toISOString();
      await api.setWorkArea([${JSON.stringify(monitor)}]);
      await api.setSettings(${JSON.stringify(settings)});
      const providers = ${JSON.stringify(providers)}.map(provider => ({
        ...provider, captured_at: stamp,
        windows: provider.windows.map(w => ({
          ...w, resets_at: new Date(now + w.resets_in_minutes * 60000).toISOString()
        }))
      }));
      await api.setSnapshot({ generated_at: stamp, providers });
    })()`);
    await waitForLayout();

    // Check the closed widget too, so the dialog cannot mask a covered trigger.
    const closed = await audit(widgetRoot);
    const providerCount = await b.evaluate('document.querySelectorAll("#providers .provider-card").length');
    if (providerCount !== providers.length) closed.issues.push('Expected ' + providers.length + ' provider cards');
    const hasTrigger = await b.evaluate('Boolean(document.querySelector(".all-limits-trigger"))');
    if (hasTrigger !== showExtraWindows) closed.issues.push('All limits button does not match the setting');
    if (!showExtraWindows || !hasTrigger) {
      await capture(name, width, height, closed);
      continue;
    }

    const panelType = await b.evaluate(`(() => {
      document.querySelector('.all-limits-trigger').click();
      return document.querySelector('.all-limits-panel')?.localName;
    })()`);
    const expectedPanel = sizePreset === 'Small' ? 'dialog' : 'section';
    if (panelType !== expectedPanel) closed.issues.push('Expected the All limits panel to open as ' + expectedPanel);
    if (panelType === 'section') {
      // Sample mode cannot resize its native window to accommodate the inline panel.
      height += 180;
      await setViewport(width, height);
    }
    await waitForLayout();
    const open = await audit(widgetRoot);
    const missing = await b.evaluate(`(() => {
      const labels = [...document.querySelectorAll('.all-limits-row-top > strong')].map(label => label.textContent);
      return ${JSON.stringify(extraLabels)}.filter(label => !labels.includes(label));
    })()`);
    if (missing.length) open.issues.push('Missing limit rows: ' + missing.join(', '));
    open.issues.push(...closed.issues.map(issue => 'Before opening the panel: ' + issue));
    await capture(name, width, height, open);
  }

  const width = 900, height = 680;
  await setViewport(width, height);
  await b.navigate('/?settings&sample', 'window.__SETTINGS_READY__ === true && !document.querySelector("#settings").inert');
  const enabled = await b.evaluate(`(() => {
    document.querySelector('[data-category="general"]').click();
    const toggle = document.querySelector('#show-extra-windows');
    if (!toggle.checked) toggle.click();
    return toggle.checked && toggle.closest('#category-general')?.checkVisibility();
  })()`);
  await waitForLayout();
  const settings = await audit('.settings-shell');
  if (!enabled) settings.issues.push('Show all limits is missing, hidden or unchecked in General');
  await capture('settings', width, height, settings);

  await writeFile(join(output, 'results.json'), JSON.stringify(results, null, 2) + '\n');
  if (results.some(result => result.fit === 'fail')) process.exitCode = 1;
} finally {
  await b.close();
}
