const accountFields = ['name', 'email', 'organization', 'organisation', 'label'];

function accountNames(account) {
  const values = typeof account === 'string' ? [account] : accountFields.map(key => account?.[key]);
  return [...new Set(values.filter(value => typeof value === 'string' && value.trim()))]
    .sort((a, b) => b.length - a.length);
}

function redact(value, names, label) {
  if (typeof value === 'string') {
    for (const name of names) value = value.replaceAll(name, label);
  } else if (Array.isArray(value)) {
    return value.map(child => redact(child, names, label));
  } else if (value && typeof value === 'object') {
    return Object.fromEntries(Object.entries(value).map(([key, child]) =>
      [key, key === 'account' ? null : redact(child, names, label)]));
  }
  return value;
}

export function displayProviders(providers, settings) {
  if (settings?.privacy?.hide_account !== true) return providers;
  return providers.map((provider, i) => provider?.account == null ? provider :
    redact(provider, accountNames(provider.account), `Account ${i + 1}`));
}
