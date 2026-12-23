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

test('local reset times change at midnight and at the reset', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(() => {
    let now = new Date(2026, 11, 7, 23, 59, 50).getTime();
    const timers = new Map();
    let nextTimer = 0;
    const NativeDate = Date;
    window.Date = class extends NativeDate {
      constructor(...args) { super(...(args.length ? args : [now])); }
      static now() { return now; }
    };
    window.setTimeout = (run, delay, ...args) => {
      timers.set(++nextTimer, {at: now + delay, run: () => run(...args)});
      return nextTimer;
    };
    window.clearTimeout = id => timers.delete(id);
    window.advanceClock = ms => {
      now += ms;
      for (const [id, timer] of [...timers])
        if (timer.at <= now && timers.delete(id)) timer.run();
    };
    window.__QUOTA_DOCS_FIXTURE__ = {
      settings: {theme: 'system', shape: 'portrait', historyEnabled: false},
      snapshot: {generated_at: new Date(now).toISOString(), providers: [{id: 'claude', state: 'OK', windows: [
        {id: 'session', kind: 'session', used_percent: 36, resets_at: new Date(2026, 11, 8, 0, 30).toISOString()},
        {id: 'weekly', kind: 'weekly', used_percent: 53, resets_at: new Date(2026, 11, 10, 9, 5).toISOString()},
      ]}]},
    };
  })()`});
  await b.navigate('/?sample=a1', 'document.querySelector(".provider-card") && window.__AI_USAGE_DEMO__');
  const labels = () => b.evaluate('[...document.querySelectorAll(".quota-window .reset")].map(e => e.textContent)');
  const text = (day, hour, minute, options) => b.call((day, hour, minute, options) => {
    const reset = new Date(2026, 11, day, hour, minute);
    const time = reset.toLocaleTimeString([], {hour: 'numeric', minute: '2-digit'});
    return options ? `${reset.toLocaleDateString([], options)} ${time}` : time;
  }, day, hour, minute, options);
  const weekday = {weekday: 'short'};
  assert.deepEqual(await labels(), ['0h 30m', '2d 9h']);
  await b.evaluate('window.__AI_USAGE_DEMO__.setSettings({localResetTime: true})');
  assert.deepEqual(await labels(), [await text(8, 0, 30, weekday), await text(10, 9, 5, weekday)]);
  await b.evaluate('advanceClock(10_000)');
  assert.deepEqual(await labels(), [await text(8, 0, 30), await text(10, 9, 5, weekday)]);
  await b.evaluate('advanceClock(30 * 60_000); new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))');
  assert.equal((await labels())[0], 'Awaiting refresh');
});

test('local reset explanations disambiguate the repeated hour in Warsaw', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.cdp('Emulation.setTimezoneOverride', {timezoneId: 'Europe/Warsaw'});
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(() => {
    const NativeDate = Date;
    window.Date = class extends NativeDate {
      constructor(...args) { super(...(args.length ? args : [Date.now()])); }
      static now() { return NativeDate.parse('2026-10-25T00:00:00Z'); }
    };
    window.__QUOTA_DOCS_FIXTURE__ = {
      settings: {theme: 'system', shape: 'portrait', historyEnabled: false, localResetTime: true, showExtraWindows: true},
      snapshot: {generated_at: new Date().toISOString(), providers: [{id: 'claude', state: 'OK', windows: [
        {id: 'session', kind: 'session', used_percent: 36, resets_at: '2026-10-25T00:30:00Z'},
        {id: 'weekly', kind: 'weekly', used_percent: 53, resets_at: '2026-10-25T01:30:00Z'},
      ]}]},
    };
  })()`});
  await b.navigate('/?sample=a1', 'document.querySelector(".provider-card") && window.__AI_USAGE_DEMO__');
  const rows = await b.evaluate('[...document.querySelectorAll(".quota-window .reset")].map(e => [e.textContent, e.title, e.getAttribute("aria-label")])');
  assert.equal(rows.length, 2);
  assert.equal(rows[0][0], rows[1][0]);
  for (const [i, offset] of ['GMT+2', 'GMT+1'].entries()) {
    assert.ok(rows[i][1].endsWith(offset), rows[i][1]);
    assert.equal(rows[i][1], rows[i][2]);
  }
  await b.evaluate('document.querySelector(".all-limits-trigger").click()');
  const details = await b.evaluate('[...document.querySelectorAll(".all-limits-list time")].map(e => e.title)');
  assert.equal(details.length, 2);
  assert.ok(details.some(title => title.endsWith('GMT+2')));
  assert.ok(details.some(title => title.endsWith('GMT+1')));
});

async function openHistoryWidget(b, creditMinutes) {
  await b.cdp('Emulation.setDeviceMetricsOverride', {
    width: 680, height: 1254, deviceScaleFactor: 1.25, mobile: false,
  });
  await b.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(() => {
    let now = new Date(2026, 11, 7, 8, 0, 10).getTime();
    let hidden = false;
    Object.defineProperty(document, 'hidden', {get: () => hidden});
    window.setHistoryHidden = value => {
      hidden = value;
      document.dispatchEvent(new Event('visibilitychange'));
    };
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
    window.advanceHistoryClock = ms => {
      now += ms;
      for (const [id, timer] of [...timers])
        if (timer.at <= now && timers.delete(id)) timer.run();
    };
    (${installHistoryIdleFixture})({creditMinutes: ${creditMinutes}});
  })()`});
  await b.navigate('/?fixture=history-idle', 'window.historyIdle?.state().quote && historyIdle.counts().render >= 2');
}

test('reset-credit ticks leave the open Clear Glass history panel in place', async t => {
  const b = await browser();
  t.after(() => b.close());
  await openHistoryWidget(b, 6);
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
    window.advanceHistoryClock(ms);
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
  assert.equal(expired.render, baseline.render + 1);
  assert.equal(expired.mountHistory, baseline.mountHistory);
  const remaining = await b.evaluate('historyIdle.state().credits');
  assert.equal(remaining[0], 'Reset credits 3');
  assert.match(remaining[1], /expires in 7m$/);
});

test('live snapshots preserve the history panel until its inputs change', async t => {
  const b = await browser();
  t.after(() => b.close());
  await openHistoryWidget(b, 86);
  const baseline = await b.call(async () => {
    const panel = document.querySelector('.history-panel');
    const body = panel.querySelector('.history-body');
    const selected = panel.querySelectorAll('.history-day-chart button')[28];
    selected.click();
    selected.focus({preventScroll: true});
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    body.scrollTop = 42;
    window.before = {panel, body, selected, day: selected.dataset.day};
    return {...window.historyIdle.counts(), scrollTop: body.scrollTop};
  });
  for (const used of [43, 61]) {
    const result = await b.call(async used => {
      window.historyIdle.publish(snapshot => { snapshot.providers[0].windows[0].used_percent = used; });
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const {panel, body, selected} = window.before;
      return {
        counts: window.historyIdle.counts(),
        samePanel: panel === document.querySelector('.history-panel'),
        scrollTop: body.scrollTop, focus: selected === document.activeElement,
        selected: selected.getAttribute('aria-pressed'),
        usage: document.querySelector('[data-provider=claude] [data-kind=session] .window-top b').textContent,
      };
    }, used);
    assert.equal(result.usage, `${used}%`);
    assert.equal(result.counts.mountHistory, baseline.mountHistory);
    assert.ok(result.samePanel && result.focus);
    assert.equal(result.scrollTop, baseline.scrollTop);
    assert.equal(result.selected, 'true');
  }
  const changed = await b.call(async () => {
    window.historyIdle.publish(snapshot => {
      snapshot.providers[0].history.daily.find(row => row.date === window.before.day).tokens = 9_000_000;
    });
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    return {
      counts: window.historyIdle.counts(),
      replaced: !window.before.panel.isConnected,
      day: document.querySelector('.history-day-chart [aria-pressed=true]').dataset.day,
      previousDay: window.before.day,
      details: document.querySelector('.history-day-summary').textContent,
    };
  });
  assert.ok(changed.replaced);
  assert.equal(changed.counts.mountHistory, baseline.mountHistory + 1);
  assert.equal(changed.day, changed.previousDay);
  assert.match(changed.details, /9,000,000 tokens/);
});

test('timestamp-only snapshots update SYNC and reschedule staleness without rendering', async t => {
  const b = await browser();
  t.after(() => b.close());
  await openHistoryWidget(b, 86);
  const result = await b.call(async () => {
    const card = document.querySelector('.provider-card');
    const count = window.historyIdle.counts().render;
    const wait = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const publish = () => window.historyIdle.publish(snapshot => {
      snapshot.generated_at = new Date().toISOString();
      for (const provider of snapshot.providers) {
        provider.captured_at = snapshot.generated_at;
        provider.windows[0].captured_at = snapshot.generated_at;
        provider.windows[0].forecast.computed_at = snapshot.generated_at;
        provider.history.computed_at = snapshot.generated_at;
      }
    });
    publish();
    await wait();
    const initial = window.historyIdle.counts().render;
    window.advanceHistoryClock(5 * 60_000);
    publish();
    await wait();
    const sync = document.querySelector('#updated').textContent;
    const refresh = window.historyIdle.counts().render;
    window.advanceHistoryClock(6 * 60_000 + 1);
    await wait();
    const stillFresh = card.isConnected && !card.classList.contains('is-stale');
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = (command, args) => command === 'get_snapshot'
      ? Promise.reject(new Error('Synthetic snapshot read failure')) : invoke(command, args);
    window.setHistoryHidden(true);
    window.advanceHistoryClock(4 * 60_000);
    window.setHistoryHidden(false);
    await wait();
    const stale = document.querySelector('.provider-card').classList.contains('is-stale');
    publish();
    await wait();
    return {count, initial, refresh, sync, stillFresh, stale,
      recovered: !document.querySelector('.provider-card').classList.contains('is-stale')};
  });
  assert.equal(result.initial, result.count);
  assert.equal(result.refresh, result.count);
  assert.equal(result.sync, 'SYNC 08:05');
  assert.ok(result.stillFresh, 'The previous freshness deadline should be replaced');
  assert.ok(result.stale, 'The refreshed snapshot should expire at the new deadline');
  assert.ok(result.recovered, 'A fresh timestamp should clear stale styling');

  const captured = await b.call(async () => {
    window.historyIdle.publish(snapshot => { snapshot.providers[0].windows[0].stale = true; });
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    document.querySelector('.all-limits-trigger').click();
    const list = document.querySelector('.all-limits-list');
    const before = list.textContent;
    const renders = window.historyIdle.counts().render;
    const now = new Date(Date.now() - 60_000);
    window.historyIdle.publish(snapshot => { snapshot.providers[0].windows[0].captured_at = now.toISOString(); });
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    return {before, after: list.textContent, stamp: now.toLocaleString(), renders,
      current: window.historyIdle.counts().render};
  });
  assert.match(captured.before, /Stale · captured/);
  assert.notEqual(captured.after, captured.before);
  assert.ok(captured.after.includes(`Stale · captured ${captured.stamp}`));
  assert.equal(captured.current, captured.renders);
});

test('a forecast expires before its snapshot and returns when its timestamp is refreshed', async t => {
  const b = await browser();
  t.after(() => b.close());
  await openHistoryWidget(b, 86);
  const result = await b.call(async () => {
    const markers = () => document.querySelectorAll('.provider-card :is([data-pace-mark],.meter-pace-mark)').length;
    const wait = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const initial = markers();
    window.advanceHistoryClock(10 * 60_000 + 1);
    await wait();
    const expired = markers();
    const stale = document.querySelector('.provider-card').classList.contains('is-stale');
    window.historyIdle.publish(snapshot => {
      for (const provider of snapshot.providers) {
        for (const window of provider.windows) window.forecast.computed_at = new Date().toISOString();
      }
    });
    await wait();
    return {initial, expired, stale, refreshed: markers()};
  });
  assert.ok(result.initial > 0);
  assert.equal(result.expired, 0);
  assert.equal(result.stale, false);
  assert.equal(result.refreshed, result.initial);
});
