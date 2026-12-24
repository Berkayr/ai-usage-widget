import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import test from 'node:test';
import {RESET_CREDIT_METER_ID} from '../app/src/limits.js';
import {fittedGeometry, normalizeSize} from '../app/src/sizing.js';
import {browser} from './helpers/browser.mjs';

const sample = JSON.parse(await readFile(new URL('../docs/tools/fixtures/quotas.json', import.meta.url)));
const sampleTime = Date.parse(sample.generated_at);

test('Compact portrait cards restore a whole plan only when the fitted heading has room', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Emulation.setDeviceMetricsOverride', {width: 340, height: 760, deviceScaleFactor: 1, mobile: false});
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `Date.now = () => ${sampleTime}`});
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  const results = await b.call(async function (snapshot) {
    const api = window.__AI_USAGE_DEMO__;
    await api.setSettings({theme: 'liquid-glass', shape: 'portrait', sizeMode: 'fixed',
      sizePreset: 'Medium', fineTune: 82, quoteEnabled: true});
    const results = [];
    for (const plan of ['Pro', 'An exceptionally long fictional subscription plan that cannot fit in this heading']) {
      await api.setSnapshot({...snapshot, providers: snapshot.providers.map(provider =>
        provider.id === 'claude' ? {...provider, plan} : provider)});
      const card = document.querySelector('[data-provider=claude]');
      const badge = card.querySelector('.plan:not(.reset-credit-badge)');
      const geometry = () => [card, ...card.querySelectorAll('*:not(.plan)')].map(el => {
        const {x, y, width, height} = el.getBoundingClientRect();
        const style = getComputedStyle(el);
        return [x, y, width, height, style.fontSize, style.padding, el.scrollWidth, el.scrollHeight];
      });
      const visible = badge.checkVisibility({visibilityProperty: true});
      const whole = badge.scrollWidth <= badge.clientWidth && badge.scrollHeight <= badge.clientHeight;
      const box = badge.getBoundingClientRect();
      const heading = badge.closest('.provider-heading');
      const bounds = heading.getBoundingClientRect();
      const clear = !visible || (box.top >= bounds.top && box.bottom <= bounds.bottom
        && box.left >= bounds.left && box.right <= bounds.right
        && [...heading.querySelectorAll('h2,.status-badge,.service-badge,.heading-reset')].every(el => {
          const other = el.getBoundingClientRect();
          return box.right <= other.left || box.left >= other.right || box.bottom <= other.top || box.top >= other.bottom;
        }));
      const before = geometry();
      badge.style.display = 'none';
      const unchanged = JSON.stringify(before) === JSON.stringify(geometry());
      badge.style.removeProperty('display');
      results.push({compact: card.dataset.usageCompact, visible, whole, clear, unchanged});
    }
    return results;
  }, sample);
  assert.deepEqual(results, [
    {compact: 'true', visible: true, whole: true, clear: true, unchanged: true},
    {compact: 'true', visible: false, whole: true, clear: true, unchanged: true},
  ]);
});

test('Crisp keeps reset credit text within the padded card interior', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `Date.now = () => ${sampleTime}`});
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  const {plan, ...codex} = sample.providers.find(provider => provider.id === 'codex');
  const snapshot = {...sample, providers: [{...codex, limit_meters: [{
    id: RESET_CREDIT_METER_ID, label: 'Reset credits', unit: 'credits', primary: false, remaining: 2,
    credit_expiries: [3, 10].map(days => new Date(sampleTime + days * 86_400_000).toISOString()),
  }]}]};
  for (const [shape, width, height] of [
    ['portrait', 340, 760], ['portrait', 145, 700], ['landscape', 700, 380],
    ['square', 340, 350], ['strip', 920, 330], ['circle', 300, 300], ['pill', 460, 110],
  ]) {
    await t.test(`${shape} at ${width}px`, async () => {
      await b.cdp('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
      const layout = await b.call(async function (shape, snapshot) {
        const api = window.__AI_USAGE_DEMO__;
        await api.setSettings({theme: 'crisp', shape, sizeMode: 'fixed', scale: 100,
          quoteEnabled: false, limitVisibility: {'codex/reset-credits': true}});
        await api.setSnapshot(snapshot);
        const line = document.querySelector('.reset-credit-line');
        if (!line) return null;
        const card = line.closest('.provider-card');
        const bounds = card.getBoundingClientRect();
        const style = getComputedStyle(card);
        const range = document.createRange();
        range.selectNodeContents(line);
        const ink = range.getBoundingClientRect();
        return {text: line.textContent, left: ink.left - bounds.left, right: bounds.right - ink.right,
          inset: parseFloat(style.borderLeftWidth) + Math.max(4, parseFloat(style.paddingLeft))};
      }, shape, snapshot);
      if (shape === 'circle' || shape === 'pill') {
        assert.equal(layout, null);
        return;
      }
      assert.equal(layout?.text, 'Reset credits 2 · 3d · 10d');
      assert.ok(layout.left >= layout.inset - 0.5 && layout.right >= layout.inset - 0.5, JSON.stringify(layout));
    });
  }
});

test('Dot Matrix keeps the sample provider titles inside the card at default and store scales', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  for (const [scale, width, height] of [[100, 340, 900], [90, 340, 760]]) {
    await b.cdp('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    const titles = await b.call(async function (scale) {
      await window.__AI_USAGE_DEMO__.setSettings({theme: 'dot-matrix', shape: 'portrait',
        sizeMode: 'fixed', scale, fitHeight: true, quoteEnabled: false});
      await document.fonts.ready;
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      return [...document.querySelectorAll('.provider-name')].map(name => {
        const card = name.closest('.provider-card');
        const gap = name.getBoundingClientRect().top - card.getBoundingClientRect().top;
        return {name: name.textContent, gap, border: parseFloat(getComputedStyle(card).borderTopWidth)};
      });
    }, scale);
    assert.deepEqual(titles.slice(0, 3).map(title => title.name), ['Claude', 'Codex', 'Gemini']);
    for (const {name, gap, border} of titles) {
      assert.ok(gap - border >= 4 * scale / 100 - 0.25, `${name} at ${scale}%: ${gap}px from outer border`);
    }
  }
});

test('Extra quota windows fit without overlap across themes', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `Date.now = () => ${sampleTime}`});
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  await b.evaluate('__AI_USAGE_DEMO__.setWorkArea([{width:1920,height:1080,scale:1,primary:true}])');

  const gemini = sample.providers.find(provider => provider.id === 'gemini');
  const pool = {id: 'claude-and-gpt-models', label: 'Claude and GPT models'};
  const snapshot = {...sample, providers: sample.providers.map(provider => provider !== gemini ? provider : {
    ...gemini, windows: [...gemini.windows, ...gemini.windows.map(window => ({
      ...window, id: `extra-${window.id}`, pool, hidden_by_default: true, used_percent: 0,
      label: `${pool.label} · ${window.kind === 'session' ? '5h' : 'weekly'}`,
    }))],
  })};

  const themes = await b.evaluate('__AI_USAGE_DEMO__.themes.map(theme => theme.id)');
  for (const [shape, sizePreset, fineTune, width] of [
    ['portrait', 'Small', 82, 237], ['portrait', 'Small', 100, 289], ['portrait', 'Medium', 100, 340],
    ['landscape', 'Small', 82, 474], ['landscape', 'Small', 100, 578], ['landscape', 'Medium', 100, 680],
  ]) {
    await b.cdp('Emulation.setDeviceMetricsOverride', {width, height: 1000, deviceScaleFactor: 1, mobile: false});
    for (const theme of themes) {
      await t.test(`${theme}/${shape}/${sizePreset}/${width}px`, async () => {
        const layout = await b.call(async function (theme, shape, sizePreset, fineTune, snapshot) {
          const api = window.__AI_USAGE_DEMO__;
          await api.setSettings({theme, shape, sizePreset, fineTune, sizeMode: 'fixed',
            widgetProviders: ['claude', 'codex', 'gemini'], quoteEnabled: false,
            historyEnabled: false, separatePools: false, showPaceDelta: false,
            limitVisibility: {'gemini/claude-and-gpt-models': true}});
          await api.setSnapshot(snapshot);
          await document.fonts.ready;
          await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));

          const card = [...document.querySelectorAll('.provider-card')].find(el => el.querySelector('.provider-name').textContent === 'Gemini');
          const windows = card.querySelector('.windows');
          const box = card.getBoundingClientRect();
          const style = getComputedStyle(card);
          const range = document.createRange();
          const walker = document.createTreeWalker(card, NodeFilter.SHOW_TEXT);
          const ink = [];
          for (let node; (node = walker.nextNode());) {
            if (!node.textContent.trim() || !node.parentElement.checkVisibility({visibilityProperty: true})) continue;
            range.selectNodeContents(node);
            for (const rect of range.getClientRects()) ink.push({node, text: node.textContent, rect});
          }
          const overlaps = ink.flatMap(({node, text, rect}, i) => ink.slice(i + 1)
            .filter(other => other.node !== node
              && Math.min(rect.right, other.rect.right) - Math.max(rect.left, other.rect.left) > .5
              && Math.min(rect.bottom, other.rect.bottom) - Math.max(rect.top, other.rect.top) > .5)
            .map(other => [text, other.text]));
          const clipped = ink.filter(({rect}) => rect.left < box.left + parseFloat(style.borderLeftWidth) - .5
            || rect.right > box.right - parseFloat(style.borderRightWidth) + .5
            || rect.top < box.top - .5 || rect.bottom > box.bottom + .5)
            .map(({text, rect}) => [text, rect.top - box.top, box.bottom - rect.bottom]);
          const visibleText = selector => [...windows.querySelectorAll(selector)]
            .filter(el => ink.some(({node}) => node.parentElement === el)).map(el => el.textContent);
          return {
            width: document.querySelector('#widget').getBoundingClientRect().width,
            labels: visibleText('.window-top > span'),
            values: visibleText('.window-top > b'),
            horizontalOverflow: windows.scrollWidth - windows.clientWidth,
            padding: Math.min(parseFloat(style.paddingLeft), parseFloat(style.paddingRight)),
            columns: getComputedStyle(windows).gridTemplateColumns.split(' ').length,
            overlaps, clipped,
          };
        }, theme, shape, sizePreset, fineTune, snapshot);
        assert.ok(Math.abs(layout.width - width) < 1, JSON.stringify(layout));
        assert.deepEqual(layout.labels, ['5-hour', 'Weekly', 'Claude and GPT · 5-hour', 'Claude and GPT · Weekly']);
        assert.deepEqual(layout.values, ['12%', '28%', '0%', '0%']);
        assert.ok(layout.horizontalOverflow <= 0 && layout.padding >= 6
          && !layout.overlaps.length && !layout.clipped.length, JSON.stringify(layout));
        if (theme === 'system' && width === 237) assert.equal(layout.columns, 1);
      });
    }
  }
  await b.cdp('Emulation.setDeviceMetricsOverride', {width: 237, height: 1000, deviceScaleFactor: 1, mobile: false});
  const claude = sample.providers.find(provider => provider.id === 'claude');
  const columns = await b.call(async function (snapshot) {
    const api = window.__AI_USAGE_DEMO__;
    await api.setSettings({theme: 'system', shape: 'portrait', sizePreset: 'Small', fineTune: 82});
    await api.setSnapshot(snapshot);
    return getComputedStyle(document.querySelector('.windows')).gridTemplateColumns.split(' ').length;
  }, {...sample, providers: [{...claude, windows: [
    ...claude.windows.slice(0, 2), {...claude.windows[1], id: 'monthly', label: 'Monthly', kind: 'monthly'},
  ]}, ...sample.providers.slice(1)]});
  assert.equal(columns, 2, 'Three short Claude windows still fit side by side');
});

test('Single-window portrait cards distribute their contents and expanded landscape cards cap their height', async t => {
  const b = await browser();
  t.after(() => b.close());
  const snapshot = JSON.parse(await readFile(new URL('../app/src/sample-providers-a1.json', import.meta.url)));
  await b.cdp('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false});
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  const layout = await b.call(async function (snapshot) {
    const api = window.__AI_USAGE_DEMO__;
    const codex = snapshot.providers.find(provider => provider.id === 'codex');
    await api.setSnapshot({...snapshot, providers: [{...codex, windows: [codex.windows.at(-1)]}]});
    const box = selector => document.querySelector(selector).getBoundingClientRect();
    await api.setSettings({theme: 'system', shape: 'portrait', scale: 100, quoteEnabled: false});
    const headingGap = box('.window-top').top - box('.provider-heading').bottom;
    const contentGaps = [box('.meter').top - box('.window-top').bottom,
      box('.window-bottom').top - box('.meter').bottom];
    await api.setSettings({shape: 'landscape', scale: 150, historyEnabled: true, historyMode: 'panel', historyPanelOpen: true});
    return {headingGap, contentGaps, cardHeight: box('.provider-card').height, widgetHeight: box('#widget').height,
      rootFont: parseFloat(getComputedStyle(document.documentElement).fontSize),
      bottom: box('.window-bottom').bottom, cardBottom: box('.provider-card').bottom};
  }, snapshot);
  assert.ok(layout.headingGap < 40, JSON.stringify(layout));
  assert.ok(layout.contentGaps.every(gap => gap > 10), JSON.stringify(layout));
  assert.ok(layout.cardHeight < layout.widgetHeight * 0.65 && layout.cardHeight <= layout.rootFont * 13, JSON.stringify(layout));
  assert.ok(layout.bottom <= layout.cardBottom);
});

test('Landscape and Square widgets fill the height reserved for an open usage panel', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false});
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  for (const shape of ['landscape', 'square']) {
    const layout = await b.call(async function (shape) {
      const api = window.__AI_USAGE_DEMO__;
      const widget = document.querySelector('#widget');
      const height = selector => document.querySelector(selector).getBoundingClientRect().height;
      await api.setSettings({theme: 'system', shape, scale: 100, quoteEnabled: false,
        historyEnabled: true, historyMode: 'panel', historyPanelOpen: true});
      const open = {reserved: parseFloat(widget.style.getPropertyValue('--widget-height')),
        widget: height('#widget'), panel: height('.history-panel')};
      await api.setSettings({historyPanelOpen: false});
      return {open, closed: height('#widget')};
    }, shape);
    assert.equal(layout.open.reserved, 560, `${shape}: ${JSON.stringify(layout)}`);
    assert.equal(layout.open.widget, layout.open.reserved, `${shape}: ${JSON.stringify(layout)}`);
    assert.ok(layout.open.panel > 540, `${shape}: ${JSON.stringify(layout)}`);
    assert.equal(layout.closed, 340, `${shape}: ${JSON.stringify(layout)}`);
  }
});

test('Balance-only providers show their credit in compact shapes', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Emulation.setDeviceMetricsOverride', {width: 480, height: 360, deviceScaleFactor: 1, mobile: false});
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  const problems = await b.call(async function (snapshot) {
    const api = window.__AI_USAGE_DEMO__;
    const balance = {id: 'openrouter', label: 'OpenRouter', state: 'OK', stale: false, category: 'api-balance', windows: [],
      meters: [{id: 'balance', label: 'Credit balance', unit: 'USD', remaining: 1234.56}, {id: 'spent', label: 'Spent', unit: 'USD', used: 7}]};
    await api.setSnapshot({...snapshot, providers: [snapshot.providers.find(p => p.id === 'claude'), balance]});
    const problems = [];
    for (const theme of ['system', 'brutalist', 'crisp', 'pebble', 'circular-rings', 'layer', 'reactor', 'glyph', 'terminal', 'retro-lcd'])
      for (const shape of ['square', 'pill', 'circle'])
        for (const scale of [100, 80]) {
          await api.setSettings({theme, shape, scale, sizeMode: 'fixed', quoteEnabled: false, historyEnabled: false,
            showExtraWindows: false, featuredProvider: 'openrouter'});
          const value = document.querySelector(shape === 'circle' ? '.dial-number' : '[data-provider=openrouter] .balance-row b');
          const area = value?.closest('.provider-card,.dial-safe').getBoundingClientRect();
          const range = document.createRange();
          if (value) range.selectNodeContents(value);
          const text = range.getBoundingClientRect();
          const shown = [...document.querySelectorAll('.balance-row')].filter(row => row.checkVisibility());
          if (value?.textContent !== '$1234.56' || !text.width || text.left < area.left - 1 || text.right > area.right + 1 ||
            text.top < area.top - 1 || text.bottom > area.bottom + 1 || shown.length !== (shape === 'circle' ? 0 : 1))
            problems.push([theme, shape, scale, value?.textContent, shown.length, [text.left, text.right, area.left, area.right].map(Math.round)]);
        }
    return problems;
  }, sample);
  assert.deepEqual(problems, []);
});

test('Quote navigation has 24px targets and Pill hides the quote even when enabled', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  const controls = await b.call(async function () {
    const api = window.__AI_USAGE_DEMO__;
    await api.setSettings({theme: 'system', shape: 'portrait', scale: 100, quoteEnabled: true});
    await api.setQuote({status: 'ok', cards: [{quote: 'First fictional quote.'}, {quote: 'Second fictional quote.'}]});
    const nav = [...document.querySelectorAll('.quote-nav button')];
    const targets = nav.map(button => {
      const {width, height} = button.getBoundingClientRect();
      return [width, height];
    });
    nav[1].click();
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const moved = document.querySelector('.quote-text').textContent === 'Second fictional quote.';
    await api.setSettings({shape: 'pill'});
    const quote = document.querySelector('#quote');
    return {targets, moved, hidden: quote.hidden && !quote.childElementCount && document.documentElement.dataset.quote === 'false'};
  });
  assert.ok(controls.targets.length === 2 && controls.targets.flat().every(size => size >= 24));
  assert.ok(controls.moved && controls.hidden);
});

test('Pill cards show whole names and percentages beside the All limits button', async t => {
  const b = await browser();
  t.after(() => b.close());
  const monitor = {name: 'fixture', x: 0, y: 0, width: 1536, height: 960, scale: 1.25, primary: true, detectedBottom: 44};
  const providers = sample.providers.filter(p => ['claude', 'codex', 'gemini'].includes(p.id));
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  for (const size of [{sizePreset: 'Small', fineTune: 82, sizeMode: 'screen'}, {sizePreset: 'Medium', fineTune: 100, sizeMode: 'fixed'}]) {
    for (const theme of ['system', 'dot-matrix', 'pastel', 'pebble']) {
      const settings = {...size, theme, shape: 'pill', fitFraction: 1, fitHeight: true, position: 'Free',
        showExtraWindows: true, historyEnabled: false, linux: {layer: 'bottom', margin: 23, monitor: monitor.name}};
      const {width, height} = fittedGeometry(normalizeSize(settings), 3, monitor, 'linux');
      await b.cdp('Emulation.setDeviceMetricsOverride',
        {width: Math.round(width), height: Math.round(height), deviceScaleFactor: 1, mobile: false});
      const layout = await b.call(async function (settings, snapshot, monitor) {
        const api = window.__AI_USAGE_DEMO__;
        await api.setWorkArea([monitor], 'linux');
        await api.setSettings(settings);
        await api.setSnapshot(snapshot);
        await document.fonts.ready;
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        const list = document.querySelector('.provider-list');
        const range = document.createRange();
        return {button: Boolean(document.querySelector('.all-limits-trigger')), cards: list.children.length,
          overflow: list.scrollWidth - list.clientWidth,
          clipped: [...list.querySelectorAll('.provider-name, .window-top > b')].filter(el => {
            range.selectNodeContents(el);
            const box = el.closest('.provider-name') ?? list;
            return range.getBoundingClientRect().right > box.getBoundingClientRect().right + 1;
          }).map(el => el.textContent)};
      }, settings, {...sample, providers}, monitor);
      assert.deepEqual(layout, {button: true, cards: 3, overflow: 0, clipped: []}, `${theme} ${size.sizePreset}`);
    }
  }
});

test('All limits and history controls have space in compact widget shapes', async t => {
  const b = await browser();
  t.after(() => b.close());
  const snapshot = JSON.parse(await readFile(new URL('../app/src/sample-snapshot.json', import.meta.url)));
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  await b.call(snapshot => __AI_USAGE_DEMO__.setSnapshot(snapshot), snapshot);
  for (const [shape, theme, width, position, panelOpen] of [
    ['square', 'compact-strip', 255, 'Top right', false],
    ['strip', 'reactor', 1440, 'Top right', false],
    ['landscape', 'frosted-glass', 420, 'Top right', false],
    ['pill', 'brutalist', 289, 'Top right', false],
    ['pill', 'brutalist', 289, 'Top right', true],
    ['pill', 'system', 289, 'Top left', true],
    ['circle', 'glyph', 289, 'Top right', true],
    ['circle', 'system', 289, 'Top left', true],
  ]) {
    await t.test(`${shape}/${position}/${panelOpen ? 'panel open' : 'panel closed'}`, async () => {
      await b.cdp('Emulation.setDeviceMetricsOverride', {width, height: 980, deviceScaleFactor: 1, mobile: false});
      const layout = await b.call(async function (shape, theme, position, panelOpen) {
        const api = window.__AI_USAGE_DEMO__;
        await api.setWorkArea([{width: 1920, height: 1080, scale: 1, primary: true}]);
        await api.setSettings({shape, theme, position, sizePreset: 'Small', fineTune: 50, colorMode: 'mono',
          showExtraWindows: true, quoteEnabled: shape !== 'strip' && shape !== 'pill',
          historyEnabled: shape === 'pill' || shape === 'circle', historyMode: 'panel', historyPanelOpen: false});
        const toggle = document.querySelector('.quote-toggle');
        if (toggle?.textContent === 'Quote') toggle.click();
        if (panelOpen) document.querySelector('.history-toggle').click();
        await document.fonts.ready;
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        const panel = document.querySelector('.history-panel');
        if (panel) await Promise.all(panel.getAnimations().map(animation => animation.finished));
        const visible = el => el.checkVisibility({visibilityProperty: true});
        const rect = el => el.getBoundingClientRect();
        const overlaps = (a, b) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > .5
          && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > .5;
        const limits = document.querySelector('.all-limits-trigger');
        const history = document.querySelector('.history-toggle');
        const usage = shape === 'circle' ? '.dial-safe' : '#providers';
        const content = [...document.querySelectorAll(`${usage}, .shape-pages button, .quote-text, .quote-source, .quote-toggle`)].filter(visible);
        const controls = [limits, history, document.querySelector('#gear')].filter(Boolean);
        const conflicts = controls.flatMap(control => [...content, ...controls]
          .filter(other => other !== control && overlaps(rect(control), rect(other)))
          .map(other => [control.className, other.className || other.id]));
        if (panel) {
          const body = panel.querySelector('.history-body');
          for (const control of controls) if (overlaps(rect(control), rect(body))) conflicts.push([control.className, 'history-body']);
          for (const item of content) if (overlaps(rect(item), rect(panel))) conflicts.push([item.className, 'history-panel']);
        }
        const source = document.querySelector('.quote-source');
        const quoteButton = document.querySelector('.quote-toggle');
        if (source && visible(source) && visible(quoteButton) && overlaps(rect(source), rect(quoteButton))) conflicts.push(['quote-source', 'quote-toggle']);
        const reachable = controls.every(control => {
          const {x, y, width, height} = rect(control);
          return document.elementFromPoint(x + width / 2, y + height / 2)?.closest('button') === control;
        });
        return {conflicts, reachable, pageButtons: document.querySelectorAll('.shape-pages button').length,
          historyHeight: panel?.querySelector('.history-body').clientHeight ?? 0,
          hasQuote: !!source && visible(source)};
      }, shape, theme, position, panelOpen);
      assert.deepEqual(layout.conflicts, []);
      assert.ok(layout.reachable, JSON.stringify(layout));
      if (shape === 'square') assert.ok(layout.pageButtons > 1, JSON.stringify(layout));
      if (panelOpen) assert.ok(layout.historyHeight >= 80, JSON.stringify(layout));
      if (shape === 'circle') assert.ok(layout.hasQuote, JSON.stringify(layout));
    });
  }
});

test('Narrow portrait footers stay clear of the limits button', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `Date.now = () => ${sampleTime}`});
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  for (const [width, height, sizePreset, fineTune] of [
    [228, 1064, 'Small', 82], [289, 634, 'Small', 100], [340, 760, 'Medium', 100],
  ]) {
    await b.cdp('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    for (const theme of ['compact-strip', 'circular-rings', 'frosted-glass', 'minimal-pace']) {
      const covered = await b.call(async function (theme, sizePreset, fineTune, snapshot) {
        const api = window.__AI_USAGE_DEMO__;
        // The button counts hidden limits only when the screen, not the widget, is wide enough.
        await api.setWorkArea([{name: 'Synthetic display', x: 0, y: 0, width: 1920, height: 1080, scale: 1, primary: true}], 'linux');
        await api.setSettings({theme, shape: 'portrait', sizeMode: 'fixed', sizePreset,
          fineTune, quoteEnabled: false, showExtraWindows: true});
        await api.setSnapshot(snapshot);
        const button = document.querySelector('.all-limits-trigger');
        if (!/^\d+ more limits?$/.test(button.textContent)) throw Error('unexpected button: ' + button.textContent);
        const box = button.getBoundingClientRect();
        return [...document.querySelectorAll('.footer span')].filter(span => {
          const text = span.getBoundingClientRect();
          return text.width && text.left < box.right && text.right > box.left && text.top < box.bottom && text.bottom > box.top;
        }).map(span => span.textContent);
      }, theme, sizePreset, fineTune, sample);
      assert.deepEqual(covered, [], `${theme} at ${width}px`);
    }
  }
});

test('A viewport-constrained Circle keeps its dial text clear of controls and arc labels', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Emulation.setDeviceMetricsOverride', {width: 289, height: 780, deviceScaleFactor: 1, mobile: false});
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  await b.evaluate('__AI_USAGE_DEMO__.setWorkArea([{width: 1920, height: 1080, scale: 1, primary: true}])');
  for (const [width, theme, sizePreset, fineTune, quoteEnabled, showExtraWindows] of [
    [289, 'pastel', 'Small', 100, true, false],
    [255, 'pastel', '2X-Large', 100, true, true],
    [255, 'terminal', '2X-Large', 100, false, true],
    [1024, 'brutalist', 'X-Large', 150, false, false],
  ]) {
    await b.cdp('Emulation.setDeviceMetricsOverride', {width, height: 780, deviceScaleFactor: 1, mobile: false});
    const layout = await b.call(async function (settings) {
      await __AI_USAGE_DEMO__.setSettings({shape: 'circle', featuredProvider: 'codex',
        historyEnabled: true, historyMode: 'panel', historyPanelOpen: true, ...settings});
      const shown = [...document.querySelectorAll('.dial-safe > *, .dial-arc-label, .quote-toggle, .all-limits-trigger')]
        .filter(el => el.checkVisibility({visibilityProperty: true}));
      const range = document.createRange();
      const labels = shown.map(el => {
        range.selectNodeContents(el);
        return {text: el.textContent, rect: range.getBoundingClientRect()};
      });
      const overlaps = labels.flatMap(({text, rect}, i) => labels.slice(i + 1)
        .filter(({rect: other}) => Math.min(rect.right, other.right) - Math.max(rect.left, other.left) > .5 &&
          Math.min(rect.bottom, other.bottom) - Math.max(rect.top, other.top) > .5)
        .map(other => [text, other.text]));
      return {overlaps, dialWidth: document.querySelector('.dial').getBoundingClientRect().width, hasQuote: shown.some(el => el.matches('.quote-toggle')),
        hasUsage: shown.some(el => el.matches('.dial-number')), hasLimits: shown.some(el => el.matches('.all-limits-trigger'))};
    }, {theme, sizePreset, fineTune, quoteEnabled, showExtraWindows});
    assert.ok(layout.dialWidth <= width / 2 + 1 && layout.hasUsage, JSON.stringify(layout));
    assert.equal(layout.hasQuote, quoteEnabled);
    assert.equal(layout.hasLimits, showExtraWindows);
    assert.deepEqual(layout.overlaps, []);
  }
});

test('Quota labels stay within their rows when Square is narrow or card history opens', async t => {
  const b = await browser();
  t.after(() => b.close());
  const snapshot = JSON.parse(await readFile(new URL('../app/src/sample-snapshot.json', import.meta.url)));
  const gemini = snapshot.providers.find(provider => provider.id === 'gemini');
  for (const window of gemini.windows.filter(window => window.id.startsWith('claude-'))) {
    window.pool = {id: 'claude-and-gpt-models', label: 'Claude and GPT models'};
  }
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  for (const [shape, theme, width, provider, wideLabel, historyMode] of [
    ['square', 'compact-strip', 255, 'gemini', 'Claude and GPT · 5-hour', null],
    ['square', 'retro-lcd', 255, 'gemini', 'Claude and GPT · 5-hour', null],
    ['landscape', 'retro-lcd', 420, 'codex', 'All devices · ACCOUNT', 'card'],
    ['landscape', 'circular-rings', 420, 'claude', '5-hour · Weekly 61%', 'under'],
    ['landscape', 'circular-rings', 255, 'claude', '5-hour · Weekly 61%', null],
    ['portrait', 'circular-rings', 420, 'claude', 'Claude Code logs · LOCAL', 'card'],
    ['portrait', 'circular-rings', 680, 'codex', 'All devices · ACCOUNT', 'card'],
  ]) {
    await t.test(`${shape}/${theme}/${provider}/${width}px`, async () => {
      await b.cdp('Emulation.setDeviceMetricsOverride', {width, height: 980, deviceScaleFactor: 1, mobile: false});
      const layout = await b.call(async function (shape, theme, provider, historyMode, snapshot) {
        const api = window.__AI_USAGE_DEMO__;
        const rings = shape === 'landscape' && theme === 'circular-rings';
        const ringsWithQuote = rings && !historyMode;
        const sizePreset = historyMode === 'under' ? 'Large' : shape === 'portrait' && provider === 'codex' ? 'Medium' : 'Small';
        await api.setWorkArea([{width: 1920, height: 1080, scale: 1, primary: true}]);
        await api.setSettings({shape, theme, sizePreset,
          fineTune: ringsWithQuote ? 100 : 50, colorMode: 'mono', quoteEnabled: shape === 'landscape' && (!rings || ringsWithQuote),
          historyMode: historyMode ?? 'card', historyEnabled: !!historyMode,
          separatePools: rings, limitVisibility: rings ? {'gemini/main': false} : {'gemini/claude-and-gpt-models': true}});
        await api.setSnapshot(snapshot);
        const selector = `.provider-card[data-provider="${provider}"]`;
        if (historyMode === 'card') document.querySelector(selector).click();
        await document.fonts.ready;
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        const card = document.querySelector(selector);
        const range = document.createRange();
        const text = rings ? '.ring-center strong, .ring-secondary' : '.window-top > span, .window-top > b, .history-scope, .reset';
        const labels = [...card.querySelectorAll(text)].map(el => {
          range.selectNodeContents(el);
          return {text: el.textContent, rects: [...range.getClientRects()]};
        }).filter(({rects}) => rects.length);
        const conflicts = labels.flatMap(({text, rects}, i) => labels.slice(i + 1)
          .filter(other => rects.some(a => other.rects.some(b =>
            Math.min(a.right, b.right) - Math.max(a.left, b.left) > .5 &&
            Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > .5)))
          .map(other => [text, other.text]));
        const history = card.querySelector('.usage-history');
        return {conflicts, labels: labels.map(({text}) => text), historyHeight: history?.clientHeight};
      }, shape, theme, provider, historyMode, snapshot);
      assert.ok(layout.labels.includes(wideLabel), JSON.stringify(layout));
      assert.deepEqual(layout.conflicts, []);
      if (historyMode) assert.ok(layout.historyHeight > 0, JSON.stringify(layout));
    });
  }
});

test('Tray-only popup paints its rounded surface over a transparent webview', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async command => {
        if (command === 'get_snapshot') return {snapshot:{providers:[]}};
        if (command === 'get_tray_settings') return {theme:'system', appearance:'dark', privacy:{},
          tray:{enabled:true,hide_widget:true}};
      }
    };
  `});
  await b.navigate('/?tray-popup', 'document.documentElement?.dataset.theme === "system" && document.querySelector(".tray-panel")');
  const style = await b.call(function () {
    const panel = document.querySelector('.tray-panel');
    return {clear: [document.documentElement, document.body, panel.parentElement].every(element =>
      getComputedStyle(element).backgroundColor === 'rgba(0, 0, 0, 0)'),
    painted: getComputedStyle(panel).backgroundColor !== 'rgba(0, 0, 0, 0)',
    radius: parseFloat(getComputedStyle(panel).borderTopLeftRadius), overflow: getComputedStyle(panel).overflow};
  });
  assert.ok(style.clear && style.painted && style.radius >= 8 && style.overflow === 'hidden', JSON.stringify(style));
});

test('Tray popup displays dated reset times and their UTC offsets with local reset time enabled', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Emulation.setDeviceMetricsOverride', {width: 320, height: 520, deviceScaleFactor: 1, mobile: false});
  await b.cdp('Emulation.setTimezoneOverride', {timezoneId: 'Europe/Warsaw'});
  await b.cdp('Emulation.setLocaleOverride', {locale: 'en-US'});
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `
    const captured_at = '2026-10-25T00:00:00Z';
    Date.now = () => Date.parse(captured_at);
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async command => {
        if (command === 'get_snapshot') return {snapshot:{generated_at:captured_at,providers:[{
          id:'claude', label:'Claude', state:'OK', captured_at, windows:[
            {id:'session',kind:'session',used_percent:38,resets_at:'2026-10-25T00:30:00Z'},
            {id:'weekly',kind:'weekly',used_percent:61,resets_at:'2026-10-25T01:30:00Z'},
            {id:'model',kind:'weekly',used_percent:20,resets_at:'2026-10-30T15:30:00Z',pool:{id:'model',label:'Model pool'}}
          ]}]}};
        if (command === 'get_tray_settings') return {theme:'system', appearance:'dark', privacy:{},localResetTime:true};
      }
    };
  `});
  await b.navigate('/?tray-popup', 'document.documentElement?.dataset.theme === "system" && document.querySelector(".tray-limit")');
  const rows = await b.call(function () {
    return [...document.querySelectorAll('.tray-session small, .tray-limit small')].map(element => {
      const rect = element.getBoundingClientRect();
      const bounds = element.closest('.tray-session,.tray-limit').getBoundingClientRect();
      return {text:element.textContent, title:element.title, accessible:element.getAttribute('aria-label'),
        fits:rect.left >= bounds.left && rect.right <= bounds.right && rect.bottom <= bounds.bottom};
    });
  });
  assert.equal(rows.length, 3);
  assert.equal(rows[0].text, rows[1].text);
  assert.match(rows[0].title, /GMT\+2/);
  assert.match(rows[1].title, /GMT\+1/);
  assert.match(rows[2].text, /Fri/);
  assert.ok(rows.every(row => row.fits && row.accessible === row.title), JSON.stringify(rows));
});
