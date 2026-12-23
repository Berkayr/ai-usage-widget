import { displayProviders, providerDataKey } from './display-privacy.js';
import { openServiceLinks, serviceBadge } from './service-status.js';
import { dailySeries, hasHistory } from './history.js';
import { applyLimits, limitKey, visibleLimitMeters } from './limits.js';
import { orderedProviders, providersInSnapshot, providersWithSetupFallback } from './provider-layout.js';
import { countdown, escapeHtml as esc, pctOf, resetExplanation, resetLabel, severity, shortWindowLabel } from './themes/dot-matrix/render.js';
import { timeToLimit } from './themes/shared/forecast.js';
import { safeState } from './themes/shared/safety.js';
import { providerLogo } from './icons/provider-logos.js';
import { settingsGear } from './icons/controls.js';
import { createRefreshFeedback, refreshProgress } from './refresh-feedback.js';

const controls = [
  ['refresh', 'Refresh', 'M20 11a8 8 0 1 0-2 6m2-11v5h-5'],
  ['settings', 'Settings'],
  ['widget', 'Open widget', 'M4 5h16v14H4z M4 9h16m-6 0v10'],
  ['close', 'Close', 'm6 6 12 12M18 6 6 18']
];
const clock = new Intl.DateTimeFormat(undefined, {hour: '2-digit', minute: '2-digit', hourCycle: 'h23'});
const name = provider => provider.label || provider.id;
const pool = window => String(window?.pool?.id || '').trim() || 'main';
const rate = window => pool(window) === 'main'
  ? (window.kind === 'session' ? 0 : 2) : (window.kind === 'session' ? 1 : 3);
const time = value => typeof value === 'string' ? Date.parse(value) : NaN;
const maxAge = 10 * 60000;
const snapshotExpired = (snapshot, now) => {
  const age = now - time(snapshot?.generated_at);
  return age < 0 || age > maxAge;
};
const windowExpired = (window, now) => time(window?.resets_at) <= now;
const percent = value => value === null ? '—' : `${Math.round(value)}%`;
const level = value => value === null ? 'unknown' : severity(value);

function primaryWindow(windows) {
  return windows.reduce((best, window) => !best || rate(window) < rate(best) ? window : best, null);
}

function previousReading(provider, window, snapshot, now) {
  return safeState(provider.state) === 'OK' && provider.stale !== true && !snapshotExpired(snapshot, now)
    ? pctOf(window) : null;
}

function captureTime(provider) {
  const captured = time(provider.captured_at);
  return Number.isFinite(captured) ? captured : time(provider.last_success_at);
}

function rowCaptureTime(provider, row) {
  return row && Object.hasOwn(row, 'captured_at') ? time(row.captured_at) : captureTime(provider);
}

function isCached(provider, window, snapshot, now) {
  const captured = rowCaptureTime(provider, window);
  const age = now - captured;
  return provider.stale === true || safeState(provider.state) === 'STALE' || snapshotExpired(snapshot, now) ||
    captureTime(provider) > now || window?.stale === true || window?.estimated === true ||
    !Number.isFinite(age) || age < 0 || age > maxAge || windowExpired(window, now);
}

function reading(provider, window, snapshot, now) {
  return isCached(provider, window, snapshot, now) ? null : previousReading(provider, window, snapshot, now);
}

function providersForTray(snapshot, settings) {
  const hidden = settings.hiddenProviders || [];
  const candidates = displayProviders(providersInSnapshot(snapshot), settings).filter(provider =>
    !settings.providerPreview || settings.providerPreview.includes(provider.id));
  const visible = orderedProviders(providersWithSetupFallback(candidates), settings);
  return applyLimits(visible, {...settings, separatePools: false}).map(provider => ({
    ...provider, windows: provider.windows.filter(window =>
      !hidden.includes(`${provider.id}~${pool(window)}`))
  }));
}

function trayForecast(provider, window, now) {
  const forecast = window?.forecast;
  if (forecast?.will_last !== false || !Number.isFinite(forecast.minutes_to_limit) ||
      forecast.minutes_to_limit < 0) return null;
  const computed = forecast.computed_at === undefined ? rowCaptureTime(provider, window) : time(forecast.computed_at);
  const end = new Date(forecast.exhausts_at ?? computed + forecast.minutes_to_limit * 60000);
  return Number.isFinite(end.getTime())
    ? timeToLimit(window, {...forecast, exhausts_at:end.toISOString()}, now) : null;
}

function resetDetails(window, now, local = false) {
  const end = time(window?.resets_at);
  if (!Number.isFinite(end)) return {left: 'Reset time unavailable', at: ''};
  if (end <= now) return {left: 'Awaiting refresh', at: ''};
  const at = `Resets at ${resetLabel(end, now, true)}`;
  return {left: local ? at : `${countdown(end, now)} left`, at,
    explanation: resetExplanation(end, now)};
}

function freshness(provider, window, snapshot, now) {
  const state = safeState(provider.state);
  if (state !== 'OK' && state !== 'STALE') {
    return ({AUTH_REQUIRED: 'Sign-in needed', RATE_LIMITED: 'Rate limited', NO_SUBSCRIPTION: 'No subscription',
      SCHEMA_CHANGED: 'Provider response changed'})[state] ?? 'Usage unavailable';
  }
  const captured = rowCaptureTime(provider, window);
  if (!isCached(provider, window, snapshot, now)) return `Live · ${clock.format(captured)}`;
  if (!Number.isFinite(captured) || captured > now) return 'Cached';
  const age = Math.max(0, Math.floor((now - captured) / 60000));
  if (age === 0) return 'Cached · just now';
  return `Cached · ${age >= 60 ? `${Math.floor(age / 60)}h` : `${age}m`} ago`;
}

function sparkline(provider, settings, now) {
  if (settings.historyEnabled === false || !hasHistory(provider)) return '';
  const days = dailySeries(provider.history, 14, new Date(now));
  if (!days.some(day => provider.history.daily.some(entry => entry?.date === day.date && Number.isFinite(entry.tokens)))) return '';
  const scale = Math.max(1, ...days.map(day => day.tokens ?? 0));
  let penDown = false;
  const path = days.map((day, i) => {
    if (!Number.isFinite(day.tokens)) { penDown = false; return ''; }
    const command = penDown ? 'L' : 'M';
    penDown = true;
    const point = `${i * 20 + 2},${(30 - 26 * day.tokens / scale).toFixed(2)}`;
    return `${command}${point} ${command === 'M' ? `l0.01,0` : ''}`;
  }).join(' ');
  return `<section class="tray-history" aria-label="Token history"><span>14-day token history</span>
    <svg viewBox="0 0 264 34" role="img" aria-label="Daily tokens over the last 14 days">
      <path d="${path}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
    </svg></section>`;
}

function ring(value) {
  return `<div class="tray-ring" data-severity="${level(value)}" role="img" aria-label="${value === null ? 'Usage unknown' : percent(value) + ' used'}">
    <svg viewBox="0 0 84 84" aria-hidden="true"><circle class="tray-track" cx="42" cy="42" r="36" />
    ${value === null ? '' : `<circle class="tray-progress" cx="42" cy="42" r="36" pathLength="100" stroke-dasharray="${value} 100" transform="rotate(-90 42 42)" />`}</svg>
    <b aria-hidden="true">${percent(value)}</b></div>`;
}

function detailMarkup(detail, explanation) {
  const attrs = explanation ? ` title="${esc(explanation)}" aria-label="${esc(explanation)}"` : '';
  return detail ? `<small${attrs}>${esc(detail)}</small>` : '';
}

function row(label, value, detail, explanation) {
  return `<li class="tray-limit">
    <div><span>${esc(label)}</span><b data-severity="${level(value)}" aria-label="${value === null ? 'Usage unknown' : percent(value) + ' used'}">${percent(value)}</b></div>
    ${value === null ? '' : `<div aria-hidden="true" class="tray-bar" data-severity="${level(value)}"><i style="width:${value}%"></i></div>`}
    ${detailMarkup(detail, explanation)}</li>`;
}

function limitRows(primary, window, settings, snapshot, now) {
  const windows = primary.windows.filter(item => item !== window).map(item => {
    const cached = isCached(primary, item, snapshot, now);
    const reset = resetDetails(item, now, settings.localResetTime);
    return row(shortWindowLabel(item), reading(primary, item, snapshot, now),
      cached ? freshness(primary, item, snapshot, now) : reset.left,
      cached ? undefined : reset.explanation);
  });
  const meters = visibleLimitMeters([primary], {...settings, shape: 'portrait'}).flatMap(group =>
    group.pools.flatMap(({meters}) => meters.filter(meter => !meter.source_window_id && !primary.windows.some(item =>
      item.id === meter.id && limitKey(primary.id, item) === limitKey(primary.id, meter)))));
  const nonQuota = meters.map(meter => {
    const share = meter.unit === '%' ? meter.used :
      meter.limit > 0 && Number.isFinite(meter.used) ? meter.used * 100 / meter.limit : null;
    const cached = meter.stale || isCached(primary, meter, snapshot, now);
    const reset = resetDetails(meter, now, settings.localResetTime);
    const detail = cached ? freshness(primary, meter, snapshot, now) :
      Number.isFinite(time(meter.resets_at)) ? reset.left :
      Number.isFinite(meter.remaining) && !cached ? `${meter.remaining.toLocaleString()} ${meter.unit || ''} remaining` : '';
    return row(meter.label, cached ? null : previousReading(primary, {used_percent: share}, snapshot, now), detail,
      cached ? undefined : reset.explanation);
  });
  return windows.length || nonQuota.length
    ? `<ul class="tray-limits" aria-label="Other limits">${windows.join('')}${nonQuota.join('')}</ul>` : '';
}

function otherRows(providers, primary, settings, snapshot, now) {
  const others = providers.filter(provider => provider !== primary);
  if (!others.length) return '';
  return `<ul class="tray-providers" aria-label="Other providers">${others.map(provider => {
    const window = primaryWindow(provider.windows);
    const value = reading(provider, window, snapshot, now);
    const cached = isCached(provider, window, snapshot, now);
    const reset = resetDetails(window, now);
    const detail = cached ? freshness(provider, window, snapshot, now) : reset.at || reset.left;
    return `<li><button type="button" class="tray-provider" data-provider="${esc(providerDataKey(provider.id, providers.indexOf(provider), settings))}">
      ${providerLogo(provider.id)}<span>${esc(name(provider))}${detailMarkup(detail, cached ? undefined : reset.explanation)}</span>
      <b data-severity="${level(value)}" aria-label="${value === null ? 'Usage unknown' : percent(value) + ' used'}">${percent(value)}</b>
    </button>${serviceBadge(provider, settings, now, name(provider))}</li>`;
  }).join('')}</ul>`;
}

function autoProvider(providers, snapshot, now) {
  let live, fallback;
  let liveUsage = -1, fallbackUsage = -1;
  for (const provider of providers) {
    const window = primaryWindow(provider.windows);
    const previous = previousReading(provider, window, snapshot, now) ?? -1;
    if (window && safeState(provider.state) === 'OK' && !isCached(provider, window, snapshot, now) &&
      (!live || previous > liveUsage)) {
      live = provider;
      liveUsage = previous;
    }
    if (!fallback || previous > fallbackUsage) {
      fallback = provider;
      fallbackUsage = previous;
    }
  }
  return live || fallback;
}

export function renderTrayPopup(snapshot, settings = {}, selected, now = Date.now()) {
  const providers = providersForTray(snapshot, settings);
  const primary = providers.find(p => p.id === selected) || providers.find(p => p.id === settings.tray?.provider && safeState(p.state) !== "AUTH_REQUIRED") ||
    autoProvider(providers, snapshot, now);
  const window = primary && primaryWindow(primary.windows);
  const usage = primary ? reading(primary, window, snapshot, now) : null;
  const {left, at, explanation} = resetDetails(window, now);
  const forecast = usage !== null && settings.showForecast !== false ? trayForecast(primary, window, now) : null;
  const limit = forecast ? `<p class="tray-forecast">${esc(forecast.label)}</p>` : '';
  const heading = primary ? name(primary) : 'AI Usage';
  const actions = controls.map(([id, label, path]) => `<button type="button" class="tray-icon-button" data-action="${id}" aria-label="${label}" title="${label}">
    ${path ? `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${path}" /></svg>` : `<span aria-hidden="true">${settingsGear}</span>`}</button>`).join('');
  return `<main class="tray-panel widget" aria-labelledby="tray-title">
    <header class="tray-header"><div class="tray-title">${providerLogo(primary?.id)}
      <div><h1 id="tray-title" tabindex="-1">${esc(heading)}</h1>${primary?.plan ? `<small>${esc(primary.plan)}</small>` : ''}</div>
    </div><div class="tray-controls">${actions}</div></header>
    <div class="tray-content"><div class="tray-rows">${primary ? `<section class="tray-session" aria-label="Primary limit">
      ${ring(usage)}<div><h2>${esc(window && window.kind !== 'session' ? shortWindowLabel(window) : 'Current session')}</h2>
      <p>${esc(left)}</p>${detailMarkup(at, explanation)}${limit}</div></section>
      ${serviceBadge(primary, settings, now, heading)}${limitRows(primary, window, settings, snapshot, now)}${otherRows(providers, primary, settings, snapshot, now)}
      ${sparkline(primary, settings, now)}` : '<p class="tray-empty">No provider readings</p>'}</div></div>
    <footer>${primary ? esc(freshness(primary, window, snapshot, now)) : 'Usage unavailable'}</footer>
    <div class="tray-feedback" role="status" hidden></div></main>`;
}

export function handleTrayKey(event, close) {
  if (event.key !== 'Escape' || event.defaultPrevented) return;
  event.preventDefault();
  close();
}

export function observeTrayHeight(invoke, onError, Observer = ResizeObserver) {
  let panel, content, rows, lastHeight;
  const observer = new Observer(() => {
    // Replace the visible scroll area with the full height of its rows.
    const height = Math.ceil(panel.getBoundingClientRect().height -
      content.getBoundingClientRect().height + rows.getBoundingClientRect().height);
    if (!height || height === lastHeight) return;
    lastHeight = height;
    invoke('resize_popup', {height}).catch(onError);
  });
  return element => {
    observer.disconnect();
    panel = element;
    content = panel.querySelector('.tray-content');
    rows = panel.querySelector('.tray-rows');
    for (const part of [panel, content, rows]) observer.observe(part, {box: 'border-box'});
  };
}

export async function mountTrayPopup() {
  const [{invoke}, {listen}, {applyAppearance}, {loadTheme, themeId}] = await Promise.all([
    import('@tauri-apps/api/core'), import('@tauri-apps/api/event'), import('./appearance.js'), import('./themes/registry.js'),
    import('./tray-popup.css'), import('./themes/shared/chrome.css')
  ]);
  const root = document.querySelector('#app');
  const observeHeight = observeTrayHeight(invoke, error => console.error('Could not resize tray popup:', error));
  const media = matchMedia('(prefers-color-scheme: light)');
  const themeStyle = document.createElement('style');
  document.head.append(themeStyle);
  let snapshot, selected, status, timer, settingsReady = false, themeRequest = 0, snapshotVersion = 0;
  let activeTheme;
  let settings = {theme: 'system', appearance: 'auto', palette: 'default', colorMode: 'calm', position: 'Top right'};
  const showStatus = () => {
    const feedback = root.querySelector('.tray-feedback');
    if (!feedback) return;
    feedback.textContent = status || '';
    feedback.hidden = !status;
    root.querySelector('[data-action="refresh"]').setAttribute('aria-disabled', String(status === refreshProgress.message));
  };
  const displayStatus = ({message, duration}) => {
    clearTimeout(timer);
    status = message;
    showStatus();
    if (duration) timer = setTimeout(() => { status = ''; showStatus(); }, duration);
  };
  const draw = (focusPrimary = false) => {
    if (!settingsReady) return;
    const previous = document.activeElement?.dataset;
    const scroll = root.querySelector('.tray-content')?.scrollTop ?? 0;
    const html = renderTrayPopup(snapshot, settings, selected);
    if (html !== draw.last) {
      root.innerHTML = html;
      draw.last = html;
      root.querySelector('.tray-content').scrollTop = focusPrimary ? 0 : scroll;
      const focus = [...root.querySelectorAll('button')].find(button =>
        (previous?.action && button.dataset.action === previous.action) ||
        (previous?.provider && button.dataset.provider === previous.provider));
      if (focusPrimary || previous?.provider && !focus) root.querySelector('h1').focus({preventScroll: true});
      else focus?.focus({preventScroll: true});
      observeHeight(root.firstElementChild);
    }
    showStatus();
  };
  const useSettings = async value => {
    settings = {...settings, ...value};
    if (value.privacy) settingsReady = true;
    draw();
    const request = ++themeRequest;
    const id = themeId(settings.theme);
    const loaded = activeTheme?.id === id ? null : await loadTheme(id);
    if (request !== themeRequest) return;
    if (loaded) {
      activeTheme = loaded.manifest;
      document.documentElement.dataset.theme = activeTheme.id;
      themeStyle.textContent = loaded.css;
    }
    applyAppearance(settings, activeTheme, media.matches);
    draw();
  };
  const refresh = createRefreshFeedback(async () => {
    const result = await invoke('refresh_now');
    if (result) { snapshot = result; draw(); }
    return result;
  }, displayStatus);
  const command = (name, args) => invoke(name, args).catch(error =>
    displayStatus({message: String(error), duration: 8000}));
  const close = () => command('close_popup');
  openServiceLinks(root, provider => command('open_service_status', {provider}));
  document.addEventListener('keydown', event => handleTrayKey(event, close));
  root.addEventListener('click', event => {
    const button = event.target.closest('button');
    if (!button) return;
    if (button.dataset.provider) {
      selected = providersForTray(snapshot, settings).find((provider, i) =>
        providerDataKey(provider.id, i, settings) === button.dataset.provider)?.id;
      draw(true);
      return;
    }
    switch (button.dataset.action) {
      case 'refresh': refresh.run(); break;
      case 'settings': invoke('open_settings').then(close, error => displayStatus({message: String(error), duration: 8000})); break;
      case 'widget': command('show_widget'); break;
      case 'close': close(); break;
    }
  });
  media.addEventListener('change', () => useSettings(settings));
  const settingsVersion = themeRequest;
  const fromDisk = snapshotVersion;
  await Promise.all([
    listen('snapshot', ({payload}) => { snapshotVersion++; snapshot = payload.snapshot; draw(); }),
    listen('settings-preview', ({payload}) => useSettings(payload)),
    listen('tray-refresh', () => refresh.run()),
    listen('refresh-error', ({payload}) => {
      if (!refresh.isRunning()) displayStatus({message: String(payload), duration: 8000});
    }),
  ]);
  const [initialSnapshot, initialSettings] = await Promise.all([invoke('get_snapshot'), invoke('get_tray_settings')]);
  if (snapshotVersion === fromDisk) snapshot = initialSnapshot.snapshot;
  settingsReady = true;
  if (themeRequest === settingsVersion) await useSettings(initialSettings);
  draw();
  setInterval(draw, 15000, false);
  if (new URLSearchParams(location.search).has('refresh')) refresh.run();
}
