import { countdown } from './themes/dot-matrix/render.js';
import { forecastClock } from './themes/shared/forecast.js';

const minute = 60_000;
const hour = 60 * minute;
const day = 24 * hour;
const minuteAtOrAfter = time => Math.ceil(time / minute) * minute;
export const nextMinute = now => minuteAtOrAfter(now + 1);

function nextLabelAt(at, now, rounded = false) {
  const remaining = at - now;
  if (remaining <= 0) return Infinity;
  const unit = remaining >= day ? hour : minute;
  const offset = rounded && unit === minute ? unit / 2 : 0;
  const change = at - Math.floor((remaining + offset) / unit) * unit + offset + 1;
  return Math.min(at, minuteAtOrAfter(change));
}

export function updateUsageClock(root, now, update) {
  let next = Infinity;
  let resized = false;
  for (const element of root.querySelectorAll('[data-reset-at],[data-forecast-at]')) {
    const reset = element.dataset.resetAt;
    const at = Number(reset ?? element.dataset.forecastAt);
    next = Math.min(next, nextLabelAt(at, now, !reset));
    // The warning threshold can fall between two rounded forecast labels.
    if (!reset && at - now >= hour) next = Math.min(next, minuteAtOrAfter(at - hour + 1));
    if (!update) continue;

    const text = element.firstChild;
    const projection = reset ? null : forecastClock(at, now);
    const label = projection ? projection.label : countdown(at, now);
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
  return { next, resized };
}
