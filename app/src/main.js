import { displayProviders } from './display-privacy.js';
import { openServiceLinks } from './service-status.js';
import {historyDefaults, historyRenderData, mountHistory, historyGeometry, fitHistoryPanel, focusedQuotaPeak, updateHistoryToggle, rememberHistoryCardFocus} from './history.js';
import './history.css';
import { paletteChoices } from './user-palettes.js';
import { observeUsageFit } from './usage-fit.js';
import { applyAppearance } from './appearance.js';
import { applyLimits, normalizeLimitVisibility, RESET_CREDIT_METER_ID, soonestResetCreditExpiry, visibleLimitMeters } from './limits.js';
import { orderedProviders, arrangeCards, providersInSnapshot, providersWithSetupFallback } from './provider-layout.js';
import { loadQuote, quoteActive, renderQuote, sampleQuote } from './quote.js';
import './quote.css';
import { providerIndex } from './themes/shared/identity.js';
import { createRenderer } from './themes/shared/render.js';
import { hideCutPaceMarks, renderRound } from './themes/shared/round.js';
import { forecastExpiresAt, windowForecast } from './themes/shared/forecast.js';
import { effectiveSizeMode, normalizeSize, widgetWidth, widgetHeight, widgetProviders, fittedGeometry, selectedWorkArea, monitorFit, workAreaMonitor, historyHeight } from './sizing.js';
import { repairHistorySeries, repairTextContrast } from './text-contrast.js';
import { createProviderLoader, nextSnapshotAgeChange, providerClockSkew, snapshotOld, startupFailure, usableSnapshot } from './live-startup.js';
import { createRefreshFeedback, refreshProgress } from './refresh-feedback.js';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { mountProviders } from './themes/shared/providers.js';
import './themes/shared/chrome.css';
import { limitsMarkup } from './themes/shared/all-limits.js';
import { loadTheme, allThemes, sharedThemeCss, widgetLayoutCss, themeId } from './themes/registry.js';
import { settingsGear } from './icons/controls.js';
import { sampleWindow } from './sample-window.js';
import { nextMinute, updateUsageClock } from './widget-clock.js';
const query = new URLSearchParams(location.search);
const widgetId = query.get('widget') || 'main';
const storageKey = key => widgetId === 'main' ? key : `${key}:${widgetId}`;
let quoteData = null;
let quoteKey = null;
let quoteBusy = false;
let quoteRetryAt = 0;
async function updateQuote() {
  if (!quoteActive(renderSettings())) { quoteData = null; quoteKey = null; return; }
  const key = new Date().toLocaleDateString() + settings.quoteMode;
  if (quoteKey === key || quoteBusy || Date.now() < quoteRetryAt) return;
  quoteBusy = true;
  try { quoteData = isSample ? sampleQuote : await loadQuote(settings, invoke); quoteKey = key; }
  // Drawing calls this function again, so a failed read must wait for the next poll.
  catch { quoteData = {status:"offline",cards:[]}; quoteRetryAt = Date.now() + 240_000; }
  finally { quoteBusy = false; draw(currentSnapshot,currentNoData); }
}
let theme;
let renderSnapshot;
let themeRequest = 0;
const themeStyle = document.createElement('style');
themeStyle.id = 'active-theme';
const baseStyle = document.createElement('style');
baseStyle.textContent = widgetLayoutCss;
const layoutStyle = document.createElement('style');
layoutStyle.textContent = sharedThemeCss;
document.head.append(baseStyle, themeStyle, layoutStyle);
import { invoke } from '@tauri-apps/api/core';
import { listen, emitTo } from '@tauri-apps/api/event';
const unlisteners = [];
let meterObserver;
let disposed = false;
const domEvents = new AbortController();
let menuCloseTimer;
async function subscribe(name, handler) {
  const options = ['settings-preview', 'history-panel-open', 'monitor-scale'].includes(name)
    ? { target: { kind: 'Window', label: getCurrentWindow().label } } : undefined;
  const unlisten = await listen(name, handler, options);
  if (disposed) unlisten(); else unlisteners.push(unlisten);
}
let pollTimer;
function dispose() {
  if (historySaveTimer) saveHistoryOpen();
  usageFit.disconnect();
  disposed = true;
  clearTimeout(menuCloseTimer);
  refreshFeedback.dispose();
  domEvents.abort();
  unlisteners.splice(0).forEach(stop => stop());
  clearInterval(pollTimer); clearTimeout(clockTimer); clearTimeout(toastTimer);
  cancelAnimationFrame(drawFrame); cancelAnimationFrame(historyFrame);
  clearTimeout(historyEnterTimer);
  meterObserver?.disconnect(); baseStyle.remove(); themeStyle.remove(); layoutStyle.remove();
  systemAppearance.removeEventListener('change', appearanceChanged);
}
if (import.meta.hot) { import.meta.hot.dispose(dispose); import.meta.hot.accept(() => location.reload()); }
window.addEventListener('pagehide', dispose, { once: true, signal: domEvents.signal });

const isSample = query.has('sample') || !('__TAURI_INTERNALS__' in window);
const docsFixture = query.has('sample') ? window.__QUOTA_DOCS_FIXTURE__ : null;
const defaultTaskbar = { enabled: false, providers: ['claude', 'codex', 'gemini'], window: 'session', showBars: false, offsetX: 0, style: 'transparent', theme: 'auto' };
const systemAppearance = matchMedia('(prefers-color-scheme: light)');
const historyState = {};
let settings = { ...historyDefaults, quoteEnabled:false, quoteMode:'qotd', quotePosition:'bottom', quoteNavigation:true, theme: 'system', appearance: 'auto', colorMode: 'calm', dotCount: 20, matchPhysicalSize: false, accentEdge: 'off', taskbar: { ...defaultTaskbar }, palette: 'default', accent: null, background: null, widgetOpacity: 100, backgroundOpacity: 100, showExtraWindows: false, showForecast: true, showPaceMarker: true, showPaceDelta: false, localResetTime: false, limitVisibility: {}, separatePools: false, fitHeight: true, scale: 100, position: 'Top right' };
try { settings.showExtraWindows = localStorage.getItem(storageKey('showExtraWindows')) === 'true'; } catch {}
let shapePage = 0;
let currentSnapshot = null;
let currentNoData = false;
let desktopInfo = null;
let monitorScale = 1;
let placementMonitors = [];
let layoutScale = 100;
let widgetGeometry;
function renderSettings() { return $('#provider-onboarding').hidden ? settings : {...settings, shape:'portrait', quoteEnabled:false, sizeMode:'fixed', fitHeight:true}; }
function layoutMonitor() {
  return selectedWorkArea(placementMonitors,renderSettings()) || {width:window.screen.availWidth,height:window.screen.availHeight,scale:1};
}
function availableLayout() {
  const platform=desktopInfo?.platform || 'linux';
  const monitor=layoutMonitor();
  const fit=monitorFit(renderSettings(),1,workAreaMonitor(monitor,renderSettings(),platform),platform);
  const unit=platform==='windows' ? monitor.scale || 1 : 1;
  return {width:fit.availableWidth/unit,height:fit.availableHeight/unit};
}
function inlineHistoryExtra() {
  if (!settings.historyEnabled || !document.querySelector('.usage-history')) return 0;
  return settings.historyMode==='under' ? 160 : 200;
}
function resetCreditExtra() {
  if (settings.shape !== 'portrait') return 0;
  return [...$('#providers').querySelectorAll('.reset-credit-line')].reduce((total, line) => {
    const style = getComputedStyle(line);
    return total + line.getBoundingClientRect().height + (parseFloat(style.marginTop) || 0) + (parseFloat(style.marginBottom) || 0);
  }, 0);
}
function updateLayoutScale(count, layout = availableLayout()) {
  if (!$('#provider-onboarding').hidden) count=3;
  const monitor=layoutMonitor();
  const unit=desktopInfo?.platform==='windows' ? monitor.scale || 1 : 1;
  const creditExtra=resetCreditExtra();
  const extra=inlineHistoryExtra() + (inlineLimitsOpen ? 180 : 0) + creditExtra;
  const geometry = placementMonitors.length ? fittedGeometry(renderSettings(),count,{...monitor,height:Math.max(1,monitor.height-extra*unit)},desktopInfo?.platform || 'linux') : null;
  layoutScale=geometry ? geometry.scale : settings.scale;
  const effective=layoutScale/(settings.matchPhysicalSize && effectiveSizeMode(renderSettings())!=='screen' ? monitorScale : 1);
  document.documentElement.style.setProperty('--ui-scale',effective/100);
  const baseHeight = widgetHeight(renderSettings(),count)*effective/100;
  const fitted=historyHeight(baseHeight,extra,layout.height);
  const baseWidth = widgetWidth(renderSettings(), count) * effective / 100;
  widgetGeometry = {
    closed: {width:baseWidth, panel:0, height:fitted.height},
    open: {...historyGeometry(baseWidth, layout.width, layoutScale), height:historyHeight(baseHeight,Math.max(0,560-baseHeight),layout.height).height},
    maxHeight:layout.height,
  };
  $('#widget').style.setProperty('--history-extra-height', `${Math.max(0, fitted.history - (inlineLimitsOpen ? 180 : 0) - creditExtra)}px`);
  $('#widget').classList.toggle('has-inline-history',extra>0);
  const cards=[...$('#providers').querySelectorAll('.provider-card')];
  $('#widget').style.setProperty('--history-rows',cards.map(card=>`minmax(0,${card.querySelector('.usage-history') ? (settings.historyMode==='under'?1.35:2) : 1}fr)`).join(' '));
  document.documentElement.style.fontSize=`${16*effective/100}px`;
  document.documentElement.dataset.microShape=String(effective<65);
  document.documentElement.dataset.readableSize=String(effective>=84.99);
  document.documentElement.dataset.portraitFit=String(effectiveSizeMode(renderSettings()) === 'screen');
  document.documentElement.style.setProperty('--shape-min-font',effective>=84.99?'11px':'9px');
}
async function refreshWorkArea() {
  const geometry=await invoke('get_placement_monitors', { widgetId });
  placementMonitors=geometry.monitors;
  applySettings();
}

document.querySelector('#app').innerHTML = `
  <main class="widget" id="widget">
    <header class="header"><div class="title-block"><div class="app-title">AI USAGE</div><div class="sync-line"><i class="beacon"></i><span id="updated">WAITING FOR DATA</span></div></div><button class="gear" id="gear" aria-label="Settings">${settingsGear}</button></header>
    <section id="provider-onboarding" hidden></section><div class="provider-list" id="providers"></div><p id="runtime-error" role="alert" hidden style="color:var(--textPrimary);font-size:var(--size-font-small);overflow-wrap:anywhere"></p>
    <div id="provider-config-error" role="alert" hidden></div>
    <p id="provider-config-status" role="status"></p>
    <nav class="shape-pages" aria-label="Provider pages" hidden></nav>
    <section class="quote-section" id="quote" hidden aria-label="Daily quote"></section>
    <footer class="footer"><span>AI USAGE</span><span>SYSTEM</span></footer>
    <nav class="context-menu" id="context-menu" hidden><button id="refresh">Refresh now</button><button id="menu-settings">Settings</button></nav>
    <div class="toast-region" role="status" aria-live="polite" aria-atomic="true">
      <div class="toast" id="toast" hidden><span class="toast-spinner" aria-hidden="true" hidden></span><span id="toast-message"></span></div>
    </div>
  </main>`;

const $ = selector => document.querySelector(selector);
function updateNarrowViewport() {
  // Container font-relative queries can retain a previous scale during resize.
  const unit = parseFloat(document.documentElement.style.fontSize) || 16;
  const hasTargetWidth = (isSample && placementMonitors.length > 0) || $('#widget').hasAttribute('data-history-window');
  const width = document.documentElement.dataset.historyOpen === 'true'
    ? widgetGeometry.open.width - widgetGeometry.open.panel
    : hasTargetWidth ? Math.round(widgetGeometry.closed.width) : $('#app').clientWidth;
  const narrow = String(width < 18 * unit);
  if (document.documentElement.dataset.narrowViewport !== narrow) document.documentElement.dataset.narrowViewport = narrow;
}
function applySettings() {
  if (!theme) return;
  settings = normalizeSize(settings);
  settings.limitVisibility = normalizeLimitVisibility(settings.limitVisibility);
  settings.separatePools = settings.separatePools === true;
  document.documentElement.dataset.shape = $('#provider-onboarding').hidden ? settings.shape : 'portrait';
  document.documentElement.dataset.smallSize = String(settings.sizePreset === 'Small');
  document.documentElement.dataset.reactorMotion = String(settings.reactorMotion === true && !document.hidden);
  document.documentElement.dataset.largeShape = String(settings.scale >= 120);
  applyAppearance(settings, theme, systemAppearance.matches);
  settings.dotCount = [10,20,30].includes(Number(settings.dotCount)) ? Number(settings.dotCount) : 20;
  document.documentElement.dataset.dotCount = settings.dotCount;
  document.documentElement.style.setProperty('--widget-opacity', settings.widgetOpacity / 100);
  document.documentElement.style.setProperty('--background-opacity', settings.backgroundOpacity / 100);
  document.documentElement.classList.toggle('fit-height', Boolean((settings.fitHeight || effectiveSizeMode(settings) === 'screen') && settings.shape === 'portrait'));
  settings.taskbar = { ...defaultTaskbar, ...settings.taskbar, colorMode: settings.colorMode, dotCount: settings.dotCount };
  document.documentElement.dataset.translucent = String(settings.widgetOpacity * settings.backgroundOpacity < 7000);
  $('#widget').classList.toggle('placing', !!settings.placementEditing);
  document.querySelector('.placement-bar')?.remove();
  if (settings.placementEditing) {
    const bar = document.createElement('div'); bar.className='placement-bar'; bar.append(document.createTextNode('Drag to place · '));
    for (const [label,action] of [['Save position','save'],['Cancel','cancel']]) { const b=document.createElement('button'); b.textContent=label; b.onclick=()=>emitTo('settings','placement-action',action); bar.append(b); }
    $('#widget').prepend(bar);
  }
  const header = $('.header'); header.removeAttribute('data-tauri-drag-region');
  header.style.cursor = settings.lockPosition === false ? 'grab' : 'default';
  if (currentSnapshot || currentNoData) draw(currentSnapshot, currentNoData);
  else {
    updateLayoutScale(1);
    applyWidgetGeometry(false, false);
  }
}
let drawFrame = 0;
let needsDraw = false;
let snapshotVersion = 0;
let lastContentKey;
let lastAgeState;
let clockTimer;
let usageClockAt = Infinity;
let redrawAt = Infinity;
let ageChangeAt = Infinity;
let forecastChangeAt = Infinity;
let forecastVisibility = '';
let recoverSnapshot;
const ageState = (snapshot, now) => snapshotOld(snapshot, now) ? 'old'
  : providersInSnapshot(snapshot).map(p => Number(providerClockSkew(p, now))).join('');

function scheduleClock(now, next) {
  usageClockAt = next;
  clearTimeout(clockTimer);
  if (document.hidden || disposed) return;
  const hour = new Date(now);
  hour.setMinutes(60, 0, 0);
  const deadline = Math.min(next, redrawAt, ageChangeAt, forecastChangeAt, limitsPanel ? nextMinute(now) : Infinity,
    historyState.days === 1 && document.documentElement.dataset.historyOpen === 'true' ? hour.getTime() : Infinity);
  if (Number.isFinite(deadline)) clockTimer = setTimeout(tickClock, Math.min(2 ** 31 - 1, Math.max(1, deadline - now)));
}

function tickClock() {
  if (document.hidden || disposed || drawFrame) return;
  const now = Date.now();
  if (now >= Math.min(redrawAt, ageChangeAt, forecastChangeAt) || (historyState.days === 1 &&
      document.documentElement.dataset.historyOpen === 'true' && historyState.panelHour !== new Date(now).getHours())) {
    draw(currentSnapshot, currentNoData);
    return;
  }
  const {next, resized, creditHeightChanged} = updateUsageClock($('#providers'), now, true);
  if (creditHeightChanged && settings.shape === 'portrait') {
    draw(currentSnapshot, currentNoData);
    return;
  }
  if (resized) usageFit.request();
  refreshLimitsList(now);
  scheduleClock(now, next);
}

function updateForecastClock(providers, now) {
  let visible = '';
  forecastChangeAt = Infinity;
  const enabled = settings.showForecast !== false || settings.showPaceMarker !== false || settings.showPaceDelta === true;
  if (enabled) for (const provider of providers) {
    if (!Array.isArray(provider.windows)) continue;
    for (const window of provider.windows) {
      if (!window?.forecast) continue;
      const forecast = windowForecast(provider, window, now);
      visible += forecast ? '1' : '0';
      if (forecast) {
        forecastChangeAt = Math.min(forecastChangeAt, Date.parse(window.resets_at), forecastExpiresAt(provider, window, now));
      }
    }
  }
  const changed = visible !== forecastVisibility;
  forecastVisibility = visible;
  return changed;
}

function nextContentChange(now) {
  const root = $('#providers');
  let next = Infinity;
  for (const badge of root.querySelectorAll('[data-service-until]')) {
    next = Math.min(next, Number(badge.dataset.serviceUntil));
  }
  if (quoteActive(renderSettings()) || $('#widget').querySelector('.history-toggle,.history-card-hint,.usage-history')) {
    const midnight = new Date(now);
    midnight.setHours(24, 0, 0, 0);
    next = Math.min(next, midnight.getTime());
  }
  return next;
}

function quotaRowsForRender(rows) {
  return Array.isArray(rows) ? rows.map(row => {
    if (!row || typeof row !== 'object' || Array.isArray(row)) return row;
    const forecast = row.forecast?.computed_at ? {...row.forecast, computed_at: undefined} : row.forecast;
    return {...row, captured_at: undefined, forecast};
  }) : rows;
}
function snapshotContentKey(snapshot) {
  if (!snapshot) return 'null';
  return JSON.stringify({...snapshot, generated_at: undefined, providers: providersInSnapshot(snapshot).map(p => ({
    ...p, captured_at: undefined, last_success_at: undefined, history: historyRenderData(p.history),
    windows: quotaRowsForRender(p.windows), meters: quotaRowsForRender(p.meters), limit_meters: quotaRowsForRender(p.limit_meters),
  }))});
}
function snapshotProviders(snapshot, now) {
  let providers = displayProviders(providersInSnapshot(snapshot), settings);
  if (settings.providerPreview) providers = providers.filter(p => settings.providerPreview.includes(p.id));
  const old = snapshotOld(snapshot, now);
  return providersWithSetupFallback(providers.map(p => old || providerClockSkew(p, now)
    ? { ...p, stale: true, state: p.state === 'OK' ? 'STALE' : p.state }
    : p));
}
function updateSyncLabel(snapshot) {
  const updated = typeof snapshot?.generated_at === 'string' ? Date.parse(snapshot.generated_at) : NaN;
  const label = Number.isFinite(updated) ? `SYNC ${new Date(updated).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false })}` : 'NO DATA YET';
  const element = $('#updated');
  if (element.textContent !== label) element.textContent = label;
}
function updateSnapshotClock(now) {
  if ($('#provider-onboarding').hidden) {
    const providers = snapshotProviders(currentSnapshot, now);
    if (ageState(currentSnapshot, now) !== lastAgeState || updateForecastClock(providers, now)) {
      draw(currentSnapshot, currentNoData);
      return;
    }
    updateSyncLabel(currentSnapshot);
    ageChangeAt = nextSnapshotAgeChange(currentSnapshot, now);
    if (limitsTrigger) limitGroups = visibleLimitMeters(orderedProviders(providers, settings), settings);
  }
  tickClock();
}
function acceptSnapshot(value) {
  $('#runtime-error').hidden = true;
  snapshotVersion++;
  const snapshot = usableSnapshot(value);
  const key = snapshotContentKey(snapshot);
  if (key !== lastContentKey) {
    lastContentKey = key;
    draw(snapshot, !snapshot);
    return;
  }
  currentSnapshot = snapshot;
  if (!document.hidden && !needsDraw) updateSnapshotClock(Date.now());
}
function draw(snapshot, noData = false) {
  if (disposed) return;
  currentSnapshot = snapshot;
  currentNoData = noData;
  needsDraw = true;
  if (drawFrame || document.hidden) return;
  drawFrame = requestAnimationFrame(() => {
    drawFrame = 0;
    if (disposed || document.hidden) return;
    needsDraw = false;
    const onboarding = !$('#provider-onboarding').hidden;
    const snapshot = onboarding ? null : currentSnapshot;
    const noData = !onboarding && currentNoData;
    const now = Date.now();
    lastAgeState = ageState(currentSnapshot, now);
    const activeProviders = snapshotProviders(snapshot, now);
    updateAllLimits(orderedProviders(activeProviders, settings), now);
    const poolSettings = settings.showExtraWindows === true && !settings.separatePools
      ? {...settings, showExtraWindows: false} : settings;
    const allProviders = orderedProviders(applyLimits(activeProviders, poolSettings), settings);
    const originalVisible = orderedProviders(activeProviders, settings);
    const pages = settings.shape === 'square' ? Math.ceil(allProviders.length / 4) : 1;
    shapePage = Math.min(shapePage, Math.max(0, pages - 1));
    const round = ['circle','pill'].includes(settings.shape);
    const selectedProviders = round ? widgetProviders(allProviders, settings.widgetProviders) : allProviders;
    if (limitsTrigger) {
      const compact = settings.shape !== 'portrait' || availableLayout().width < 340;
      const more = limitGroups.reduce((total, group) => total + group.pools.reduce((count, pool) =>
        count + pool.meters.filter(row => !row.primary &&
          !selectedProviders.some(provider => (provider.baseId || provider.id) === group.provider.id &&
            provider.windows?.some(window => window.id === row.source_window_id &&
              (window.pool?.id || 'main') === pool.id && !window.hidden_by_default))).length, 0), 0);
      limitsTrigger.textContent = inlineLimitsOpen ? 'Hide limits' : compact || !more
        ? 'All limits' : `${more} more ${more === 1 ? 'limit' : 'limits'}`;
    }
    const selectedBaseIds = new Set(selectedProviders.map(p => p.baseId || p.id));
    const historyProviders = round ? originalVisible.filter(p => selectedBaseIds.has(p.id)) : originalVisible;
    const paged = round ? {...snapshot,providers:selectedProviders} : pages > 1 ? {...snapshot, providers:allProviders.slice(shapePage*4, shapePage*4+4)} : {...snapshot,providers:allProviders};
    const pageNav = $('.shape-pages'); pageNav.hidden = pages <= 1; pageNav.replaceChildren();
    for (let page=0;page<pages && pages>1;page++) { const button=document.createElement('button'); button.textContent=`${page+1}`; button.setAttribute('aria-label', `Provider page ${page+1} of ${pages}`); button.setAttribute('aria-current', String(page===shapePage)); button.onclick=()=>{shapePage=page;draw(currentSnapshot,currentNoData);}; pageNav.append(button); }
    const resetCredits = settings.shape === 'portrait' && limitsTrigger
      ? Object.fromEntries(limitGroups.flatMap(g => {
          const meter = g.pools.find(p => p.id === 'main')
            ?.meters.find(row => row.id === RESET_CREDIT_METER_ID && !row.stale);
          if (!meter || !Number.isSafeInteger(meter.remaining) || meter.remaining < 0) return [];
          return [[g.provider.id, { remaining: meter.remaining, expiresAt: soonestResetCreditExpiry(meter, now) }]];
        })) : undefined;
    let creditChangeAt = Infinity;
    const quotaFocus = focusedQuotaPeak($('#widget'));
    const restoreHistoryFocus = rememberHistoryCardFocus($('#providers'));
    if (round) renderRound($('#providers'), paged, { ...settings, showExtraWindows: false }, now, noData);
    else (settings.shape === 'square' ? createRenderer(settings.theme) : renderSnapshot)($('#providers'), paged, {
      noData, resetCredits, settings, now, onCreditChange: next => { creditChangeAt = Math.min(creditChangeAt, next); },
    });
    $('#providers').querySelectorAll('.provider-card').forEach((card,i) => {
      const index=providerIndex(paged.providers[i],i);
      card.style.setProperty('--provider-identity',`var(--provider-${index})`);
      card.dataset.identity=index;
    });
    const layout = availableLayout();
    const panelLayout = [document.documentElement.dataset.mode, monitorScale, layout.width, layout.height, devicePixelRatio];
    const historyOpen = mountHistory($('#widget'), $('#providers'), paged.providers || [], settings, historyState,
      () => draw(currentSnapshot,currentNoData), changeHistoryOpen, new Date(now), historyProviders, panelLayout, quotaFocus);
    arrangeCards($('#providers'), paged.providers || [], settings);
    restoreHistoryFocus?.();
    updateSyncLabel(snapshot);
    const count = round ? selectedProviders.length : $('#providers').querySelectorAll('.provider-card').length;
    $('#widget').style.setProperty('--provider-count', Math.max(1,count));
    document.documentElement.dataset.denseShape = String(settings.shape !== 'portrait' && (settings.shape === 'square' ? count > 1 : count > 3));
    $('#widget').style.setProperty('--shape-columns', settings.shape === 'square' ? (count > 1 ? 2 : 1) : Math.min(3, Math.max(1,count)));
    $('#widget').style.setProperty('--shape-rows', settings.shape === 'square' ? (count > 2 ? 2 : 1) : (count > 3 ? 2 : 1));
    updateLayoutScale(count, layout);
    applyWidgetGeometry(historyOpen);
    renderQuote($('#quote'),renderSettings(),quoteData,()=>draw(currentSnapshot,currentNoData),repairTextContrast);
    updateQuote();
    repairTextContrast($('#widget'));
    repairHistorySeries($('#widget'));
    usageFit.refresh();
    historyState.fittedPanel = historyOpen ? historyState.panel : undefined;
    redrawAt = Math.min(creditChangeAt, nextContentChange(now));
    ageChangeAt = nextSnapshotAgeChange(snapshot, now);
    updateForecastClock(activeProviders, now);
    scheduleClock(now, updateUsageClock($('#providers'), now, false).next);
    if (!isSample) {
      console.debug('snapshot-rendered', snapshot?.generated_at);
      invoke('snapshot_rendered', { generatedAt: snapshot?.generated_at || 'none' }).catch(() => {});
    }
  });
}
const usageFit = observeUsageFit($('#providers'), providers => { fitHistoryPanel(providers); hideCutPaceMarks($('#widget')); });
let nextResize, lastResize, resizing = false;
async function resizeWidget() {
  if (resizing || disposed) return;
  resizing = true;
  try {
    while (nextResize && !disposed) {
      const {args, key} = nextResize;
      nextResize = undefined;
      if (key === lastResize) continue;
      try {
        await invoke('resize_widget', args);
        lastResize = key;
      } catch (error) {
        lastResize = undefined;
        showToast(String(error));
      }
    }
  } finally { resizing = false; }
}

function applyWidgetGeometry(open, resize = true, anchor = false) {
  const root = document.documentElement;
  const {width, height, panel} = open ? widgetGeometry.open : widgetGeometry.closed;
  root.dataset.historyOpen = String(open);
  const widget = $('#widget');
  const round = ['circle', 'pill'].includes(root.dataset.shape);
  const panelWidth = widgetGeometry.open.panel;
  widget.style.setProperty('--history-panel-width', isSample && round ? `min(${panelWidth}px, 50cqw)` : `${panelWidth}px`);
  widget.style.setProperty('--round-base-width', `${width - panel}px`);
  widget.style.maxHeight = `${widgetGeometry.maxHeight}px`;
  widget.style.setProperty('--widget-height', `${height}px`);
  if (isSample) {
    if (open && round) $('#app').style.width = `min(${width}px, 100%)`;
    else if (open || placementMonitors.length) $('#app').style.width = `${width}px`;
    else $('#app').style.removeProperty('width');
  } else if (anchor) {
    widget.setAttribute('data-history-window', '');
    widget.style.setProperty('--history-window-width', `${Math.round(width)}px`);
  }
  updateNarrowViewport();
  if (isSample || !resize) return;
  const args = {scale:layoutScale, widthCssPx:width, heightCssPx:height, onboarding:!$('#provider-onboarding').hidden || open,
    cornerRadiusCssPx:(() => {
      const widget = $('#widget');
      const {width,height} = widget.getBoundingClientRect();
      const radii = getComputedStyle(widget).borderTopLeftRadius.trim().split(/\s+/);
      const pixels = [radii[0],radii[1] ?? radii[0]].map((value,index) =>
        value.endsWith('%') ? parseFloat(value) / 100 * (index ? height : width) : parseFloat(value));
      return Math.max(0,Math.min(width / 2,height / 2,...pixels.map(value => Number.isFinite(value) ? value : 0)));
    })()};
  nextResize = {args, key: JSON.stringify(args)};
  void resizeWidget();
}

let historyFrame = 0;
let historyRevision = 0;
let historySaveTimer = 0;
let historySavesPending = 0;
let historyEnterTimer = 0;
let enteringPanel;
function revealHistoryPanel() {
  clearTimeout(historyEnterTimer);
  historyEnterTimer = 0;
  $('#widget').removeAttribute('data-history-window');
  $('#widget').style.removeProperty('--history-window-width');
  if (enteringPanel?.isConnected) enteringPanel.dataset.enter = 'visible';
  enteringPanel = undefined;
}

function renderHistoryToggle() {
  historyFrame = 0;
  if (!historyState.setPanelOpen) return;
  const open = settings.historyPanelOpen;
  if (String(open) === document.documentElement.dataset.historyOpen) return;
  const now = new Date();
  historyState.setPanelOpen(open, now);
  const {width} = open ? widgetGeometry.open : widgetGeometry.closed;
  const waitForViewport = !isSample && Math.abs(innerWidth - width) > 1;
  applyWidgetGeometry(open, true, waitForViewport);
  enteringPanel = open ? $('.history-panel') : undefined;
  if (open) {
    const panel = enteringPanel;
    if (historyState.fittedPanel !== panel) {
      repairTextContrast(panel);
      repairHistorySeries(panel);
      fitHistoryPanel($('#providers'));
      historyState.fittedPanel = panel;
    }
  }
  if (waitForViewport) {
    if (enteringPanel) enteringPanel.dataset.enter = 'pending';
    clearTimeout(historyEnterTimer);
    historyEnterTimer = setTimeout(revealHistoryPanel, 150);
  } else revealHistoryPanel();
  scheduleClock(now.getTime(), usageClockAt);
}

function saveHistoryOpen() {
  clearTimeout(historySaveTimer);
  historySaveTimer = 0;
  historySavesPending++;
  void invoke('save_history_panel', {open: settings.historyPanelOpen})
    .catch(error => showToast(String(error)))
    .finally(() => { historySavesPending--; });
}

function changeHistoryOpen(open, persist = true) {
  historyRevision++;
  settings.historyPanelOpen = open;
  const button = historyState.panelButton;
  if (button) {
    updateHistoryToggle(button, $('#widget').classList.contains('history-left'), open);
    if (persist && document.activeElement !== button) button.focus({preventScroll:true});
  }
  if (!historyFrame) historyFrame = requestAnimationFrame(renderHistoryToggle);
  if (isSample || !persist) return;
  clearTimeout(historySaveTimer);
  historySaveTimer = setTimeout(saveHistoryOpen, 250);
}
async function currentSample() {
  const {default:sample} = query.get('sample') === 'a1'
    ? await import('./sample-providers-a1.json')
    : await import('./sample-snapshot.json');
  const now = Date.now();
  return { ...sample, generated_at: new Date(now).toISOString(), providers: sample.providers.map(provider => ({ ...provider, captured_at: new Date(now).toISOString(), windows: (provider.windows || []).map(window => sampleWindow(window, now)) })) };
}
// While settings are open, `settings` may hold an unsaved preview.
async function settingsOpen() { return !isSample && await invoke('settings_open').catch(() => false) === true; }
async function persist() { if (await settingsOpen()) return; if (!isSample) try { localStorage.setItem(storageKey('widgetTheme'), settings.theme); localStorage.setItem(storageKey('widgetLook'), JSON.stringify({ colorMode: settings.colorMode, accentEdge: settings.accentEdge, dotCount: settings.dotCount, matchPhysicalSize: settings.matchPhysicalSize })); } catch {} if (!isSample) try { await invoke('save_settings', { settings, widgetId }); } catch (error) { showToast(String(error)); } }
let toastTimer;
let toastUntil = 0;
function showToast(message, duration = 3200) {
  if (disposed) return;
  const toast = $('#toast');
  toast.title = message;
  $('.toast-spinner').hidden = duration !== 0;
  $('#toast-message').textContent = message;
  toast.hidden = false;
  toastUntil = duration ? Date.now() + duration : 0;
  scheduleToast();
}
function scheduleToast() {
  clearTimeout(toastTimer);
  if (!toastUntil || document.hidden) return;
  toastTimer = setTimeout(() => {
    toastUntil = 0;
    if (refreshFeedback.isRunning()) showToast(refreshProgress.message, refreshProgress.duration);
    else {
      $('#toast').hidden = true;
      $('#toast-message').textContent = '';
    }
  }, Math.max(0, toastUntil - Date.now()));
}

const refreshFeedback = createRefreshFeedback(async () => {
  if (!isSample) return invoke('refresh_now');
  await new Promise(resolve => setTimeout(resolve, 300));
  const snapshot = await currentSample();
  draw(snapshot);
  return snapshot;
}, ({ message, duration }) => showToast(message, duration));

async function activateTheme(id, next) {
  const request = ++themeRequest;
  const historyVersion = historyRevision;
  // A preview read before the save finished still holds the old panel state.
  const savingHistory = historySaveTimer !== 0 || historySavesPending > 0;
  const resolvedId = themeId(id);
  const loaded = theme?.id === resolvedId ? null : await loadTheme(resolvedId, {includeShared:false});
  if (disposed || request !== themeRequest) return;
  if (loaded) {
    theme = loaded.manifest;
    renderSnapshot = loaded.renderSnapshot;
    themeStyle.textContent = loaded.css;
    document.documentElement.dataset.theme = theme.id;
    $('.footer span:last-child').textContent = theme.name.toUpperCase();
  }
  if (savingHistory || historyVersion !== historyRevision) next = {...next, historyPanelOpen: settings.historyPanelOpen};
  if (!loaded && !Object.entries(next).some(([key, value]) => key !== 'theme' &&
      JSON.stringify(settings[key]) !== JSON.stringify(value))) return;
  settings = {...settings, ...next, theme: theme.id};
  if (!paletteChoices(theme, settings)[settings.palette]) settings.palette = Object.keys(theme.palettes)[0];
  applySettings();
}
function appearanceChanged() { if (settings.appearance === 'auto') applySettings(); }
systemAppearance.addEventListener('change', appearanceChanged);
const openSettings = () => isSample ? window.open('/?settings&sample', 'settings', 'width=900,height=680') : invoke('open_settings').catch(error => showToast(String(error)));
$('#gear').onclick = openSettings;
if (!isSample) openServiceLinks($('#providers'), provider => invoke('open_service_status', {provider}),
  error => showToast(String(error)));
const menu = $('#context-menu');
let limitsTrigger, limitsMenu, limitsPanel;
let limitGroups = [];
let inlineLimitsOpen = false;
let lastLimitsMarkup;

function updateAllLimits(providers, now) {
  if (settings.showExtraWindows !== true || !$('#provider-onboarding').hidden) {
    if (limitsPanel) closeAllLimits();
    limitsTrigger?.remove();
    limitsMenu?.remove();
    limitsTrigger = limitsMenu = undefined;
    return;
  }
  if (inlineLimitsOpen && (settings.shape !== 'portrait' || availableLayout().width < 300)) {
    closeAllLimits();
    openAllLimits();
  }
  if (!limitsTrigger) {
    limitsTrigger = document.createElement('button');
    limitsTrigger.className = 'all-limits-trigger';
    limitsTrigger.type = 'button';
    limitsTrigger.setAttribute('aria-expanded', 'false');
    limitsTrigger.onclick = () => openAllLimits(true);
    limitsMenu = document.createElement('button');
    limitsMenu.id = 'menu-all-limits';
    limitsMenu.textContent = 'All limits';
    menu.append(limitsMenu);
  }
  const standalone = ['circle', 'portrait'].includes(settings.shape);
  const owner = standalone ? $('#widget') : $('.header');
  if (limitsTrigger.parentElement !== owner) {
    if (standalone) owner.append(limitsTrigger);
    else owner.querySelector('.title-block').after(limitsTrigger);
  }
  limitGroups = visibleLimitMeters(providers, settings);
  refreshLimitsList(now);
}

function refreshLimitsList(now) {
  if (!limitsPanel) return;
  const markup = limitsMarkup(limitGroups, now, settings.localResetTime);
  if (markup === lastLimitsMarkup) return;
  const list = limitsPanel.querySelector('.all-limits-list');
  const scroll = list.scrollTop;
  list.innerHTML = markup;
  list.scrollTop = scroll;
  lastLimitsMarkup = markup;
}

function openAllLimits(allowInline = false) {
  if (!limitsTrigger) return;
  if (limitsPanel) {
    if (allowInline && inlineLimitsOpen) closeAllLimits();
    else limitsPanel.querySelector('button').focus();
    return;
  }
  inlineLimitsOpen = allowInline && settings.shape === 'portrait' &&
    $('#widget').getBoundingClientRect().width >= 300 &&
    $('#widget').getBoundingClientRect().height + 180 <= availableLayout().height &&
    !document.querySelector('.history-panel');
  limitsPanel = document.createElement(inlineLimitsOpen ? 'section' : 'dialog');
  limitsPanel.className = 'all-limits-panel';
  limitsPanel.id = 'all-limits-panel';
  limitsPanel.setAttribute('aria-labelledby', 'all-limits-title');
  lastLimitsMarkup = limitsMarkup(limitGroups, Date.now(), settings.localResetTime);
  limitsPanel.innerHTML = `<header><h2 id="all-limits-title">All limits</h2><button type="button">Close</button></header>
    <div class="all-limits-list" tabindex="0">${lastLimitsMarkup}</div>`;
  limitsPanel.querySelector('button').onclick = closeAllLimits;
  limitsPanel.addEventListener('cancel', event => { event.preventDefault(); closeAllLimits(); });
  $('#widget').append(limitsPanel);
  limitsTrigger.setAttribute('aria-controls', limitsPanel.id);
  limitsTrigger.setAttribute('aria-expanded', 'true');
  setMenuFocus(true);
  if (inlineLimitsOpen) draw(currentSnapshot, currentNoData);
  else {
    limitsPanel.showModal();
    tickClock();
  }
  limitsPanel.querySelector('button').focus();
}

function closeAllLimits() {
  limitsPanel?.remove();
  limitsPanel = undefined;
  lastLimitsMarkup = undefined;
  if (inlineLimitsOpen) {
    inlineLimitsOpen = false;
    draw(currentSnapshot, currentNoData);
  }
  limitsTrigger?.removeAttribute('aria-controls');
  limitsTrigger?.setAttribute('aria-expanded', 'false');
  limitsTrigger?.focus({preventScroll: true});
  // Keep keyboard focus on the disclosure until the user leaves the widget.
  if (!limitsTrigger || settings.showExtraWindows !== true) setMenuFocus(false);
}
function setMenuFocus(open) {
  // Passive Linux widgets accept keyboard focus only while a control needs it.
  if (!isSample && desktopInfo?.platform === 'linux' && $('#provider-onboarding').hidden && $('#provider-config-error').hidden) {
    invoke('set_linux_focus', { open, focus: open }).catch(() => {});
  }
}
function closeMenu() {
  clearTimeout(menuCloseTimer);
  if (menu.hidden) return;
  menu.hidden = true;
  setMenuFocus(false);
}
$('#widget').addEventListener('contextmenu', event => {
  event.preventDefault();
  if (limitsPanel?.matches('dialog')) return;
  clearTimeout(menuCloseTimer);
  const opening = menu.hidden;
  menu.hidden = false;
  const box = $('#widget').getBoundingClientRect();
  const right = Math.min(box.right, document.documentElement.clientWidth);
  const bottom = Math.min(box.bottom, document.documentElement.clientHeight);
  const round = ['circle', 'pill'].includes(document.documentElement.dataset.shape);
  const insetX = round ? (right - box.left) * .15 : 0;
  const insetY = round ? (bottom - box.top) * .15 : 0;
  const position = (point, start, end, inset, size) => end - start - 2 * inset < size
    ? (start + end - size) / 2 : Math.max(start + inset, Math.min(point, end - inset - size));
  menu.style.left = `${position(event.clientX, box.left, right, insetX, menu.offsetWidth)}px`;
  menu.style.top = `${position(event.clientY, box.top, bottom, insetY, menu.offsetHeight)}px`;
  if (opening) {
    menu.querySelector('button').focus({ preventScroll: true });
    setMenuFocus(true);
  }
}, { signal: domEvents.signal });
document.documentElement.addEventListener('mouseleave', () => {
  if (!menu.hidden) menuCloseTimer = setTimeout(closeMenu, 600);
}, { signal: domEvents.signal });
document.documentElement.addEventListener('mouseenter', () => clearTimeout(menuCloseTimer), { signal: domEvents.signal });
menu.addEventListener('click', event => {
  const item = event.target.closest('button');
  if (menu.hidden || !item) return;
  closeMenu();
  if (item.id === 'refresh') void refreshFeedback.run();
  if (item.id === 'menu-settings') openSettings();
  if (item.id === 'menu-all-limits') openAllLimits();
}, { signal: domEvents.signal });
document.addEventListener('pointerdown', event => {
  if (!menu.contains(event.target)) closeMenu();
}, { capture: true, signal: domEvents.signal });
window.addEventListener('keydown', event => {
  if (event.key !== 'Escape') return;
  if (limitsPanel) { event.preventDefault(); closeAllLimits(); }
  else closeMenu();
}, { signal: domEvents.signal });
window.addEventListener('blur', () => {
  closeMenu();
  if (!limitsPanel && limitsTrigger) setMenuFocus(false);
}, { signal: domEvents.signal });
let lastDotTier;
function measureViewport() {
  if (document.hidden) return;
  updateNarrowViewport();
  if (historyEnterTimer) {
    const {width} = document.documentElement.dataset.historyOpen === 'true' ? widgetGeometry.open : widgetGeometry.closed;
    if (Math.abs(innerWidth - width) <= 1) revealHistoryPanel();
  }
  if (theme?.id !== 'dot-matrix' || historyState.setPanelOpen) return;
  const tier = $('#app').clientWidth < 220 * (parseFloat(document.documentElement.style.fontSize) || 16) / 16;
  if (lastDotTier !== undefined && tier !== lastDotTier && (currentSnapshot || currentNoData)) draw(currentSnapshot, currentNoData);
  lastDotTier = tier;
}
function syncVisibility() {
  const hidden = document.hidden;
  document.documentElement.toggleAttribute('data-widget-paused', hidden);
  document.documentElement.dataset.reactorMotion = String(settings.reactorMotion === true && !hidden);
  clearInterval(pollTimer);
  if (hidden) {
    closeMenu();
    clearTimeout(toastTimer);
    clearTimeout(clockTimer);
    cancelAnimationFrame(drawFrame); drawFrame = 0;
    cancelAnimationFrame(historyFrame); historyFrame = 0;
    usageFit.cancel();
    return;
  }
  scheduleToast();
  measureViewport();
  if (needsDraw) draw(currentSnapshot, currentNoData);
  else if (currentSnapshot || currentNoData) {
    renderHistoryToggle();
    updateSnapshotClock(Date.now());
    usageFit.request();
  }
  if (recoverSnapshot) {
    recoverSnapshot();
    updateQuote();
    startRecovery();
  }
}
function startRecovery() {
  if (!document.hidden) pollTimer = setInterval(() => { recoverSnapshot(); updateQuote(); }, 300_000);
}
document.addEventListener('visibilitychange', syncVisibility, { signal: domEvents.signal });
syncVisibility();

let initialSettingsError = null;
if (docsFixture) settings = {...settings, ...normalizeSize(docsFixture.settings)};
if (!isSample) {
  try { settings = {...settings, ...normalizeSize(await invoke('load_settings', { widgetId }), true)}; }
  catch (error) { initialSettingsError = error; }
}
await activateTheme(settings.theme, {});
$('#widget').addEventListener('pointerdown', event => { if (event.button === 0 && settings.lockPosition === false && (['circle','pill'].includes(settings.shape) || event.target.closest('.header')) && !event.target.closest('button, a') && !isSample) getCurrentWindow().startDragging().catch(() => showToast('Use the monitor map to place this widget.')); }, { signal: domEvents.signal });
$('#widget').addEventListener('dragstart', event => event.preventDefault(), { signal: domEvents.signal });
meterObserver = new ResizeObserver(measureViewport);
meterObserver.observe($('#app'));
window.addEventListener('keydown', async event => { if (!event.ctrlKey || event.altKey || event.metaKey) return; if (event.key === ',') {event.preventDefault();openSettings();return;} if (!['+','=','-','0'].includes(event.key)) return; event.preventDefault(); if (await settingsOpen()) { showToast('Save or discard settings first'); return; } const key=effectiveSizeMode(settings)==='screen'?'fitFineTune':'fineTune',value=Number(settings[key] ?? 100); if (event.key === '+' || event.key === '=') settings[key] = Math.min(150, value + 5); else if (event.key === '-') settings[key] = Math.max(50, value - 5); else if (event.key === '0') settings[key] = 100; applySettings(); await persist(); }, { signal: domEvents.signal });
if (isSample) {
  if (!docsFixture) draw(await currentSample());
}
else {
  try {
    if (initialSettingsError) throw initialSettingsError;
    await subscribe('monitor-scale', event => { const factor = Number(event.payload); if (factor > 0 && factor !== monitorScale) { monitorScale = factor; refreshWorkArea().catch(error=>showToast(String(error))); } });
    const [factor, info, geometry] = await Promise.all([
      invoke('get_monitor_scale'), invoke('get_desktop_info'), invoke('get_placement_monitors', { widgetId }),
    ]);
    monitorScale = factor;
    desktopInfo = info;
    placementMonitors = geometry.monitors;
    applySettings();
    const onboarding = $('#provider-onboarding');
    const configError = $('#provider-config-error');
    const loadProviders = createProviderLoader({
      onboarding, providers: $('#providers'), configError, loading: $('#provider-config-status'),
      invoke, mountProviders, applySettings,
      redraw() {
        document.documentElement.dataset.shape = onboarding.hidden ? settings.shape : 'portrait';
        draw(currentSnapshot, !currentSnapshot);
      },
      showToast, createElement: tag => document.createElement(tag), isDisposed: () => disposed,
    });
    await Promise.all([
      subscribe('monitors-changed', () => refreshWorkArea().catch(error => showToast(String(error)))),
      subscribe('provider-config-changed', loadProviders),
      subscribe('snapshot', event => acceptSnapshot(event.payload.snapshot)),
    ]);
    const snapshotEvent = snapshotVersion;
    const initial = await invoke('get_snapshot');
    if (snapshotVersion === snapshotEvent) acceptSnapshot(initial.snapshot);
    // Events deliver writes immediately; poll only as recovery and age check.
    recoverSnapshot = async () => {
      try {
        const version = snapshotVersion;
        const result = await invoke('get_snapshot');
        if (!disposed && version === snapshotVersion) acceptSnapshot(result.snapshot);
      } catch { /* The next snapshot event or recovery will retry. */ }
    };
    startRecovery();
    await Promise.all([
      subscribe('open-settings', openSettings),
      subscribe('open-all-limits', () => openAllLimits()),
      subscribe('settings-preview', async event => {
        const next = event.payload;
        await activateTheme(next.theme ?? settings.theme, next);
      }),
      subscribe('history-panel-open', event => {
        if (!historySaveTimer) changeHistoryOpen(event.payload, false);
      }),
      subscribe('taskbar-settings-changed', event => { settings.taskbar = { ...defaultTaskbar, ...event.payload }; applySettings(); }),
      subscribe('refresh-error', event => showToast(event.payload)),
    ]);
    await loadProviders();
  } catch (error) {
    const failure = startupFailure(error, currentSnapshot);
    $('#provider-onboarding').hidden = true;
    $('#providers').hidden = false;
    $('#runtime-error').textContent = failure.message;
    $('#runtime-error').hidden = false;
    draw(failure.snapshot, failure.noData);
    showToast(failure.message);
  }
}

// Documentation captures can inject synthetic data only in explicit sample mode.
if (docsFixture) {
  const fixture = docsFixture;
  draw(fixture.snapshot);
  if (fixture.providerConfig) {
    const config = structuredClone(fixture.providerConfig);
    const save = async ids => {
      config.initialized = true;
      for (const [id, provider] of Object.entries(config.providers)) provider.enabled = ids.includes(id);
      window.__QUOTA_DOCS_PROVIDER_SELECTION__ = ids;
    };
    const needsConsent = config.initialized === false;
    $('#provider-onboarding').hidden = !needsConsent;
    $('#providers').hidden = needsConsent;
    applySettings();
    if (needsConsent) mountProviders($('#provider-onboarding'), config, save, () => { $('#provider-onboarding').hidden = true; $('#providers').hidden = false; applySettings(); });
  }
  window.__QUOTA_DOCS_READY__ = true;
}

if (isSample) window.__AI_USAGE_DEMO__ = { async setWorkArea(monitors,platform='linux') { desktopInfo={...desktopInfo,platform}; placementMonitors=monitors; applySettings(); await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))); }, async setSnapshot(snapshot, noData = false) { draw(snapshot, noData); await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))); }, async setSettings(next) { if ('scale' in next && !('sizePreset' in next) && !('fineTune' in next)) next = normalizeSize(next); await activateTheme(next.theme ?? settings.theme, next); if (drawFrame) await new Promise(r=>requestAnimationFrame(r)); }, async setQuote(data) { quoteData=data; draw(currentSnapshot,currentNoData); await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))); }, themes: await allThemes(), getSettings:()=>structuredClone(settings) };
