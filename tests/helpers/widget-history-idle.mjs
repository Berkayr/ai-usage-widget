export function installHistoryIdleFixture({scale = 1.25, scrollbar = true, creditMinutes = 86} = {}) {
  const now = Date.now();
  const providers = ['claude', 'codex', 'gemini'];
  const date = days => {
    const value = new Date(now);
    value.setDate(value.getDate() - days);
    return [value.getFullYear(), String(value.getMonth() + 1).padStart(2, '0'),
      String(value.getDate()).padStart(2, '0')].join('-');
  };
  const at = minutes => new Date(now + minutes * 60_000).toISOString();
  const settings = {
    theme: 'liquid-glass', palette: 'neutral', colorMode: 'vivid', appearance: 'auto',
    shape: 'portrait', sizeMode: 'screen', position: 'Free', historyEnabled: true,
    historyMode: 'panel', historyPanelOpen: true, historyPanelLayout: 'stacked',
    showExtraWindows: true, quoteEnabled: true, quotePosition: 'top',
    limitVisibility: Object.fromEntries(providers.map(id => [id + '/reset-credits', true])),
  };
  let snapshot = {generated_at: at(1), providers: providers.map((id, i) => ({
    id, label: ['Claude Code', 'Codex', 'Gemini'][i], state: 'OK', captured_at: at(0),
    history: {
      scope: i === 1 ? 'account' : 'local', missing_days_unknown: true,
      source: ['claude-code-logs', 'codex-session-logs', 'antigravity-cli-logs'][i],
      daily: Array.from({length: 30}, (_, day) => ({date: date(day),
        tokens: day % 8 === i ? null : 280_000 + (day * 321_123 + i * 99_987) % 740_000,
        cost: i === 0 ? 1 + day / 3 : null, partial: day % 7 === i})),
      models: Array.from({length: 48}, (_, model) => ({
        model: id + '-model-variant-' + (model + 1), tokens: 100_000 + model * 43_210,
        cost: i === 0 ? 1 + model / 3 : null,
      })),
    },
    quota_history: i === 0 ? {
      as_of: date(0), average: 46, today: 59, peak: {date: date(3), used_percent: 93},
      current_streak: 5, best_streak: 8, this_week: 61, last_week: 54,
      daily_peaks: Array.from({length: 14}, (_, day) => ({
        date: date(day), used_percent: (59 + day * 39) % 100,
      })),
    } : undefined,
    windows: ['session', 'weekly'].map((kind, j) => ({
      id: kind, kind, used_percent: 28 + i * 11 + j * 9, resets_at: at(j ? 2000 : 116),
      forecast: {exhausts_at: at(96), pace_expected: 27, pace_delta: 9},
    })),
    limit_meters: [{id: 'meter/main/reset-credits', remaining: 3, expires_at: at(creditMinutes + i * 7)}],
  }))};
  const quote = {status: 'ok', cards: [{author: 'Test Author',
    quote: 'Leave room for the unexpected. The best days are sometimes the ones we could never have planned.',
    reason: 'Synthetic daily quote'}]};
  const counts = {render: 0, mountHistory: 0, resize: 0, raf: 0, timeout: 0, interval: 0,
    styleReads: 0, resizeWidget: 0, fitWindow: 0, snapshotReads: 0, timeoutFired: 0};
  let callbackId = 0;
  const callbacks = new Map();
  const listeners = new Map();
  const resizeRequests = [], historySaves = [];
  let resizeGate, saveGate;
  window.__TAURI_INTERNALS__ = {
    metadata: {currentWindow: {label: 'main'}, currentWebview: {label: 'main'}},
    transformCallback(callback) {
      callbacks.set(++callbackId, callback);
      return callbackId;
    },
    async invoke(cmd, args) {
      switch (cmd) {
        case 'load_settings': return settings;
        case 'get_monitor_scale': return scale;
        case 'get_desktop_info': return {platform: 'linux'};
        case 'get_placement_monitors': return {monitors: [{primary: true, width: 1920, height: 1315, scale}]};
        case 'get_provider_config': return {initialized: true};
        case 'get_quote': return quote;
        case 'get_snapshot': counts.snapshotReads++; return {snapshot};
        case 'snapshot_rendered': counts.render++; break;
        case 'resize_widget':
          counts.resizeWidget++;
          resizeRequests.push(args);
          await resizeGate?.promise;
          break;
        case 'fit_window_height': counts.fitWindow++; break;
        case 'save_history_panel': historySaves.push(args.open); await saveGate?.promise; break;
        case 'plugin:event|listen':
          listeners.set(args.event, callbacks.get(args.handler));
          callbacks.delete(args.handler);
          return args.handler;
      }
    },
  };
  const observe = window.ResizeObserver;
  window.ResizeObserver = class extends observe {
    constructor(run) {
      super((entries, observer) => { counts.resize++; run(entries, observer); });
    }
  };
  const raf = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = run => { counts.raf++; return raf(run); };
  const timeout = window.setTimeout.bind(window);
  window.setTimeout = (run, delay, ...args) => {
    counts.timeout++;
    return timeout((...args) => { counts.timeoutFired++; run(...args); }, delay, ...args);
  };
  const interval = window.setInterval.bind(window);
  window.setInterval = (...args) => { counts.interval++; return interval(...args); };
  const style = window.getComputedStyle.bind(window);
  window.getComputedStyle = (...args) => { counts.styleReads++; return style(...args); };
  new MutationObserver(records => {
    for (const record of records) for (const node of record.addedNodes)
      if (node.classList?.contains('history-panel')) counts.mountHistory++;
  }).observe(document, {subtree: true, childList: true});

  if (!scrollbar) document.addEventListener('DOMContentLoaded', () => {
    const css = document.createElement('style');
    css.textContent = '.history-panel .history-body { scrollbar-width: none !important; }';
    document.head.append(css);
  }, {once: true});

  window.historyIdle = {
    counts: () => ({...counts}),
    holdResize() { resizeGate = Promise.withResolvers(); },
    releaseResize() { resizeGate?.resolve(); resizeGate = undefined; },
    resizeRequests: () => resizeRequests.slice(),
    historySaves: () => historySaves.slice(),
    holdSave() { saveGate = Promise.withResolvers(); },
    releaseSave() { saveGate?.resolve(); saveGate = undefined; },
    preview: () => listeners.get('settings-preview')({event: 'settings-preview', payload: structuredClone(settings)}),
    publish(change) {
      snapshot = structuredClone(snapshot);
      change(snapshot);
      listeners.get('snapshot')({event: 'snapshot', payload: {snapshot: structuredClone(snapshot)}});
    },
    state() {
      const panel = document.querySelector('.history-panel');
      const body = panel?.querySelector('.history-body');
      const widget = document.querySelector('#widget');
      return {
        theme: document.documentElement?.dataset.theme, shape: document.documentElement?.dataset.shape,
        viewport: [innerWidth, innerHeight, devicePixelRatio], hidden: document.hidden,
        widget: widget && [widget.clientWidth, widget.clientHeight],
        history: body && [body.scrollHeight, body.clientHeight, body.offsetWidth - body.clientWidth],
        partial: body?.textContent.includes('partial'), stacked: Boolean(body?.querySelector('.history-section')),
        series: body?.querySelectorAll('[data-history-provider="all"] .history-bar-fill > i').length ?? 0,
        peaks: body?.querySelectorAll('.history-quota-peaks li').length ?? 0,
        models: body?.textContent.includes('Models · all available history'),
        cost: body?.textContent.includes('at API prices'),
        range: panel?.querySelector('[aria-pressed=true]')?.title,
        quote: document.querySelector('.quote-text')?.textContent,
        credits: [...document.querySelectorAll('.reset-credit-line')].map(line => line.textContent),
        animations: document.getAnimations().map(animation => animation.playState),
      };
    },
  };
}
