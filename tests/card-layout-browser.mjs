import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import test from 'node:test';
import {RESET_CREDIT_METER_ID} from '../app/src/limits.js';
import {browser} from './helpers/browser.mjs';

const sample = JSON.parse(await readFile(new URL('../docs/tools/fixtures/quotas.json', import.meta.url)));
const sampleTime = Date.parse(sample.generated_at);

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
