import {providerNames} from './themes/dot-matrix/render.js';

const safeLabels = new Set(['5-hour', 'Weekly', 'Reset credits']);

export function providerDataKey(id, index, settings) {
  return settings?.privacy?.hide_account === true && !Object.hasOwn(providerNames, id)
    ? `provider-${index + 1}` : id;
}

export function displayProviders(providers, settings) {
  if (settings?.privacy?.hide_account !== true) return providers;
  return providers.map((provider, i) => {
    if (!provider || typeof provider !== 'object') return provider;
    const label = `Account ${i + 1}`;
    const names = typeof provider.account === 'string' ? [provider.account] :
      ['name', 'email', 'organization', 'organisation', 'label'].map(key => provider.account?.[key]);
    const knownAccount = value => typeof value === 'string' &&
      names.some(name => typeof name === 'string' && name.trim() && value.includes(name));
    const pools = new Map();
    const hideRows = rows => Array.isArray(rows) ? rows.map((row, index) => {
      if (!row || typeof row !== 'object') return row;
      const title = safeLabels.has(row.label) ? row.label : knownAccount(row.label) ? label : `Quota ${index + 1}`;
      const pool = row.pool;
      if (pool && !pools.has(pool.id)) pools.set(pool.id, pool.id === 'main' ? label : `Pool ${pools.size + 1}`);
      return {...row, label:title, raw_label:null, limit_label:title,
        ...(pool ? {pool:{...pool, label:pools.get(pool.id)}} : {})};
    }) : rows;
    const name = !knownAccount(provider.label) && Object.hasOwn(providerNames, provider.id)
      ? providerNames[provider.id] : label;
    return {...provider, label:name, account:null, plan:null, error:null,
      windows:hideRows(provider.windows), meters:hideRows(provider.meters),
      limit_meters:hideRows(provider.limit_meters)};
  });
}
