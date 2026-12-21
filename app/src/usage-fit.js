const boxOverflowsHorizontally = el => el.scrollWidth > el.clientWidth;
const boxOverflows = el => el.scrollHeight > el.clientHeight || boxOverflowsHorizontally(el);
// A constrained grid can overlap its own heading without overflowing the card.
const truncatedPlan = el => [...el.querySelectorAll('.plan')].some(plan => plan.scrollWidth > plan.clientWidth);
const overflows = el => boxOverflows(el) || (el.classList.contains('provider-card') && (truncatedPlan(el) || [...el.querySelectorAll('.windows,.quota-window')].some(boxOverflows)));

// Observe content and font changes; Portrait also grows within existing type tiers.
export function observeUsageFit(root, afterFit) {
  let frame = 0;
  let width, height;
  let disconnected = false;
  const cancel = () => {
    if (frame) cancelAnimationFrame(frame);
    frame = 0;
  };
  const refresh = () => {
    cancel();
    if (disconnected || document.hidden) return;
    fitUsage(root);
    afterFit?.(root);
    ({width, height} = root.getBoundingClientRect());
  };
  const request = () => {
    if (frame || disconnected || document.hidden) return;
    frame = requestAnimationFrame(refresh);
  };
  const observer = new ResizeObserver(() => {
    if (document.hidden) return;
    const size = root.getBoundingClientRect();
    // Adding the history column can round the same card budget by one layout unit.
    const rounding = 1 / 32;
    if (width === undefined || Math.abs(size.width - width) > rounding || Math.abs(size.height - height) > rounding) request();
  });
  observer.observe(root);
  document.fonts.ready.then(request);
  document.fonts.addEventListener('loadingdone', request);
  return {
    cancel,
    refresh,
    request,
    disconnect() {
      disconnected = true;
      cancel();
      observer.disconnect();
      document.fonts.removeEventListener('loadingdone', request);
    }
  };
}

export function fitUsage(root) {
  if (!root.clientHeight) return;
  const {shape, quote, quotePage} = document.documentElement.dataset;
  const sharedQuote = quote === 'true' && (shape === 'landscape' || (shape === 'square' && quotePage === 'true'));
  root.style.minHeight = sharedQuote ? `${root.closest('.widget').getBoundingClientRect().height * .55}px` : '';
  const cards = [...root.querySelectorAll('.provider-card')];
  for (const el of root.closest('.widget').querySelectorAll('[data-usage-font]')) {
    el.style.fontSize = el.dataset.usageFont;
    delete el.dataset.usageFont;
  }
  // Recompute from authored styles after viewport, theme, quote or font changes.
  delete root.dataset.usageScroll;
  root.style.removeProperty('grid-template-rows');
  root.style.setProperty('--portrait-growth', 0);
  root.style.removeProperty('flex-shrink');
  root.style.removeProperty('padding-bottom');
  for (const card of cards) {
    card.removeAttribute('data-hide-forecast');
    delete card.dataset.usageCompact;
    delete card.dataset.usageStacked;
    delete card.dataset.usageMetadata;
    delete card.dataset.usageBadge;
    delete card.dataset.usageInlineReset;
    card.style.removeProperty('padding-bottom');
    card.style.removeProperty('padding-inline');
    for (const plan of card.querySelectorAll('.plan')) {
      delete plan.dataset.usagePlan;
      plan.style.removeProperty('visibility');
    }
    if (document.documentElement.dataset.shape === 'portrait') {
      card.style.removeProperty('min-height');
      card.style.removeProperty('max-height');
    }
    if (shape === 'portrait') for (const ring of card.querySelectorAll('.ring-display')) {
      ring.style.removeProperty('height');
      ring.style.removeProperty('width');
    }
  }
  // The scale changes geometry, but readable text has a physical 11px floor.
  for (const el of root.closest('.widget').querySelectorAll('*')) {
    if (el.closest('.history-panel')) continue;
    if (document.documentElement.dataset.readableSize === 'true' && [...el.childNodes].some(n => n.nodeType === Node.TEXT_NODE && n.textContent.trim()) && parseFloat(getComputedStyle(el).fontSize) > 0 && parseFloat(getComputedStyle(el).fontSize) < 11) {
      if (!el.hasAttribute('data-usage-font')) el.dataset.usageFont = el.style.fontSize;
      el.style.fontSize = '11px';
    }
  }
  cards.forEach(fitPortraitGraphics);
  cards.forEach(stackNarrowWindows);
  const paceWidth = Math.max(220, 11.25 * parseFloat(getComputedStyle(document.documentElement).fontSize));
  for (const row of root.querySelectorAll('.quota-window:has(.pace-delta)'))
    row.toggleAttribute('data-narrow-pace', row.clientWidth < paceWidth);
  cards.forEach(compactCard);
  cards.forEach(stackNarrowWindows);
  cards.forEach(compactCard);
  cards.forEach(fitInlineResets);
  if (shape !== 'portrait') for (const card of cards) {
    if ([...card.querySelectorAll('.forecast-line')].some(line => line.getClientRects().length) && overflows(card))
      card.setAttribute('data-hide-forecast', '');
  }
  // Spend the existing compact tier before scrolling a long Portrait list.
  if (shape === 'portrait' && overflows(root.closest('.widget'))) {
    cards.forEach(card => { card.dataset.usageCompact = 'true'; });
    cards.forEach(compactCard);
  }
  cards.forEach(fitPortraitGraphics);
  if (shape === 'portrait') cards.forEach(restoreSidePadding);
  if (shape === 'portrait' && overflows(root.closest('.widget'))) root.style.flexShrink = '1';
  growPortraitContent(root, cards);
  if (shape === 'portrait' && cards.length && !root.closest('.has-inline-history')) {
    // Keep the equal tracks unless a card still clips after compaction.
    if (cards.some(card => card.scrollHeight > card.clientHeight + 1 || card.scrollWidth > card.clientWidth + 1)) {
      root.dataset.usageScroll = '';
      cards.forEach(card => card.style.removeProperty('min-height'));
    } else {
      const height = Math.max(...cards.map(card => card.getBoundingClientRect().height));
      cards.forEach(card => { card.style.minHeight = `${height}px`; });
    }
    cards.forEach(settleCardRounding);
  }
  // Fractional rem budgets can round scrollHeight up while clientHeight rounds down.
  // Remove that rounding debt from trailing space, preserving every card's height.
  const debt = root.scrollHeight - root.clientHeight;
  const padding = parseFloat(getComputedStyle(root).paddingBottom);
  if (debt > 0 && debt <= padding) root.style.paddingBottom = `${padding - debt}px`;
  fitHeader(root.closest('.widget'));
  cards.forEach(restorePlan);
}

function restorePlan(card) {
  if (!card.dataset.usageCompact && !card.dataset.usageStacked) return;
  const plan = card.querySelector('.plan:not(.reset-credit-badge)');
  if (!plan || card.dataset.usageMetadata === 'hidden') return;
  const heading = plan.closest('.provider-heading');
  const elements = [card, ...card.querySelectorAll('*')].filter(el => el !== plan);
  const geometry = el => {
    const {x, y, width, height} = el.getBoundingClientRect();
    return [x, y, width, height, el.clientWidth, el.clientHeight, el.scrollWidth, el.scrollHeight];
  };
  const before = elements.map(geometry);
  plan.dataset.usagePlan = 'true';
  const visibility = plan.style.visibility;
  plan.style.removeProperty('visibility');
  const box = plan.getBoundingClientRect();
  const inside = el => {
    const bounds = el.getBoundingClientRect();
    return box.left >= bounds.left && box.right <= bounds.right && box.top >= bounds.top && box.bottom <= bounds.bottom;
  };
  const overlaps = rect => box.left < rect.right && box.right > rect.left && box.top < rect.bottom && box.bottom > rect.top;
  const range = document.createRange();
  range.selectNodeContents(plan);
  const text = range.getBoundingClientRect();
  const style = getComputedStyle(plan);
  const clipped = text.left < box.left + parseFloat(style.borderLeftWidth)
    || text.right > box.right - parseFloat(style.borderRightWidth);
  const collision = [...card.querySelectorAll('h2,.provider-name,.status-badge,.service-badge,.heading-reset,.reset,.reset-credit-badge,.reset-credit-line')].some(el => {
    range.selectNodeContents(el);
    return overlaps(el.getBoundingClientRect()) || [...range.getClientRects()].some(overlaps);
  });
  // Keep the badge only when every other fitted box and its overflow stay unchanged.
  if (!box.width || !box.height || boxOverflows(plan) || clipped || !inside(plan.parentElement) || !inside(heading) || !inside(card) || collision
      || elements.some((el, i) => geometry(el).some((value, j) => value !== before[i][j]))) {
    delete plan.dataset.usagePlan;
    plan.style.visibility = visibility;
  }
}

// Native resizing uses the shared geometry even in a short viewport.
export function fittedUsageHeight(widget, limit = Infinity) {
  return Math.min(parseFloat(getComputedStyle(widget).getPropertyValue('--widget-height')) || widget.getBoundingClientRect().height, limit);
}

function growPortraitContent(root, cards) {
  if (document.documentElement.dataset.portraitFit !== 'true' || !cards.length || root.querySelector('.ring-display')) return;
  const widget = root.closest('.widget');
  const fits = () => !overflows(root) && !overflows(widget)
    && cards.every(card => !overflows(card) && !pairedWindowsTooNarrow(card));
  root.style.setProperty('--portrait-growth', 1);
  if (fits()) return;
  let low=0, high=1;
  for (let i=0; i<8; i++) {
    const middle=(low+high)/2;
    root.style.setProperty('--portrait-growth', middle);
    if (fits()) low=middle; else high=middle;
  }
  root.style.setProperty('--portrait-growth', low);
}

// A constrained grid can overlap its intrinsic graphic without overflowing.
// Reserve the text rows before sizing graphics, keeping the labels intact.
function fitPortraitGraphics(card) {
  if (document.documentElement.dataset.shape !== 'portrait') return;
  const ring = card.querySelector('.ring-display');
  if (!ring) return;
  ring.style.removeProperty('height');
  ring.style.removeProperty('width');
  const style = getComputedStyle(card);
  const paired = style.gridTemplateColumns.split(' ').length > 1;
  const outerHeight = el => {const s=getComputedStyle(el);return el.getBoundingClientRect().height + parseFloat(s.marginTop) + parseFloat(s.marginBottom);};
  const reserved = [...card.children].filter(el => el !== ring && (!paired || !el.classList.contains('windows'))).reduce((sum, el) => sum + outerHeight(el), 0);
  const labelHeight = ring.querySelector('.ring-center strong').getBoundingClientRect().height;
  const padding = parseFloat(style.paddingTop) + parseFloat(style.paddingBottom);
  // Keep the shared track height; compactCard handles labels that exceed it.
  card.style.minHeight = '0';
  const available = card.clientHeight - padding - reserved - (parseFloat(style.rowGap) || 0);
  const diameter = Math.min(ring.getBoundingClientRect().width, Math.max(labelHeight, available));
  ring.style.height = ring.style.width = `${diameter}px`;
}

// Intrinsic text widths catch collisions and ellipsis that scrollWidth misses.
function stackNarrowWindows(card) {
  const heading = card.querySelector('.provider-heading>div');
  if (heading && heading.scrollWidth > heading.clientWidth) card.dataset.usageMetadata = 'hidden';
  const badge = card.querySelector('.status-badge');
  const name = heading?.querySelector('.provider-name');
  const nameRange = document.createRange();
  if (name) nameRange.selectNodeContents(name);
  if (heading && badge && (heading.scrollWidth > heading.clientWidth || (name && nameRange.getBoundingClientRect().right > heading.getBoundingClientRect().right - 2))) {
    badge.title = badge.textContent;
    card.dataset.usageBadge = 'compact';
  }
  if (!['landscape', 'strip'].includes(document.documentElement.dataset.shape)) return;
  const tooNarrow = [...card.querySelectorAll('.window-top')].some(row => {
    if (!row.getClientRects().length) return false;
    const gap = Math.max(8, parseFloat(getComputedStyle(row).columnGap) || 0);
    return windowTextWidth(row) + gap + 8 > row.getBoundingClientRect().width;
  });
  if (tooNarrow) card.dataset.usageStacked = 'true';
}

function windowTextWidth(row) {
  const range = document.createRange();
  return [...row.children].reduce((sum, el) => {
    range.selectNodeContents(el);
    const textWidth = [...range.getClientRects()].reduce((width, rect) => width + rect.width, 0);
    return sum + textWidth + parseFloat(getComputedStyle(el).fontSize) * .16;
  }, 0);
}

function pairedRowOverflows(row) {
  if (!row.getClientRects().length) return false;
  if (boxOverflowsHorizontally(row)) return true;
  const top = row.querySelector('.window-top');
  // Some themes put the label and value directly in the quota row's layout.
  const box = getComputedStyle(top).display === 'contents' ? row : top;
  const style = getComputedStyle(box);
  const available = box.getBoundingClientRect().width
    - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight)
    - parseFloat(style.borderLeftWidth) - parseFloat(style.borderRightWidth);
  return windowTextWidth(top) + (parseFloat(style.columnGap) || 0) > available;
}

function pairedWindowsTooNarrow(card) {
  const {shape} = document.documentElement.dataset;
  const minimum = shape === 'square' ? 2 : 3;
  const windows = card.querySelector(`.windows:has(.quota-window:nth-child(${minimum}))`);
  if (!windows || !['portrait', 'landscape', 'square', 'strip'].includes(shape)) return false;
  const style = getComputedStyle(windows);
  return style.display === 'grid' && style.gridTemplateColumns.split(' ').length > 1
    && (boxOverflowsHorizontally(windows) || [...windows.querySelectorAll('.quota-window')].some(pairedRowOverflows));
}

// A shallow card can keep timing beside usage when all three labels fit whole.
function fitInlineResets(card) {
  if (!card.dataset.usageStacked || !overflows(card)) return;
  const rows = [...card.querySelectorAll('.quota-window')];
  const fits = rows.every(row => {
    const texts = [...row.querySelectorAll('.window-top>span,.window-top>b,.reset')];
    const needed = texts.reduce((sum, el) => {
      const range = document.createRange();range.selectNodeContents(el);
      return sum + range.getBoundingClientRect().width + parseFloat(getComputedStyle(el).fontSize)*.16;
    }, 16);
    const style = getComputedStyle(card);
    const available = card.querySelector('.ring-display') ? card.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight) : row.clientWidth;
    return needed <= available;
  });
  if (fits) card.dataset.usageInlineReset = 'true';
}

function compactCard(card) {
  compactCardContent(card);
  // The compact tier can introduce a second column. Check its final text widths before painting.
  if (!pairedWindowsTooNarrow(card)) return;
  card.dataset.usageStacked = 'true';
  compactCardContent(card);
}

function compactCardContent(card) {
  if (!overflows(card)) return;
  if (truncatedPlan(card)) {
    for (const plan of card.querySelectorAll('.plan')) if (plan.scrollWidth > plan.clientWidth) plan.style.visibility = 'hidden';
    if (!boxOverflows(card) && ![...card.querySelectorAll('.windows,.quota-window')].some(boxOverflows)) return;
  }
  card.dataset.usageCompact = 'true';
  settleCardRounding(card);
  if (!overflows(card)) return;
  const texts = [...card.querySelectorAll('*')].filter(el => [...el.childNodes].some(n => n.nodeType === Node.TEXT_NODE && n.textContent.trim()) && parseFloat(getComputedStyle(el).fontSize) > 0);
  const sizes = texts.map(el => parseFloat(getComputedStyle(el).fontSize));
  for (const el of texts) if (!el.hasAttribute('data-usage-font')) el.dataset.usageFont = el.style.fontSize;
  // Existing small labels keep their authored size; newly reduced text stops at 11px.
  for (let reduction = .5; reduction <= Math.max(...sizes); reduction += .5) {
    texts.forEach((el, i) => {el.style.fontSize = `${Math.max(Math.min(11, sizes[i]), sizes[i] - reduction)}px`;});
    settleCardRounding(card);
    if (!overflows(card)) break;
  }
}

// Height decides the compact tier, so give the side padding back where the text still fits.
function restoreSidePadding(card) {
  if (card.dataset.usageCompact !== 'true' || parseFloat(getComputedStyle(card).paddingLeft) >= 12) return;
  // Compare with the compact layout: display type may already exceed its line box.
  const debts = () => [card, card.parentElement, ...card.querySelectorAll('.windows,.quota-window,.plan')]
    .flatMap(el => [el.scrollHeight - el.clientHeight, el.scrollWidth - el.clientWidth]);
  const before = debts(), height = card.scrollHeight;
  for (const padding of [12, 8]) {
    card.style.paddingInline = `${padding}px`;
    if (card.scrollHeight <= height && !pairedWindowsTooNarrow(card)
      && debts().every((debt, i) => debt <= Math.max(0, before[i]))) return;
  }
  card.style.removeProperty('padding-inline');
}

// The title is frame chrome, so it must fit even at fractional screen sizes.
function fitHeader(widget) {
  const title=widget?.querySelector('.app-title');
  if (!title || !title.getClientRects().length) return;
  title.style.removeProperty('font-size');
  const range=document.createRange();range.selectNodeContents(title);
  const width=range.getBoundingClientRect().width;
  const available=title.parentElement.clientWidth;
  if (width>available && width>0) title.style.fontSize=`${parseFloat(getComputedStyle(title).fontSize)*available/width}px`;
}

function settleCardRounding(card) {
  const debt = card.scrollHeight - card.clientHeight;
  const padding = parseFloat(getComputedStyle(card).paddingBottom);
  if (debt === 1 && padding > 0) card.style.paddingBottom = `${Math.max(0, padding - debt)}px`;
}
