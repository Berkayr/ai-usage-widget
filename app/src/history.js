import {providerDataKey} from './display-privacy.js';
import {providerIndex} from './themes/shared/identity.js';
import {escapeHtml as esc} from './themes/dot-matrix/render.js';

export const historyDefaults = {historyEnabled:true, historyMode:'card', historyCost:true, historyModels:true, historyHeatmap:true, historyMachines:false, historyPanelOpen:false, historyPanelLayout:'stacked'};
const historyRanges = new Map([[1,['Today','1d']],[7,['7 days','7d']],[30,['30 days','30d']],[90,['3 months','3m']],[180,['6 months','6m']]]);
const maxHistoryDays = 180;
const number = value => Number.isFinite(value) && value > 0 ? value : 0;
const hasTokenCount = value => Number.isFinite(value) && value >= 0;
export function formatTokens(value) {
  const n = number(value);
  return n >= 1e9 ? `${(n/1e9).toFixed(2)}B` : n >= 1e6 ? `${+(n/1e6).toFixed(1)}M` : n >= 1e3 ? `${+(n/1e3).toFixed(1)}K` : String(n);
}
export const formatMoney = value => `$${number(value).toFixed(number(value) >= 100 ? 0 : 2)}`;
export const hasHistory = provider => ['local','account'].includes(provider?.history?.scope) && Array.isArray(provider.history.daily);
const dayKey = d => `${d.getFullYear()}-${String(d.getMonth()+1).padStart(2,'0')}-${String(d.getDate()).padStart(2,'0')}`;
export function historyRenderData(history) {
  if (!history?.computed_at) return history;
  // The hourly chart uses the local date of the calculation.
  return {...history, computed_at: Array.isArray(history.today_hourly) ? dayKey(new Date(history.computed_at)) : undefined};
}
// A cached snapshot computed yesterday must not show its hours under today.
function todayHourly(history, now = new Date()) {
  if (!Array.isArray(history?.today_hourly)) return null;
  const today = dayKey(now);
  if (history.computed_at && dayKey(new Date(history.computed_at)) !== today) return null;
  if (history.missing_days_unknown && (!Array.isArray(history.daily) ||
      !history.daily.some(row => row?.date === today && hasTokenCount(row.tokens)))) return null;
  return history.today_hourly;
}
const namedRows = (rows, key) => Array.isArray(rows) ? rows.filter(row => typeof row?.[key] === 'string' && row[key].trim()) : [];
function visibleMachines(history, enabled) {
  if (enabled !== true) return [];
  const rows = namedRows(history?.machines, 'id');
  return new Set(rows.map(row => row.id)).size >= 2 ? rows : [];
}
export const splitMachines = (history, enabled) => visibleMachines(history, enabled).length > 0;
function dailyEntries(history) {
  const entries = new Map();
  for (const row of Array.isArray(history?.daily) ? history.daily : []) {
    if (typeof row?.date !== 'string') continue;
    if (hasTokenCount(row.tokens) || row.tokens === null) entries.set(row.date, row);
    else if (!entries.has(row.date)) entries.set(row.date, {tokens:null});
  }
  return entries;
}
export function dailySeries(history, days = 30, now = new Date()) {
  const end = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 12);
  const entries = dailyEntries(history);
  return Array.from({length:days}, (_,i)=>{
    const date = new Date(end); date.setDate(date.getDate() - days + i + 1);
    const key = dayKey(date);
    return dailyRow(history,key,entries.get(key));
  });
}
function dailyRow(history, date, entry) {
  const missing = history?.scope === 'account' || history?.missing_days_unknown;
  return {date, tokens:missing ? null : 0, ...entry};
}
const sum = rows => rows.reduce((total,row)=>total + number(row.tokens),0);
const partial = rows => rows.some(row=>row.tokens == null || row.partial);
const totalLabel = (rows, format = formatTokens) => rows.every(row=>row.tokens == null) ? 'No data' :
  `${format(sum(rows))}${partial(rows) ? ' · partial' : ''}`;
function statValue(label) {
  const [value, note] = label.split(' · ');
  return `${value}${note ? ` <small class="history-stat-note">${note}</small>` : ''}`;
}
const todayLabel = (history, rows) => {
  if (rows[0]?.source === 'local') return `${formatTokens(sum(rows))} · local only`;
  if (rows[0]?.tokens == null) return history.local ? 'No local records today' :
    history.scope === 'account' ? 'No data yet today' : 'No data';
  return totalLabel(rows);
};

export function aggregateHistory(providers, days = 30, now = new Date()) {
  const tools = providers.filter(hasHistory);
  const series = tools.map(p=>dailySeries(p.history,days,now));
  const combined={scope:'all', tools, daily:dailySeries({scope:'local'},days,now).map((row,i)=>({
    ...row, tokens:series.every(rows=>rows[i].tokens == null) ? null : series.reduce((n,rows)=>n+number(rows[i].tokens),0),
    partial:series.some(rows=>partial([rows[i]])),
    by_provider:Object.fromEntries(tools.map((p,j)=>[p.id,number(series[j][i].tokens)]))
  }))};
  if (tools.some(p=>todayHourly(p.history,now))) {
    combined.today_hourly=Array.from({length:24},(_,hour)=>tools.reduce((total,p)=>
      total+number(todayHourly(p.history,now)?.[hour]),0));
  }
  return combined;
}

export function hourlyBars(history, now = new Date()) {
  const hourly=todayHourly(history,now);
  if (!hourly) return '<p class="history-note">Hourly data unavailable</p>';
  const rows=hourly.slice(0,now.getHours()+1), max=Math.max(1,...rows.map(number));
  return `<div class="history-bars" role="img" aria-label="Today by local hour">${rows.map((v,h)=>`<div class="history-bar" title="${String(h).padStart(2,'0')}:00 · ${formatTokens(v)}" style="height:${100*number(v)/max}%"><i style="flex:1;--history-series:var(--history-identity,var(--history-accent))"></i></div>`).join('')}</div><div class="history-axis"><span>00:00</span><span>${String(now.getHours()).padStart(2,'0')}:00</span></div>`;
}
export function allHourlyBars(history, now = new Date()) {
  const tools=history.tools.filter(p=>todayHourly(p.history,now));
  const hours=Array.from({length:now.getHours()+1},(_,hour)=>tools.map(p=>number(todayHourly(p.history,now)[hour])));
  const max=Math.max(1,...hours.map(values=>values.reduce((a,b)=>a+b,0)));
  return `<div class="history-bars" role="img" aria-label="Today by local hour">${hours.map((values,hour)=>{
    const total=values.reduce((a,b)=>a+b,0);
    return `<div class="history-bar" title="${String(hour).padStart(2,'0')}:00 · ${formatTokens(total)}" style="height:${100*total/max}%">${values.map((value,i)=>`<i style="flex:${value};--history-series:${color(providerIndex(tools[i],i))}"></i>`).join('')}</div>`;
  }).join('')}</div><div class="history-axis"><span>00:00</span><span>${String(now.getHours()).padStart(2,'0')}:00</span></div>`;
}
function combinedLine(history, now = new Date()) {
  const rows=dailySeries(history,7,now);
  return `All tools · Today ${totalLabel(rows.slice(-1))} · 7d ${totalLabel(rows)}`;
}
const color = i => `var(--history-provider-${i % 12},var(--history-accent))`;
export function bars(history, days, machines = false, now, selectable = false) {
  const rows = dailySeries(history,days,now), max = Math.max(1,...rows.map(r=>number(r.tokens)));
  const tools=history.tools || [];
  const ids = tools.length ? tools.map(p=>p.id) : visibleMachines(history,machines).map(m=>m.id);
  const chartLabel = `Daily tokens for the last ${days} days` +
    (selectable ? '. Use Left and Right arrow keys, Home or End to select a day.' : '');
  const missing = selectable ? [] : rows.filter(row=>row.tokens == null);
  const slotTag = selectable ? 'button' : 'div';
  const fillTag = selectable ? 'span' : 'div';
  return `<div class="history-bars history-days${days > 30 ? ' history-bars-dense' : ''}${selectable ? ' history-day-chart' : ''}" role="${selectable ? 'group' : 'img'}" aria-label="${chartLabel}${missing.length ? '; No data: '+missing.map(row=>row.date).join(', ') : ''}">${rows.map(row=>{
    const date = esc(row.date);
    const label = row.tokens == null ? 'No data' : formatTokens(row.tokens) +
      (row.source === 'local' ? ' · local only' : row.partial ? ' · partial' : '');
    const title = `${date} · ${label}`;
    const slot = `<${slotTag}${selectable ? ' type="button"' : ''} class="history-bar"${selectable ? ` data-day="${date}"` : ''} title="${title}" aria-label="${title}"${selectable ? ` aria-pressed="false" tabindex="${row === rows.at(-1) ? 0 : -1}"` : ''}>`;
    if (row.tokens == null) return `${slot}</${slotTag}>`;

    const values = ids.length ? ids.map(id=>number((tools.length ? row.by_provider : row.by_machine)?.[id])) : [number(row.tokens)];
    const rest = Math.max(0,number(row.tokens)-values.reduce((a,b)=>a+b,0));
    if (ids.length && rest) values.push(rest);
    const height = 100*number(row.tokens)/max;
    const segments = values.map((v,i)=>`<i style="flex:${v};--history-series:${ids.length ? color(tools.length ? providerIndex(tools[i],i) : i) : 'var(--history-identity,var(--history-accent))'}"></i>`).join('');
    return `${slot}<${fillTag} class="history-bar-fill"${selectable ? ' aria-hidden="true"' : ''} style="height:${height}%">${segments}</${fillTag}></${slotTag}>`;
  }).join('')}</div><div class="history-axis"><span>${rows[0].date.slice(5)}</span><span>${rows.at(-1).date.slice(5)}</span></div>`;
}
export function dayDetails(tools, date) {
  const rows = tools.map(({history})=>dailyRow(history,date,dailyEntries(history).get(date)));
  const format = value => `${value.toLocaleString('en-US')} ${value === 1 ? 'token' : 'tokens'}`;
  const sources = rows.map((row,i)=>rowScope(tools[i].history?.scope,row));
  const mixed = sources.includes('local') && sources.includes('account');
  return `<h3>Day details · <time datetime="${esc(date)}">${esc(date)}</time></h3><p class="history-day-total">Total · ${totalLabel(rows,format)}</p>${
    mixed ? '<p class="history-day-mixed">Total mixes account-wide and local counts.</p>' : ''}<dl>${tools.map((tool,i)=>{
    const source = {local:'Local logs', account:'Account-wide'}[sources[i]];
    return `<div><dt>${esc(tool.label || tool.id)}</dt><dd>${totalLabel([rows[i]],format)}</dd>${
      source ? `<dd class="history-day-source">${source}</dd>` : ''}</div>`;
  }).join('')}</dl>`;
}

function bindDayDetails(body, tools, state, active) {
  const chart = body.querySelector('.history-day-chart');
  if (!chart) return;
  const days = [...chart.querySelectorAll('button')];
  const details = body.querySelector('.history-day-details');
  const summary = details.querySelector('.history-day-summary');
  const previous = details.querySelector('[data-day-step="-1"]');
  const next = details.querySelector('[data-day-step="1"]');
  let selected = -1;
  let tabStop = days.at(-1);
  const select = index => {
    if (index === selected || index < 0 || index >= days.length) return;
    tabStop.tabIndex = -1;
    days[selected]?.setAttribute('aria-pressed','false');
    selected = index;
    tabStop = days[index];
    tabStop.tabIndex = 0;
    tabStop.setAttribute('aria-pressed','true');
    state.day = tabStop.dataset.day;
    details.hidden = false;
    summary.innerHTML = dayDetails(tools,state.day);
    previous.disabled = index === 0;
    next.disabled = index === days.length - 1;
  };
  const move = (step, button, other) => {
    const focused = document.activeElement === button;
    select(selected + step);
    if (focused && button.disabled) other.focus();
  };
  select(days.findIndex(day=>day.dataset.day === state.day));
  chart.onclick = event => select(days.indexOf(event.target.closest('button')));
  chart.onkeydown = event => {
    const index = days.indexOf(event.target);
    if (index < 0) return;
    const target = {ArrowLeft:index - 1, ArrowRight:index + 1, Home:0, End:days.length - 1}[event.key];
    if (!Number.isInteger(target)) return;
    event.preventDefault();
    if (target >= 0 && target < days.length) {
      select(target);
      days[target].focus();
    }
  };
  previous.onclick = () => move(-1,previous,next);
  next.onclick = () => move(1,next,previous);
  if (active?.dataset.day) tabStop.focus({preventScroll:true});
  if (!details.hidden && active?.dataset.dayStep) {
    const button = active.dataset.dayStep === '-1' ? previous : next;
    (button.disabled ? tabStop : button).focus({preventScroll:true});
  }
}
function priceCoverage(rows) {
  return rows.some(d=>number(d.unpriced_tokens)>0) ? ' · priced tokens only'
    : rows.some(d=>(number(d.tokens)>0 || Number.isFinite(d.cost)) && d.unpriced_tokens !== 0)
      ? ' · coverage unknown' : '';
}
function price(rows, history) {
  if (!rows.some(d=>Number.isFinite(d.cost))) return '';
  const value = rows.reduce((sum,d)=>sum+number(d.cost),0);
  return `<p class="history-price" title="Estimated API price equivalent, not your actual bill. Prices as of ${esc(history.prices_as_of || 'unknown')}; unpriced tokens may be excluded.">≈ ${formatMoney(value)} at API prices${priceCoverage(rows)}</p>`;
}
const noPrice = ' · API price unavailable';
const hasPrices = (history, rows) => Boolean(history.prices_as_of) || rows.some(row=>Number.isFinite(row.cost));
const modelPrice = model => Number.isFinite(model.cost) ? ` · ≈ ${formatMoney(model.cost)}`
  : number(model.tokens)>0 ? noPrice : '';
// Gemini history has no price table (cost is null), so only the source label differs from Claude's.
const localLabel = history => ({
  'antigravity-cli-logs': 'Antigravity CLI logs',
  'codex-session-logs': 'Codex session logs',
})[history.source] || 'Claude Code logs';
const quotaPercent = value => Number.isFinite(value) ? `${+value.toFixed(1)}%` : 'No data';
const streakDays = days => `${days} ${days === 1 ? 'day' : 'days'}`;

export function quotaSummary(summary, now = new Date(), providerId = '') {
  if (summary?.as_of !== dayKey(now) || !Array.isArray(summary.daily_peaks)) return '';
  const peak = summary.peak;
  const cards = [
    ['14d avg', quotaPercent(summary.average)],
    ['14d peak', peak ? `${quotaPercent(peak.used_percent)} <time datetime="${esc(peak.date)}">${esc(peak.date)}</time>` : 'No data'],
    ['Today', quotaPercent(summary.today)],
    ['Streak', streakDays(summary.current_streak)],
    ['180d best', streakDays(summary.best_streak)]
  ];
  const measuredDays = count => Number.isInteger(count) && count > 0 && count <= 7
    ? ` (${count} measured ${count === 1 ? 'day' : 'days'})` : '';
  let change = '';
  // Compare only weekdays measured in both weeks; daily_peaks runs back from today.
  const pairs = summary.daily_peaks.slice(0, (now.getDay() + 6) % 7 + 1)
    .map((row, i) => [row.used_percent, summary.daily_peaks[i + 7]?.used_percent])
    .filter(pair => pair.every(Number.isFinite));
  if (pairs.length) {
    const delta = pairs.reduce((sum, [current, previous]) => sum + current - previous, 0) / pairs.length;
    const points = +Math.abs(delta).toFixed(1);
    change = points
      ? ` · <span aria-label="${points} percentage points ${delta > 0 ? 'higher' : 'lower'} than on the same days last week">${delta > 0 ? '↑' : '↓'}${points} pp vs same days last week</span>`
      : ' · Same as the same days last week';
    change += ` (${streakDays(pairs.length)})`;
  }
  return `<section class="history-quota" aria-label="Quota usage summary" data-quota-provider="${esc(providerId)}">
    <dl class="history-quota-cards">${cards.map(([label, value]) => `<div><dt>${label}</dt><dd>${value}</dd></div>`).join('')}</dl>
    <p class="history-quota-week" title="Average of the highest percentage each day across this provider’s quota windows">Average daily peak this week ${quotaPercent(summary.this_week)}${Number.isFinite(summary.this_week) ? measuredDays(summary.this_week_days) : ''}${change}</p>
    <h3>Daily peaks</h3>
    <ul class="history-quota-peaks" aria-label="Daily peaks, oldest first. Use left and right arrows to browse days.">${[...summary.daily_peaks].reverse().map((row, i) => {
      const value = quotaPercent(row.used_percent);
      const height = Number.isFinite(row.used_percent) ? Math.max(0, Math.min(100, row.used_percent)) : 0;
      const label = `${row.date}: ${value}`;
      const marker = value === 'No data' ? 'history-quota-peak-empty' : row.used_percent === 0 ? 'history-quota-peak-zero' : '';
      return `<li title="${esc(label)}" data-quota-day="${esc(row.date)}" tabindex="${i === summary.daily_peaks.length - 1 ? 0 : -1}"><span class="sr-only">${esc(label)}</span><i aria-hidden="true"${marker ? ` class="${marker}"` : ''} style="height:${height}%"></i></li>`;
    }).join('')}</ul>
    <div class="history-quota-axis"><span>${esc(summary.daily_peaks.at(-1)?.date || '')}</span><span>${esc(summary.daily_peaks[0]?.date || '')}</span></div>
    <p class="history-quota-selection" aria-hidden="true"></p>
  </section>`;
}

export function focusedQuotaPeak(widget) {
  const peak = document.activeElement?.closest('[data-quota-day]');
  if (!peak || !widget.contains(peak)) return null;
  return {provider:peak.closest('.history-quota').dataset.quotaProvider, day:peak.dataset.quotaDay};
}

function bindQuotaPeaks(container, focused) {
  for (const section of container.querySelectorAll('.history-quota')) {
    const list = section.querySelector('.history-quota-peaks');
    const label = section.querySelector('.history-quota-selection');
    const days = [...list.children];
    if (!days.length) continue;
    let active = days.at(-1);
    list.addEventListener('focusin', event => {
      if (!days.includes(event.target)) return;
      active.tabIndex = -1;
      active = event.target;
      active.tabIndex = 0;
      label.textContent = active.title;
    });
    list.onkeydown = event => {
      if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      const current = days.indexOf(event.target);
      if (current < 0) return;
      const next = {ArrowLeft:current - 1, ArrowRight:current + 1, Home:0, End:days.length - 1}[event.key];
      if (!Number.isInteger(next)) return;
      event.preventDefault();
      days[Math.max(0, Math.min(next, days.length - 1))].focus();
    };
    if (focused && focused.provider === section.dataset.quotaProvider) {
      (days.find(day => day.dataset.quotaDay === focused.day) || active).focus({preventScroll:true});
    }
  }
}

function providerDetails(provider, settings, days, panel, now) {
  const tokenHistory = hasHistory(provider) || provider.history?.scope === 'all';
  return quotaSummary(provider.quota_history, now, provider.id) +
    (tokenHistory ? details(provider.history, settings, days, panel, now) : '');
}

function rowScope(scope, row) {
  if (!hasTokenCount(row.tokens)) return null;
  return scope === 'local' || row.source === 'local' ? 'local' : scope === 'account' ? 'account' : null;
}
export function combinedDailyScope(series) {
  let local = false, account = false;
  for (const {scope, rows} of series) {
    for (const row of rows) {
      const source = rowScope(scope,row);
      if (source === 'local') local = true;
      else if (source === 'account') account = true;
      if (local && account) return 'Local + account';
    }
  }
  return local ? 'Local' : account ? 'Account' : 'No data';
}

function details(history, settings, days, panel, now) {
  const rows = dailySeries(history,Math.max(days,30),now);
  const today=rows.slice(-1);
  const dayTotal=todayLabel(history,today);
  const rangeTotals=[['7d',rows.slice(-7)],['30d',rows.slice(-30)]];
  if (days > 30) rangeTotals.push([historyRanges.get(days)?.[0],rows]);
  const selectable = panel && days > 1 && Boolean(history.tools);
  const hourlyChart = days === 1 && todayHourly(history,now);
  let chart, machineChart = false;
  if (hourlyChart && history.tools) chart=allHourlyBars(history,now);
  else if (hourlyChart) chart=hourlyBars(history,now);
  else if (days === 1 && (history.local || history.scope === 'account')) {
    chart=`<p class="history-today">${today[0].tokens == null ? dayTotal : formatTokens(sum(today))+' tokens today'}</p>`;
  } else if (days === 1 && history.scope === 'local') chart=hourlyBars(history,now);
  else {
    chart=bars(history,days,settings.historyMachines,now,selectable);
    machineChart = !history.tools;
  }
  if (hourlyChart) {
    const accountTotals = history.tools?.some(p=>p.history.scope === 'account');
    chart = '<p class="history-note">Hourly chart · local logs only' +
      (accountTotals ? '. Daily totals may include account-wide usage.' : '') + '</p>' + chart;
  }
  if (selectable) chart += `<div class="history-day-details" hidden>
    <div class="history-day-summary" aria-live="polite"></div>
    <div class="history-day-nav">
      <button type="button" data-day-step="-1">Previous day</button>
      <button type="button" data-day-step="1">Next day</button>
    </div>
  </div>`;
  const toolSeries = (history.tools ?? []).map(({history: toolHistory}) => ({
    scope:toolHistory.scope, rows:dailySeries(toolHistory,days,now)
  }));
  const scope = history.scope === 'all' ? `Selected days · ${combinedDailyScope(toolSeries)}` :
    history.scope === 'local' ? localLabel(history) + ' · LOCAL' :
    history.local ? 'All devices · ACCOUNT with local fallback' : 'All devices · ACCOUNT';
  let html = `<div class="history-scope">${scope}</div><div class="history-kpis"><span>Today<b>${statValue(dayTotal)}</b></span>${rangeTotals.map(([label,data])=>`<span>${label}<b>${statValue(totalLabel(data))}</b></span>`).join('')}</div>${chart}`;
  if (history.tools) html += `<div class="history-legend">${history.tools.map((p,i)=>{
    const label=esc(p.label || p.id), providerRows=toolSeries[i].rows;
    const value=days === 1 ? todayLabel(p.history,providerRows) : totalLabel(providerRows);
    const noHourly = hourlyChart && !todayHourly(p.history,now);
    return `<span${noHourly ? ' class="history-no-hourly"' : ''} style="--history-series:${color(providerIndex(p,i))}">${label} · ${value}${noHourly ? ' · no hourly data' : ''}</span>`;
  }).join('')}</div>`;
  const selectedRows = rows.slice(-days);
  if (settings.historyCost && history.scope === 'local') html += price(selectedRows,history);
  const machines = visibleMachines(history,settings.historyMachines);
  if (machineChart && machines.length) {
    html += `<p class="history-note">Recorded tokens in chart range</p><div class="history-legend">${machines.map((m,i)=>{
      const tokens = selectedRows.reduce((total,row)=>total + (row.tokens == null ? 0 : number(row.by_machine?.[m.id])),0);
      return `<span style="--history-series:${color(i)}">${esc(m.id)} · ${formatTokens(tokens)}</span>`;
    }).join('')}</div>`;
  }
  const models = settings.historyModels ? namedRows(history.models, 'model') : [];
  if (models.length) {
    const total = Math.max(1,sum(models));
    const showPrices = settings.historyCost && hasPrices(history,models);
    html += `<h3>Models · all available history</h3><div class="history-model-bar">${models.map((m,i)=>`<i style="flex:${number(m.tokens)};--history-series:${color(i)}"></i>`).join('')}</div><div class="history-legend">${models.map((m,i)=>`<span style="--history-series:${color(i)}">${esc(m.model)} ${Math.round(number(m.tokens)/total*100)}%${showPrices ? modelPrice(m) : ''}</span>`).join('')}</div>`;
  }
  if (panel && settings.historyHeatmap && history.scope === 'local' && Array.isArray(history.heatmap)) {
    const max = Math.max(1,...history.heatmap.flat().map(number));
    html += '<h3>Activity · all available history</h3><div class="history-heat"><span aria-hidden="true"></span><div class="history-hours">' +
      [0,6,12,18].map(hour => `<span style="grid-column:${hour + 1}">${String(hour).padStart(2,'0')}</span>`).join('') + '</div>';
    ['Mon','Tue','Wed','Thu','Fri','Sat','Sun'].forEach((day,d)=>{
      html += `<span class="history-weekday">${day}</span>${Array.from({length:24},(_,h)=>{const value = number(history.heatmap[d]?.[h]); return `<i title="${day} ${h}:00 · ${formatTokens(value)}" style="opacity:${.12+.88*Math.sqrt(value/max)}"></i>`;}).join('')}`;
    });
    html += '</div>';
  }
  if (panel && machines.length) {
    const showPrices = settings.historyCost && hasPrices(history,machines);
    html += `<h3>Computers · all available history</h3>${machines.map(m=>{
      let estimate = '';
      if (showPrices && Number.isFinite(m.cost)) estimate = ` · ≈ ${formatMoney(m.cost)} at API prices${priceCoverage([m])}`;
      else if (showPrices && number(m.tokens)>0) estimate = noPrice;
      return `<p>${esc(m.id)} · ${formatTokens(m.tokens)}${estimate}</p>`;
    }).join('')}`;
  }
  if (history.local && history.scope === 'account') html += '<p class="history-note">When an account total is missing, Codex session logs supply this computer’s recorded tokens.</p>';
  else if (history.scope === 'account') html += '<p class="history-note">Account totals only. Model, computer and activity breakdowns are unavailable.</p>';
  return html;
}
export function historyGeometry(baseWidth, availableWidth, scale = 100) {
  const available = Math.max(1, availableWidth);
  const panel = Math.min(360 * scale / 100, available / 2);
  return {panel, width: Math.min(baseWidth, available - panel) + panel};
}
export function panelOnLeft(settings) {
  return settings.position === 'Free' ? (settings.placement?.xRatio ?? settings.placement?.x_ratio ?? 1) >= .5 : !settings.position?.endsWith('left');
}
export function fitHistoryPanel(root) {
  const panel = root.closest('.widget').querySelector('.history-panel');
  if (!panel) return;
  const heading = root.querySelector('.provider-card h2');
  const label = root.querySelector('.provider-card .window-top>span');
  if (heading) {
    const headingSize = parseFloat(getComputedStyle(heading).fontSize);
    const labelSize = label ? parseFloat(getComputedStyle(label).fontSize) : headingSize;
    panel.style.setProperty('--history-label-size', `${Math.min(labelSize, headingSize)}px`);
  }
  const controls = panel.querySelector('.history-controls');
  const buttons = controls.querySelectorAll('button');
  buttons.forEach(button => { if (button.textContent !== button.title) button.textContent = button.title; });
  if (controls.scrollWidth > controls.clientWidth) {
    buttons.forEach(button => { button.textContent = button.dataset.compactLabel; });
  }
}
// Privacy-mode DOM keys can be positional. Keep focus identity out of the DOM.
const historyCardProviders = new WeakMap();

export function rememberHistoryCardFocus(root) {
  const active = document.activeElement;
  const id = historyCardProviders.get(active);
  if (id === undefined || !root.contains(active)) return;
  return () => {
    if (active.isConnected || document.activeElement !== document.body) return;
    [...root.querySelectorAll('.provider-card')].find(card => historyCardProviders.get(card) === id)
      ?.focus({preventScroll:true});
  };
}

export function mountHistory(widget, root, providers, value, state, redraw, saveOpen, now = new Date(), scopeProviders = providers, panelLayout, quotaFocus = focusedQuotaPeak(widget)) {
  const settings = {...historyDefaults,...value};
  // Panel and aggregate totals use the unpaged list while card mapping uses the current page.
  const today = dayKey(now);
  const canShowHistory = p => hasHistory(p) ||
    (settings.historyMode !== 'under' && p?.quota_history?.as_of === today);
  const available = (scopeProviders ?? providers).filter(canShowHistory);
  const tokenProviders = available.filter(hasHistory);
  const enabled = settings.historyEnabled && available.length > 0;
  const {historyPanelOpen: open, ...panelSettings} = settings;
  const days = state.days || 30;
  const left = panelOnLeft(settings);
  widget.classList.toggle('history-left', left);
  const disclosure = enabled && settings.historyMode === 'panel';
  widget.classList.toggle('has-history-toggle', disclosure);
  if (disclosure) {
    let button = widget.querySelector('.history-toggle');
    if (!button) {
      button = document.createElement('button');
      button.className = 'history-toggle';
      button.type = 'button';
      widget.querySelector('#gear').before(button);
    }
    button.onclick = () => saveOpen(button.getAttribute('aria-expanded') !== 'true');
    let key;
    const panelKey = () => key ??= JSON.stringify([panelSettings, panelLayout,
      days, state.provider, available.map(p => [p.id, p.baseId, p.label, historyRenderData(p.history), p.quota_history]),
    ]);
    if (state.panel && (state.panelButton !== button || state.panelKey !== panelKey())) state.panel = undefined;
    state.panelButton = button;
    state.setPanelOpen = (next, panelNow = now) => {
      const oldPanel = widget.querySelector('.history-panel');
      if (!next && oldPanel) {
        // Read the scroll offset before changing the panel's containing box.
        state.panelScrollTop = oldPanel.querySelector('.history-body').scrollTop;
        delete oldPanel.dataset.enter;
        oldPanel.remove();
      }
      updateHistoryToggle(button, left, next);
      widget.classList.toggle('has-history-panel', next);
      if (!next) return false;
      const day = dayKey(panelNow);
      const hour = days === 1 ? panelNow.getHours() : null;
      if (!state.panel || state.panelDay !== day || state.panelHour !== hour) {
        state.panelKey = panelKey();
        state.panelDay = day;
        state.panelHour = hour;
        state.panel = buildHistoryPanel(widget, settings, state, redraw, panelNow, available, tokenProviders, oldPanel);
      } else if (state.panel !== oldPanel) {
        widget.append(state.panel);
        if (state.panelScrollTop) state.panel.querySelector('.history-body').scrollTop = state.panelScrollTop;
      }
      return true;
    };
    widget.querySelector(':scope > .history-total')?.remove();
    return state.setPanelOpen(Boolean(open));
  }
  state.panel = state.panelButton = state.setPanelOpen = state.panelScrollTop = undefined;
  widget.querySelectorAll('.history-panel, .history-toggle, :scope > .history-total').forEach(el=>el.remove());
  widget.classList.toggle('has-history-panel', false);
  if (!enabled) return false;
  const showTotals = settings.historyMode === 'under' || state.open;
  const combined = showTotals && tokenProviders.length >= 2
    ? aggregateHistory(tokenProviders,7,now) : null;
  if (combined) {
    const line=document.createElement('div');line.innerHTML=combinedLine(combined,now);line.className='history-total';widget.insertBefore(line,root);
  }
  root.querySelectorAll('.provider-card').forEach((card,i)=>{
    const provider = providers[i]; if (!canShowHistory(provider)) return;
    const section = document.createElement('section'); section.className='usage-history';
    section.setAttribute('style', `--history-identity:${color(providerIndex(provider, i))}`);
    if (settings.historyMode === 'under') {
      const rows = dailySeries(provider.history,14,now);
      section.classList.add('history-mini');
      section.innerHTML = `${bars(provider.history,14,false,now)}<div class="history-mini-label">Today ${todayLabel(provider.history,rows.slice(-1))} · 7d ${totalLabel(rows.slice(-7))} <b>${esc(provider.history.scope.toUpperCase())}</b></div>`;
    } else {
      const open = state.open === provider.id;
      card.tabIndex=0; card.setAttribute('role','button'); card.setAttribute('aria-expanded',String(open));
      card.setAttribute('aria-label',`${provider.label || provider.id} usage history`);
      const hint=document.createElement('span'); hint.className='history-card-hint'; hint.textContent=open?'▴ Hide history':hasHistory(provider)?'▾ 30d history':'▾ Quota history'; card.append(hint);
      const key = providerDataKey(provider.id, i, settings);
      card.dataset.historyProvider=key;
      historyCardProviders.set(card, provider.id);
      const toggle=()=>{state.open=open?null:provider.id; redraw(); requestAnimationFrame(()=>[...root.querySelectorAll('.provider-card')].find(c=>c.dataset.historyProvider===key)?.focus());};
      card.onclick=e=>{if (!e.target.closest('button,a,input,select,[data-quota-day]')) toggle();};
      card.onkeydown=e=>{if(e.target===card && ['Enter',' '].includes(e.key)){e.preventDefault();toggle();}};
      if (!open) return;
      section.innerHTML=providerDetails(provider,settings,30,false,now);
    }
    card.append(section);
  });
  bindQuotaPeaks(root, quotaFocus);
  return false;
}

export function updateHistoryToggle(button, left, open) {
  const arrow = (left !== open) ? '‹' : '›';
  if (button.textContent !== arrow) button.textContent = arrow;
  if (button.getAttribute('aria-expanded') === String(open)) return;
  button.setAttribute('aria-label', open ? 'Close usage history' : 'Open usage history');
  button.setAttribute('aria-expanded', String(open));
}

function buildHistoryPanel(widget, settings, state, redraw, now, available, tokenProviders, oldPanel) {
  const days = state.days || 30;
  const combined = tokenProviders.length >= 2 ? aggregateHistory(tokenProviders,maxHistoryDays,now) : null;
  const oldChart = oldPanel?.querySelector('.history-day-chart');
  const oldBody = oldPanel?.querySelector('.history-body');
  const focused = document.activeElement;
  const activeControl = focused && oldPanel?.querySelector('.history-controls')?.contains(focused) ? focused : null;
  const active = oldChart && oldBody.contains(focused) ? focused : null;
  const quotaFocus = focused && oldPanel?.contains(focused) ? focusedQuotaPeak(widget) : null;
  const panel=document.createElement('aside'); panel.className='history-panel'; panel.setAttribute('aria-label','Usage history');
  const controls=document.createElement('div'); controls.className='history-controls';
  const stacked=settings.historyPanelLayout !== 'single';
  const select=document.createElement('select'); select.setAttribute('aria-label','History provider');
  if (combined) select.add(new Option('All tools','all'));
  const choices = new Map(available.map((p, i) => [providerDataKey(p.id, i, settings), p]));
  if (combined) choices.set('all', {id:'all',history:combined});
  for (const [key, p] of choices) {
    if (key !== 'all') select.add(new Option(p.label || p.id, key));
  }
  const provider = available.find(p => p.id === state.provider) || choices.get('all') || available[0];
  select.value = [...choices].find(([, p]) => p === provider)[0];
  select.onchange = () => { state.provider = choices.get(select.value)?.id; redraw(); };
  if (!stacked) controls.append(select);
  const hasTokenChart = stacked ? tokenProviders.length > 0 : provider.id === 'all' || hasHistory(provider);
  if (hasTokenChart) for (const [rangeDays, [label, compactLabel]] of historyRanges) {
    const button = document.createElement('button');
    button.textContent = button.title = label;
    button.dataset.compactLabel = compactLabel;
    button.setAttribute('aria-pressed', String(days === rangeDays));
    button.onclick = () => {
      if (rangeDays === (state.days || 30)) return;
      state.days = rangeDays;
      redraw();
    };
    controls.append(button);
  }
  panel.append(controls);
  const body=document.createElement('div'); body.className='history-body';
  const allHistory = stacked && tokenProviders.length ? (combined || aggregateHistory(tokenProviders,maxHistoryDays,now)) : combined;
  if (stacked) {
    const sections=allHistory ? [{id:'all',label:'All tools',history:allHistory},...available] : available;
    body.innerHTML=sections.map((p,i)=>`<section class="history-section" data-history-provider="${esc(p.id === 'all' ? p.id : providerDataKey(p.id,i,settings))}" style="--history-identity:${color(providerIndex(p,Math.max(0,i-1)))}"><h2>${esc(p.label || p.id)}</h2>${providerDetails(p,settings,days,true,now)}</section>`).join('');
  } else {
    if (provider.id !== 'all') {
      body.setAttribute('style', `--history-identity:${color(providerIndex(provider, available.indexOf(provider)))}`);
    }
    body.innerHTML=providerDetails(provider,settings,days,true,now);
  }
  panel.append(body);
  const scrollTop = oldBody && (!oldChart || (oldChart.children.length === days && body.querySelector('.history-day-chart'))) ? oldBody.scrollTop : 0;
  oldPanel?.remove();
  widget.append(panel);
  bindQuotaPeaks(body, quotaFocus);
  bindDayDetails(body, allHistory?.tools, state, active);
  if (activeControl) {
    const nextControl = activeControl.matches('select') ? controls.querySelector('select')
      : [...controls.querySelectorAll('button')].find(button => button.title === activeControl.title);
    nextControl?.focus({preventScroll:true});
  }
  if (scrollTop) body.scrollTop = scrollTop;
  return panel;
}
