import assert from 'node:assert/strict';
import test from 'node:test';
import {browser} from './helpers/browser.mjs';
import {installWidgetMemoryFixture} from './helpers/widget-memory.mjs';

async function heapObjects(browser) {
  const chunks = [];
  const stop = browser.on('HeapProfiler.addHeapSnapshotChunk', ({chunk}) => chunks.push(chunk));
  try {
    await browser.cdp('HeapProfiler.takeHeapSnapshot');
  } finally {
    stop();
  }
  const {snapshot: {meta}, nodes, strings} = JSON.parse(chunks.join(''));
  const fields = meta.node_fields;
  const typeIndex = fields.indexOf('type');
  const nameIndex = fields.indexOf('name');
  const detachedIndex = fields.indexOf('detachedness');
  const types = meta.node_types[typeIndex];
  assert.ok(detachedIndex >= 0, 'Heap snapshot must mark detached DOM nodes');
  const result = {detached: 0, images: 0, canvases: 0, imageData: 0};
  for (let i = 0; i < nodes.length; i += fields.length) {
    const type = types[nodes[i + typeIndex]];
    const name = strings[nodes[i + nameIndex]];
    if (type === 'native') {
      if (nodes[i + detachedIndex] === 2) result.detached++;
      if (name === 'HTMLImageElement' || /^<img[ >]/.test(name)) result.images++;
      if (name === 'HTMLCanvasElement' || /^<canvas[ >]/.test(name)) result.canvases++;
    }
    if ((type === 'object' || type === 'native') && name === 'ImageData') result.imageData++;
  }
  return result;
}

async function measure(browser) {
  await browser.cdp('HeapProfiler.collectGarbage');
  const {usedSize, backingStorageSize} = await browser.cdp('Runtime.getHeapUsage');
  return {usedSize, backingStorageSize, ...await browser.cdp('Memory.getDOMCounters'),
    ...await heapObjects(browser), ...await browser.evaluate('widgetMemory.counts()')};
}

for (const path of ['/?sample=a1', '/?fixture=memory']) {
  test(`widget memory stays bounded through snapshot cycles in ${path}`, {timeout: 110_000}, async t => {
    const b = await browser();
    t.after(() => b.close());
    await b.cdp('Emulation.setTimezoneOverride', {timezoneId: 'Europe/Warsaw'});
    await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(${installWidgetMemoryFixture})()`});
    await b.navigate(path, 'window.widgetMemory?.ready() && document.querySelector(".history-panel")');
    const cycle = count => b.call(async count => {
      for (let i = 0; i < count; i++) await window.widgetMemory.cycle();
    }, count);
    await cycle(24);
    const baseline = await measure(b);
    t.diagnostic(JSON.stringify(baseline));
    for (let batch = 0; batch < 3; batch++) {
      await cycle(48);
      const current = await measure(b);
      t.diagnostic(JSON.stringify(current));
      assert.equal(current.cycles, baseline.cycles + (batch + 1) * 48);
      assert.equal(current.documents, baseline.documents);
      assert.equal(current.canvases, 1, 'Expected one shared color sampling canvas');
      assert.ok(current.canvasReads - baseline.canvasReads <= (current.cycles - baseline.cycles) * 96,
        'Contrast repair repeatedly read identical colors from the canvas');
      assert.equal(current.timers, baseline.timers);
      assert.equal(current.liveBlobUrls, 0);
      assert.ok(current.nodes <= baseline.nodes + 32, 'Detached or live DOM nodes accumulated');
      assert.ok(current.detached <= baseline.detached + 16, 'Detached DOM nodes survived GC');
      assert.ok(current.jsEventListeners <= baseline.jsEventListeners + 8, 'Event listeners accumulated');
      assert.ok(current.usedSize <= baseline.usedSize + 512 * 1024, 'Retained JS heap grew');
      assert.ok(current.backingStorageSize <= baseline.backingStorageSize + 64 * 1024, 'Backing storage grew');
      for (const resource of ['images', 'canvases', 'imageData'])
        assert.ok(current[resource] <= baseline[resource] + 1, `Retained ${resource} accumulated`);
    }
  });
}
