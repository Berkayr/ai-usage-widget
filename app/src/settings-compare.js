// A null override clears an inherited value, while a missing key inherits it.
export function canonical(value, path = '') {
  if (value === null && path.startsWith('widgets.overrides.'))
    return null;
  if (value == null)
    return undefined;
  if (Array.isArray(value))
    return value.map(item => canonical(item, path) ?? null);
  if (typeof value !== 'object')
    return value;
  const entries =
      Object.entries(value)
          .flatMap(([ key, child ]) => {
            if (!path && key === 'providerPreview')
              return [];
            if (path === 'placement' || path.endsWith('.placement'))
              key = ({x_ratio : 'xRatio', y_ratio : 'yRatio'})[key] || key;
            const normalized = canonical(child, path ? `${path}.${key}` : key);
            return normalized === undefined ? [] : [ [ key, normalized ] ];
          })
          .sort(([ a ], [ b ]) => a.localeCompare(b));
  // An empty visibility map explicitly clears inherited pool choices.
  return entries.length || path === 'limitVisibility' || path.endsWith('.limitVisibility')
    ? Object.fromEntries(entries) : undefined;
}
export function equalSettings(a, b, path = '') {
  return JSON.stringify(canonical(a, path)) === JSON.stringify(canonical(b, path));
}
export function differingKeys(a, b, path = '') {
  return [...new Set([...Object.keys(a), ...Object.keys(b) ]) ].filter(
      key => !equalSettings({[key] : a[key]}, {[key] : b[key]}, path));
}
