export function installWidgetMemoryFixture() {
  const NativeDate = Date;
  let now = NativeDate.UTC(2026, 11, 7, 8);
  let sequence = 0;
  let timerId = 0;
  const timers = new Map();
  const callbacks = new Map();
  const events = new Map();
  const activeUrls = new Set();
  let canvasReads = 0;
  let renders = 0;
  const readPixels = CanvasRenderingContext2D.prototype.getImageData;
  CanvasRenderingContext2D.prototype.getImageData = function (...args) {
    canvasReads++;
    return readPixels.apply(this, args);
  };
  const createUrl = URL.createObjectURL;
  const revokeUrl = URL.revokeObjectURL;
  URL.createObjectURL = blob => {
    const url = createUrl.call(URL, blob);
    activeUrls.add(url);
    return url;
  };
  URL.revokeObjectURL = url => {
    activeUrls.delete(url);
    revokeUrl.call(URL, url);
  };
  window.Date = class extends NativeDate {
    constructor(...args) { super(...(args.length ? args : [now])); }
    static now() { return now; }
  };
  window.setTimeout = (run, delay = 0, ...args) => {
    timers.set(++timerId, {at: now + Number(delay), run: () => run(...args)});
    return timerId;
  };
  window.clearTimeout = id => timers.delete(id);
  function advance(ms) {
    now += ms;
    for (const [id, timer] of [...timers]) {
      if (timer.at <= now && timers.delete(id)) timer.run();
    }
  }
  const at = (offset = 0) => new Date(now + offset).toISOString();
  const settings = {theme: 'liquid-glass', palette: 'neutral', appearance: 'dark', shape: 'portrait',
    historyEnabled: true, historyMode: 'panel', historyPanelOpen: true, showPaceDelta: true};
  function snapshot() {
    return {generated_at: at(), providers: ['claude', 'codex', 'gemini'].map((id, i) => ({
      id, state: 'OK', captured_at: at(), history: {scope: 'local',
        daily: Array.from({length: 30}, (_, day) => ({
          date: at(-day * 86_400_000).slice(0, 10), tokens: 100 + (sequence + day + i) % 70,
        }))},
      windows: ['session', 'weekly'].map((kind, j) => ({
        id: kind, kind, used_percent: 28 + (sequence + i + j) % 60,
        resets_at: at((j + 1) * 124 * 60_000),
        forecast: {exhausts_at: at(61 * 60_000), pace_expected: 27, pace_delta: 9},
      })),
    }))};
  }
  const sample = new URLSearchParams(location.search).has('sample');
  if (sample) window.__QUOTA_DOCS_FIXTURE__ = {settings, snapshot: snapshot()};
  window.__TAURI_INTERNALS__ = {
    metadata: {currentWindow: {label: 'main'}, currentWebview: {label: 'main'}},
    transformCallback(callback) { const id = callbacks.size + 1; callbacks.set(id, callback); return id; },
    async invoke(cmd, args) {
      switch (cmd) {
        case 'load_settings': return settings;
        case 'get_monitor_scale': return 1;
        case 'get_desktop_info': return {platform:'linux'};
        case 'get_placement_monitors': return {monitors:[{primary:true,width:1920,height:1080,scale:1}]};
        case 'get_provider_config': return {initialized: true};
        case 'get_snapshot': return {snapshot: snapshot()};
        case 'refresh_now': return snapshot();
        case 'snapshot_rendered': renders++; break;
        case 'plugin:event|listen': events.set(args.event, args.handler); return args.handler;
      }
    },
  };
  const emit = (event, payload) => callbacks.get(events.get(event))({payload});
  const frame = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  const panel = open => {
    if (Boolean(document.querySelector('.history-panel')) !== open)
      document.querySelector('.history-toggle').click();
    return frame();
  };
  const preview = async () => {
    if (sample) await window.__AI_USAGE_DEMO__.setSettings({theme: settings.theme});
    else { await emit('settings-preview', settings); await frame(); }
  };
  const refresh = async () => {
    document.querySelector('#widget').dispatchEvent(new MouseEvent('contextmenu', {bubbles: true}));
    document.querySelector('#refresh').click();
    if (document.querySelector('#toast-message').textContent !== 'Refreshing…') throw Error('Refresh feedback did not start');
    advance(300);
    // The first sample refresh downloads its snapshot chunk, which can take longer than a few frames.
    for (let i = 0; i < 300 && document.querySelector('#toast-message').textContent === 'Refreshing…'; i++) await frame();
    if (!document.querySelector('#toast-message').textContent.startsWith('Updated ')) throw Error('Refresh feedback did not complete');
    advance(8_000);
    if (!document.querySelector('#toast').hidden) throw Error('Refresh feedback did not expire');
  };
  window.widgetMemory = {
    ready: () => sample ? Boolean(window.__AI_USAGE_DEMO__) : events.has('refresh-error'),
    async cycle() {
      sequence++;
      for (let minute = 0; minute < 5; minute++) advance(60_000);
      const next = snapshot();
      if (sample) await window.__AI_USAGE_DEMO__.setSnapshot(next);
      else {
        const before = renders;
        emit('snapshot', {snapshot: next});
        await frame();
        if (renders <= before) throw Error('Snapshot event did not render');
      }
      if (!document.querySelector('.provider-card')?.textContent.includes(`${next.providers[0].windows[0].used_percent}%`))
        throw Error('Snapshot did not update quota');
      if (sequence % 12 === 0) {
        await panel(false);
        if (!sample) {
          emit('refresh-error', 'Synthetic refresh error');
          if (document.querySelector('#toast').hidden) throw Error('Error toast did not open');
        }
        await refresh();
        await preview();
        await panel(true);
      }
    },
    counts: () => ({cycles: sequence, timers: timers.size, liveBlobUrls: activeUrls.size, canvasReads, renders}),
  };
}
