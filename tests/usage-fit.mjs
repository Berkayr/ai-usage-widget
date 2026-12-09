import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fittedUsageHeight, observeUsageFit } from '../app/src/usage-fit.js';

test('shared geometry survives a short viewport and stops at the work area', () => {
  const widget = {height:'1158px', getBoundingClientRect:()=>({height:300})};
  globalThis.getComputedStyle = el => ({getPropertyValue:()=>el.height || ''});
  assert.equal(fittedUsageHeight(widget), 1158);
  assert.equal(fittedUsageHeight(widget,1500), 1158);
  assert.equal(fittedUsageHeight(widget,900), 900);
});

test('unmeasured content uses its rendered height', () => {
  globalThis.getComputedStyle = () => ({getPropertyValue:()=>''});
  assert.equal(fittedUsageHeight({dataset:{},getBoundingClientRect:()=>({height:326})},900),326);
});

test('font readiness cannot schedule a fit after the observer disconnects', async t => {
  let resolveFonts;
  const fonts = new EventTarget();
  fonts.ready = new Promise(resolve => { resolveFonts = resolve; });
  let frameRequested = 0;
  let observerDisconnected = false;
  const globals = {
    document: { fonts },
    requestAnimationFrame: () => ++frameRequested,
    cancelAnimationFrame: () => {},
    ResizeObserver: class {
      observe() {}
      disconnect() { observerDisconnected = true; }
    }
  };
  for (const [key, value] of Object.entries(globals)) {
    const original = Object.getOwnPropertyDescriptor(globalThis, key);
    Object.defineProperty(globalThis, key, { configurable: true, value });
    t.after(() => {
      if (original) Object.defineProperty(globalThis, key, original);
      else delete globalThis[key];
    });
  }
  const fit = observeUsageFit({});
  fonts.dispatchEvent(new Event('loadingdone'));
  assert.equal(frameRequested, 1);
  fit.disconnect();
  assert.equal(observerDisconnected, true);
  resolveFonts();
  await fonts.ready;
  fonts.dispatchEvent(new Event('loadingdone'));
  assert.equal(frameRequested, 1);
});

test('history column rounding does not refit cards, but a real resize does', t => {
  const fonts = new EventTarget();
  fonts.ready = Promise.resolve();
  let onResize;
  let frameRequested = 0;
  const globals = {
    document: { fonts },
    requestAnimationFrame: () => ++frameRequested,
    cancelAnimationFrame: () => {},
    ResizeObserver: class {
      constructor(callback) { onResize = callback; }
      observe() {}
      disconnect() {}
    },
  };
  for (const [key, value] of Object.entries(globals)) {
    const original = Object.getOwnPropertyDescriptor(globalThis, key);
    Object.defineProperty(globalThis, key, { configurable: true, value });
    t.after(() => {
      if (original) Object.defineProperty(globalThis, key, original);
      else delete globalThis[key];
    });
  }
  const size = {width: 240, height: 600};
  const fit = observeUsageFit({getBoundingClientRect: () => size});
  fit.refresh();
  size.width -= 1 / 64;
  onResize();
  assert.equal(frameRequested, 0);
  size.width -= 1;
  onResize();
  assert.equal(frameRequested, 1);
  fit.disconnect();
});
