import assert from 'node:assert/strict';
import test from 'node:test';
import {browser} from './helpers/browser.mjs';
import {installHistoryIdleFixture} from './helpers/widget-history-idle.mjs';

test('the widget clock updates labels in place and sleeps while hidden', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'no-preference'}]});
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(() => {
    let now = Date.parse('2026-12-07T08:00:10Z');
    let hidden = false;
    let nextTimer = 0;
    const timers = new Map();
    const NativeDate = Date;
    window.Date = class extends NativeDate {
      constructor(...args) { super(...(args.length ? args : [now])); }
      static now() { return now; }
    };
    window.setTimeout = (callback, delay, ...args) => {
      timers.set(++nextTimer, {at: now + delay, run: () => callback(...args)});
      return nextTimer;
    };
    window.clearTimeout = id => timers.delete(id);
    Object.defineProperty(document, 'hidden', {get: () => hidden});
    window.clockTest = {
      setHidden(value) { hidden = value; document.dispatchEvent(new Event('visibilitychange')); },
      advance(ms) {
        now += ms;
        for (const [id, timer] of [...timers]) {
          if (timer.at > now || !timers.delete(id)) continue;
          timer.run();
        }
      },
      dueIn: () => [...timers.values()].map(timer => timer.at - now),
    };
    const at = ms => new Date(now + ms).toISOString();
    window.__QUOTA_DOCS_FIXTURE__ = {
      settings: {theme: 'system', shape: 'portrait', historyEnabled: true,
        historyMode: 'panel', historyPanelOpen: true, showPaceDelta: true},
      snapshot: {generated_at: at(0), providers: [{
        id: 'claude', state: 'OK', history: {scope: 'local', daily: [{date: '2026-12-07', tokens: 100}]},
        windows: [{
          id: 'session', kind: 'session', used_percent: 36, resets_at: at(120 * 60_000),
          forecast: {minutes_to_limit: 61, exhausts_at: at(61 * 60_000), pace_expected: 27, pace_delta: 9},
        }, {
          id: 'weekly', kind: 'weekly', used_percent: 53, resets_at: at(250_000),
          forecast: {minutes_to_limit: 3, exhausts_at: at(180_000), pace_expected: 25},
        }],
      }]},
    };
  })()`});
  await b.navigate('/?sample=a1', 'document.querySelector(".history-panel") && window.__AI_USAGE_DEMO__');
  await b.evaluate(`(() => {
    window.original = ['.provider-card', '.history-day-chart', '.pace-delta'].map(s => document.querySelector(s));
    document.querySelector('.history-controls button').focus();
    window.focused = document.activeElement;
  })()`);
  assert.deepEqual(await b.evaluate('clockTest.dueIn()'), [50_000]);
  await b.evaluate('clockTest.advance(50_000)');
  assert.equal(await b.evaluate('document.querySelector(".reset").firstChild.data'), '1h 59m');
  assert.equal(await b.evaluate('document.querySelector(".forecast-line").textContent'), 'Limit in ~1h 0m');
  assert.match(await b.evaluate('document.querySelector(".window-top b").title'), /^Limit in ~1h 0m/);
  assert.ok(await b.evaluate(`original.every((node, i) => node && node ===
    document.querySelector(['.provider-card', '.history-day-chart', '.pace-delta'][i])) &&
    document.activeElement === focused`));

  await b.evaluate('clockTest.advance(60_000)');
  assert.equal(await b.evaluate('document.querySelector(".forecast-line").dataset.severity'), 'warning');
  await b.evaluate('clockTest.setHidden(true); clockTest.advance(60_000)');
  assert.deepEqual(await b.evaluate('clockTest.dueIn()'), []);
  assert.equal(await b.evaluate('document.querySelector(".reset").firstChild.data'), '1h 58m');
  assert.ok(await b.evaluate('document.documentElement.hasAttribute("data-widget-paused")'));
  await b.evaluate('clockTest.setHidden(false)');
  assert.equal(await b.evaluate('document.querySelector(".reset").firstChild.data'), '1h 57m');
  assert.ok(await b.evaluate('document.querySelector(".provider-card") === original[0]'));

  await b.evaluate('clockTest.advance(80_000); new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))');
  assert.equal(await b.evaluate('document.querySelector("[data-kind=weekly] .reset").textContent'), 'Awaiting refresh');
  assert.ok(await b.evaluate('!document.querySelector("[data-kind=weekly] .forecast-line,.quota-window[data-kind=weekly] .meter-pace-mark")'));

  await b.evaluate('window.__AI_USAGE_DEMO__.setSettings({theme: "reactor", shape: "circle", reactorMotion: true})');
  const reactorActive = 'document.getAnimations().some(a => a.animationName === "reactor-breathe")';
  assert.ok(await b.evaluate(reactorActive));
  await b.evaluate('clockTest.setHidden(true); getComputedStyle(document.querySelector(".reactor-core")).animationName');
  assert.equal(await b.evaluate(reactorActive), false);
  await b.evaluate('clockTest.setHidden(false)');
  assert.ok(await b.evaluate(reactorActive));
});

test('reset-credit ticks leave the open Clear Glass history panel in place', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Emulation.setDeviceMetricsOverride', {
    width: 680, height: 1254, deviceScaleFactor: 1.25, mobile: false,
  });
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(() => {
    let now = Date.parse('2026-12-07T08:00:10Z');
    let timerId = 0;
    const timers = new Map();
    const NativeDate = Date;
    window.Date = class extends NativeDate {
      constructor(...args) { super(...(args.length ? args : [now])); }
      static now() { return now; }
    };
    window.setTimeout = (run, delay, ...args) => {
      timers.set(++timerId, {at: now + delay, run: () => run(...args)});
      return timerId;
    };
    window.clearTimeout = id => timers.delete(id);
    window.advanceCreditClock = ms => {
      now += ms;
      for (const [id, timer] of [...timers])
        if (timer.at <= now && timers.delete(id)) timer.run();
    };
    (${installHistoryIdleFixture})({creditMinutes: 6});
  })()`});
  await b.navigate('/?fixture=history-idle', 'window.historyIdle?.state().quote && historyIdle.counts().render >= 2');
  const {viewport, history, partial, series, peaks, models, cost, range, credits} = await b.evaluate('historyIdle.state()');
  assert.deepEqual(viewport, [680, 1254, 1.25]);
  assert.ok(history[0] > history[1], 'The history body must scroll');
  assert.equal(range, '30 days');
  assert.ok(partial && series === 90 && peaks === 14 && models && cost);
  assert.equal(credits.length, 3);
  assert.match(credits[0], /expires in 6m$/);

  const baseline = await b.call(() => {
    const body = document.querySelector('.history-body');
    body.scrollTop = 42;
    const button = document.querySelector('.history-controls [aria-pressed=true]');
    button.focus({preventScroll: true});
    window.historyBeforeTick = {body, button, card: document.querySelector('.provider-card')};
    return window.historyIdle.counts();
  });
  const tick = ms => b.call(async ms => {
    window.advanceCreditClock(ms);
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    return window.historyIdle.counts();
  }, ms);
  for (const [elapsed, minutes] of [[50_000, 5], [60_000, 4], [60_000, 3]]) {
    const counts = await tick(elapsed);
    assert.equal(counts.render, baseline.render, 'A credit countdown remounted the widget');
    assert.equal(counts.mountHistory, baseline.mountHistory);
    assert.match((await b.evaluate('historyIdle.state().credits'))[0], new RegExp(`expires in ${minutes}m$`));
  }
  await new Promise(resolve => setTimeout(resolve, 1500));
  assert.ok(await b.call(() => {
    const {body, button, card} = window.historyBeforeTick;
    return body.isConnected && body.scrollTop === 42 && button === document.activeElement && card.isConnected;
  }));
  assert.equal(await b.evaluate('historyIdle.counts().mountHistory'), baseline.mountHistory);

  const expired = await tick(190_000);
  assert.equal(expired.mountHistory, baseline.mountHistory + 1);
  const remaining = await b.evaluate('historyIdle.state().credits');
  assert.equal(remaining[0], 'Reset credits 3');
  assert.match(remaining[1], /expires in 7m$/);
});
