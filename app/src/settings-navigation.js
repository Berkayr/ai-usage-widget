const icon = paths => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">${paths}</svg>`;
export const settingsCategories = [
  ['general', 'General', icon('<path d="M4 7h16M4 17h16"/><circle cx="9" cy="7" r="3"/><circle cx="15" cy="17" r="3"/>')],
  ['quote', 'Quote', icon('<path d="M7 11h4V5H5v6c0 4 2 6 5 7M17 11h4V5h-6v6c0 4 2 6 5 7"/>')],
  ['theme', 'Theme', icon('<path d="M4 5h16v14H4z"/><path d="M8 9h8M8 12h5M8 15h3"/>')],
  ['colors', 'Colors', icon('<circle cx="12" cy="12" r="9"/><path d="M12 3v18M12 7h6M12 12h9M12 17h6"/>')],
  ['shape-size', 'Shape & Size', icon('<rect x="3" y="6" width="18" height="12" rx="6"/><path d="M8 10v4M12 9v6M16 10v4"/>')],
  ['display', 'Display', icon('<rect x="3" y="4" width="18" height="14" rx="2"/><path d="M8 21h8M12 18v3"/>')],
  ['providers', 'Providers', icon('<rect x="3" y="3" width="7" height="7" rx="2"/><rect x="14" y="3" width="7" height="7" rx="2"/><rect x="3" y="14" width="7" height="7" rx="2"/><rect x="14" y="14" width="7" height="7" rx="2"/>')],
  ['notifications', 'Notifications', icon('<path d="M5 17h14l-2-3V9a5 5 0 0 0-10 0v5zM10 20h4"/>')],
  ['history', 'History', icon('<path d="M3 11a9 9 0 1 1 3 8M3 4v7h7M12 7v5l3 2"/>')],
  ['queue', 'Queue', icon('<path d="M9 6h11M9 12h11M9 18h11M4 6h1M4 12h1M4 18h1"/>')],
  ['taskbar', 'Taskbar', icon('<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 15h18M7 18h2M12 18h2"/>')],
  ['about', 'About', icon('<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7h.01"/>')]
];

export function mountNavigation(sections, onSelect) {
  const nav = document.querySelector('.settings-shell > nav');
  const tabs = [...nav.querySelectorAll('[data-category]')];
  const narrow = matchMedia('(max-width: 559px)');
  let selected;
  const available = () => tabs.filter(tab => !tab.hidden);
  function select(id) {
    const active = available().find(tab => tab.dataset.category === id) || available()[0];
    selected = active.dataset.category;
    for (const tab of tabs) {
      const current = tab === active;
      tab.setAttribute('aria-selected', String(current));
      tab.tabIndex = current ? 0 : -1;
      sections[tab.dataset.category].hidden = !current;
    }
    document.querySelector('.settings-content').scrollTop = 0;
    active.scrollIntoView({block:'nearest', inline:'nearest'});
    try { localStorage.setItem('settings-category', selected); }
    catch { /* Navigation still works when local storage is unavailable. */ }
    onSelect?.(selected);
  }
  for (const tab of tabs) tab.onclick = () => select(tab.dataset.category);
  nav.onkeydown = event => {
    const visible = available(), index = visible.indexOf(document.activeElement);
    if (index < 0) return;
    const delta = {ArrowDown:1, ArrowUp:-1, ...(narrow.matches ? {ArrowRight:1, ArrowLeft:-1} : {})}[event.key];
    if (delta === undefined && !['Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const next = event.key === 'Home' ? visible[0] : event.key === 'End' ? visible.at(-1)
        : visible[(index + delta + visible.length) % visible.length];
    select(next.dataset.category);
    next.focus();
    next.scrollIntoView({block:'nearest', inline:'nearest'});
  };
  const orientation = () => nav.setAttribute('aria-orientation', narrow.matches ? 'horizontal' : 'vertical');
  narrow.addEventListener('change', orientation);
  orientation();
  let remembered;
  try { remembered = localStorage.getItem('settings-category'); }
  catch { /* Use General when storage is unavailable. */ }
  nav.querySelector('[data-category=queue]').hidden = true;
  select(remembered === 'appearance' ? 'theme' : remembered);
  let firstPlatform = true;
  return {
    platform(value, queueAvailable) {
      nav.querySelector('[data-category=taskbar]').hidden = value !== 'windows';
      nav.querySelector('[data-category=queue]').hidden = !queueAvailable;
      select(firstPlatform && remembered === 'queue' ? remembered : selected);
      firstPlatform = false;
    }
  };
}

const descriptions = {
  'notify-enabled':'Send quota alerts after you save these settings.',
  'notify-threshold':'Alert when usage rises past a configured percentage.',
  'notify-thresholds':'Enter whole percentages separated by commas.',
  'notify-forecast':'Alert when current usage is projected to run out before reset.',
  'notify-lead':'Minimum time between projected exhaustion and quota reset.',
  'notify-reset':'Alert when a quota used at least 50% in its previous period renews.',
  'notify-unused':'Alert when more than half of a long quota remains in the last 24 hours.',
  'notify-quiet-start':'Use local time. Fill both times to enable quiet hours.',
  'notify-quiet-end':'A limit reached during quiet hours can alert afterward if it is still full.',
  'webhook-enabled':'Also send alerts to the saved endpoint.',
  'webhook-format':'Choose the payload your endpoint accepts.',
  'webhook-url':'Enter an HTTPS endpoint to replace the saved URL.',
  'webhook-remove':'Remove the endpoint when you save.',
  'history-enabled':'Show token history when a provider supplies it.',
  'local-history':"Counts tokens from this computer's logs. Nothing is stored.",
  'local-history-codex':'Save to fill missing account days with token counts from local Codex sessions.',
  'local-history-gemini':'Counts tokens from Antigravity CLI logs on this computer. Unofficial format that may break. Nothing is stored.',
  'history-mode':'Choose where usage history appears in the widget.',
  'history-panel-layout':'Show all tools together or choose one at a time in the side panel.',
  'history-cost':'Estimated API prices, not your actual bill.',
  'history-models':'Show token shares for models reported by local logs.',
  'history-heatmap':'Show activity by weekday and hour for Claude.',
  'history-machines':'Shown only when 2+ computers are found',
  'start-at-login':'Open the widget when you sign in.',
  'tray-enabled':'Show quota usage in the system tray.',
  'tray-provider':'Auto follows the provider with the highest current usage.',
  'tray-style':'Choose a numeric badge or a gauge.',
  'tray-hide-widget':'Hide desktop widgets while the tray icon is active.',
  'show-extra-windows':'Include additional quotas and credits reported by your providers.',
  'claude-reset-grants':'Show limit resets granted to your Claude account.',
  'hide-account':'Hide account names, email addresses and organizations in the app and terminal output.',
  'status-badge-enabled':'When on, the app checks public provider status pages at most every 10 minutes. No account data is sent.',
  'show-forecast':'Show how soon a quota is projected to run out before reset.',
  'show-pace-marker':'Mark how much quota would be used at an even pace.',
  'show-pace-delta':'Show the difference from an even pace on wide Portrait and Landscape cards.',
  'local-reset-time':'Show the clock time and day of each reset instead of a countdown.',
  'native-collector':'Collect usage inside the app. When off, the app starts Python for each refresh.',
  'separate-pools':'Give each visible additional pool its own provider card.',
  'quote-enabled':'Fetch a daily quote when enabled; see the privacy note below.',
  'quote-position':'Place the quote above or below usage.',
  'quote-mode':'Choose the source of each daily quote.',
  'quote-navigation':'Show buttons to browse quotes.',
  appearance:'Follow the system or choose light or dark.',
  'color-mode':'Choose calm, vivid or monochrome indicators.',
  palette:'Choose the color palette of the theme.',
  accent:'Override the palette accent color.', background:'Override the widget background.',
  'widget-opacity':'Adjust transparency of the whole widget.',
  'background-opacity':'Adjust the background without fading text.',
  'accent-edge':'Choose where the accent edge appears.',
  'dot-count':'Number of marks in each quota track.',
  'reactor-motion':'Animate the round Reactor widget.',
  'size-mode':'Use a fixed size or a share of the screen.',
  scale:'Fine-tune the selected fixed size.',
  'fit-height':'End the portrait widget after its content.',
  'match-physical-size':'Keep a similar physical size on different displays.',
  'fit-fraction':'Maximum share of the available screen height.',
  'fit-fine-tune':'Fine-tune the screen share independently of fixed size.',
  'lock-position':'Prevent moving the widget by dragging its header.',
  position:'Choose a screen corner, or Free to place the widget yourself.',
  'placement-monitor':'Choose the display for the widget.',
  snap:'Align map placement to edges, center or the grid.',
  disconnected:'Choose what happens when a display is unavailable.',
  'fallback-monitor':'Display to use when the selected monitor disconnects.',
  'reserved-top':'Leave extra space above the widget.',
  'reserved-bottom':'Leave extra space below the widget.',
  'linux-layer':'Show above windows or on the desktop.',
  'linux-margin':'Space between the widget and the screen edge.',
  'linux-monitor':'Choose the layer-shell display.',
  'featured-provider':'Choose the provider to emphasize.',
  'featured-position':'Place the featured provider at the top or bottom.',
  'taskbar-enabled':'Show quota usage in the Windows taskbar.',
  'taskbar-style':'Choose a transparent strip or a chip.',
  'taskbar-theme':'Follow the system or choose light or dark.',
  'taskbar-window':'Choose which quota windows to display.',
  'taskbar-bars':'Show small bars alongside taskbar values.'
};

export function decorateRows(root) {
  for (const label of root.querySelectorAll('label:not(.provider-choice):not(.palette-token)')) {
    if (label.querySelector('.setting-copy') || label.closest('#palette-tools')) continue;
    const text = [...label.childNodes].filter(node => node.nodeType === Node.TEXT_NODE);
    const title = text.map(node => node.textContent.trim()).join(' ').trim();
    if (!title) continue;
    const input = label.querySelector('input,select');
    const copy = document.createElement('span'), name = document.createElement('strong'), hint = document.createElement('small');
    copy.className = 'setting-copy';
    name.textContent = title;
    hint.textContent = descriptions[input?.id] || (input?.dataset.widgetProvider
        ? 'Include this provider in round and pill shapes.' : input?.dataset.providerColor
        ? 'Identify this provider across widget shapes.' : 'Include this provider in the taskbar strip.');
    copy.append(name, hint);
    for (const node of text) node.remove();
    label.prepend(copy);
    label.classList.add('setting-row');
    if (input?.type === 'checkbox') input.setAttribute('role', 'switch');
  }
}

// Keep native fieldset semantics while placing the heading above its card.
export function decorateGroups(root) {
  for (const field of root.querySelectorAll('fieldset')) {
    if (field.querySelector(':scope > .settings-card')) continue;
    field.classList.add('settings-group');
    const card = document.createElement('div');
    card.className = 'settings-card';
    card.append(...[...field.children].filter(child => child.tagName !== 'LEGEND'));
    field.append(card);
  }
}
