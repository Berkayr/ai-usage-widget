import {escapeHtml} from './themes/shared/safety.js';

const pages = Object.freeze({
  claude: 'https://status.claude.com',
  anthropic_admin: 'https://status.claude.com',
  codex: 'https://status.openai.com',
  openai_admin: 'https://status.openai.com',
  copilot: 'https://www.githubstatus.com',
});
const degraded = new Set(['minor', 'major', 'critical', 'maintenance']);

export function serviceBadge(provider, settings, now, name) {
  const status = provider?.service_status;
  const id = provider?.baseId || provider?.id;
  if (settings?.status_badge?.enabled !== true || !Object.hasOwn(pages, id) ||
      !degraded.has(status?.indicator) || !Number.isFinite(status.checked_at)) return '';
  const age = now / 1000 - status.checked_at;
  if (age < 0 || age >= 15 * 60) return '';
  return `<a class="service-badge" href="${pages[id]}" data-service-status="${id}" data-service-until="${Math.ceil((status.checked_at + 15 * 60) * 1000)}" target="_blank" rel="noopener noreferrer" aria-label="${escapeHtml(name)}: Service degraded. Open status page">Service degraded</a>`;
}

export function openServiceLinks(root, open, onError) {
  root.addEventListener('click', event => {
    const link = event.target.closest('a[data-service-status]');
    if (!link) return;
    event.preventDefault();
    open(link.dataset.serviceStatus).catch(onError);
  });
}
