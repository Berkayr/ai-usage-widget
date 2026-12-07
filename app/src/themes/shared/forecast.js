import { escapeHtml } from './safety.js';

const minute = 60_000;
const timeOf = value => typeof value === 'string' ? Date.parse(value) : NaN;
const clock = new Intl.DateTimeFormat([], { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' });

export function forecastExpiresAt(provider, window, now) {
  const timestamp = window.forecast?.computed_at ?? window.captured_at ?? provider.captured_at ?? provider.last_success_at;
  if (timestamp == null) return Infinity;
  const measuredAt = timeOf(timestamp);
  return measuredAt <= now ? measuredAt + 10 * minute + 1 : -Infinity;
}

export function windowForecast(provider, window, now) {
  const reset = timeOf(window?.resets_at);
  const used = window?.used_percent;
  if (String(provider.state).toUpperCase() !== 'OK' || provider.stale ||
      window?.stale || window?.estimated || !Number.isFinite(used) ||
      used <= 0 || used >= 100 || !(reset > now) || now >= forecastExpiresAt(provider, window, now)) return null;
  return window.forecast;
}

export function timeToLimit(window, forecast, now) {
  const minutes = forecast?.minutes_to_limit;
  const exhausts = timeOf(forecast?.exhausts_at);
  const reset = timeOf(window?.resets_at);
  if (forecast?.will_last || !Number.isFinite(minutes) || minutes < 0 ||
      !Number.isFinite(exhausts) || !(exhausts < reset)) return null;
  return {
    ...forecastClock(exhausts, now),
    exhausts,
    detail: `At this pace the limit is reached around ${clock.format(exhausts)}, before the reset at ${clock.format(reset)}`,
  };
}

export function forecastClock(exhausts, now) {
  const remaining = Math.max(0, (exhausts - now) / minute);
  const rounded = Math.round(remaining);
  const hours = Math.floor(rounded / 60);
  const duration = remaining >= 1440 ? `${Math.floor(remaining / 1440)}d ${Math.floor(remaining / 60) % 24}h`
    : hours ? `${hours}h ${rounded % 60}m` : `${rounded}m`;
  return {
    label: `Limit in ~${duration}`,
    warning: remaining < 60,
  };
}

export function forecastLine(limit) {
  if (!limit) return '';
  const detail = escapeHtml(limit.detail);
  return `<span role="group" data-forecast-at="${limit.exhausts}" class="forecast-line"${limit.warning ? ' data-severity="warning"' : ''} title="${detail}" aria-label="${detail}">${limit.label}</span>`;
}

export function pacePosition(forecast, settings) {
  const expected = forecast?.pace_expected;
  return settings.showPaceMarker !== false && Number.isFinite(expected) &&
    expected >= 0 && expected <= 100 ? expected : null;
}

export const paceSegment = (position, count) => position === null ? -1 : Math.round(position * (count - 1) / 100);

export function paceDescription(position) {
  return position === null ? '' : `, even pace ${Math.round(position)}%`;
}

export function ringPaceMark(position, center, radius, length) {
  if (position === null) return '';
  return `<line class="ring-pace-mark" x1="${center}" x2="${center}" y1="${center - radius - length / 2}" y2="${center - radius + length / 2}" transform="rotate(${position * 3.6} ${center} ${center})"><title>Even pace ${Math.round(position)}%</title></line>`;
}

export function paceDelta(forecast) {
  const delta = forecast?.pace_delta;
  if (!Number.isFinite(delta) || Math.abs(delta) > 100) return '';
  const points = Math.round(Math.abs(delta));
  if (!points) return '';
  const detail = `${points} percentage points ${delta > 0 ? 'ahead of' : 'behind'} even pace`;
  return `<span role="group" class="pace-delta"${delta > 0 ? ' data-severity="warning"' : ''} title="${detail}" aria-label="${detail}">${delta > 0 ? '⇡' : '⇣'}${points}%</span>`;
}
