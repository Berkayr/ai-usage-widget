// Fictional snapshots only; no user files or native settings are read.
import assert from 'node:assert/strict';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import test from 'node:test';
import {browser} from './helpers/browser.mjs';
import {installHistoryIdleFixture} from './helpers/widget-history-idle.mjs';

const contrastSource = await readFile(new URL('../app/src/text-contrast.js', import.meta.url), 'utf8');
const contrastModule = 'data:text/javascript,' + encodeURIComponent(contrastSource);

test('rapid history toggles preserve cards and apply the final native geometry', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]});
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(${installHistoryIdleFixture})()`});
  await b.navigate('/', 'document.querySelector(".history-panel") && historyIdle.counts().render >= 2');
  const result = await b.call(async () => {
    const wait = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    await wait();
    const baseline = historyIdle.counts();
    const open = historyIdle.resizeRequests().at(-1);
    const card = document.querySelector('.provider-card');
    const panel = document.querySelector('.history-panel');
    const body = panel.querySelector('.history-body');
    body.scrollTop = 32;
    const scrollTop = body.scrollTop;
    const toggle = document.querySelector('.history-toggle');
    historyIdle.holdResize();
    toggle.click();
    await wait();
    const closed = {expanded: toggle.getAttribute('aria-expanded'), panels: document.querySelectorAll('.history-panel').length};
    toggle.click();
    for (let i = 0; i < 200; i++) toggle.click();
    await wait();
    if (historyIdle.counts().resizeWidget !== baseline.resizeWidget + 1) throw Error('Concurrent resize');
    historyIdle.releaseResize();
    await wait();
    await new Promise(resolve => setTimeout(resolve, 300));
    const requests = historyIdle.resizeRequests().slice(baseline.resizeWidget);
    return {
      closed, expanded: toggle.getAttribute('aria-expanded'),
      panels: document.querySelectorAll('.history-panel').length,
      samePanel: panel === document.querySelector('.history-panel'), sameCard: card.isConnected,
      scrollTop, restoredScrollTop: body.scrollTop,
      renderCount: historyIdle.counts().render - baseline.render,
      fitCount: historyIdle.counts().fitWindow - baseline.fitWindow,
      geometry: requests.map(({widthCssPx, heightCssPx}) => [widthCssPx, heightCssPx]),
      openSize: [open.widthCssPx, open.heightCssPx],
      saved: historyIdle.historySaves(), animation: getComputedStyle(panel).animationName,
    };
  });
  assert.deepEqual(result.closed, {expanded: 'false', panels: 0});
  assert.equal(result.expanded, 'true');
  assert.equal(result.panels, 1);
  assert.ok(result.samePanel && result.sameCard);
  assert.ok(result.scrollTop > 0);
  assert.equal(result.restoredScrollTop, result.scrollTop);
  assert.equal(result.renderCount, 0);
  assert.equal(result.fitCount, 0);
  assert.equal(result.geometry.length, 2);
  assert.ok(result.geometry[0][0] < result.openSize[0]);
  assert.deepEqual(result.geometry[1], result.openSize);
  assert.deepEqual(result.saved, [true]);
  assert.equal(result.animation, 'none');
});

test('a settings preview during an in-flight save keeps the last history toggle', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(${installHistoryIdleFixture})()`});
  await b.navigate('/', 'document.querySelector(".history-panel") && historyIdle.counts().render >= 2');
  const result = await b.call(async () => {
    const wait = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const toggle = document.querySelector('.history-toggle');
    const state = () => [toggle.getAttribute('aria-expanded'), document.querySelectorAll('.history-panel').length];
    await wait();
    historyIdle.holdSave();
    toggle.click();
    await new Promise(resolve => setTimeout(resolve, 350));
    const saves = historyIdle.historySaves();
    await historyIdle.preview();
    await wait();
    const during = state();
    historyIdle.releaseSave();
    await wait();
    const after = state();
    await historyIdle.preview();
    await wait();
    return {saves, during, after, later: state()};
  });
  assert.deepEqual(result.saves, [false]);
  assert.deepEqual(result.during, ['false', 0]);
  assert.deepEqual(result.after, ['false', 0]);
  assert.deepEqual(result.later, ['true', 1], 'a preview after the save applies normally');
});

test('a theme storm keeps one active stylesheet and skips identical requests', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__ && document.querySelector(".provider-card")');
  const result = await b.call(async () => {
    const demo = window.__AI_USAGE_DEMO__;
    const ids = demo.themes.map(theme => theme.id);
    const style = document.querySelector('#active-theme');
    const original = style.firstChild;
    await demo.setSettings({theme: demo.getSettings().theme});
    const unchanged = original === style.firstChild;
    await Promise.all(Array.from({length: 200}, (_, i) => demo.setSettings({theme: ids[i % ids.length]})));
    return {unchanged, count: document.querySelectorAll('#active-theme').length,
      sameStyle: style === document.querySelector('#active-theme'),
      theme: document.documentElement.dataset.theme, expected: ids[199 % ids.length]};
  });
  assert.equal(result.count, 1);
  assert.equal(result.theme, result.expected);
  assert.ok(result.unchanged && result.sameStyle);
});

test('reselecting the current history range and day keeps DOM and heap bounded', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__ && document.querySelector(".provider-card")');
  await b.call(async () => {
    await window.__AI_USAGE_DEMO__.setSettings({historyMode: 'panel', historyPanelOpen: true});
    document.querySelector('.history-controls [data-compact-label="6m"]').click();
    await new Promise(resolve => requestAnimationFrame(resolve));
    document.querySelector('.history-day-chart button').click();
  });
  const measure = async () => {
    await b.cdp('HeapProfiler.collectGarbage');
    return {
      elements: await b.evaluate('document.querySelectorAll("*").length'),
      ...await b.cdp('Memory.getDOMCounters'),
      ...await b.cdp('Runtime.getHeapUsage'),
    };
  };
  const before = await measure();
  const result = await b.call(async () => {
    const range = document.querySelector('.history-controls [aria-pressed="true"]');
    const day = document.querySelector('.history-day-chart [aria-pressed="true"]');
    const summary = document.querySelector('.history-day-summary time');
    const card = document.querySelector('.provider-card');
    for (let i = 0; i < 200; i++) {
      range.click();
      day.click();
      if (i % 20 === 19) await new Promise(resolve => requestAnimationFrame(resolve));
    }
    return {range: range.title, date: day.dataset.day, summary: summary.dateTime,
      sameCard: card.isConnected, sameSummary: summary.isConnected};
  });
  assert.equal(result.range, '6 months');
  assert.equal(result.summary, result.date);
  assert.ok(result.sameCard && result.sameSummary, 'Reselecting history replaced existing content');
  const after = await measure();
  assert.equal(after.elements, before.elements);
  assert.ok(after.nodes <= before.nodes + 16, 'Retained DOM nodes grew');
  assert.ok(after.jsEventListeners <= before.jsEventListeners + 2, 'Retained listeners grew');
  assert.ok(after.usedSize <= before.usedSize + 512 * 1024, 'Retained JS heap grew');
});

function historyAppearance(panel, root, {contrast, rgba, surface}) {
  const composite = (paint, background) => background.map((channel, i) =>
    paint[i] * paint[3] + channel * (1 - paint[3]));
  const sections = panel ? [panel] : [...root.querySelectorAll('.usage-history')];
  const text = sections.flatMap(section => [...section.querySelectorAll('*')]).filter(el =>
    el.getClientRects().length && [...el.childNodes].some(node =>
      node.nodeType === Node.TEXT_NODE && node.textContent.trim()));
  const bars = sections.flatMap(section => [...section.querySelectorAll('.history-bar-fill > i')]).filter(el => {
    const {width, height} = el.getBoundingClientRect();
    return width > 0 && height > 0;
  });
  const fills = bars.concat(sections.flatMap(section => [...section.querySelectorAll(
    '.history-model-bar > i,.history-quota-peaks i:not(.history-quota-peak-empty)')]).filter(el =>
    el.getBoundingClientRect().width > 0 && el.getBoundingClientRect().height > 0));
  const failures = (elements, property, backgroundOf, minimum) => elements.flatMap(el => {
    // Resolve each translucent layer over its ancestors, including the widget and test desktop.
    const background = surface(backgroundOf(el));
    const paint = rgba(getComputedStyle(el)[property]);
    const ratio = contrast(composite(paint, background), background);
    return ratio < minimum ? [`${el.textContent.trim() || el.closest('[title]')?.title || el.tagName}: ${ratio.toFixed(2)}:1`] : [];
  });
  const panelStyle = panel && getComputedStyle(panel);
  const cardStyle = getComputedStyle(root.querySelector('.provider-card'));
  return {
    panelAlpha: panelStyle && rgba(panelStyle.backgroundColor)[3],
    cardAlpha: rgba(cardStyle.backgroundColor)[3],
    panelImage: panelStyle?.backgroundImage,
    cardImage: cardStyle.backgroundImage,
    blur: panelStyle?.backdropFilter,
    scroll: panel && getComputedStyle(panel.querySelector('.history-body')).scrollbarWidth,
    controlAlphas: panel ? [...panel.querySelectorAll('.history-controls button,.history-kpis>span,.history-quota-cards>div'),
      document.querySelector('.history-toggle')].map(el => rgba(getComputedStyle(el).backgroundColor)[3]) : [],
    font: sections.every(section => getComputedStyle(section).fontFamily ===
      getComputedStyle(section.closest('.provider-card') || root.firstElementChild).fontFamily),
    text: failures(text, 'color', el => el, 4.5),
    fills: failures(fills, 'backgroundColor', el => el.parentElement, 3),
    measuredFills: fills.length,
    seriesColors: new Set(bars.map(el => getComputedStyle(el).backgroundColor)).size,
  };
}

function dayMarkerAppearance({contrast, rgba, surface}) {
  const panel = document.querySelector('.history-panel');
  const days = [...panel.querySelectorAll('.history-day-chart [data-day]')].slice(-2).reverse();
  const highlight = document.createElement('span');
  highlight.style.cssText = 'background:Highlight;forced-color-adjust:none';
  document.body.append(highlight);
  const highlightColor = getComputedStyle(highlight).backgroundColor;
  highlight.remove();
  const range = panel.querySelector('.history-controls button[aria-pressed=true]');
  return {
    forced: matchMedia('(forced-colors: active)').matches,
    rangeHighlighted: getComputedStyle(range).borderTopColor === highlightColor,
    days: days.map((day, i) => {
      day.click();
      const marker = getComputedStyle(day, '::after');
      const ground = surface(day);
      const paint = rgba(marker.backgroundColor);
      const ink = ground.map((v, j) => paint[j] * paint[3] + v * (1 - paint[3]));
      return {
        date: day.dataset.day,
        pressed: panel.querySelector('.history-day-chart [aria-pressed=true]')?.dataset.day,
        detail: panel.querySelector('.history-day-details time')?.dateTime,
        height: parseFloat(marker.height),
        previousMarker: getComputedStyle(days[1 - i], '::after').content,
        ratio: contrast(ink, ground),
      };
    }),
  };
}

function checkDayMarkerAppearance(result, forced, scene) {
  assert.equal(result.forced, forced, scene);
  if (forced) assert.ok(result.rangeHighlighted, `${scene}: selected range uses Highlight`);
  assert.equal(result.days.length, 2, scene);
  assert.notEqual(result.days[0].date, result.days[1].date, scene);
  for (const {date, pressed, detail, height, previousMarker, ratio} of result.days) {
    assert.equal(pressed, date, scene);
    assert.equal(detail, date, scene);
    assert.ok(height >= 3, `${scene}/${date}: selection marker has visible height`);
    assert.equal(previousMarker, 'none', `${scene}: the other day must not have a marker`);
    assert.ok(ratio >= 3, `${scene}/${date}: selection marker contrast ${ratio.toFixed(2)}:1 < 3:1`);
  }
}

function checkHistoryAppearance(result, scene, solid = false) {
  if (result.panelAlpha !== null) {
    if (solid) {
      assert.equal(result.panelAlpha, 1, `${scene}: solid fallback`);
      assert.equal(result.panelImage, 'none', `${scene}: solid fallback has no gradient`);
    } else {
      assert.ok(result.panelAlpha <= result.cardAlpha + .05,
        `${scene}: panel alpha ${result.panelAlpha} exceeds card alpha ${result.cardAlpha}`);
      // Reactor prepends corner-bracket gradients to its card fill.
      assert.ok(result.cardImage.endsWith(result.panelImage), `${scene}: panel and card gradients differ`);
    }
    assert.equal(result.blur, 'none', `${scene}: nested panel blur`);
    assert.equal(result.scroll, 'thin', `${scene}: panel scrollbar`);
  }
  assert.ok(result.font, `${scene}: history should use the provider card font`);
  assert.deepEqual(result.text, [], `${scene}: history text needs 4.5:1 contrast`);
  assert.ok(result.measuredFills > 0, `${scene}: no painted bar segments to measure`);
  assert.deepEqual(result.fills, [], `${scene}: history bar fills need 3:1 contrast`);
}

async function checkPaintedPanelContrast(browser, scene) {
  const samples = await browser.evaluate(`(() => {
    const panel = document.querySelector('.history-panel');
    const fills = '.history-bar-fill > i';
    const samples = [...panel.querySelectorAll('*')].flatMap(el => {
      const isFill = el.matches(fills);
      const text = [...el.childNodes].find(node => node.nodeType === Node.TEXT_NODE && node.textContent.trim());
      if (!isFill && !text) return [];
      const range = document.createRange();
      if (text) range.selectNodeContents(text);
      const rect = isFill ? el.getBoundingClientRect() : range.getBoundingClientRect();
      if (!rect.width || !rect.height) return [];
      const x = Math.floor(rect.x + rect.width / 2), y = Math.floor(rect.y + rect.height / 2);
      const hit = document.elementFromPoint(x, y);
      if (!hit || !hit.contains(el) && !el.contains(hit)) return [];
      return [{x,y,minimum:isFill ? 3 : 4.5,
        paint:getComputedStyle(el)[isFill ? 'backgroundColor' : 'color'],
        name:isFill ? el.closest('[title]')?.title : text.textContent.trim()}];
    });
    const style = document.createElement('style');
    style.id = 'history-test-hide-ink';
    style.textContent = '.history-panel *{color:transparent!important;text-shadow:none!important}'
      + '.history-panel .history-bar-fill > i{opacity:0}';
    document.head.append(style);
    return samples;
  })()`);
  const {data} = await browser.cdp('Page.captureScreenshot',{format:'png'});
  const failures = await browser.evaluate(`(async () => {
    document.querySelector('#history-test-hide-ink').remove();
    const {contrast,rgba} = await import(${JSON.stringify(contrastModule)});
    const image = new Image();
    image.src = 'data:image/png;base64,' + ${JSON.stringify(data)};
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = image.width; canvas.height = image.height;
    const context = canvas.getContext('2d',{willReadFrequently:true});
    context.drawImage(image,0,0);
    return ${JSON.stringify(samples)}.flatMap(({x,y,minimum,paint,name}) => {
      const background = [...context.getImageData(x,y,1,1).data].slice(0,3);
      const ink = rgba(paint);
      const color = background.map((channel,i) => ink[i]*ink[3] + channel*(1-ink[3]));
      const ratio = contrast(color,background);
      return ratio < minimum ? [name + ' ' + ratio.toFixed(2) + ':1'] : [];
    });
  })()`);
  assert.ok(samples.some(({minimum}) => minimum === 3), `${scene}: visible painted bars`);
  assert.ok(samples.some(({minimum}) => minimum === 4.5), `${scene}: visible painted text`);
  assert.deepEqual(failures, [], `${scene}: contrast over painted widget and panel backgrounds`);
}

test('History controls, axes and heatmap share the panel grid beside a circular widget', async t => {
  const b = await browser();
  t.after(() => b.close());
  const sample = JSON.parse(await readFile(new URL('../app/src/sample-providers-a1.json', import.meta.url)));
  sample.providers.find(provider => provider.id === 'codex').windows.find(window => window.kind === 'session').used_percent = 88;
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  for (const [width, height, position, theme, radius] of [
    [900, 680, 'Top left', 'system', 8],
    [900, 680, 'Top right', 'system', 8],
    [900, 680, 'Top right', 'brutalist', 0],
    [520, 440, 'Top right', 'dot-matrix', 8],
    [900, 680, 'Top left', 'retro-lcd', 5],
  ]) {
    await b.cdp('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    const result = await b.call(async function (sample, width, height, position, theme) {
      const api = window.__AI_USAGE_DEMO__;
      await api.setWorkArea([{name: 'Fixture display', primary: true, width, height, scale: 1}]);
      await api.setSettings({theme, position, shape: 'circle', scale: 100, historyEnabled: true,
        historyMode: 'panel', historyPanelOpen: false, historyHeatmap: true});
      await api.setSnapshot(sample);
      const rect = element => element.getBoundingClientRect();
      const widget = document.querySelector('#widget');
      const closed = rect(widget);
      const closedMarker = widget.querySelector('.dial-status');
      const markerVisible = closedMarker && getComputedStyle(closedMarker).display !== 'none';
      const wait = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      document.querySelector('.history-toggle').click();
      await wait();
      const panel = document.querySelector('.history-panel');
      await Promise.all(panel.getAnimations().map(animation => animation.finished));
      const opened = rect(widget);
      const panelBox = rect(panel);
      const left = position.endsWith('right');
      const gap = left ? opened.left - panelBox.right : panelBox.left - opened.right;
      const ring = widget.querySelector('.dial-rings');
      const badges = [...widget.querySelectorAll('.dial-arc-label,.service-badge')];
      const graphics = [ring, ...ring.querySelectorAll('.dial-track,.dial-value,.ring-pace-mark'), ...badges];
      const controls = [...widget.querySelectorAll('.history-toggle,#gear')];
      const overlaps = controls.flatMap(control => {
        const box = rect(control);
        return graphics.filter(graphic => {
          const other = rect(graphic);
          return box.left < other.right && box.right > other.left && box.top < other.bottom && box.bottom > other.top;
        }).map(graphic => [control.id || control.className, graphic.getAttribute('class')]);
      });
      const controlsReachable = controls.length === 2 && controls.every(control => {
        const {x, y, width, height} = rect(control);
        return document.elementFromPoint(x + width / 2, y + height / 2)?.closest('button') === control;
      });
      const markers = [...ring.querySelectorAll('.dial-status')];
      const markersHidden = markers.length > 0 && markers.every(marker => getComputedStyle(marker).display === 'none');
      const heat = panel.querySelector('.history-heat');
      const cells = [...heat.querySelectorAll('i')];
      const hourOffsets = [...heat.querySelectorAll('.history-hours span')].map((label, index) => {
        const hour = rect(label), cell = rect(cells[index * 6]);
        return (hour.left + hour.width / 2) - (cell.left + cell.width / 2);
      });
      const dayOffsets = [...heat.querySelectorAll('.history-weekday')].map((label, index) => {
        const row = rect(label), cell = rect(cells[index * 24]);
        return (row.top + row.height / 2) - (cell.top + cell.height / 2);
      });
      const axisGaps = [...panel.querySelectorAll('.history-axis,.history-quota-axis')].map(axis =>
        rect(axis).top - rect(axis.previousElementSibling).bottom);
      const buttons = [...panel.querySelectorAll('.history-controls button')];
      const radii = buttons.map(button => parseFloat(getComputedStyle(button).borderTopLeftRadius));
      const range = buttons.find(button => button.title === '7 days');
      const rangeBox = rect(range);
      const clickable = document.elementFromPoint(rangeBox.x + rangeBox.width / 2, rangeBox.y + rangeBox.height / 2) === range;
      range.click();
      await wait();
      const selected = document.querySelector('.history-controls [aria-pressed=true]').title;
      document.querySelector('.history-toggle').click();
      await wait();
      return {equalSides: Math.abs(opened.width - opened.height), closedWidth: closed.width, openWidth: opened.width,
        panelLeft: panelBox.left, panelRight: panelBox.right, panelBottom: panelBox.bottom, gap, hourOffsets,
        dayOffsets, axisGaps, radii, fontSize: parseFloat(getComputedStyle(document.documentElement).fontSize),
        clickable, selected, overlaps, controlsReachable, markerVisible, markersHidden,
        focused: document.activeElement.matches('.history-toggle'),
        closedAgain: !document.querySelector('.history-panel')};
    }, sample, width, height, position, theme);
    assert.ok(result.equalSides < 0.1 && result.gap >= 4, JSON.stringify(result));
    assert.deepEqual(result.overlaps, [], `${theme}, ${position}: circle control overlaps`);
    assert.ok(result.controlsReachable && result.markerVisible && result.markersHidden, JSON.stringify(result));
    if (width > 700) assert.equal(result.openWidth, result.closedWidth);
    assert.ok(result.panelLeft >= 0 && result.panelRight <= width && result.panelBottom <= height, JSON.stringify(result));
    assert.ok(result.hourOffsets.length === 4 && result.hourOffsets.every(offset => Math.abs(offset) <= 1));
    assert.ok(result.dayOffsets.length === 7 && result.dayOffsets.every(offset => Math.abs(offset) < 0.5));
    assert.ok(result.axisGaps.length > 0 && result.axisGaps.every(gap => gap >= 5), JSON.stringify(result));
    assert.ok(result.radii.length === 5 && result.radii.every(value => Math.abs(value - radius * result.fontSize / 16) < 0.02));
    assert.ok(result.clickable && result.focused && result.closedAgain);
    assert.equal(result.selected, '7 days');
  }
});

test('Usage history browser behavior', async t => {
  const output=process.env.HISTORY_SCREENSHOTS || '/tmp/ai-usage-a3';
  await mkdir(output,{recursive:true});
  const sample=JSON.parse(await readFile(new URL('../app/src/sample-providers-a1.json',import.meta.url)));
  const b=await browser();
  t.after(() => b.close());
  // Keep the sample's priced days in range and use the browser's local calendar.
  const sampleDay=sample.providers.find(p=>p.id==='claude').history.daily.at(-1).date;
  const previousDate=new Date(`${sampleDay}T12:00:00Z`);
  previousDate.setUTCDate(previousDate.getUTCDate()-1);
  const previousDay=previousDate.toISOString().slice(0,10);
  await b.cdp('Page.addScriptToEvaluateOnNewDocument',{source:`(() => {
    const NativeDate=Date, now=new NativeDate(${JSON.stringify(sampleDay+'T12:00:00')}).getTime();
    window.Date=class extends NativeDate {
      constructor(...args) { super(...(args.length ? args : [now])); }
      static now() { return now; }
    };
  })()`});
  const capture=async name=>{const r=await b.cdp('Page.captureScreenshot',{format:'png'});await writeFile(`${output}/${name}.png`,Buffer.from(r.data,'base64'));};
  await b.cdp('Emulation.setDeviceMetricsOverride',{width:700,height:900,deviceScaleFactor:1,mobile:false});
  await b.navigate('/?sample=a1','window.__AI_USAGE_DEMO__');
  await b.evaluate(`(async () => {
    document.body.style.background = '#808080';
    await __AI_USAGE_DEMO__.setSnapshot(${JSON.stringify(sample)});
  })()`);
  assert.equal(await b.evaluate('__AI_USAGE_DEMO__.getSettings().historyPanelLayout'),'stacked','Default panel layout');
  const themes=await b.evaluate('__AI_USAGE_DEMO__.themes.map(t=>t.id)');
  let checks=0;
  for(const theme of themes) for(const appearance of ['light','dark']) for(const mode of ['under','card','panel']) {
    await b.evaluate(`__AI_USAGE_DEMO__.setSettings(${JSON.stringify({theme,appearance,historyMode:mode,historyPanelLayout:'single',historyEnabled:true,historyPanelOpen:false,historyMachines:true,shape:'portrait',scale:100,featuredProvider:'none',background:'#4a7ab0'})})`);
    const result=await b.evaluate(`(async()=>{
      const wait=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
      const root=document.querySelector('#providers');
      if(${JSON.stringify(mode)}==='card') {
        root.querySelector('[aria-expanded=true]')?.click();await wait();
        root.children[0].dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));await wait();
        if(root.querySelectorAll('[aria-expanded=true]').length!==1)throw Error('Enter expands one card');
        root.children[1].dispatchEvent(new KeyboardEvent('keydown',{key:' ',bubbles:true}));await wait();
        if(root.querySelectorAll('[aria-expanded=true]').length!==1 || !root.children[1].querySelector('.usage-history'))throw Error('Space switches expanded card');
        root.children[0].click();await wait();
      }
      if(${JSON.stringify(mode)}==='panel'){document.querySelector('.history-toggle').click();await wait();}
      const panel=document.querySelector('.history-panel'),scope=panel || root;
      return {sections:root.querySelectorAll('.usage-history').length,panel:!!panel,
        bars:scope.querySelectorAll('.history-bar').length,
        noGemini:!root.children[2].hasAttribute('aria-expanded'),selection:panel?.querySelector('select')?.value,width:panel?.getBoundingClientRect().width,
        heat:scope.querySelectorAll('.history-heat i').length,
        appearance:(${historyAppearance.toString()})(panel,root,await import(${JSON.stringify(contrastModule)}))};
    })()`);
    assert.equal(result.noGemini,true,`${theme} ${mode}: Gemini`);
    assert.equal(result.sections,mode==='under'?2:mode==='card'?1:0,`${theme} ${mode}`);
    assert.equal(result.panel,mode==='panel');assert.ok(result.bars>0);
    if(mode==='panel'){assert.ok(result.width>=250);assert.equal(result.selection,'all');assert.equal(result.heat,0);}
    checkHistoryAppearance(result.appearance, `${theme}/${appearance}/${mode}`);
    if(theme==='system' && appearance==='light')await capture(mode);
    if (mode === 'panel') {
      assert.equal(result.appearance.seriesColors, theme === 'glyph' ? 1 : 2,
        `${theme}/${appearance}: keep provider colors over a custom widget background`);
      const stacked = await b.evaluate(`(async () => {
        await __AI_USAGE_DEMO__.setSettings({historyPanelLayout:'stacked',historyPanelOpen:true,background:null});
        const panel = document.querySelector('.history-panel');
        return {
          appearance:(${historyAppearance.toString()})(panel,document.querySelector('#providers'),
            await import(${JSON.stringify(contrastModule)})),
          heat:panel.querySelectorAll('.history-heat i').length
        };
      })()`);
      checkHistoryAppearance(stacked.appearance, `${theme}/${appearance}/stacked`);
      assert.equal(stacked.heat, 168, `${theme}/${appearance}: stacked Claude heatmap`);
      if (['aurora','liquid-glass','reactor'].includes(theme)) {
        await checkPaintedPanelContrast(b, `${theme}/${appearance}/stacked`);
      }
      if (['aurora','frosted-glass','liquid-glass'].includes(theme)) {
        assert.ok(stacked.appearance.controlAlphas.every(alpha => alpha > 0 && alpha < .25),
          `${theme}/${appearance}: glass controls should have a subtle tint`);
      }
    }
    checks++;
  }
  console.log(`PASS: ${checks} theme/appearance/history combinations and ${themes.length * 2} stacked panels, card surface, control tint, font, contrast, scrollbar and heatmap`);
  for (const feature of [
    {name:'prefers-reduced-transparency',value:'reduce'},
    {name:'prefers-contrast',value:'more'},
    {name:'forced-colors',value:'active'},
    {name:'mono'},
  ]) {
    await b.cdp('Emulation.setEmulatedMedia',{features:feature.value ? [feature] : []});
    for (const appearance of ['light','dark']) {
      const result = await b.evaluate(`(async () => {
        await __AI_USAGE_DEMO__.setSettings({theme:'liquid-glass',appearance:${JSON.stringify(appearance)},
          colorMode:${JSON.stringify(feature.value ? 'calm' : 'mono')},historyPanelOpen:true});
        return (${historyAppearance.toString()})(document.querySelector('.history-panel'),
          document.querySelector('#providers'),await import(${JSON.stringify(contrastModule)}));
      })()`);
      checkHistoryAppearance(result, `liquid-glass/${appearance}/${feature.name}`, true);
    }
  }
  console.log('PASS: 8 Clear Glass fallback scenes in light and dark');
  for (const forced of [false, true]) {
    await b.cdp('Emulation.setEmulatedMedia',{features:forced ? [{name:'forced-colors',value:'active'}] : []});
    for (const appearance of ['light','dark']) {
      const result = await b.evaluate(`(async () => {
        await __AI_USAGE_DEMO__.setSettings({theme:'liquid-glass',appearance:${JSON.stringify(appearance)},
          colorMode:'calm',historyPanelLayout:'single',historyPanelOpen:true});
        return (${dayMarkerAppearance.toString()})(await import(${JSON.stringify(contrastModule)}));
      })()`);
      checkDayMarkerAppearance(result, forced, `liquid-glass/${appearance}/${forced ? 'forced' : 'normal'}`);
    }
  }
  await b.cdp('Emulation.setEmulatedMedia',{features:[]});
  await b.evaluate(`(async () => {
    await __AI_USAGE_DEMO__.setSettings({appearance:'dark',historyPanelLayout:'stacked'});
    document.body.style.background = '';
  })()`);
  console.log(await b.evaluate(`(async()=>{
    const snapshot=${JSON.stringify(sample)};snapshot.providers=snapshot.providers.slice(0,2);
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);
    await __AI_USAGE_DEMO__.setSettings({theme:'system',historyMode:'card',historyPanelLayout:'single',historyEnabled:true,historyPanelOpen:false,background:null});
    document.querySelector('[aria-expanded=true]')?.click();
    await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    const widget=document.querySelector('#widget');
    const closed=widget.getBoundingClientRect().height;
    document.querySelector('.provider-card').click();
    await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    const expanded=widget.getBoundingClientRect().height;
    if(expanded<closed)throw Error('Expanded history shrinks the widget');
    const history=document.querySelector('.usage-history');
    if(!history || history.getBoundingClientRect().height<=0)throw Error('Expanded history must remain available inside its card');
    document.querySelector('[aria-expanded=true]').click();
    await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    if(Math.abs(widget.getBoundingClientRect().height-closed)>2)throw Error('Closed history changes the shared outer height');
    const wait=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    await __AI_USAGE_DEMO__.setSettings({historyMode:'panel',position:'Top left',historyPanelOpen:true});
    if(document.querySelector('#widget').classList.contains('history-left'))throw Error('Panel direction');
    const select=document.querySelector('.history-controls select');select.value='codex';select.dispatchEvent(new Event('change'));await wait();
    if(document.querySelector('.history-heat,.history-price'))throw Error('Account-only extras');
    [...document.querySelectorAll('.history-controls button')].find(b=>b.title==='7 days').click();await wait();
    if(document.querySelectorAll('.history-panel .history-bar').length!==7)throw Error('Range');
    document.querySelector('.history-toggle').click();await wait();
    if(document.querySelector('.history-panel') || __AI_USAGE_DEMO__.getSettings().historyPanelOpen)throw Error('Close');
    await __AI_USAGE_DEMO__.setSettings({historyMode:'panel',historyPanelOpen:true});await wait();
    const choose=async id=>{const s=document.querySelector('.history-controls select');s.value=id;s.dispatchEvent(new Event('change'));await wait();};
    await choose('claude');
    if(document.querySelectorAll('.history-heat i').length!==168)throw Error('Local heatmap remains available');
    document.querySelector('.history-controls button').click();await wait();
    if(document.querySelectorAll('.history-panel .history-bar').length!==new Date().getHours()+1)throw Error('Local hourly Today');
    await choose('all');
    document.querySelector('.history-controls button').click();await wait();
    const allBars=[...document.querySelectorAll('.history-panel .history-bar')];
    if(allBars.length!==new Date().getHours()+1)throw Error('All tools Today hourly bars: '+allBars.length+' vs '+(new Date().getHours()+1));
    if(allBars.some(bar=>bar.querySelectorAll('i').length!==1))throw Error('Account history must not enter hourly stacks');
    const legend=[...document.querySelectorAll('.history-panel .history-legend span')].map(el=>el.textContent).join(' | ');
    if(!legend.includes('OpenAI Codex ·') || !legend.includes('no hourly data'))throw Error('Account Today explanation remains visible');
    const omitted=document.querySelector('.history-panel .history-no-hourly');
    if(!omitted?.textContent.includes('OpenAI Codex') || getComputedStyle(omitted,'::before').visibility!=='hidden')throw Error('Daily-only provider must not have an hourly color key');
    if(![...document.querySelectorAll('.history-panel .history-note')].some(e=>e.textContent.includes('Hourly chart · local logs only. Daily totals may include account-wide usage.')))throw Error('Hourly chart scope');
    await choose('codex');
    snapshot.providers=${JSON.stringify(sample.providers.slice(0,3))};
    snapshot.providers.find(p=>p.id==='codex').history.daily=[];
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);await wait();
    if(!document.querySelector('.history-today').textContent.includes('No data yet today'))throw Error('Missing account Today must be unknown');
    const now=new Date(), date=[now.getFullYear(),String(now.getMonth()+1).padStart(2,'0'),String(now.getDate()).padStart(2,'0')].join('-');
    snapshot.providers.find(p=>p.id==='codex').history.daily=[{date,tokens:0}];
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);await wait();
    if(document.querySelector('.history-today').textContent!=='0 tokens today')throw Error('Known account zero');
    await __AI_USAGE_DEMO__.setSettings({historyEnabled:false});
    if(document.querySelector('.history-toggle,.usage-history,.history-total'))throw Error('Disabled history');
    return 'PASS: inward panel, provider selector, account restrictions, 7-day range, close state and disable';
  })()`));
  await b.cdp('Emulation.setDeviceMetricsOverride',{width:1229,height:768,deviceScaleFactor:1.25,mobile:false});
  await b.evaluate(`(async()=>{
    const wait=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    const snapshot=${JSON.stringify(sample)};snapshot.providers=snapshot.providers.slice(0,3);
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);
    await __AI_USAGE_DEMO__.setWorkArea([{name:'fixture',primary:true,x:0,y:36,width:1229,height:732,detectedTop:36,scale:1.25}]);
    await __AI_USAGE_DEMO__.setSettings({theme:'brutalist',shape:'portrait',quoteEnabled:true,historyEnabled:true,historyPanelOpen:true,linux:{margin:18},position:'Top right',scale:100});
    // The browser hosts the native window at its work-area origin plus margin.
    const app=document.querySelector('#app');app.style.position='absolute';app.style.top='54px';app.style.left='18px';app.style.maxWidth='1193px';app.style.height='696px';
    await wait();
  })()`);
  for(const mode of ['under','card','panel','stacked']) {
    const result=await b.evaluate(`(async()=>{
      const wait=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
      await __AI_USAGE_DEMO__.setSettings({historyMode:${JSON.stringify(mode==='stacked'?'panel':mode)},historyPanelLayout:${JSON.stringify(mode==='stacked'?'stacked':'single')},historyPanelOpen:true});await wait();
      if(${JSON.stringify(mode)}==='panel' && !document.querySelector('.history-panel')){document.querySelector('.history-toggle')?.click();await wait();}
      if(${JSON.stringify(mode)}==='card' && !document.querySelector('[aria-expanded=true]')){document.querySelector('.provider-card').click();await wait();}
      if(${JSON.stringify(mode)}==='panel') {
        const select=document.querySelector('.history-controls select');if(select.value!=='all'){select.value='all';select.dispatchEvent(new Event('change'));await wait();}
        document.querySelector('.history-controls button')?.click();await wait();
        if(document.querySelector('.history-controls select').value!=='all')throw Error('All tools selection');
        if(document.querySelector('.history-controls [aria-pressed=true]').title!=='Today')throw Error('Today range');
        if(document.querySelectorAll('.history-panel .history-bar').length!==new Date().getHours()+1)throw Error('Today hourly bars in fit scenario');
      }
      const widget=document.querySelector('#widget'),r=widget.getBoundingClientRect(),doc=document.scrollingElement;
      const cards=[...document.querySelectorAll('.provider-card')];
      return {x:r.x,y:r.y,right:r.right,bottom:r.bottom,height:r.height,overflow:doc.scrollHeight>doc.clientHeight || doc.scrollWidth>doc.clientWidth,
        cards:cards.map(c=>{const h=c.querySelector('.provider-heading').getBoundingClientRect(),r=c.getBoundingClientRect();return {top:h.top,bottom:h.bottom,cardTop:r.top,cardBottom:r.bottom,width:r.width,listWidth:document.querySelector('#providers').clientWidth};}),
        histories:[...document.querySelectorAll('.usage-history,.history-body')].map(h=>({height:h.clientHeight,scroll:h.scrollHeight,overflow:getComputedStyle(h).overflowY}))};
    })()`);
    assert.ok(result.x>=18 && result.y>=54 && result.right<=1211.1 && result.bottom<=750.1,`${mode}: ${JSON.stringify(result)}`);
    assert.equal(result.overflow,false,mode);
    for(const card of result.cards)assert.ok(card.top>=card.cardTop && card.bottom<=card.cardBottom,`${mode}: visible heading ${JSON.stringify(result)}`);
    for(const card of result.cards)assert.ok(Math.abs(card.width-card.listWidth)<2,`${mode}: full width cards`);
    if(['card','stacked'].includes(mode))assert.ok(result.histories.some(h=>h.scroll>h.height),'History scrolls internally');
    for(const h of result.histories){assert.ok(h.height>0,`${mode}: visible history ${JSON.stringify(result)}`);assert.equal(h.overflow,'auto');}
    await capture(`brutalist-fit-${mode}`);
  }
  console.log('PASS: 1229×768 with y=36 panel reservation, margins, Brutalist, quote, three providers and all history modes');
  await b.cdp('Emulation.setDeviceMetricsOverride',{width:900,height:900,deviceScaleFactor:1,mobile:false});
  await b.navigate('/?sample=a1','window.__AI_USAGE_DEMO__');
  await b.evaluate(`__AI_USAGE_DEMO__.setSnapshot(${JSON.stringify(sample)})`);
  for(const theme of themes) for(const position of ['Top right','Top left']) for(const open of [false,true]) {
    const result=await b.evaluate(`(async()=>{
      await __AI_USAGE_DEMO__.setSettings({theme:${JSON.stringify(theme)},position:${JSON.stringify(position)},shape:'portrait',historyEnabled:true,historyMode:'panel',historyPanelLayout:'stacked',historyPanelOpen:${open},quoteEnabled:true});
      await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
      const button=document.querySelector('.history-toggle'),r=button.getBoundingClientRect(),w=document.querySelector('#widget').getBoundingClientRect();
      const overlaps=[...document.querySelectorAll('#widget button,#widget select,#widget a,#widget input,#widget .title-block,#widget .provider-card,#widget #quote')].filter(el=>el!==button && !el.contains(button)).filter(el=>{const q=el.getBoundingClientRect();return q.width && q.height && getComputedStyle(el).visibility!=='hidden' && r.left<q.right && r.right>q.left && r.top<q.bottom && r.bottom>q.top;}).map(el=>el.id || el.className);
      const sections=[...document.querySelectorAll('.history-section')].map(el=>({id:el.dataset.historyProvider,top:el.getBoundingClientRect().top,bottom:el.getBoundingClientRect().bottom}));
      return {width:r.width,height:r.height,inset:Math.min(r.left-w.left,w.right-r.right,r.top-w.top,w.bottom-r.bottom),overlaps,sections,selector:!!document.querySelector('.history-controls select'),cursor:getComputedStyle(button).cursor};
    })()`);
    assert.ok(result.width>=28 && result.height>=28 && result.inset>=8,`${theme} open=${open}: ${JSON.stringify(result)}`);
    assert.deepEqual(result.overlaps,[],`${theme} open=${open}`);assert.equal(result.cursor,'pointer');
    if(open){assert.deepEqual(result.sections.map(s=>s.id),['all','claude','codex']);assert.equal(result.selector,false);for(let i=1;i<result.sections.length;i++)assert.ok(result.sections[i].top>=result.sections[i-1].bottom);}
    if(theme==='system' && open)await capture('stacked-panel');
  }
  console.log(await b.evaluate(`(async()=>{
    const wait=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    await __AI_USAGE_DEMO__.setSettings({theme:'system',historyPanelLayout:'stacked',historyMode:'panel',historyPanelOpen:true});
    [...document.querySelectorAll('.history-controls button')].find(b=>b.title==='7 days').click();await wait();
    for(const section of document.querySelectorAll('.history-section'))if(section.querySelectorAll('.history-bar').length!==7)throw Error('Shared stacked range');
    const claude=document.querySelector('[data-history-provider=claude]');
    if(!claude.querySelector('.history-heat'))throw Error('Stacked Claude heatmap');
    if(!claude.querySelector('.history-price'))throw Error('Stacked Claude price for the selected 7 days');
    if(document.querySelector('[data-history-provider=codex] .history-heat,[data-history-provider=codex] .history-price'))throw Error('Stacked account restrictions');
    const body=document.querySelector('.history-body');body.scrollTop=body.scrollHeight;await wait();
    const last=document.querySelector('.history-section:last-child').getBoundingClientRect(),viewport=body.getBoundingClientRect();
    if(last.bottom>viewport.bottom+1)throw Error('Last stacked provider is reachable by scrolling');
    const snapshot=${JSON.stringify(sample)};snapshot.providers=snapshot.providers.slice(0,1);
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);await wait();
    if(document.querySelectorAll('.history-section').length!==2)throw Error('One provider still has All tools summary');
    await __AI_USAGE_DEMO__.setSnapshot(${JSON.stringify(sample)});await wait();
    document.querySelector('.history-toggle').focus();
    return 'PASS: shared stacked range, provider extras, internal scrolling and one-provider summary';
  })()`));
  await b.cdp('Page.bringToFront');
  for(const key of ['Enter',' ']) {
    await b.evaluate(`document.querySelector('.history-toggle').focus()`);
    await b.cdp('Input.dispatchKeyEvent',{type:'keyDown',key,text:key==='Enter'?'\r':' ',code:key==='Enter'?'Enter':'Space',windowsVirtualKeyCode:key==='Enter'?13:32});
    await b.cdp('Input.dispatchKeyEvent',{type:'keyUp',key,code:key==='Enter'?'Enter':'Space',windowsVirtualKeyCode:key==='Enter'?13:32});
    const state=await b.evaluate(`new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve({open:!!document.querySelector('.history-panel'),focus:document.activeElement.className,label:document.activeElement.getAttribute('aria-label')}))))`);
    assert.equal(state.open,key===' ',JSON.stringify(state));assert.equal(state.focus,'history-toggle');assert.equal(state.label,key===' '?'Close usage history':'Open usage history');
  }
  console.log('PASS: 17 themes at both edges, open/closed button insets, target size, no overlaps; stacked sections and hidden selector');
  console.log(await b.evaluate(`(async()=>{
    const wait=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    const saved=__AI_USAGE_DEMO__.getSettings();
    const snapshot=${JSON.stringify(sample)};
    const history=snapshot.providers.find(p=>p.id==='claude').history;
    const dateKey=offset=>{
      const day=new Date();day.setDate(day.getDate()-offset);
      return [day.getFullYear(),day.getMonth()+1,day.getDate()].map(n=>String(n).padStart(2,'0')).join('-');
    };
    history.machines=[{id:'Windows fixture',tokens:90,cost:0.25,unpriced_tokens:10},
      {id:'Linux fixture',tokens:10,cost:0,unpriced_tokens:0}];
    history.daily=[{date:dateKey(16),tokens:90,by_machine:{'Windows fixture':90}},
      {date:dateKey(0),tokens:10,by_machine:{'Linux fixture':10}}];
    history.today_hourly=[10,...Array(23).fill(0)];
    delete history.computed_at;
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);
    const range=async label=>{
      [...document.querySelectorAll('.history-controls button')].find(b=>b.title===label).click();await wait();
    };
    for (const historyPanelLayout of ['stacked','single']) {
      await __AI_USAGE_DEMO__.setSettings({historyPanelLayout,historyMode:'panel',historyPanelOpen:true,historyMachines:true,historyCost:true});await wait();
      const scope=()=>document.querySelector(historyPanelLayout==='stacked'?'.history-section[data-history-provider=claude]':'.history-body');
      if (historyPanelLayout==='single') {
        const select=document.querySelector('.history-controls select');
        select.value='claude';select.dispatchEvent(new Event('change'));await wait();
      }
      const legend=()=>[...scope().querySelectorAll('.history-legend span')].map(e=>e.textContent).filter(text=>text.includes(' fixture ·')).join(' | ');
      await range('30 days');
      if (legend()!=='Windows fixture · 90 | Linux fixture · 10') throw Error('Computer key must include the plotted older day');
      await range('7 days');
      if (legend()!=='Windows fixture · 0 | Linux fixture · 10') throw Error('Computer key must use the selected chart range');
      const totals=[...scope().querySelectorAll('h3')].find(h=>h.textContent==='Computers · all available history');
      if (totals?.nextElementSibling?.textContent!=='Windows fixture · 90 · ≈ $0.25 at API prices · priced tokens only') throw Error('All-history computer price coverage changed');
      if (totals.nextElementSibling.nextElementSibling?.textContent!=='Linux fixture · 10 · ≈ $0.00 at API prices') throw Error('Known zero computer price changed');
      if (totals.nextElementSibling.scrollWidth>totals.nextElementSibling.clientWidth+1) throw Error('Computer price coverage overflows');
      await range('Today');
      if (legend() || !scope().querySelector('[aria-label="Today by local hour"]')) throw Error('Hourly chart must not have a computer key');
      if (historyPanelLayout==='stacked' && !document.querySelector('[data-history-provider=all] .history-legend span')) throw Error('All tools must retain its provider key');
    }
    await __AI_USAGE_DEMO__.setSnapshot(${JSON.stringify(sample)});
    await __AI_USAGE_DEMO__.setSettings({historyPanelLayout:saved.historyPanelLayout,historyMachines:saved.historyMachines,historyCost:saved.historyCost});await wait();
    await range('7 days');
    return 'PASS: computer key matches 30-day and 7-day charts and is omitted for hourly charts';
  })()`));
  // Use a sparse synthetic history to check that gaps and long ranges survive the real UI.
  const checkCodexRange=async (label,days)=>b.evaluate(`(async()=>{
    const wait=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    const dateKey=offset=>{
      const day=new Date();day.setDate(day.getDate()-offset);
      return [day.getFullYear(),day.getMonth()+1,day.getDate()].map(n=>String(n).padStart(2,'0')).join('-');
    };
    const snapshot=${JSON.stringify(sample)};
    const codex=snapshot.providers.find(p=>p.id==='codex');
    codex.history={scope:'account',source:'app-server',local:{},computed_at:new Date().toISOString(),
      today_hourly:Array.from({length:24},(_,h)=>h===0?42000:0),
      daily:[{date:dateKey(140),tokens:96000},{date:dateKey(60),tokens:64000},{date:dateKey(12),tokens:105000},
        {date:dateKey(8),tokens:0},{date:dateKey(0),tokens:42000,source:'local',partial:true}]};
    snapshot.providers=[codex];
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);
    await __AI_USAGE_DEMO__.setSettings({theme:'crisp',appearance:'light',position:'Top left',historyMode:'panel',
      historyPanelLayout:'single',historyPanelOpen:true,quoteEnabled:false});
    [...document.querySelectorAll('.history-controls button')].find(b=>b.title===${JSON.stringify(label)}).click();await wait();
    const panel=document.querySelector('.history-panel'),bars=[...panel.querySelectorAll('.history-bar')];
    if(!panel.querySelector('.history-kpis').textContent.includes('42K local only'))throw Error('Codex local Today');
    if(bars.length!==${days})throw Error('Codex selected range: '+bars.length);
    if(${days}>24) {
      const gap=bars.find(b=>b.title===dateKey(9)+' · No data');
      const zero=bars.find(b=>b.title===dateKey(8)+' · 0')?.querySelector('.history-bar-fill');
      if(!gap || gap.firstElementChild || !zero)throw Error('Gap and zero must render differently');
      if(getComputedStyle(gap.parentElement).borderBottomColor!=='rgba(0, 0, 0, 0)' ||
        getComputedStyle(zero,'::after').borderBottomStyle!=='solid')throw Error('Baseline must skip gaps and mark zero');
      const body=panel.querySelector('.history-body'),scrollTop=body.scrollTop;
      gap.scrollIntoView({block:'center'});await wait();
      const {left,top,width,height}=gap.getBoundingClientRect();
      if(width===0 || height===0 || document.elementFromPoint(left+width/2,top+height/2)!==gap) {
        throw Error('Missing day must have a hover target');
      }
      body.scrollTop=scrollTop;await wait();
    }
  })()`);
  const elapsedHours=await b.evaluate('new Date().getHours()+1');
  for (const [label,days,filename] of [['Today',elapsedHours,'gecmis-codex-today'],
    ['3 months',90,'gecmis-3-months'],['6 months',180,'gecmis-6-months']]) {
    await checkCodexRange(label,days);
    await capture(filename);
  }
  console.log('PASS: Codex local Today and sparse 3- and 6-month charts');
  await b.cdp('Emulation.setDeviceMetricsOverride',{width:516,height:900,deviceScaleFactor:1,mobile:false});
  await b.navigate('/?sample=a1','window.__AI_USAGE_DEMO__');
  const dates=await b.evaluate(`(async()=>{
    const now=new Date();
    const dates=Array.from({length:180},(_,i)=>{
      const day=new Date(now.getFullYear(),now.getMonth(),now.getDate()-179+i,12);
      return [day.getFullYear(),day.getMonth()+1,day.getDate()].map(n=>String(n).padStart(2,'0')).join('-');
    });
    const snapshot=${JSON.stringify(sample)};
    snapshot.generated_at=now.toISOString();
    snapshot.providers=snapshot.providers.slice(0,3);
    const examples={claude:[4000,12000,3000],codex:[0,null,7500],gemini:[2000,8000,5000]};
    for (const provider of snapshot.providers) {
      const [first,second,last]=examples[provider.id];
      provider.history={scope:provider.id==='codex'?'account':'local',missing_days_unknown:true,
        daily:dates.map((date,i)=>({date,tokens:i===0?first:i===1?second:i===179?last:1000*((i*7)%11+1)})).filter(row=>row.tokens!==null)};
    }
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);
    await __AI_USAGE_DEMO__.setSettings({theme:'system',appearance:'light',position:'Top left',shape:'portrait',sizeMode:'fixed',
      scale:100,linux:{margin:8},quoteEnabled:false,historyEnabled:true,historyMode:'panel',historyPanelLayout:'single',historyPanelOpen:true});
    await __AI_USAGE_DEMO__.setWorkArea([{name:'fixture',primary:true,x:0,y:0,width:516,height:900,scale:1}]);
    const controls=document.querySelector('.history-controls');
    if (controls.querySelector('select').selectedOptions[0].text!=='All tools') throw Error('All tools must be selected');
    [...controls.querySelectorAll('button')].find(button=>button.title==='6 months').click();
    await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
    return [dates[0],dates[1],dates.at(-1)];
  })()`);
  const readDay=()=>b.evaluate(`(()=>{
    const panel=document.querySelector('.history-panel'),body=panel.querySelector('.history-body');
    const details=panel.querySelector('.history-day-details'),chart=panel.querySelector('.history-day-chart');
    const buttons=[...details.querySelectorAll('button')],bounds=body.getBoundingClientRect();
    return {hidden:details.hidden,count:chart.children.length,date:details.querySelector('time')?.dateTime,
      pressed:chart.querySelector('[aria-pressed=true]')?.dataset.day,tabStops:chart.querySelectorAll('[tabindex="0"]').length,
      total:details.querySelector('.history-day-total')?.textContent,
      rows:Object.fromEntries([...details.querySelectorAll('dt')].map(label=>[label.textContent,label.nextElementSibling.textContent])),
      sources:[...details.querySelectorAll('dl>div')].map(row=>row.querySelector('.history-day-source')?.textContent ?? null),
      mixed:Boolean(details.querySelector('.history-day-mixed')),
      namesFit:[...details.querySelectorAll('dt')].every(label=>{
        const range=document.createRange();range.selectNodeContents(label);
        return range.getClientRects().length===1;
      }),
      disabled:buttons.map(button=>button.disabled),focus:document.activeElement.dataset.dayStep,
      width:panel.getBoundingClientRect().width,overflow:body.scrollWidth>body.clientWidth,
      targets:buttons.map(button=>[button.offsetWidth,button.offsetHeight]),
      fits:[...details.querySelectorAll('h3,p,dt,dd,button')].every(el=>{
        const range=document.createRange();range.selectNodeContents(el);
        return [...range.getClientRects()].every(r=>r.left>=bounds.left && r.right<=bounds.left+body.clientWidth);
      })};
  })()`);
  const before=await readDay();
  assert.equal(before.hidden,true);
  assert.equal(before.count,180);
  assert.equal(before.tabStops,1);
  await b.cdp('Page.bringToFront');
  const point=await b.evaluate(`(()=>{
    const bar=document.querySelector('.history-day-chart').children[1],r=bar.getBoundingClientRect();
    if (bar.dataset.day!==${JSON.stringify(dates[1])}) throw Error('Second bar has the wrong date: '+bar.dataset.day);
    // Fractional pointer coordinates can snap to a neighboring bar in the dense chart.
    const center=r.x+r.width/2,y=Math.round(r.y+r.height/2);
    const x=[Math.floor(center),Math.ceil(center)].find(x=>document.elementFromPoint(x,y)===bar);
    if (x===undefined) throw Error('Second bar has no mouse target: '+bar.dataset.day);
    return {x,y};
  })()`);
  for (const type of ['mousePressed','mouseReleased']) {
    await b.cdp('Input.dispatchMouseEvent',{type,...point,button:'left',clickCount:1});
  }
  const selected=await readDay();
  assert.equal(selected.hidden,false);
  assert.equal(selected.date,dates[1],'Click selects the second day');
  assert.equal(selected.pressed,dates[1]);
  assert.equal(selected.tabStops,1);
  assert.equal(selected.total,'Total · 20,000 tokens · partial');
  assert.deepEqual(selected.rows,{'Claude Code':'12,000 tokens','OpenAI Codex':'No data','Google Gemini':'8,000 tokens'});
  assert.deepEqual(selected.sources,['Local logs',null,'Local logs']);
  assert.equal(selected.mixed,false);
  assert.equal(selected.namesFit,true);
  assert.deepEqual(selected.disabled,[false,false]);
  assert.equal(selected.width,250);
  assert.equal(selected.overflow,false);
  assert.equal(selected.fits,true);
  for (const [width,height] of selected.targets) assert.ok(width>=44 && height>=44,JSON.stringify(selected));
  await capture('day-details-250px');

  const key=async (key,code,windowsVirtualKeyCode,text)=>{
    await b.cdp('Input.dispatchKeyEvent',{type:'keyDown',key,code,windowsVirtualKeyCode,text});
    await b.cdp('Input.dispatchKeyEvent',{type:'keyUp',key,code,windowsVirtualKeyCode});
  };
  await b.evaluate(`document.querySelector('[data-day-step="-1"]').focus()`);
  await key('Enter','Enter',13,'\r');
  const first=await readDay();
  assert.equal(first.date,dates[0]);
  assert.equal(first.pressed,dates[0]);
  assert.equal(first.total,'Total · 6,000 tokens');
  assert.equal(first.rows['OpenAI Codex'],'0 tokens');
  assert.deepEqual(first.sources,['Local logs','Account-wide','Local logs']);
  assert.equal(first.mixed,true);
  assert.equal(first.fits,true);
  await capture('day-details-mixed-250px');
  assert.deepEqual(first.disabled,[true,false]);
  assert.equal(first.focus,'1');
  await key(' ','Space',32,' ');
  const second=await readDay();
  assert.equal(second.date,dates[1]);
  assert.deepEqual(second.rows,selected.rows);
  await b.evaluate(`document.querySelector('.history-day-chart [tabindex="0"]').focus()`);
  await key('End','End',35);
  const last=await readDay();
  assert.equal(last.date,dates[2]);
  assert.equal(last.pressed,dates[2]);
  assert.equal(last.total,'Total · 15,500 tokens');
  assert.equal(last.rows['OpenAI Codex'],'7,500 tokens');
  assert.deepEqual(last.disabled,[false,true]);
  await b.evaluate(`__AI_USAGE_DEMO__.setSettings({historyPanelLayout:'stacked'})`);
  assert.equal((await readDay()).date,dates[2],'Stacked All tools keeps the selected day');
  console.log('PASS: Day details in the 250 px panel, chart selection, missing vs. zero, keyboard navigation and range boundaries');

  const zeroDay = new Date(Date.parse(sampleDay) - 2 * 86_400_000).toISOString().slice(0, 10);
  await b.evaluate(`(async () => {
    const snapshot = ${JSON.stringify(sample)};
    const claude = snapshot.providers[0];
    const day = ${JSON.stringify(sampleDay)};
    const yesterday = new Date(day + 'T12:00:00Z');
    yesterday.setUTCDate(yesterday.getUTCDate() - 1);
    const previous = yesterday.toISOString().slice(0, 10);
    const zeroDay = ${JSON.stringify(zeroDay)};
    claude.quota_history = {
      as_of: day, average: 55, peak: {date: previous, used_percent: 67},
      today: null, this_week: 63, last_week: 59, current_streak: 1, best_streak: 2,
      daily_peaks: [{date: day, used_percent: null}, {date: previous, used_percent: 67}, {date: zeroDay, used_percent: 0}]
    };
    delete claude.history;
    snapshot.providers = [claude];
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);
    await __AI_USAGE_DEMO__.setSettings({historyPanelLayout:'single'});
  })()`);
  for (const theme of themes) for (const appearance of ['light', 'dark']) {
    const result = await b.evaluate(`(async () => {
      await __AI_USAGE_DEMO__.setSettings({theme:${JSON.stringify(theme)},appearance:${JSON.stringify(appearance)}});
      const body = document.querySelector('.history-body');
      const summary = body.querySelector('.history-quota');
      const card = summary.querySelector('.history-quota-cards > div');
      const colors = getComputedStyle(card);
      const peaks = [...summary.querySelectorAll('.history-quota-peaks li')].map(slot => {
        const {height, width} = slot.querySelector('i').getBoundingClientRect();
        const rect = slot.getBoundingClientRect();
        return {height, width, slotWidth:rect.width, slotHeight:rect.height, bottom:rect.bottom,
          title:slot.title, label:slot.querySelector('.sr-only').textContent};
      });
      return {
        label: summary.getAttribute('aria-label'), width: card.offsetWidth, background: colors.backgroundColor,
        text: colors.color, overflow: body.scrollWidth > body.clientWidth,
        peaks,
        appearance: (${historyAppearance.toString()})(body.closest('.history-panel'),
          document.querySelector('#providers'), await import(${JSON.stringify(contrastModule)}))
      };
    })()`);
    assert.equal(result.label, 'Quota usage summary');
    assert.ok(result.width > 0 && result.background !== result.text, `${theme}/${appearance}`);
    assert.equal(result.overflow, false, `${theme}/${appearance}`);
    const labels = [`${zeroDay}: 0%`, `${previousDay}: 67%`, `${sampleDay}: No data`];
    assert.deepEqual(result.peaks.map(p => p.label), labels);
    assert.deepEqual(result.peaks.map(p => p.title), labels);
    const [zero, positive, missing] = result.peaks;
    assert.ok(zero.height >= 2 && zero.width >= zero.slotWidth - .1, `${theme}/${appearance}: visible measured zero`);
    assert.ok(missing.height >= 2 && missing.width > 0 && missing.width < zero.width, `${theme}/${appearance}: shorter missing-data mark`);
    assert.ok(Math.abs(positive.height - .67 * positive.slotHeight) < 1, `${theme}/${appearance}: positive bar keeps its scale`);
    assert.equal(new Set(result.peaks.map(p => p.bottom)).size, 1, `${theme}/${appearance}: single row`);
    checkHistoryAppearance(result.appearance, `${theme}/${appearance}/quota-only`);
  }
  console.log(`PASS: quota-only history panel across ${themes.length * 2} theme/appearance combinations`);

  await b.evaluate(`(async () => {
    const snapshot = ${JSON.stringify(sample)};
    const day = ${JSON.stringify(sampleDay)};
    const claude = snapshot.providers.find(provider => provider.id === 'claude');
    const codex = snapshot.providers.find(provider => provider.id === 'codex');
    claude.quota_history = {as_of: day, daily_peaks: [{date: day, used_percent: 67}]};
    delete claude.history;
    codex.quota_history = claude.quota_history;
    snapshot.providers = [claude, codex];
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);
    const wait = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const choose = async id => {
      const selector = document.querySelector('.history-controls select');
      selector.value = id;
      if (selector.value !== id) throw Error('Missing history provider: ' + id);
      selector.dispatchEvent(new Event('change', {bubbles:true}));
      await wait();
    };
    const range = title => [...document.querySelectorAll('.history-controls button')].find(button => button.title === title);
    const bars = () => document.querySelectorAll('.history-body .history-bar').length;
    await choose('codex');
    range('30 days').click();
    await wait();
    await choose('claude');
    if (!document.querySelector('.history-body .history-quota') || range('7 days') || bars()) {
      throw Error('A fixed quota summary must not offer token ranges');
    }
    await choose('codex');
    if (bars() !== 30 || !document.querySelector('.history-body .history-quota')) {
      throw Error('Switching through quota history must preserve the token range and mixed provider summary');
    }
    range('7 days').click();
    await wait();
    if (bars() !== 7) throw Error('Token range must still change the token chart');
  })()`);

  await b.navigate('/?sample=a1','window.__AI_USAGE_DEMO__');
  await b.evaluate(`(async () => {
    const snapshot = ${JSON.stringify(sample)};
    snapshot.providers = snapshot.providers.slice(0, 3);
    const claude = snapshot.providers[0];
    const day = ${JSON.stringify(sampleDay)};
    claude.quota_history = {
      as_of: day, average: 66, peak: {date: day, used_percent: 83},
      today: 83, this_week: 66, last_week: 59, current_streak: 5, best_streak: 5,
      daily_peaks: claude.history.daily.slice(-14).reverse().map(({date}, i) =>
        ({date, used_percent: i < 5 ? [83, 66, 63, 63, 54][i] : null}))
    };
    const days = claude.history.daily.slice(-30);
    for (const provider of snapshot.providers) {
      provider.history = {
        scope: provider.id === 'codex' ? 'account' : 'local', missing_days_unknown: true,
        daily: days.flatMap(({date}, i) => {
          const tokens = {8: 3_550_000_000, 28: 6_787_300_000, 29: 212_700_000}[i];
          return tokens ? [{date, tokens: tokens / 3, partial: true}] : [];
        })
      };
    }
    await __AI_USAGE_DEMO__.setSnapshot(snapshot);
    await __AI_USAGE_DEMO__.setSettings({historyMode:'panel',historyPanelLayout:'stacked',
      historyPanelOpen:true,historyEnabled:true,position:'Top right',sizeMode:'fixed',quoteEnabled:false});
    await __AI_USAGE_DEMO__.setWorkArea([{name:'fixture',primary:true,x:0,y:0,width:516,height:900,scale:1}]);
  })()`);
  for (const scale of [69.7, 70, 100, 130]) {
    await b.evaluate(`__AI_USAGE_DEMO__.setSettings({theme:'liquid-glass',appearance:'light',shape:'portrait',scale:${scale},historyMode:'panel',historyPanelLayout:'stacked',historyPanelOpen:true,historyEnabled:true})`);
    const sizing = await b.evaluate(`(async () => {
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const panel = document.querySelector('.history-panel');
      const px = el => parseFloat(getComputedStyle(el).fontSize);
      const label = px(document.querySelector('.provider-card .window-top>span'));
      const heading = px(document.querySelector('.provider-card h2'));
      const controls = [...panel.querySelectorAll('.history-controls button')];
      const groups = [...panel.querySelectorAll('.history-kpis')];
      const quotaCards = [...panel.querySelectorAll('.history-quota-cards > div')];
      const text = [...panel.querySelectorAll('*')].filter(el =>
        el.getClientRects().length && [...el.childNodes].some(node => node.nodeType === 3 && node.textContent.trim()));
      const overflows = el => el.scrollWidth > el.clientWidth;
      const lines = el => {
        const range = document.createRange();
        range.selectNode(el.firstChild);
        return range.getClientRects().length;
      };
      const overlaps = groups.flatMap(group => {
        const stats = [...group.children].map(el => el.getBoundingClientRect());
        return stats.filter((a, i) => stats.slice(i + 1).some(b =>
          a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top));
      });
      return {
        label, heading, max: Math.max(...[panel, ...panel.querySelectorAll('*')].map(px)),
        offSize: text.filter(el => Math.abs(px(el) - label) > 1).map(el => el.textContent.trim()),
        buttons: controls.map(el => ({label:el.textContent, size:px(el)})),
        buttonRows: new Set(controls.map(el => el.offsetTop)).size,
        quotaRows: new Set(quotaCards.map(el => el.offsetTop)).size,
        quotaCards: quotaCards.length,
        quotaLines: [...panel.querySelectorAll('.history-quota-cards :is(dt,dd)')].map(lines),
        totals: [...groups[0].querySelectorAll('b')].map(el => el.firstChild.textContent.trim()),
        notes: [...groups[0].querySelectorAll('.history-stat-note')].map(el => el.textContent),
        overflows: [panel.querySelector('.history-body'), panel.querySelector('.history-controls'),
          ...controls, ...quotaCards, ...panel.querySelectorAll('.history-quota-cards :is(dt,dd,time), .history-kpis>span, .history-kpis b, .history-stat-note')]
          .filter(overflows).map(el => el.textContent.trim()),
        overlaps: overlaps.length
      };
    })()`);
    const scene = `scale ${scale}:`;
    assert.ok(sizing.max <= sizing.heading, `${scene} panel max ${sizing.max}px exceeds heading ${sizing.heading}px`);
    assert.deepEqual(sizing.offSize, [], `${scene} text must match widget label within 1px`);
    assert.equal(sizing.buttons.length, 5, `${scene} range count`);
    assert.ok(sizing.buttons.every(button => button.size >= sizing.label), `${scene} range font size`);
    assert.equal(sizing.buttonRows, 1, `${scene} range buttons share one row`);
    assert.deepEqual(sizing.totals, ['212.7M', '7.00B', '10.55B'], `${scene} three large token stats`);
    assert.deepEqual(sizing.notes, ['partial', 'partial', 'partial'], `${scene} partial token stats`);
    assert.equal(sizing.quotaCards, 5, `${scene} all quota cards are present`);
    assert.ok(sizing.quotaRows <= 2, `${scene} quota rows ${sizing.quotaRows}`);
    assert.ok(sizing.quotaLines.every(count => count === 1), `${scene} quota labels and values stay on one line`);
    assert.deepEqual(sizing.overflows, [], `${scene} horizontal overflow`);
    assert.equal(sizing.overlaps, 0, `${scene} token stat boxes intersect`);
  }
  for (const scale of [70,100]) for (const appearance of ['light','dark']) {
    await b.evaluate(`(async () => {
      await __AI_USAGE_DEMO__.setSettings({appearance:${JSON.stringify(appearance)},scale:${scale}});
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    })()`);
    await capture(`boyut-${scale}-${appearance}`);
  }
  console.log('PASS: history panel type scale and compact layout at 69.7, 70, 100 and 130; screenshots at 70 and 100');

  await b.navigate('/?settings&sample' ,'window.__SETTINGS_READY__');
  console.log(await b.evaluate(`(()=>{
    const $=s=>document.querySelector(s),check=(v,m)=>{if(!v)throw Error(m);};
    $('[data-category=history]').click();
    check($('#history-explanation').textContent.includes('daily token usage') && $('#local-history').labels[0].textContent.includes('Read Claude Code logs'),'History explanation');
    const mode=$('#history-mode'),layout=$('#history-panel-layout'),preview=$('#history-preview');
    mode.value='under';mode.dispatchEvent(new Event('change'));const under=preview.innerHTML;
    check(layout.disabled && preview.dataset.mode==='under','Under preview');
    mode.value='card';mode.dispatchEvent(new Event('change'));check(preview.innerHTML!==under && preview.textContent.includes('Click a card'),'Card preview');
    mode.value='panel';mode.dispatchEvent(new Event('change'));check(!layout.disabled,'Panel layout enabled');
    layout.value='stacked';layout.dispatchEvent(new Event('change'));const stacked=preview.innerHTML;
    check(preview.querySelectorAll('.history-preview-card').length===3,'Stacked preview');
    layout.value='single';layout.dispatchEvent(new Event('change'));check(preview.innerHTML!==stacked && preview.querySelectorAll('.history-preview-card').length===1,'Single preview');
    check($('[data-export-format=csv]').textContent==='Export CSV' &&
      $('[data-export-format=json]').textContent==='Export JSON','Export controls');
    return 'PASS: History explanation, responsive schematic previews and export controls';
  })()`));
  await capture('history-settings-preview');
  const previews=await b.evaluate(`(()=>{document.querySelector('[data-category=theme]').click();return ['aurora','crisp','glyph','layer','liquid-glass','pastel','pebble'].map(id=>{const el=document.querySelector('[data-theme='+id+'] .theme-preview');return {id,text:el.textContent,width:el.clientWidth,height:el.clientHeight,gradient:getComputedStyle(el).backgroundImage};});})()`);
  for(const p of previews){assert.ok(p.text.trim() && p.width>0 && p.height>0,p.id);if(p.id==='aurora')assert.notEqual(p.gradient,'none');}
  await capture('theme-previews');console.log('PASS: seven theme previews; Aurora gradient preserved');
});

test('History panel keeps keyboard focus across redraws', async t => {
  const sample=JSON.parse(await readFile(new URL('../app/src/sample-providers-a1.json',import.meta.url)));
  const b=await browser();
  t.after(() => b.close());
  await b.navigate('/?sample=a1','window.__AI_USAGE_DEMO__');
  await b.cdp('Page.bringToFront');
  await b.evaluate(`(async () => {
    await __AI_USAGE_DEMO__.setSnapshot(${JSON.stringify(sample)});
    await __AI_USAGE_DEMO__.setSettings({historyEnabled:true,historyMode:'panel',historyPanelLayout:'single',historyPanelOpen:true});
  })()`);
  const range = label => `[...document.querySelectorAll('.history-controls button')].find(button=>button.title===${JSON.stringify(label)})`;
  await b.evaluate(`${range('30 days')}.click(); ${range('7 days')}.focus()`);
  await b.cdp('Input.dispatchKeyEvent',{type:'keyDown',key:'Enter',text:'\r',code:'Enter',windowsVirtualKeyCode:13});
  await b.cdp('Input.dispatchKeyEvent',{type:'keyUp',key:'Enter',code:'Enter',windowsVirtualKeyCode:13});
  await b.evaluate(`new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))`);
  assert.ok(await b.evaluate(`document.activeElement===${range('7 days')} && document.activeElement.getAttribute('aria-pressed')==='true'`), 'Keyboard range change keeps focus on its button');
  await b.evaluate(`(() => {
    const select=document.querySelector('.history-controls select');
    select.focus(); select.value='claude'; select.dispatchEvent(new Event('change'));
  })()`);
  assert.ok(await b.evaluate(`document.activeElement===document.querySelector('.history-controls select') && document.activeElement.value==='claude'`), 'Provider change keeps focus on its select');
  await b.evaluate(`__AI_USAGE_DEMO__.setSnapshot(${JSON.stringify(sample)})`);
  assert.ok(await b.evaluate(`document.activeElement===document.querySelector('.history-controls select')`), 'Snapshot redraw keeps focus on the select');
  await b.evaluate(`(document.querySelector('#gear').focus(), __AI_USAGE_DEMO__.setSnapshot(${JSON.stringify(sample)}))`);
  assert.ok(await b.evaluate(`document.activeElement===document.querySelector('#gear')`), 'Panel redraw leaves outside focus alone');
});
