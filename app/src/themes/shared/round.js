import { displayProviders, providerDataKey } from '../../display-privacy.js';
import { serviceBadge } from '../../service-status.js';
import { featuredProvider } from '../../provider-layout.js';
import { providerIndex, identityColor, identityPatterns } from './identity.js';
import { escapeHtml as esc, pctOf, resetLabel, resetClockAttribute, severity, shortWindowLabel, providerNames } from '../dot-matrix/render.js';
import { createRenderer } from './render.js';
import { hasMeterData, meterText, providerEmptyState, providerWindow } from './provider-state.js';
import { forecastLine, paceDescription, pacePosition, ringPaceMark, timeToLimit, windowForecast } from './forecast.js';
const renderers = new Map();
// Width, cap and segmentation form a stable signature for each dial theme.
export const dialStyles = {
  system: {width:6, cap:'round'},
  brutalist: {width:12, cap:'butt'},
  'circular-rings': {width:13, cap:'round'},
  'dot-matrix': {width:7, cap:'round', pattern:'.1 3'},
  'retro-lcd': {width:9, cap:'butt', pattern:'1.3 .7'},
  terminal: {width:4, cap:'butt', pattern:'1 1'},
  'frosted-glass': {width:8, cap:'round'},
  'minimal-pace': {width:2, cap:'butt'},
  'compact-strip': {width:5, cap:'square'},
  reactor: {width:9, cap:'butt', pattern:'9 1'},
};
const usage = w => pctOf(w || {});
const label = p => providerNames[p.id] || p.label || p.id || 'Provider';
const balance = p => p.windows?.length ? undefined : (p.meters || []).find(hasMeterData);
function endpoint(w, r) {
  const p = usage(w) ?? 0, level = severity(p);
  if (level === 'normal') return '';
  const color = `var(--severity${({normal:'Normal',warning:'Warning',danger:'Danger'})[level]})`;
  const angle = p / 100 * 2 * Math.PI - Math.PI / 2;
  return `<circle class="dial-status" cx="${170+r*Math.cos(angle)}" cy="${170+r*Math.sin(angle)}" r="${level==='danger'?5:4}" style="fill:${color};stroke:var(--bgWidget);stroke-width:2"/>`;
}
function dialTrack(item, i, context) {
  const {p:provider,w,position} = item, {style,settings,multi,color} = context;
  const r = 151 - i * 17, p = usage(w), index = providerIndex(provider, i);
  const pattern = multi && settings.colorMode === 'mono' ? identityPatterns[index] : style.pattern;
  const dash = pattern ? `stroke-dasharray="${pattern}"` : '';
  return `<defs><mask id="dial-mask-${i}"><circle class="dial-pattern" cx="170" cy="170" r="${r}" pathLength="100" fill="none" stroke="white" stroke-width="${style.width*(settings.colorMode==='vivid'?1.12:1)}" stroke-linecap="${style.cap}" ${dash}/></mask></defs><g transform="rotate(-90 170 170)"><circle mask="url(#dial-mask-${i})" class="dial-track" cx="170" cy="170" r="${r}"/><circle mask="url(#dial-mask-${i})" class="dial-value" style="stroke:${color(provider,w,i)}" data-identity="${index}" data-severity="${severity(p??0)}" cx="170" cy="170" r="${r}" pathLength="100" stroke-dasharray="${p??0} 100"/></g>${endpoint(w,r)}${ringPaceMark(position, 170, r, style.width + 4)}`;
}
function formatPct(w) {
  const v = usage(w);
  return v === null ? '—' : `${w?.estimated ? '~' : ''}${Math.round(v)}%`;
}
function secondaryRowsText(hero) {
  const wins = hero.p.windows || [];
  const others = wins.filter(w => w !== hero.w);
  const standardOnly = others.length <= 1
    && (!others[0] || (others[0].kind === 'weekly' && (!others[0].pool?.id || others[0].pool.id === 'main')));
  if (standardOnly) {
    const weeklyWin = wins.find(w => w.kind === 'weekly');
    return `Weekly ${formatPct(weeklyWin)}`;
  }
  const separateCard = Boolean(hero.p.baseId);
  // The center fits one line; the rings carry the remaining windows.
  return others.slice(0, 1).map(w => `${esc(shortWindowLabel(w, separateCard))} ${formatPct(w)}`).join('');
}
function center(hero, count, limitAt, now, noData, local) {
  if (!hero) {
    const title = count ? 'ALL PROVIDERS' : noData ? 'NO DATA YET' : 'NO ACTIVE PROVIDERS';
    const detail = count ? 'Select a featured provider' : noData ? 'Waiting for first reading' : 'Choose providers in Settings';
    return `<div class="dial-safe"><strong class="dial-number">—</strong><div class="dial-name">${title}</div><small class="dial-reset">${detail}</small></div>`;
  }
  const value = usage(hero.w);
  const empty = ['NOT_INSTALLED', 'AUTH_REQUIRED'].includes(hero.p.state) ? providerEmptyState(hero.p, value !== null) : null;
  if (empty && value === null) {
    return `<div class="dial-safe" title="${esc(empty.detail)}"><strong class="dial-number">—</strong><div class="dial-name">${esc(label(hero.p))}</div><small class="dial-reset">${esc(empty.title)}</small></div>`;
  }
  const credit = balance(hero.p);
  if (credit) {
    return `<div class="dial-safe"><strong class="dial-number dial-balance">${esc(meterText(credit))}</strong><div class="dial-name">${esc(label(hero.p))}</div><small class="dial-weekly">${esc(credit.label || 'Balance')}</small></div>`;
  }
  const line = forecastLine(limitAt(hero.p, hero.w));
  const reset = hero.w?.resets_at;
  return `<div class="dial-safe"><strong class="dial-number">${value === null?'—':`${hero.w?.estimated?'~':''}${Math.round(value)}%`}</strong><div class="dial-name">${esc(label(hero.p))}</div><small class="dial-weekly">${secondaryRowsText(hero)}</small><small class="dial-reset"${resetClockAttribute(reset, now, local)}>${esc(resetLabel(reset, now, local))}</small>${line}</div>`;
}
function quotaTracks(providers, items) {
  if (providers.length !== 1) return items;
  if (balance(providers[0])) return items;
  const wins = providers[0].windows || [];
  if (!wins.length || (wins.length === 2 && wins.some(w => w.kind === 'session') && wins.some(w => w.kind === 'weekly'))) {
    return ['session','weekly'].map(kind => ({p:providers[0],w:wins.find(w => w.kind === kind)}));
  }
  const rank = w => w.kind === 'session' ? 0 : w.kind === 'weekly' ? 1 : 2;
  return [...wins].sort((a, b) => rank(a) - rank(b)).slice(0, 4).map(w => ({p:providers[0],w}));
}
function renderPill(root, snapshot, settings, now, noData) {
  if (!renderers.has(settings.theme)) renderers.set(settings.theme, createRenderer(settings.theme));
  renderers.get(settings.theme)(root, snapshot, { showExtraWindows: settings.showExtraWindows, settings, now, noData });
}
export function renderRound(root, snapshot, settings, now = Date.now(), noData = false) {
  const providers = displayProviders(snapshot?.providers || [], settings);
  if (settings.shape === 'pill') return renderPill(root, snapshot, settings, now, noData);
  const items = providers.map(p => ({p,w:providerWindow(p)}));
  const chosen = featuredProvider(providers, settings);
  const hero = items.find(item => item.p === chosen);
  const limitAt = (p, w) => settings.showForecast !== false ? timeToLimit(w, windowForecast(p, w, now), now) : null;
  const tracks = quotaTracks(providers, items).map(({p,w}) =>
    ({p,w,position:pacePosition(windowForecast(p, w, now), settings),limit:limitAt(p,w)}));
  const color = (p,w,i) => settings.colorMode === 'mono' ? 'var(--textPrimary)' : identityColor(providerIndex(p,i));
  const style = dialStyles[settings.theme] || dialStyles.system;
  const context = {style,settings,multi:providers.length>1,color};
  const core = settings.theme === 'reactor' ? '<div class="reactor-core" aria-hidden="true"></div>' : '';
  const description = tracks.map(({p,w,position,limit}) => balance(p) ? `${label(p)} ${meterText(balance(p))}` : `${label(p)} ${w?.kind || 'quota'} ${w?.estimated?'~':''}${usage(w) ?? 'unknown'}%${paceDescription(position)}${limit ? `, ${limit.label}. ${limit.detail}` : ''}`).join(', ');
  const width = style.width * (settings.colorMode === 'vivid' ? 1.12 : 1);
  const badges = providers.map(p => serviceBadge(p, settings, now, label(p))).join('');
  root.innerHTML = `<div class="dial">${core}<svg class="dial-rings" style="stroke-width:${width};stroke-linecap:${style.cap}" viewBox="0 0 340 340" role="img" aria-label="${esc(description)}">${tracks.map((item,i)=>dialTrack(item,i,context)).join('')}</svg>${providers.length === 1 && balance(providers[0]) ? '' : arcLabels(tracks,color,settings)}${center(hero,providers.length,limitAt,now,noData,settings.localResetTime)}${badges ? `<div class="dial-services">${badges}</div>` : ''}</div>`;
}
// The buttons lie over the rings, and half a mark beside one would look like a flaw.
export function hideCutPaceMarks(widget) {
  const covers = [...widget.querySelectorAll('.header button,.dial-services>*,.quote-toggle,.all-limits-trigger')].map(el => el.getBoundingClientRect());
  for (const mark of widget.querySelectorAll('.dial .ring-pace-mark')) {
    const r = mark.getBoundingClientRect();
    const cut = covers.some(c => r.right > c.left && r.left < c.right && r.bottom > c.top && r.top < c.bottom);
    mark.style.visibility = cut ? 'hidden' : '';
  }
}
const overlap = (a,b) => Math.abs(a.x-b.x)<46 && Math.abs(a.y-b.y)<22;
function validLabel(candidate, placed) {
  if (Math.hypot(Math.abs(candidate.x)+22,Math.abs(candidate.y)+10)>160) return false;
  if (Math.abs(candidate.x)<40 && candidate.y<-105) return false;
  if (Math.abs(candidate.x)<96 && Math.abs(candidate.y)<65) return false;
  return !placed.some(b => overlap(candidate,b));
}
function labelPosition(w, i, placed) {
  const radius = 133 - i * 17, angle = (usage(w) ?? 0)/100*2*Math.PI-Math.PI/2;
  for (let step=0;step<70;step++) {
    const offset = step===0 ? 0 : Math.ceil(step/2)*.12*(step%2?1:-1), a = angle+offset;
    const candidate = {x:radius*Math.cos(a),y:radius*Math.sin(a)};
    if (validLabel(candidate,placed)) return candidate;
  }
  return null;
}
// Move nearby endpoints along their own ring; reserve the center and 8px rim.
function arcLabels(tracks, color, settings) {
  const placed = [];
  return tracks.map(({p,w,limit},i) => {
    const box = labelPosition(w,i,placed);
    if (!box) return '';
    placed.push(box);
    const value = usage(w);
    const title = limit ? `${label(p)} · ${limit.label}. ${limit.detail}` : label(p);
    return `<span class="dial-arc-label" data-provider="${esc(providerDataKey(p.id,i,settings))}"${limit ? ' data-forecast-tooltip' : ''} title="${esc(title)}" style="left:${(170+box.x)/3.4}%;top:${(170+box.y)/3.4}%;--identity:${color(p,w,i)}">${value===null?'—':`${w?.estimated?'~':''}${Math.round(value)}%`}</span>`;
  }).join('');
}
