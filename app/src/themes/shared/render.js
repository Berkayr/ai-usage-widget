import { displayProviders } from '../../display-privacy.js';
import { serviceBadge } from '../../service-status.js';
import { providerLogo } from '../../icons/provider-logos.js';
import { expiryCountdown, expiryLevel, nextExpiryLevelChange, normalizeLimitVisibility, resetCreditExpiryList, resetCreditKey, resetCreditMeter, soonestResetCreditExpiry } from '../../limits.js';
import { providerEmptyState, hasMeterData } from './provider-state.js';
import { escapeHtml as esc, safeState } from './safety.js';
import { severity, resetLabel, resetClockAttribute, pctOf, shortWindowLabel, hiddenStates, providerNames, dotCount, dots } from '../dot-matrix/render.js';
import { forecastLine, paceDelta, paceDescription, pacePosition, paceSegment, ringPaceMark, timeToLimit, windowForecast } from './forecast.js';
import { creditClockLabel } from '../../widget-clock.js';

function meter(window, type, position) {
  const pct = pctOf(window);
  const level = pct === null ? 'unknown' : severity(pct);
  const style = `--used:${pct ?? 0}%;--level:var(--severity${level === 'warning' ? 'Warning' : level === 'danger' ? 'Danger' : 'Normal'})`;
  const label = pct === null ? 'Usage unknown' : `${Math.round(pct)}% used${paceDescription(position)}`;
  if (type === 'dot-matrix') return dots(pct, window, undefined, position);
  if (type === 'system') return `<div class="meter ${pct === null ? 'unknown' : ''}" data-severity="${level}" style="${style}" role="img" aria-label="${label}"><i></i>${position === null ? '' : `<em class="meter-pace-mark" style="--pace-position:${position}%"></em>`}</div>`;
  const count = dotCount(), active = pct === null ? 0 : Math.round(pct * count / 100);
  const marker = paceSegment(position, count);
  const paceMark = position === null ? '' : ` data-pace-mark style="--pace-position:${position}%"`;
  return `<div class="segments ${esc(type)} ${pct === null ? 'unknown' : ''}" style="${style}" role="img" aria-label="${label}">${Array.from({length: count}, (_,i) => `<i class="${i < active ? `on ${pct >= 50 && i >= Math.floor(count / 2) - 1 ? 'threshold' : ''}` : ''}"${i === marker ? paceMark : ''}></i>`).join('')}</div>`;
}
function row(window, type, { separateCard, shape, forecast, now, settings }) {
  const pct = pctOf(window), local = settings.localResetTime === true;
  const text = shape === 'pill'
    ? (!separateCard && window?.pool?.id && window.pool.id !== 'main' ? shortWindowLabel(window, false) : ({session:'5h',weekly:'W'}[window.kind] || shortWindowLabel(window, separateCard)))
    : shortWindowLabel(window, separateCard);
  const position = shape === 'pill' && !(settings.scale >= 120) ? null : pacePosition(forecast, settings);
  const limit = settings.showForecast !== false ? timeToLimit(window, forecast, now) : null;
  const tooltip = limit ? ` title="${esc(`${limit.label}. ${limit.detail}`)}"` : '';
  const delta = settings.showPaceDelta === true && ['portrait', 'landscape'].includes(shape) ? paceDelta(forecast) : '';
  return `<div class="quota-window" data-kind="${esc(window.kind || 'quota')}"><div class="window-top"><span>${esc(text)}</span><b data-severity="${pct === null ? 'unknown' : severity(pct)}"${tooltip}>${pct === null ? '—' : `${window.estimated ? '~' : ''}${Math.round(pct)}%`}</b></div>${meter(window,type,position)}<div class="window-bottom">${forecastLine(limit)}<span class="reset"${resetClockAttribute(window.resets_at, now, local)}>${esc(resetLabel(window.resets_at, local, now))}${delta}</span></div></div>`;
}
function rings(windows, separateCard, paceAt) {
  const rank = w => w.kind === 'session' ? 0 : w.kind === 'weekly' ? 1 : 2;
  const ordered = [...windows].sort((a,b) => rank(a) - rank(b));
  const shown = ordered.slice(0, 4);
  if (!shown.length) return '';
  const primary = shown.find(w => w.kind === 'session') || shown[0];
  const pct = pctOf(primary);
  const summary = [shortWindowLabel(primary, separateCard), ...ordered.filter(w => w !== primary).map(w =>
    `${shortWindowLabel(w, separateCard)} ${pctOf(w) === null ? '—' : Math.round(pctOf(w)) + '%'}`
  )].join(' · ');
  return `<div class="ring-display"><svg viewBox="0 0 160 160" aria-label="Concentric usage rings" role="img">${shown.map((window,i) => {
    const p = pctOf(window), r = 67 - i * 13;
    return `<circle class="ring-track" cx="80" cy="80" r="${r}"/><circle class="ring-value" data-severity="${p === null ? 'unknown' : severity(p)}" cx="80" cy="80" r="${r}" pathLength="100" stroke-dasharray="${p ?? 0} 100" transform="rotate(-90 80 80)"/>${ringPaceMark(paceAt(window), 80, r, 12)}`;
  }).join('')}</svg><div class="ring-center"><strong data-severity="${pct === null ? 'unknown' : severity(pct)}">${pct === null ? '—' : Math.round(pct)+'%'}</strong></div></div><small class="ring-secondary" title="${esc(summary)}">${esc(summary)}</small>`;
}
export function createRenderer(type) {
  return (root, snapshot, { noData = false, showExtraWindows = false, resetCredits, onCreditChange, settings = {}, now = Date.now() } = {}) => {
    const shape = settings.shape ?? globalThis.document?.documentElement?.dataset?.shape;
    const local = settings.localResetTime === true;
    const visibility = normalizeLimitVisibility(settings.limitVisibility);
    const providers = displayProviders(Array.isArray(snapshot?.providers) ? snapshot.providers : [], settings).filter(p => !hiddenStates.has(String(p.state).toUpperCase()));
    root.innerHTML = providers.map(p => {
      const state = safeState(p.state);
      const separateCard = Boolean(p.baseId);
      const windows = (Array.isArray(p.windows) ? p.windows : []).filter(w => showExtraWindows || !w.hidden_by_default)
        // The fixed-height pill fits two rows at every size.
        .slice(0, shape === 'pill' ? 2 : undefined);
      const badge = state !== 'OK' || p.stale ? `<span class="status-badge ${p.stale || state === 'STALE' ? 'stale' : state.toLowerCase()}">${esc(p.stale && state === 'OK' ? 'STALE' : state.replaceAll('_',' '))}</span>` : '';
      const creditVis = visibility[resetCreditKey(p.id)];
      const creditMeter = !separateCard && !p.stale ? resetCreditMeter(p) : null;
      // Accept a per-provider map ({codex, claude} of counts or {remaining, expiresAt}) or a legacy bare count for Codex.
      const rawCredit = resetCredits && typeof resetCredits === 'object'
        ? ((p.id === 'codex' || p.id === 'claude') ? resetCredits[p.id] : undefined)
        : (p.id === 'codex' ? resetCredits : undefined);
      const creditCount = rawCredit && typeof rawCredit === 'object' ? (rawCredit.remaining ?? rawCredit.count) : rawCredit;
      const creditExpiresAt = rawCredit && typeof rawCredit === 'object'
        ? (rawCredit.expiresAt ?? soonestResetCreditExpiry(rawCredit, now))
        : (creditMeter ? soonestResetCreditExpiry(creditMeter, now) : null);
      const badgeExpiry = creditCount > 0 ? expiryLevel(creditExpiresAt, now) : null;
      const creditBadge = creditVis !== false && !badge && Number.isSafeInteger(creditCount) && creditCount >= 0
        ? `<span class="plan reset-credit-badge"${badgeExpiry ? ` data-expiry="${badgeExpiry}"` : ''}>Reset credits: ${esc(creditCount.toLocaleString())}</span>` : '';
      if (creditBadge && creditCount > 0) onCreditChange?.(nextExpiryLevelChange(creditExpiresAt, now));
      let creditLine = '';
      if (creditVis === true && !separateCard && shape !== 'circle' && shape !== 'pill' && !p.stale) {
        const lineCount = creditMeter && !creditMeter.stale ? creditMeter.remaining
          : (Number.isSafeInteger(creditCount) && creditCount >= 0 ? creditCount : null);
        const lineExpiresAt = creditMeter && !creditMeter.stale
          ? soonestResetCreditExpiry(creditMeter, now) : creditExpiresAt;
        if (Number.isSafeInteger(lineCount) && lineCount >= 0) {
          const expiries = lineCount > 0 ? resetCreditExpiryList(creditMeter || rawCredit, now, {includeDistant:true}) : [];
          if (!expiries.length && lineCount > 0 && expiryCountdown(lineExpiresAt, now))
            expiries.push({at: lineExpiresAt, count: 1, level: null});
          for (const {at} of expiries) onCreditChange?.(nextExpiryLevelChange(at, now));
          const listed = expiries.filter((entry, index) => index === 0 || entry.level !== null);
          const expiryMarkup = listed.map(({at, count, level}) => {
            const stamp = new Date(at).getTime();
            return `<span${level ? ` data-expiry="${level}"` : ''} data-credit-expiry-at="${stamp}" data-credit-count="${count}">${esc(creditClockLabel(stamp, count, now))}</span>`;
          }).join(' · ');
          const text = `Reset credits ${lineCount.toLocaleString()}${listed.length === 1 ? ` · expires in ${expiryMarkup}` : expiryMarkup ? ` · ${expiryMarkup}` : ''}`;
          creditLine = `<div class="reset-credit-line">${text}</div>`;
        }
      }
      const name = providerNames[String(p.id).toLowerCase()] || p.label || p.id || 'Provider';
      const meters = (Array.isArray(p.meters) ? p.meters : []).filter(hasMeterData).map(m => `<div class="balance-row"><span>${esc(m.label || 'Balance')}</span><b>${Number.isFinite(m.remaining) ? (m.unit === 'USD' ? '$'+m.remaining.toFixed(2) : `${esc(m.remaining)} ${esc(m.unit)}`) : Number.isFinite(m.used) ? (m.unit === 'USD' ? '$'+m.used.toFixed(2)+' used' : `${esc(m.used)} ${esc(m.unit)} used`) : Number.isFinite(m.limit) ? (m.unit === 'USD' ? '$'+m.limit.toFixed(2)+' limit' : `${esc(m.limit)} ${esc(m.unit)} limit`) : '—'}</b></div>`).join('');
      const empty = providerEmptyState(p, windows.length > 0 || Boolean(meters));
      const geminiExtraPool = (p.baseId || p.id) === 'gemini' && windows.length >= 3 &&
        windows.some(window => window.pool?.id && window.pool.id !== 'main');
      const forecastAt = w => windowForecast(p, w, now);
      const sessionReset = windows.find(w => w.kind === 'session')?.resets_at;
      return `<article class="provider-card ${p.stale ? 'is-stale' : ''}"${geminiExtraPool ? ' data-gemini-extra-pool="true"' : ''}><div class="provider-heading"><div><h2>${providerLogo(p.baseId || p.id)}<span class="provider-name">${esc(name)}</span></h2>${p.plan ? `<span class="plan">${esc(p.plan)}</span>` : ''}${creditBadge}</div>${serviceBadge(p, settings, now, name)}${badge}<small class="heading-reset"${resetClockAttribute(sessionReset, now, local)}>${esc(resetLabel(sessionReset, local, now))}</small></div>${type === 'circular-rings' ? rings(windows, separateCard, w => pacePosition(forecastAt(w), settings)) : ''}<div class="windows" style="--window-count:${windows.length}">${windows.map(w => row(w, type, { separateCard, shape, forecast: forecastAt(w), now, settings })).join('')}</div>${meters}${empty ? `<div class="empty-window" role="status"><strong>${esc(empty.title)}</strong><small>${esc(empty.detail)}</small></div>` : ''}${creditLine}</article>`;
    }).join('') || `<div class="no-data"><strong>${noData ? 'NO DATA YET' : 'NO ACTIVE PROVIDERS'}</strong><small>${noData ? 'Waiting for the first reading' : 'Open Settings, then Providers'}</small></div>`;
  };
}
