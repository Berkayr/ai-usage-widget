import { resetLabel } from './themes/dot-matrix/render.js';
import { forecastClock } from './themes/shared/forecast.js';
import { expiryCountdown } from './limits.js';

const minute = 60_000;
const hour = 60 * minute;
const day = 24 * hour;
const minuteAtOrAfter = time => Math.ceil(time / minute) * minute;
export const nextMinute = now => minuteAtOrAfter(now + 1);

function nextLabelAt(at, now, rounded = false, local = false) {
  const remaining = at - now;
  if (remaining <= 0) return Infinity;
  // A local label only changes when the day prefix rolls over or the reset passes.
  if (local) return Math.min(at, minuteAtOrAfter(new Date(now).setHours(24, 0, 0, 0)));
  const unit = remaining >= day ? hour : minute;
  const offset = rounded && unit === minute ? unit / 2 : 0;
  const change = at - Math.floor((remaining + offset) / unit) * unit + offset + 1;
  return Math.min(at, minuteAtOrAfter(change));
}

export function creditClockLabel(at, count, now) {
  const label = expiryCountdown(at, now).replace(/^expires in /, '');
  return count > 1 ? `${count}× ${label}` : label;
}

export function updateUsageClock(root, now, update) {
  let next = Infinity;
  let resized = false;
  for (const element of root.querySelectorAll('[data-reset-at],[data-forecast-at]')) {
    const reset = element.dataset.resetAt;
    const at = Number(reset ?? element.dataset.forecastAt);
    next = Math.min(next, nextLabelAt(at, now, !reset, element.hasAttribute('data-reset-local')));
    // The warning threshold can fall between two rounded forecast labels.
    if (!reset && at - now >= hour) next = Math.min(next, minuteAtOrAfter(at - hour + 1));
    if (!update) continue;

    const text = element.firstChild;
    const projection = reset ? null : forecastClock(at, now);
    const label = projection ? projection.label : resetLabel(at, element.hasAttribute('data-reset-local'), now);
    if (text.data !== label) {
      resized ||= text.length !== label.length;
      text.data = label;
      const percentage = projection && element.closest('.quota-window')?.querySelector('.window-top b');
      if (percentage) percentage.title = `${label}. ${element.title}`;
    }
    if (projection && projection.warning !== (element.dataset.severity === 'warning')) {
      if (projection.warning) element.dataset.severity = 'warning';
      else delete element.dataset.severity;
    }
  }
  const creditHeights = new Map();
  for (const element of root.querySelectorAll('[data-credit-expiry-at]')) {
    const at = Number(element.dataset.creditExpiryAt);
    if (at <= now) continue;
    next = Math.min(next, nextMinute(now));
    if (!update) continue;
    const label = creditClockLabel(at, Number(element.dataset.creditCount), now);
    const text = element.firstChild;
    if (text.data === label) continue;
    const line = element.parentElement;
    if (!creditHeights.has(line)) creditHeights.set(line, line.getBoundingClientRect().height);
    text.data = label;
  }
  // A wrapped line changes the native portrait height budget.
  const creditHeightChanged = [...creditHeights].some(([line, height]) => line.getBoundingClientRect().height !== height);
  return { next, resized, creditHeightChanged };
}
