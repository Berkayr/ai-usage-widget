import { escapeHtml as esc, safeState } from './safety.js';
import { resetLabel, resetExplanation, pctOf, severity } from '../dot-matrix/render.js';
import { expiryCountdown, expiryLevel, resetCreditExpiryList, RESET_CREDIT_METER_ID, soonestResetCreditExpiry } from '../../limits.js';

const line = value => String(value ?? '').replace(/[\s\u0000-\u001f\u007f-\u009f]+/gu, ' ').trim();
const amount = (value, unit) => `${new Intl.NumberFormat(undefined, {maximumFractionDigits: 2}).format(value)} ${unit}`;

function measurement(row, unit) {
  if (Number.isFinite(row.used) && Number.isFinite(row.limit)) {
    return `${amount(row.used, unit)} of ${amount(row.limit, unit)} used`;
  }
  if (Number.isFinite(row.remaining)) return `${amount(row.remaining, unit)} remaining`;
  if (Number.isFinite(row.used)) return `${amount(row.used, unit)} used`;
  if (Number.isFinite(row.limit)) return `${amount(row.limit, unit)} limit`;
  return 'Usage unavailable';
}

function limitLabel(row) {
  const label = line(row.label);
  if (row.unit !== '%') return label;
  return label.replace(/(^| · )(5 hours?|5h|session|7 days?|week(?:ly)?)$/i, (_, scope, name) =>
    /^(7|week)/i.test(name) ? scope + (scope ? 'weekly' : 'Weekly') : scope + '5-hour');
}

function rowMarkup(row, label, now, local) {
  const isResetCredit = row.id === RESET_CREDIT_METER_ID && Number.isSafeInteger(row.remaining) && row.remaining >= 0;
  if (isResetCredit) label = `Reset credits: ${row.remaining.toLocaleString()}`;
  const unit = line(row.unit);
  const hasAmounts = Number.isFinite(row.used) && Number.isFinite(row.limit) && row.limit > 0;
  const share = unit === '%' ? row.used : hasAmounts ? row.used / row.limit * 100 : null;
  const pct = pctOf({used_percent: share});
  const level = pct === null ? 'unknown' : severity(pct);
  const percent = pct === null ? '' : `<b data-severity="${level}">${row.estimated ? '~' : ''}${Math.round(pct)}%</b>`;
  const bar = unit === '%' || pct !== null
    ? `<span class="all-limits-bar" data-severity="${level}" aria-hidden="true" style="--used:${pct ?? 0}%"></span>` : '';
  const details = isResetCredit ? [] : unit !== '%' ? [measurement(row, unit)] : pct === null ? ['Usage unavailable'] : [];
  if (row.credits && Object.values(row.credits).some(Number.isFinite)) details.push(measurement(row.credits, 'credits'));
  const reset = Date.parse(row.resets_at);
  const resetDate = new Date(reset);
  const explanation = Number.isFinite(reset) ? esc(local ? resetExplanation(reset, now) : `Resets ${resetDate.toLocaleString()}`) : '';
  const resetMarkup = Number.isFinite(reset)
    ? `<time datetime="${resetDate.toISOString()}" ${local ? `aria-label="${explanation}" ` : ''}title="${explanation}">${esc(resetLabel(resetDate, now, local))}</time>`
    : unit === '%' ? '<span>Reset time unavailable</span>' : '';
  const expiryList = isResetCredit && row.remaining > 0 ? resetCreditExpiryList(row, now) : [];
  const reportedExpiry = !isResetCredit && typeof row.expires_at === 'string' ? Date.parse(row.expires_at) : NaN;
  const soonest = isResetCredit && row.remaining > 0 ? soonestResetCreditExpiry(row, now) : null;
  const meterExpiryLevel = soonest ? expiryLevel(soonest, now) : null;
  const expiryMarkup = expiryList.map((entry, index) => {
    const stamp = Date.parse(entry.at);
    const date = new Date(stamp);
    const words = expiryCountdown(entry.at, now);
    return `<time class="all-limits-expiry"${entry.level ? ` data-expiry="${entry.level}"` : ''} datetime="${date.toISOString()}">${index === 0 ? 'Next reported expiry' : 'Then'}${entry.count > 1 ? ` · ${entry.count} credits` : ''}: ${esc(date.toLocaleString())}${words ? ` (${esc(words)})` : ''}</time>`;
  }).join('') || (Number.isFinite(reportedExpiry) ? (() => {
    const date = new Date(reportedExpiry);
    const level = Number.isFinite(row.remaining) && row.remaining > 0 ? expiryLevel(reportedExpiry, now) : null;
    return `<time class="all-limits-expiry"${level ? ` data-expiry="${level}"` : ''} datetime="${date.toISOString()}">Next reported expiry ${esc(date.toLocaleString())}${row.remaining > 0 ? ` (${esc(expiryCountdown(reportedExpiry, now))})` : ''}</time>`;
  })() : '');
  const grantsMarkup = isResetCredit && Array.isArray(row.grants) ? row.grants.flatMap(grant => {
    if (!grant || typeof grant !== 'object') return [];
    const grantLabel = line(grant.label);
    if (!grantLabel || !Number.isSafeInteger(grant.left) || grant.left < 0 || !Number.isSafeInteger(grant.total) || grant.total < 0) return [];
    const ends = typeof grant.ends_at === 'string' ? Date.parse(grant.ends_at) : NaN;
    const grantLevel = grant.left > 0 ? expiryLevel(grant.ends_at, now) : null;
    const grantWords = grant.left > 0 ? expiryCountdown(grant.ends_at, now) : '';
    const until = Number.isFinite(ends) ? ` · until ${new Date(ends).toLocaleString()}${grantWords ? ` (${grantWords})` : ''}` : '';
    return [`<span class="all-limits-grant"${grantLevel ? ` data-expiry="${grantLevel}"` : ''}>${esc(`${grantLabel} · ${grant.left}/${grant.total}${until}`)}</span>`];
  }).join('') : '';
  if (row.stale) {
    const captured = Date.parse(row.captured_at);
    details.push(Number.isFinite(captured) ? `Stale · captured ${new Date(captured).toLocaleString()}` : 'Stale');
  }
  return `<li><div class="all-limits-row-top"${meterExpiryLevel ? ` data-expiry="${meterExpiryLevel}"` : ''}><strong>${esc(label)}</strong>${percent}</div>${bar}${resetMarkup}${expiryMarkup}${grantsMarkup}${details.length ? `<span>${esc(details.join(' · '))}</span>` : ''}</li>`;
}

export function limitsMarkup(groups, now = Date.now(), local = false) {
  if (!groups.length) return '<p>No limits reported</p>';
  return groups.map(({provider, pools}) => {
    const state = safeState(provider.state);
    const label = line(provider.label || provider.id);
    return `<section><h3>${esc(label)}${state === 'OK' ? '' : ` · ${esc(state.replaceAll('_', ' '))}`}</h3>${pools.map(pool => {
      const name = line(pool.label);
      const labels = pool.meters.map(limitLabel);
      const scope = name.toLowerCase();
      const showHeading = pool.id !== 'main' && scope !== label.toLowerCase() &&
        labels.some(text => text.toLowerCase() !== scope && !text.toLowerCase().startsWith(scope + ' · '));
      return `${showHeading ? `<h4>${esc(name)}</h4>` : ''}<ul>${pool.meters.map((row, index) => rowMarkup(row, labels[index], now, local)).join('')}</ul>`;
    }).join('')}</section>`;
  }).join('');
}
