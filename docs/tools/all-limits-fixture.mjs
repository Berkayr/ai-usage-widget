import { readFile } from 'node:fs/promises';
import { RESET_CREDIT_METER_ID, visibleLimitMeters } from '../../app/src/limits.js';

const sample = JSON.parse(await readFile(new URL('../../app/src/sample-providers-a1.json', import.meta.url), 'utf8'));

function extraWindow(base, id, poolId, poolLabel, label, used_percent) {
  return { ...base, id, label, used_percent, hidden_by_default: true, pool: { id: poolId, label: poolLabel } };
}

export function allLimitsSnapshot(now = Date.now()) {
  const stamp = new Date(now).toISOString();
  const providers = sample.providers.filter(p => ['claude', 'codex', 'gemini'].includes(p.id)).map(provider => {
    const [session, weekly] = provider.windows;
    let windows = provider.windows;
    if (provider.id === 'claude') windows = [
      session, weekly,
      extraWindow(weekly, 'seven_day_opus', 'opus', 'Opus', 'Opus · weekly', 17),
      extraWindow(weekly, 'seven_day_sonnet', 'sonnet', 'Sonnet', 'Sonnet · weekly', 35)
    ];
    if (provider.id === 'codex') windows = [
      session, weekly,
      extraWindow(session, 'nova-primary', 'nova', 'Nova', 'Nova · 5 hour', 14),
      extraWindow(weekly, 'nova-secondary', 'nova', 'Nova', 'Nova · 7 day', 52)
    ];
    if (provider.id === 'gemini') windows = windows.map(window => window.id.startsWith('claude-')
      ? extraWindow(window, window.id, 'claude-and-gpt-models', 'Claude and GPT models', window.label, window.used_percent)
      : window);
    const record = {
      id: provider.id, label: provider.label, plan: 'DEMO', state: 'OK', captured_at: stamp,
      windows: windows.map(window => ({
        ...window, resets_at: new Date(now + window.resets_in_minutes * 60000).toISOString()
      }))
    };
    if (record.id === 'codex') {
      const [group] = visibleLimitMeters([record], { showExtraWindows: true });
      record.limit_meters = group.pools.flatMap(pool => pool.meters);
      record.limit_meters.push({ id: RESET_CREDIT_METER_ID, label: 'Reset credits', unit: 'credits',
        remaining: 3, primary: false, credit_expiries: [new Date(now + 86400000).toISOString()] });
    }
    if (record.id === 'claude') {
      const [group] = visibleLimitMeters([record], { showExtraWindows: true });
      record.limit_meters = group.pools.flatMap(pool => pool.meters);
      const later = new Date(now + 90 * 86400000).toISOString();
      record.limit_meters.push({ id: RESET_CREDIT_METER_ID, label: 'Reset credits', unit: 'credits',
        remaining: 1, primary: false, credit_expiries: [later], expires_at: later,
        grants: [
          { label: 'New model launch: one reset', left: 1, total: 1, ends_at: later, usable_now: true },
          { label: 'One full limit reset', left: 0, total: 1, ends_at: new Date(now + 4 * 86400000).toISOString(), usable_now: false }
        ] });
    }
    return record;
  });
  return { generated_at: stamp, providers };
}
