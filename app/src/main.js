import { displayProviders } from './display-privacy.js';
import { openServiceLinks } from './service-status.js';
import {historyDefaults, mountHistory, historyGeometry, fitHistoryPanel} from './history.js';
import './history.css';
import { paletteChoices } from './user-palettes.js';
import { observeUsageFit } from './usage-fit.js';
import { applyAppearance } from './appearance.js';
import { applyLimits, normalizeLimitVisibility, RESET_CREDIT_METER_ID, soonestResetCreditExpiry, visibleLimitMeters } from './limits.js';
import { orderedProviders, arrangeCards, providersInSnapshot } from './provider-layout.js';
import { loadQuote, renderQuote, sampleQuote } from './quote.js';
import './quote.css';
import { providerIndex } from './themes/shared/identity.js';
import { createRenderer } from './themes/shared/render.js';
import { renderRound } from './themes/shared/round.js';
import { effectiveSizeMode, normalizeSize, widgetWidth, widgetHeight, widgetProviders, fittedGeometry, selectedWorkArea, monitorFit, workAreaMonitor, historyHeight } from './sizing.js';
import { hiddenStates } from './themes/dot-matrix/render.js';
import { repairHistorySeries, repairTextContrast } from './text-contrast.js';
import { createProviderLoader, providerClockSkew, snapshotOld, startupFailure, usableSnapshot } from './live-startup.js';
import { createRefreshFeedback, refreshProgress } from './refresh-feedback.js';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { mountProviders } from './themes/shared/providers.js';
import './themes/shared/chrome.css';
import { limitsMarkup } from './themes/shared/all-limits.js';
import { loadTheme, allThemes } from './themes/registry.js';
import { settingsGear } from './icons/controls.js';
import defaultSample from './sample-snapshot.json';
import { sampleWindow } from './sample-window.js';
import providerSample from './sample-providers-a1.json';
const widgetId = new URLSearchParams(location.search).get('widget') || 'main';
const storageKey = key => widgetId === 'main' ? key : `${key}:${widgetId}`;
const sample = new URLSearchParams(location.search).get('sample') === 'a1' ? providerSample : defaultSample;
let quoteData = null;
let quoteKey = null;
let quoteBusy = false;
async function updateQuote() {
  if (settings.quoteEnabled !== true) { quoteData = null; quoteKey = null; return; }
  const key = new Date().toLocaleDateString() + settings.quoteMode;
  if (quoteKey === key || quoteBusy) return;
  quoteBusy = true;
  try { quoteData = isSample ? sampleQuote : await loadQuote(settings, invoke); quoteKey = key; }
  catch { quoteData = {status:"offline",cards:[]}; }
  finally { quoteBusy = false; draw(currentSnapshot,currentNoData); }
}
let theme;
let renderSnapshot;
let themeRequest = 0;
const themeStyle = document.createElement('style');
themeStyle.id = 'active-theme';
document.head.append(themeStyle);
// Wayland does not expose layer-bottom occlusion. Avoid continuous animation
// even if the compositor keeps the document's visibility state as visible.
const motionStyle = document.createElement('style');
motionStyle.textContent = ':root:not([data-reactor-motion=true]) *::before,:root:not([data-reactor-motion=true]) *::after,:root:not([data-reactor-motion=true]) *:not(.toast-spinner){animation:none!important} @media(prefers-reduced-motion:reduce){*,*::before,*::after{transition:none!important}}';
document.head.append(motionStyle);
import { invoke } from '@tauri-apps/api/core';
import { listen, emitTo } from '@tauri-apps/api/event';
const unlisteners = [];
let meterObserver;
let disposed = false;
const domEvents = new AbortController();
let menuCloseTimer;
async function subscribe(name, handler) {
  const options = ['settings-preview', 'monitor-scale'].includes(name)
    ? { target: { kind: 'Window', label: getCurrentWindow().label } } : undefined;
  const unlisten = await listen(name, handler, options);
  if (disposed) unlisten(); else unlisteners.push(unlisten);
}
let pollTimer;
let forecastTimer;
function dispose() {
  usageFit.disconnect();
  disposed = true;
  clearTimeout(menuCloseTimer);
  refreshFeedback.dispose();
  domEvents.abort();
  unlisteners.splice(0).forEach(stop => stop());
  clearInterval(pollTimer); clearInterval(forecastTimer); clearTimeout(toastTimer);
  cancelAnimationFrame(drawFrame);
  fitObserver?.disconnect(); meterObserver?.disconnect(); themeStyle.remove(); motionStyle.remove();
  systemAppearance.removeEventListener('change', appearanceChanged);
}
if (import.meta.hot) { import.meta.hot.dispose(dispose); import.meta.hot.accept(() => location.reload()); }
window.addEventListener('pagehide', dispose, { once: true, signal: domEvents.signal });

const isSample = new URLSearchParams(location.search).has('sample') || !('__TAURI_INTERNALS__' in window);
const defaultTaskbar = { enabled: false, providers: ['claude', 'codex', 'gemini'], window: 'session', showBars: false, offsetX: 0, style: 'transparent', theme: 'auto' };
const systemAppearance = matchMedia('(prefers-color-scheme: light)');
const historyState = {};
let settings = { ...historyDefaults, quoteEnabled:false, quoteMode:'qotd', quotePosition:'bottom', quoteNavigation:true, theme: 'system', appearance: 'auto', colorMode: 'calm', dotCount: 20, matchPhysicalSize: false, accentEdge: 'off', taskbar: { ...defaultTaskbar }, palette: 'default', accent: null, background: null, widgetOpacity: 100, backgroundOpacity: 100, showExtraWindows: false, showForecast: true, showPaceMarker: true, showPaceDelta: false, limitVisibility: {}, separatePools: false, fitHeight: true, scale: 100, position: 'Top right' };
try { settings.showExtraWindows = localStorage.getItem(storageKey('showExtraWindows')) === 'true'; } catch {}
let shapePage = 0;
let currentSnapshot = null;
let currentNoData = false;
let desktopInfo = null;
let monitorScale = 1;
let placementMonitors = [];
let layoutScale = 100;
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
function updateLayoutScale(count) {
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
  const fitted=historyHeight(baseHeight,extra,availableLayout().height);
  const heightLimit=document.querySelector('.history-panel') ? historyHeight(baseHeight,Math.max(0,560-baseHeight),availableLayout().height).height : fitted.height;
  $('#widget').style.setProperty('--history-extra-height', `${Math.max(0, fitted.history - (inlineLimitsOpen ? 180 : 0) - creditExtra)}px`);
  $('#widget').classList.toggle('has-inline-history',extra>0);
  const cards=[...$('#providers').querySelectorAll('.provider-card')];
  $('#widget').style.setProperty('--history-rows',cards.map(card=>`minmax(0,${card.querySelector('.usage-history') ? (settings.historyMode==='under'?1.35:2) : 1}fr)`).join(' '));
  document.documentElement.style.setProperty('--portrait-height-limit', `${heightLimit}px`);
  document.documentElement.style.setProperty('--widget-height', `${heightLimit}px`);
  document.documentElement.style.fontSize=`${16*effective/100}px`;
  document.documentElement.dataset.microShape=String(effective<65);
  document.documentElement.dataset.readableSize=String(effective>=84.99);
  document.documentElement.dataset.portraitFit=String(effectiveSizeMode(renderSettings()) === 'screen');
  document.documentElement.style.setProperty('--shape-min-font',effective>=84.99?'11px':'9px');
  updateNarrowViewport();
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
  const unit = parseFloat(getComputedStyle(document.documentElement).fontSize);
  document.documentElement.dataset.narrowViewport = String($('#app').clientWidth < 18 * unit);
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
  document.documentElement.style.setProperty('--shape-min-font', '11px');
  applyAppearance(settings, theme, systemAppearance.matches);
  settings.dotCount = [10,20,30].includes(Number(settings.dotCount)) ? Number(settings.dotCount) : 20;
  document.documentElement.dataset.dotCount = settings.dotCount;
  updateLayoutScale(Math.max(1,$('#providers').querySelectorAll('.provider-card').length));
  const effectiveScale = layoutScale / (settings.matchPhysicalSize && effectiveSizeMode(renderSettings())!=='screen' ? monitorScale : 1);
  document.documentElement.dataset.microShape = String(effectiveScale < 65);
  document.documentElement.style.setProperty('--widget-opacity', settings.widgetOpacity / 100);
  document.documentElement.style.setProperty('--background-opacity', settings.backgroundOpacity / 100);
  document.documentElement.style.setProperty('--ui-scale', effectiveScale / 100);
  document.documentElement.style.fontSize = `${16 * effectiveScale / 100}px`;
  updateNarrowViewport();
  document.documentElement.classList.toggle('fit-height', Boolean((settings.fitHeight || effectiveSizeMode(settings) === 'screen') && settings.shape === 'portrait')); lastFitHeight = 0;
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

}
let drawFrame = 0;
let lastSnapshotKey;
let lastAgeState;
function acceptSnapshot(value) {
  $('#runtime-error').hidden = true;
  const snapshot = usableSnapshot(value);
  const key = JSON.stringify(snapshot);
  const old = snapshotOld(snapshot) ? 'old' : providersInSnapshot(snapshot).map(p => Number(providerClockSkew(p))).join('');
  if (key === lastSnapshotKey && old === lastAgeState) return;
  lastSnapshotKey = key; lastAgeState = old;
  draw(snapshot, !snapshot);
}
function draw(snapshot, noData = false) {
  if (disposed) return;
  currentSnapshot = snapshot;
  currentNoData = noData;
  if (drawFrame || document.hidden) return;
  drawFrame = requestAnimationFrame(() => {
    drawFrame = 0;
    if (disposed) return;
    const onboarding = !$('#provider-onboarding').hidden;
    const snapshot = onboarding ? null : currentSnapshot;
    const noData = !onboarding && currentNoData;
    let providers = displayProviders(providersInSnapshot(snapshot), settings);
    if (settings.providerPreview) providers = providers.filter(p => settings.providerPreview.includes(p.id));
    const now = Date.now();
    const old = snapshotOld(snapshot, now);
    providers = providers.map(p => old || providerClockSkew(p, now)
      ? { ...p, stale: true, state: p.state === 'OK' ? 'STALE' : p.state }
      : p);
    const activeProviders = providers.filter(p => !hiddenStates.has(p.state.toUpperCase()));
    updateAllLimits(orderedProviders(activeProviders, settings));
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
    if (round) renderRound($('#providers'), paged, { ...settings, showExtraWindows: false }, now, noData);
    else (settings.shape === 'square' ? createRenderer(settings.theme) : renderSnapshot)($('#providers'), paged, { noData, resetCredits, settings, now });
    $('#providers').querySelectorAll('.provider-card').forEach((card,i) => {
      const index=providerIndex(paged.providers[i],i);
      card.style.setProperty('--provider-identity',`var(--provider-${index})`);
      card.dataset.identity=index;
    });
    const historyOpen = mountHistory($('#widget'), $('#providers'), paged.providers || [], settings, historyState, () => draw(currentSnapshot,currentNoData), open => { settings.historyPanelOpen=open; persist(); draw(currentSnapshot,currentNoData); }, undefined, historyProviders);
    document.documentElement.dataset.historyOpen = String(historyOpen);
    arrangeCards($('#providers'), paged.providers || [], settings);
    const updated = typeof snapshot?.generated_at === 'string' ? Date.parse(snapshot.generated_at) : NaN;
    $('#updated').textContent = Number.isFinite(updated) ? `SYNC ${new Date(updated).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false })}` : 'NO DATA YET';
    const count = round ? selectedProviders.length : $('#providers').querySelectorAll('.provider-card').length;
    $('#widget').style.setProperty('--provider-count', Math.max(1,count));
    document.documentElement.dataset.denseShape = String(settings.shape !== 'portrait' && (settings.shape === 'square' ? count > 1 : count > 3));
    $('#widget').style.setProperty('--shape-columns', settings.shape === 'square' ? (count > 1 ? 2 : 1) : Math.min(3, Math.max(1,count)));
    $('#widget').style.setProperty('--shape-rows', settings.shape === 'square' ? (count > 2 ? 2 : 1) : (count > 3 ? 2 : 1));
    updateLayoutScale(count);
    const baseWidth = widgetWidth(renderSettings(),count) * layoutScale / 100 / (settings.matchPhysicalSize && effectiveSizeMode(renderSettings())!=='screen' ? monitorScale : 1);
    const availableWidth = availableLayout().width;
    const geometry = historyOpen ? historyGeometry(baseWidth,availableWidth,layoutScale) : {panel:0,width:baseWidth};
    const panelWidth = geometry.panel;
    const width = geometry.width;
    $('#widget').style.setProperty('--history-panel-width', `${panelWidth}px`);
    if (isSample && (historyOpen || placementMonitors.length)) $('#app').style.width = `${width}px`; else $('#app').style.removeProperty('width');
    const maxHeight = parseFloat(document.documentElement.style.getPropertyValue('--portrait-height-limit'));
    if (!isSample) invoke('resize_widget', {scale:layoutScale,widthCssPx:width,maxHeightCssPx:maxHeight,onboarding:!$('#provider-onboarding').hidden || historyOpen,cornerRadiusCssPx:(() => {
      const widget = $('#widget');
      const {width,height} = widget.getBoundingClientRect();
      const radii = getComputedStyle(widget).borderTopLeftRadius.trim().split(/\s+/);
      const pixels = [radii[0],radii[1] ?? radii[0]].map((value,index) =>
        value.endsWith('%') ? parseFloat(value) / 100 * (index ? height : width) : parseFloat(value));
      return Math.max(0,Math.min(width / 2,height / 2,...pixels.map(value => Number.isFinite(value) ? value : 0)));
    })()}).catch(error=>showToast(String(error)));
    renderQuote($('#quote'),renderSettings(),quoteData,()=>draw(currentSnapshot,currentNoData),repairTextContrast);
    updateQuote();
    repairTextContrast($('#widget'));
    repairHistorySeries($('#widget'));
    usageFit.refresh();
    requestFit();
    if (!isSample) {
      console.debug('snapshot-rendered', snapshot?.generated_at);
      invoke('snapshot_rendered', { generatedAt: snapshot?.generated_at || 'none' }).catch(() => {});
    }
  });
}
const usageFit = observeUsageFit($('#providers'), fitHistoryPanel);
let fitObserver;
let lastFitHeight = 0;
let fitPending = false;
async function requestFit() {
  // Every native window uses the same theme-independent geometry as its shell.
  if (fitPending || document.hidden) return;
  fitPending = true;
  await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  fitPending = false;
  if (disposed) return;
  const count = $('#providers').querySelectorAll('.provider-card').length;
  const contentHeight = widgetHeight(renderSettings(),$('#provider-onboarding').hidden ? count : 3) * layoutScale / 100 / (settings.matchPhysicalSize && effectiveSizeMode(renderSettings())!=='screen' ? monitorScale : 1);
  const extra=inlineHistoryExtra() + (inlineLimitsOpen ? 180 : 0) + resetCreditExtra();
  const height = historyHeight(contentHeight,document.querySelector('.history-panel') ? Math.max(0,560-contentHeight) : extra,availableLayout().height).height;
  document.documentElement.style.setProperty('--widget-height', `${height}px`);
  document.documentElement.style.setProperty('--portrait-height-limit', `${height}px`);
  $('#widget').style.maxHeight=`${availableLayout().height}px`;
  if (isSample) return;
  if (Math.abs(height - lastFitHeight) < 2) return;
  lastFitHeight = height;
  invoke('fit_window_height', { heightCssPx: height }).catch(() => {});
}
function currentSample() {
  const now = Date.now();
  return { ...sample, generated_at: new Date(now).toISOString(), providers: sample.providers.map(provider => ({ ...provider, captured_at: new Date(now).toISOString(), windows: (provider.windows || []).map(window => sampleWindow(window, now)) })) };
}
// While settings are open, `settings` may hold an unsaved preview.
async function settingsOpen() { return !isSample && await invoke('settings_open').catch(() => false) === true; }
async function persist() { if (await settingsOpen()) return; if (!isSample) try { localStorage.setItem(storageKey('widgetTheme'), settings.theme); localStorage.setItem(storageKey('widgetLook'), JSON.stringify({ colorMode: settings.colorMode, accentEdge: settings.accentEdge, dotCount: settings.dotCount, matchPhysicalSize: settings.matchPhysicalSize })); } catch {} if (!isSample) try { await invoke('save_settings', { settings, widgetId }); } catch (error) { showToast(String(error)); } }
let toastTimer;
function showToast(message, duration = 3200) {
  if (disposed) return;
  clearTimeout(toastTimer);
  const toast = $('#toast');
  toast.title = message;
  $('.toast-spinner').hidden = duration !== 0;
  $('#toast-message').textContent = message;
  toast.hidden = false;
  if (duration) toastTimer = setTimeout(() => {
    if (refreshFeedback.isRunning()) showToast(refreshProgress.message, refreshProgress.duration);
    else {
      toast.hidden = true;
      $('#toast-message').textContent = '';
    }
  }, duration);
}

const refreshFeedback = createRefreshFeedback(async () => {
  if (!isSample) return invoke('refresh_now');
  await new Promise(resolve => setTimeout(resolve, 300));
  const snapshot = currentSample();
  draw(snapshot);
  return snapshot;
}, ({ message, duration }) => showToast(message, duration));

async function activateTheme(id) {
  const request = ++themeRequest;
  const loaded = await loadTheme(id);
  if (disposed || request !== themeRequest) return;
  theme = loaded.manifest; renderSnapshot = loaded.renderSnapshot;
  settings.theme = theme.id;
  themeStyle.textContent = loaded.css;
  document.documentElement.dataset.theme = theme.id;
  if (!paletteChoices(theme, settings)[settings.palette]) settings.palette = Object.keys(theme.palettes)[0];
  settings.accent = null; settings.background = null;
  $('.footer span:last-child').textContent = theme.name.toUpperCase();
  applySettings();
  if (currentSnapshot || currentNoData) draw(currentSnapshot, currentNoData);
  requestFit();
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

function updateAllLimits(providers) {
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
    limitsTrigger.setAttribute('aria-expanded', 'false');
    limitsTrigger.onclick = () => openAllLimits(true);
    $('#widget').append(limitsTrigger);
    limitsMenu = document.createElement('button');
    limitsMenu.id = 'menu-all-limits';
    limitsMenu.textContent = 'All limits';
    menu.append(limitsMenu);
  }
  limitGroups = visibleLimitMeters(providers, settings);
  if (limitsPanel) {
    const list = limitsPanel.querySelector('.all-limits-list');
    const markup = limitsMarkup(limitGroups);
    if (list.innerHTML !== markup) {
      const scroll = list.scrollTop;
      list.innerHTML = markup;
      list.scrollTop = scroll;
    }
  }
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
  limitsPanel.innerHTML = `<header><h2 id="all-limits-title">All limits</h2><button type="button">Close</button></header>
    <div class="all-limits-list" tabindex="0">${limitsMarkup(limitGroups)}</div>`;
  limitsPanel.querySelector('button').onclick = closeAllLimits;
  limitsPanel.addEventListener('cancel', event => { event.preventDefault(); closeAllLimits(); });
  $('#widget').append(limitsPanel);
  limitsTrigger.setAttribute('aria-controls', limitsPanel.id);
  limitsTrigger.setAttribute('aria-expanded', 'true');
  setMenuFocus(true);
  if (inlineLimitsOpen) draw(currentSnapshot, currentNoData);
  else limitsPanel.showModal();
  limitsPanel.querySelector('button').focus();
}

function closeAllLimits() {
  limitsPanel?.remove();
  limitsPanel = undefined;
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
document.addEventListener('visibilitychange', () => {
  if (document.hidden) closeMenu();
  else if (isSample && currentSnapshot) draw(currentSnapshot, currentNoData);
}, { signal: domEvents.signal });

let initialSettingsError = null;
if (!isSample) {
  try { settings = {...settings, ...normalizeSize(await invoke('load_settings', { widgetId }), true)}; }
  catch (error) { initialSettingsError = error; }
}
const initialOverrides = {accent:settings.accent, background:settings.background};
await activateTheme(settings.theme);
Object.assign(settings, initialOverrides); applySettings();
$('#widget').addEventListener('pointerdown', event => { if (event.button === 0 && settings.lockPosition === false && (['circle','pill'].includes(settings.shape) || event.target.closest('.header')) && !event.target.closest('button, a') && !isSample) getCurrentWindow().startDragging().catch(() => showToast('Use the monitor map to place this widget.')); }, { signal: domEvents.signal });
let lastTier;
meterObserver = new ResizeObserver(() => { updateNarrowViewport(); const tier = $('#app').clientWidth < 220 * parseFloat(getComputedStyle(document.documentElement).fontSize) / 16; if (tier !== lastTier) { lastTier = tier; if (currentSnapshot || currentNoData) draw(currentSnapshot,currentNoData); } });
meterObserver.observe($('#app'));
fitObserver = new ResizeObserver(requestFit); fitObserver.observe($('#widget')); window.addEventListener('keydown', async event => { if (!event.ctrlKey || event.altKey || event.metaKey) return; if (event.key === ',') {event.preventDefault();openSettings();return;} if (!['+','=','-','0'].includes(event.key)) return; event.preventDefault(); if (await settingsOpen()) { showToast('Save or discard settings first'); return; } const key=effectiveSizeMode(settings)==='screen'?'fitFineTune':'fineTune',value=Number(settings[key] ?? 100); if (event.key === '+' || event.key === '=') settings[key] = Math.min(150, value + 5); else if (event.key === '-') settings[key] = Math.max(50, value - 5); else if (event.key === '0') settings[key] = 100; applySettings(); requestFit(); await persist(); }, { signal: domEvents.signal });
if (isSample) draw(currentSample());
else {
  try {
    if (initialSettingsError) throw initialSettingsError;
    await subscribe('monitor-scale', event => { const factor = Number(event.payload); if (factor > 0 && factor !== monitorScale) { monitorScale = factor; refreshWorkArea().catch(error=>showToast(String(error))); } });
    monitorScale = await invoke('get_monitor_scale');
    desktopInfo = await invoke('get_desktop_info');
    await refreshWorkArea();
    await subscribe('monitors-changed',()=>refreshWorkArea().catch(error=>showToast(String(error))));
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
    await subscribe('provider-config-changed', loadProviders);
    await subscribe('snapshot', event => acceptSnapshot(event.payload.snapshot));
    const initial = await invoke('get_snapshot'); acceptSnapshot(initial.snapshot);
    // Events deliver writes immediately; poll only as recovery and age check.
    const recoverSnapshot = async () => {
      try { acceptSnapshot((await invoke('get_snapshot')).snapshot); } catch {}
    };
    const updateVisibility = () => {
      document.documentElement.dataset.reactorMotion = String(settings.reactorMotion === true && !document.hidden);
      clearInterval(pollTimer);
      if (document.hidden) {
        cancelAnimationFrame(drawFrame); drawFrame = 0;
      } else {
        draw(currentSnapshot, currentNoData);
        recoverSnapshot(); updateQuote();
        pollTimer = setInterval(()=>{recoverSnapshot();updateQuote();}, 300000);
      }
    };
    document.addEventListener('visibilitychange', updateVisibility, { signal: domEvents.signal });
    updateVisibility();
    await subscribe('open-settings', openSettings);
    await subscribe('open-all-limits', () => openAllLimits());
    await subscribe('settings-preview', async event => {
      const next = event.payload; const overrides = { accent: next.accent, background: next.background };
      settings = { ...settings, ...next }; await activateTheme(settings.theme); Object.assign(settings, overrides); applySettings();
    });
    await subscribe('taskbar-settings-changed', event => { settings.taskbar = { ...defaultTaskbar, ...event.payload }; applySettings(); });
    await subscribe('refresh-error', event => showToast(event.payload));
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

forecastTimer = setInterval(() => {
  if ($('#providers').querySelector('.forecast-line,[data-forecast-tooltip],[data-pace-mark],.meter-pace-mark,.ring-pace-mark,.pace-delta'))
    draw(currentSnapshot, currentNoData);
}, 60_000);

// Documentation captures can inject synthetic data only in explicit sample mode.
if (new URLSearchParams(location.search).has('sample') && window.__QUOTA_DOCS_FIXTURE__) {
  const fixture = window.__QUOTA_DOCS_FIXTURE__;
  settings = { ...settings, ...normalizeSize(fixture.settings) };
  const overrides = { accent: settings.accent, background: settings.background };
  await activateTheme(settings.theme); Object.assign(settings, overrides); applySettings();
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

if (isSample) window.__AI_USAGE_DEMO__ = { async setWorkArea(monitors,platform='linux') { desktopInfo={...desktopInfo,platform}; placementMonitors=monitors; applySettings(); await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))); }, async setSnapshot(snapshot, noData = false) { draw(snapshot, noData); await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))); }, async setSettings(next) { if ('scale' in next && !('sizePreset' in next) && !('fineTune' in next)) next = normalizeSize(next); settings = {...settings,...next}; const overrides={accent:settings.accent,background:settings.background}; await activateTheme(settings.theme); Object.assign(settings,overrides); applySettings(); await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))); }, async setQuote(data) { quoteData=data; draw(currentSnapshot,currentNoData); await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))); }, themes: await allThemes(), getSettings:()=>structuredClone(settings) };
