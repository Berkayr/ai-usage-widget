import { escapeHtml } from '../shared/safety.js';
import { paceDescription, paceSegment } from '../shared/forecast.js';
const hiddenStates = new Set(['DISABLED']);
const providerNames = { claude: 'Claude', codex: 'Codex', gemini: 'Gemini', copilot: 'Copilot', openrouter: 'OpenRouter', deepseek: 'DeepSeek', jetbrains: 'JetBrains', zai: 'Z.ai', moonshot: 'Kimi', siliconflow: 'SiliconFlow', openai_admin: 'OpenAI API', anthropic_admin: 'Anthropic API' };

const severity = pct => pct >= 80 ? 'danger' : pct >= 50 ? 'warning' : 'normal';
export const dotCount = () => {
  if (document.querySelector('#app').clientWidth < 220 * parseFloat(getComputedStyle(document.documentElement).fontSize) / 16) return 10;
  return [10,20,30].includes(Number(document.documentElement.dataset.dotCount)) ? Number(document.documentElement.dataset.dotCount) : 20;
};
function countdown(value, now = Date.now()) {
  if (!value) return 'RESET UNKNOWN';
  const delta = new Date(value).getTime() - now;
  if (!Number.isFinite(delta)) return 'RESET UNKNOWN';
  if (delta <= 0) return 'Awaiting refresh';
  const minutes = Math.floor(delta / 60000);
  if (minutes < 1440) return `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
  return `${Math.floor(minutes / 1440)}d ${Math.floor((minutes % 1440) / 60)}h`;
}
export function resetLabel(value, now = Date.now(), local = false) {
  const reset = new Date(value ?? NaN);
  if (!local || !(reset.getTime() > now)) return countdown(value, now);
  const time = reset.toLocaleTimeString([], {hour: 'numeric', minute: '2-digit'});
  if (reset.getTime() < new Date(now).setHours(24, 0, 0, 0)) return time;
  // A weekday alone is ambiguous once it can also mean today.
  const day = reset.getTime() < new Date(now).setHours(7 * 24, 0, 0, 0) ? {weekday: 'short'} : {month: 'short', day: 'numeric'};
  return `${reset.toLocaleDateString([], day)} ${time}`;
}
export function resetExplanation(value, now) {
  if (new Date(value).getTime() <= now) return 'Awaiting refresh';
  return `Resets ${new Date(value).toLocaleString([], {hour: 'numeric', minute: '2-digit', year: 'numeric', month: 'short', day: 'numeric', timeZoneName: 'shortOffset'})}`;
}
export function resetClockAttribute(value, now, local = false) {
  const at = new Date(value).getTime();
  if (!value || !(at > now)) return '';
  const explanation = local ? escapeHtml(resetExplanation(at, now)) : '';
  return ` data-reset-at="${at}"${local ? ` data-reset-local title="${explanation}" aria-label="${explanation}"` : ''}`;
}
function dots(pct, quotaWindow = {}, count = dotCount(), position = null) {
  if (!Number.isFinite(pct)) return `<div class="dot-bar unknown" aria-label="Usage unknown">${'<i></i>'.repeat(count)}</div>`;
  const active = pct > 0 ? Math.max(1, Math.round(count * pct / 100)) : 0;
  const marker = paceSegment(position, count);
  return `<div class="dot-bar" role="img" aria-label="${quotaWindow.estimated ? '~' : ''}${pct}% used${paceDescription(position)}">${Array.from({ length: count }, (_, i) => `<i class="${i < active ? `on ${pct >= 50 && i >= Math.floor(count / 2) - 1 ? 'threshold' : ''}` : ''}"${i === marker ? ' data-pace-mark' : ''} data-severity="${severity(pct)}"></i>`).join('')}</div>`;
}
function pctOf(window) {
  return typeof window?.used_percent === 'number' && Number.isFinite(window.used_percent) ? Math.max(0, Math.min(100, window.used_percent)) : null;
}
function shortWindowLabel(window, separateCard = false) {
  const kind = String(window.kind || '').toLowerCase();
  const raw = String(window.label || window.id || 'Quota');
  const pool = !separateCard && window?.pool?.id && window.pool.id !== 'main' ? window.pool : null;
  let label = pool && raw.includes(' · ') ? raw : kind === 'session' ? '5-hour' : kind === 'weekly' ? 'Weekly' : raw;
  if (label.includes(' · ')) {
    const [group, name] = label.split(' · ', 2);
    const shortGroup = group.replace(/^Gemini 4 /i, '').replace(/ models$/i, '').trim();
    const shortName = /^(weekly|week)$/i.test(name) ? 'Weekly' : /^(5h|session|5-hour)$/i.test(name) ? '5-hour' : name;
    return `${shortGroup} · ${shortName}`;
  }
  if (pool && pool.label && !raw.toLowerCase().includes(String(pool.label).toLowerCase())) {
    const shortGroup = String(pool.label).replace(/^Gemini 4 /i, '').replace(/ models$/i, '').trim();
    return `${shortGroup} · ${label}`;
  }
  return label;
}
export { renderSnapshot } from './snapshot.js';

export { dots, escapeHtml, severity, countdown, pctOf, shortWindowLabel, hiddenStates, providerNames };
