export function sampleWindow(window, now) {
  const after = minutes => new Date(now + minutes * 60_000).toISOString();
  const forecast = window.forecast;
  return {
    ...window,
    resets_at: Number.isFinite(window.resets_in_minutes) ? after(window.resets_in_minutes) : null,
    ...(forecast && {forecast: {
      ...forecast,
      computed_at: after(0),
      exhausts_at: Number.isFinite(forecast.minutes_to_limit) ? after(forecast.minutes_to_limit) : null
    }})
  };
}
