const MAX_VISIBILITY_KEYS = 256;
const MAX_KEY_LENGTH = 128;
const DAY_MS = 24 * 60 * 60 * 1000;
const EXPIRY_WARN_MS = 14 * DAY_MS;
const EXPIRY_DANGER_MS = 7 * DAY_MS;
const expiryStamp = value => typeof value === 'number' ? value : typeof value === 'string' ? Date.parse(value) : NaN;
export const RESET_CREDIT_METER_ID = 'meter/main/reset-credits';

// Local clock label for a future reset; null once it has passed or is invalid.
export function resetClock(value, now) {
  if (!value) return null;
  const reset = new Date(value);
  if (!(reset.getTime() > now)) return null;
  const tomorrow = new Date(now);
  tomorrow.setDate(tomorrow.getDate() + 1);
  const day = reset.toDateString();
  const prefix = day === new Date(now).toDateString() ? '' : day === tomorrow.toDateString() ? 'tomorrow '
    : `${reset.toLocaleDateString(undefined, {weekday: 'short'})} `;
  return `resets ${prefix}${reset.toLocaleTimeString(undefined, {hour: '2-digit', minute: '2-digit'})}`;
}

export function resetCreditKey(providerId) {
  return `${providerId}/reset-credits`;
}

export function resetCreditMeter(provider) {
  if (!Array.isArray(provider?.limit_meters)) return null;
  return provider.limit_meters.find(
    row => row && row.id === RESET_CREDIT_METER_ID && Number.isSafeInteger(row.remaining) && row.remaining >= 0,
  ) || null;
}

export function expiryLevel(isoDate, now = Date.now()) {
  const stamp = expiryStamp(isoDate);
  if (!Number.isFinite(stamp) || !Number.isFinite(now)) return null;
  const delta = stamp - now;
  if (delta <= 0) return null;
  if (delta < EXPIRY_DANGER_MS) return 'danger';
  if (delta < EXPIRY_WARN_MS) return 'warn';
  return null;
}

export function nextExpiryLevelChange(isoDate, now) {
  const stamp = expiryStamp(isoDate);
  return [stamp - EXPIRY_WARN_MS + 1, stamp - EXPIRY_DANGER_MS + 1, stamp]
    .find(time => time > now) ?? Infinity;
}

export function expiryCountdown(isoDate, now = Date.now()) {
  const stamp = expiryStamp(isoDate);
  if (!Number.isFinite(stamp) || !Number.isFinite(now)) return '';
  const delta = stamp - now;
  if (delta <= 0) return '';
  const totalMinutes = Math.floor(delta / 60000);
  const days = Math.floor(totalMinutes / 1440);
  const hours = Math.floor((totalMinutes % 1440) / 60);
  const minutes = totalMinutes % 60;
  if (days >= 7) return `expires in ${days}d`;
  if (days >= 1) return hours > 0 ? `expires in ${days}d ${hours}h` : `expires in ${days}d`;
  if (hours >= 1) return minutes > 0 ? `expires in ${hours}h ${minutes}m` : `expires in ${hours}h`;
  return `expires in ${Math.max(1, minutes)}m`;
}

function hasActiveGrantCredits(grant) {
  return grant && typeof grant === 'object' && grant.paused !== true
    && Number.isSafeInteger(grant.left) && grant.left > 0;
}

export function soonestResetCreditExpiry(meter, now = Date.now()) {
  if (!meter || typeof meter !== 'object') return null;
  let soonestStamp = Infinity;
  let soonestIso = null;
  const consider = value => {
    if (typeof value !== 'string') return;
    const stamp = Date.parse(value);
    if (Number.isFinite(stamp) && stamp > now && stamp < soonestStamp) {
      soonestStamp = stamp;
      soonestIso = value;
    }
  };
  if (Array.isArray(meter.grants) && meter.grants.length) {
    for (const grant of meter.grants) {
      if (hasActiveGrantCredits(grant)) consider(grant.ends_at);
    }
    return soonestIso;
  }
  consider(meter.expires_at);
  if (Array.isArray(meter.credit_expiries)) {
    for (const date of meter.credit_expiries) consider(date);
  }
  return soonestIso;
}

export function resetCreditExpiryList(meter, now = Date.now(), {includeDistant = false} = {}) {
  if (!meter || typeof meter !== 'object') return [];
  const expiries = [];
  const add = (value, count = 1) => {
    if (typeof value !== 'string') return;
    const stamp = Date.parse(value);
    if (Number.isFinite(stamp) && stamp > now) expiries.push({at: value, stamp, count});
  };
  if (Array.isArray(meter.grants) && meter.grants.length) {
    for (const grant of meter.grants) {
      if (hasActiveGrantCredits(grant)) add(grant.ends_at, grant.left);
    }
  } else {
    if (Array.isArray(meter.credit_expiries) && meter.credit_expiries.length) {
      for (const date of meter.credit_expiries) add(date);
    } else add(meter.expires_at);
  }
  expiries.sort((a, b) => a.stamp - b.stamp);
  const grouped = [];
  for (const expiry of expiries) {
    const previous = grouped[grouped.length - 1];
    if (previous && Date.parse(previous.at) === expiry.stamp) previous.count += expiry.count;
    else grouped.push({at: expiry.at, count: expiry.count, level: expiryLevel(expiry.at, now)});
  }
  return includeDistant ? grouped : grouped.filter((entry, index) => index === 0 || entry.level !== null);
}

export function poolOf(window, provider) {
  const rawId = window?.pool?.id;
  if (typeof rawId === 'string' && rawId.trim()) {
    const id = rawId.trim();
    const rawLabel = window.pool?.label;
    const label = typeof rawLabel === 'string' && rawLabel.trim() ? rawLabel.trim() : id;
    return { id, label };
  }
  const fallback = typeof provider?.label === 'string' && provider.label.trim()
    ? provider.label.trim()
    : String(provider?.id || 'Main');
  return { id: 'main', label: fallback };
}

export function limitKey(providerId, window) {
  const poolId = typeof window?.pool?.id === 'string' && window.pool.id.trim()
    ? window.pool.id.trim()
    : 'main';
  return `${providerId}/${poolId}`;
}

export function normalizeLimitVisibility(value) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return {};
  const result = {};
  let count = 0;
  for (const [key, flag] of Object.entries(value)) {
    if (count >= MAX_VISIBILITY_KEYS) break;
    if (typeof flag !== 'boolean') continue;
    if (typeof key !== 'string' || !key || key.length > MAX_KEY_LENGTH || /[\x00-\x1f\x7f]/.test(key)) continue;
    result[key] = flag;
    count++;
  }
  return result;
}

function quotaWindows(provider) {
  if (!Array.isArray(provider?.windows)) return [];
  return provider.windows.filter(window => window && typeof window === 'object' && !Array.isArray(window));
}

export function providerPools(provider) {
  const pools = new Map();
  for (const w of quotaWindows(provider)) {
    const pool = poolOf(w, provider);
    const key = `${provider?.id || ''}/${pool.id}`;
    if (!pools.has(pool.id)) pools.set(pool.id, { id: pool.id, label: pool.label, key, windows: [] });
    pools.get(pool.id).windows.push(w);
  }
  return [...pools.values()];
}

function cloneWindow(w) {
  const copy = { ...w };
  if (w?.pool && typeof w.pool === 'object') copy.pool = { ...w.pool };
  return copy;
}

function cloneProvider(provider, windows) {
  const copy = { ...provider, windows };
  if (Array.isArray(provider.meters)) copy.meters = provider.meters.map(m => ({ ...m }));
  return copy;
}

export function applyLimits(providers, settings = {}) {
  if (!Array.isArray(providers)) return [];
  const showExtra = settings?.showExtraWindows === true;
  const separate = settings?.separatePools === true;
  const visibility = normalizeLimitVisibility(settings?.limitVisibility);
  const out = [];

  for (const provider of providers) {
    if (!provider || typeof provider !== 'object') continue;
    const windows = quotaWindows(provider);
    const pools = providerPools(provider);
    const mainKey = `${provider.id}/main`;
    const mainShown = Object.hasOwn(visibility, mainKey) ? visibility[mainKey] : true;

    const shownByPool = new Map();
    for (const pool of pools) {
      const shown = Object.hasOwn(visibility, pool.key)
        ? visibility[pool.key]
        : pool.id === 'main'
          ? true
          : showExtra || pool.windows.some(w => !w.hidden_by_default);
      if (!shown) continue;
      const kept = [];
      for (const w of pool.windows) {
        if (pool.id === 'main') {
          if (w.hidden_by_default && (!showExtra || w.used_percent === null)) continue;
          kept.push(cloneWindow(w));
        } else {
          if (w.used_percent === null) continue;
          const copy = cloneWindow(w);
          delete copy.hidden_by_default;
          kept.push(copy);
        }
      }
      shownByPool.set(pool.id, { pool, windows: kept });
    }

    if (!separate) {
      const combined = [];
      for (const w of windows) {
        const pool = poolOf(w, provider);
        if (!shownByPool.has(pool.id)) continue;
        if (pool.id === 'main') {
          if (w.hidden_by_default && (!showExtra || w.used_percent === null)) continue;
          combined.push(cloneWindow(w));
        } else {
          if (w.used_percent === null) continue;
          const copy = cloneWindow(w);
          delete copy.hidden_by_default;
          combined.push(copy);
        }
      }
      out.push(cloneProvider(provider, combined));
      continue;
    }

    const derivedCards = [];
    for (const [poolId, entry] of shownByPool) {
      if (poolId === 'main' || !entry.windows.length) continue;
      const prefix = `${entry.pool.label} · `;
      const derived = {
        ...provider,
        id: `${provider.id}~${poolId}`,
        baseId: provider.id,
        label: entry.pool.label,
        windows: entry.windows.map(w => {
          const copy = cloneWindow(w);
          if (typeof copy.label === 'string' && copy.label.startsWith(prefix)) {
            copy.label = copy.label.slice(prefix.length);
          }
          return copy;
        }),
        meters: []
      };
      delete derived.history;
      delete derived.quota_history;
      derivedCards.push(derived);
    }

    const mainWindows = shownByPool.get('main')?.windows ?? [];
    const omitBase = !mainShown && derivedCards.length > 0;
    if (!omitBase) out.push(cloneProvider(provider, mainWindows));
    out.push(...derivedCards);
  }

  return out;
}

function validMeter(row) {
  return row && ['id', 'label', 'unit'].every(key => typeof row[key] === 'string' && row[key].trim()) &&
    typeof row.primary === 'boolean' &&
    (row.pool == null || ['id', 'label'].every(key => typeof row.pool[key] === 'string' && row.pool[key].trim())) &&
    ['used', 'limit', 'remaining'].every(key => row[key] == null || Number.isFinite(row[key])) &&
    (['used', 'limit', 'remaining'].some(key => Number.isFinite(row[key])) || Number.isFinite(Date.parse(row.resets_at)));
}

function legacyMeters(provider) {
  const rows = new Map();
  const copilot = provider.id === 'copilot';
  const legacy = Array.isArray(provider.meters) ? provider.meters.filter(Boolean) : [];
  const matched = new Set();
  for (const w of quotaWindows(provider)) {
    if (!Number.isFinite(w.used_percent) && !Number.isFinite(Date.parse(w.resets_at))) continue;
    const pool = poolOf(w, provider), source = w.id || w.label || 'quota';
    if (provider.id === 'codex' && source === 'credits') continue;
    const identity = w.limit_identity || (provider.id === 'claude' && pool.id === 'main'
      ? (source === 'fiveHour' ? 'five_hour' : source === 'sevenDay' ? 'seven_day' : source) : source);
    const id = JSON.stringify(['window', pool.id, identity]);
    const used = Number.isFinite(w.used_percent) ? w.used_percent : null;
    const row = {id, pool, unit: '%', label: w.limit_label || w.raw_label || w.label || source,
      used, limit: 100, remaining: used === null ? null : 100 - used,
      primary: !w.hidden_by_default && !w.limit_extra && pool.id === 'main',
      source_window_id: source, resets_at: w.resets_at, estimated: w.estimated, stale: w.stale, captured_at: w.captured_at};
    const credits = copilot && pool.id === 'main' && legacy.find(m => m.id === source + '-credits');
    if (credits) {
      row.credits = credits;
      row.resets_at ||= credits.resets_at;
      matched.add(credits);
    }
    if (!rows.has(id) || rows.get(id).used === null || (source === identity && used !== null)) rows.set(id, row);
  }
  for (const m of legacy) {
    if (matched.has(m) || !['used', 'limit', 'remaining'].some(key => Number.isFinite(m[key]))) continue;
    const pool = poolOf(m, provider);
    const id = JSON.stringify(['meter', pool.id, m.id || m.label || 'balance']);
    rows.set(id, {...m, id, pool, label: m.label || m.id || 'Balance', primary: pool.id === 'main' && !m.hidden_by_default});
  }
  return [...rows.values()];
}

export function visibleLimitMeters(providers, settings) {
  const visibility = normalizeLimitVisibility(settings.limitVisibility);
  const hidden = settings.hiddenProviders || [];
  const selection = ['circle', 'pill'].includes(settings.shape) ? settings.widgetProviders : undefined;
  return providers.flatMap(provider => {
    const projected = provider.limit_meters;
    const usable = Array.isArray(projected) && projected.length && projected.every(validMeter) &&
      new Set(projected.map(row => row.id)).size === projected.length;
    const rows = usable ? projected : legacyMeters(provider);
    const pools = new Map();
    for (const row of rows) {
      const pool = poolOf(row, provider);
      const derivedId = `${provider.id}~${pool.id}`;
      if (hidden.includes(provider.id) || hidden.includes(derivedId)) continue;
      if (Array.isArray(selection) && !selection.includes(provider.id) && !selection.includes(derivedId)) continue;
      const creditFlag = row.id === RESET_CREDIT_METER_ID ? visibility[resetCreditKey(provider.id)] : undefined;
      const flag = creditFlag !== undefined ? creditFlag : visibility[limitKey(provider.id, row)];
      if (flag === false || (flag !== true && !row.primary && settings.showExtraWindows !== true)) continue;
      if (!pools.has(pool.id)) pools.set(pool.id, {...pool, meters: []});
      pools.get(pool.id).meters.push({...row, stale: row.stale ?? provider.stale,
        captured_at: row.captured_at ?? provider.captured_at});
    }
    return pools.size ? [{provider, pools: [...pools.values()]}] : [];
  });
}
