import { escapeHtml as esc, safeState } from './safety.js';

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

function rowMarkup(row, now) {
  const unit = line(row.unit);
  const usage = unit === '%' ? Number.isFinite(row.used) ? `${row.estimated ? '~' : ''}${Math.round(row.used)}% used` : 'Usage unavailable'
    : measurement(row, unit);
  const details = [usage];
  if (row.credits && Object.values(row.credits).some(Number.isFinite)) details.push(measurement(row.credits, 'credits'));
  const reset = Date.parse(row.resets_at);
  if (Number.isFinite(reset)) details.push(`Resets ${new Date(reset).toLocaleString()}`);
  else if (unit === '%') details.push('Reset time unavailable');
  const expiry = Date.parse(row.expires_at);
  if (expiry > now) details.push(`Next reported expiry ${new Date(expiry).toLocaleString()}`);
  if (row.stale) {
    const captured = Date.parse(row.captured_at);
    details.push(Number.isFinite(captured) ? `Stale · captured ${new Date(captured).toLocaleString()}` : 'Stale');
  }
  return `<li><strong>${esc(line(row.label))}</strong><span>${esc(details.join(' · '))}</span></li>`;
}

export function limitsMarkup(groups, now = Date.now()) {
  if (!groups.length) return '<p>No limits reported</p>';
  return groups.map(({provider, pools}) => {
    const state = safeState(provider.state);
    const label = line(provider.label || provider.id);
    return `<section><h3>${esc(label)}${state === 'OK' ? '' : ` · ${esc(state.replaceAll('_', ' '))}`}</h3>${pools.map(pool => `
      ${pools.length > 1 || pool.id !== 'main' ? `<h4>${esc(line(pool.label))}</h4>` : ''}
      <ul>${pool.meters.map(row => rowMarkup(row, now)).join('')}</ul>`).join('')}</section>`;
  }).join('');
}
