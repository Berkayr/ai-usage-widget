import assert from 'node:assert/strict';
import test from 'node:test';
import { createRenderer } from '../app/src/themes/shared/render.js';
import { renderRound } from '../app/src/themes/shared/round.js';
import { forecastExpiresAt } from '../app/src/themes/shared/forecast.js';
import { sampleWindow } from '../app/src/sample-window.js';

const start = Date.parse('2026-12-02T18:00:00Z');
const after = minutes => new Date(start + minutes * 60_000).toISOString();
const projection = { minutes_to_limit: 78, exhausts_at: after(78), will_last: false, pace_expected: 25, pace_delta: 8 };
const window = { kind: 'session', used_percent: 33, resets_at: after(180), forecast: projection };
const snapshot = (quota = {}, provider = {}) => ({ providers: [{id: 'claude', state: 'OK', windows: [{...window, ...quota}], ...provider}] });
const render = ({type = 'system', shape = 'portrait', now = start, settings, quota, provider} = {}) => {
  const root = {};
  const options = {shape, featuredProvider: 'first', ...settings};
  if (shape === 'circle' || shape === 'pill') renderRound(root, snapshot(quota, provider), {...options, theme: type}, now);
  else createRenderer(type)(root, snapshot(quota, provider), {settings: options, now});
  return root.innerHTML;
};

test('shows local limit and reset times in the title and accessible label', () => {
  const html = render();
  assert.match(html, /<b [^>]+title="Limit in ~1h 18m\. At this pace/);
  assert.match(html, /class="forecast-line" title="At this pace the limit is reached around [^"]+, before the reset at [^"]+" aria-label="At this pace the limit is reached around [^"]+, before the reset at [^"]+">Limit in ~1h 18m/);
  assert.match(render({quota: {resets_at: after(3800), forecast: {...projection, minutes_to_limit: 3120, exhausts_at: after(3120)}}}), /Limit in ~2d 4h/);
});

test('recomputes from exhaustion time, warns below one hour and stops at zero', () => {
  assert.match(render({now: Date.parse(after(18))}), /class="forecast-line" title=.*>Limit in ~1h 0m/);
  assert.match(render({now: Date.parse(after(19))}), /class="forecast-line" data-severity="warning"[^>]+>Limit in ~59m/);
  assert.match(render({now: Date.parse(after(79))}), /Limit in ~0m/);
  assert.doesNotMatch(render({now: Date.parse(after(180))}), /forecast-line/);
});

test('expires the projection and pace marker from the measurement, not the latest provider read', () => {
  const quota = {captured_at: after(0), forecast: {...projection, computed_at: after(0)}};
  const boundary = Date.parse(after(10));
  const provider = {captured_at: after(9)};
  const redrawAt = forecastExpiresAt(provider, {...window, ...quota}, boundary);
  assert.equal(redrawAt, boundary + 1);
  for (const shape of ['portrait', 'circle']) {
    const marker = shape === 'portrait' ? /meter-pace-mark/ : /ring-pace-mark/;
    const at = (now, reading = quota) => render({shape, now, quota: reading, provider});
    assert.match(at(boundary), /forecast-line/);
    assert.match(at(boundary), marker);
    assert.doesNotMatch(at(redrawAt), /forecast-line|Limit in ~/);
    assert.doesNotMatch(at(redrawAt), marker);
    assert.match(at(redrawAt), /33%/);
    assert.match(at(redrawAt, {...quota, captured_at: after(9),
      forecast: {...quota.forecast, computed_at: after(9)}}), /forecast-line/);
  }
});

test('legacy forecasts use their available window or provider timestamp', () => {
  const now = Date.parse(after(11));
  assert.doesNotMatch(render({now, quota: {captured_at: after(0)}, provider: {captured_at: after(10)}}), /forecast-line/);
  assert.doesNotMatch(render({now, provider: {last_success_at: after(0)}}), /forecast-line/);
  assert.match(render({now, provider: {captured_at: after(10)}}), /forecast-line/);
  assert.match(render({now}), /forecast-line/);
  assert.match(render({now, quota: sampleWindow({...window, resets_in_minutes: 180,
    forecast: {...projection, computed_at: after(0)}}, now)}), /forecast-line/);
});

test('does not trust an invalid or future forecast measurement', () => {
  for (const computed_at of ['invalid', after(1)]) {
    assert.doesNotMatch(render({quota: {forecast: {...projection, computed_at}}, provider: {captured_at: after(0)}}), /forecast-line/);
  }
});

test('hides absent, invalid, unknown, stale and will-last projections', () => {
  for (const forecast of [undefined, {...projection, will_last: true}, {...projection, minutes_to_limit: null},
    {...projection, minutes_to_limit: '78'}, {...projection, minutes_to_limit: -1}, {...projection, exhausts_at: 'invalid'},
    {...projection, exhausts_at: after(180)}]) {
    assert.doesNotMatch(render({quota: {forecast}}), /forecast-line/);
  }
  for (const quota of [{estimated:true}, {stale:true}, {used_percent:null}, {used_percent: 0}, {used_percent:100},
    {resets_at:null}, {resets_at:'invalid'}]) {
    assert.doesNotMatch(render({quota}), /forecast-line|meter-pace-mark/);
  }
  for (const provider of [{stale:true}, {state:'STALE'}, {state:'RATE_LIMITED'}]) {
    assert.doesNotMatch(render({provider}), /forecast-line|meter-pace-mark/);
  }
});

test('marks the correct bar, dot, segment and ring positions', t => {
  const priorDocument = globalThis.document;
  const priorStyle = globalThis.getComputedStyle;
  globalThis.document = {querySelector: () => ({clientWidth: 340}), documentElement: {dataset: {dotCount: 20}}};
  globalThis.getComputedStyle = () => ({fontSize: '16px'});
  t.after(() => {
    globalThis.document = priorDocument;
    globalThis.getComputedStyle = priorStyle;
  });
  assert.match(render(), /class="meter-pace-mark" style="--pace-position:25%"/);
  for (const type of ['dot-matrix', 'terminal']) {
    const segments = [...render({type}).matchAll(/<i [^>]+><\/i>/g)];
    assert.equal(segments.length, 20);
    assert.equal(segments.findIndex(([html]) => html.includes('data-pace-mark')), 5);
  }
  assert.match(render({type: 'circular-rings'}), /class="ring-pace-mark"[^>]+rotate\(90 80 80\)/);
  assert.match(render({shape: 'circle'}), /class="ring-pace-mark"[^>]+rotate\(90 170 170\)/);
  assert.match(render({shape: 'circle'}), /Limit in ~1h 18m/);
  assert.doesNotMatch(render({shape: 'pill'}), /meter-pace-mark/);
  assert.match(render({shape: 'pill', settings: {scale:120}}), /meter-pace-mark/);
  const willLast = {...projection, will_last: true, minutes_to_limit: null, exhausts_at: null, pace_expected: 0};
  assert.match(render({quota: {forecast: willLast}}), /--pace-position:0%/);
  assert.doesNotMatch(render({quota: {forecast: {...projection, pace_expected: 101}}}), /meter-pace-mark/);
});

test('renders signed delta only when enabled for Portrait or Landscape', () => {
  const settings = {showPaceDelta: true};
  assert.doesNotMatch(render(), /pace-delta/);
  assert.match(render({settings}), /class="pace-delta" data-severity="warning"[^>]+>⇡8%/);
  assert.match(render({shape:'landscape', settings, quota:{forecast:{...projection, pace_delta:-5}}}), /class="pace-delta" title="5 percentage points behind even pace"[^>]+>⇣5%/);
  assert.doesNotMatch(render({shape:'square', settings}), /pace-delta/);
  assert.doesNotMatch(render({settings, quota:{forecast:{...projection, pace_delta:-.2}}}), /pace-delta/);
});

test('display settings independently disable their forecast elements', () => {
  assert.doesNotMatch(render({settings:{showForecast:false}}), /forecast-line/);
  assert.match(render({settings:{showForecast:false}}), /meter-pace-mark/);
  assert.doesNotMatch(render({settings:{showPaceMarker:false}}), /meter-pace-mark/);
  assert.match(render({settings:{showPaceMarker:false}}), /forecast-line/);
  assert.doesNotMatch(render({shape:'circle', settings:{showForecast:false, showPaceMarker:false}}), /forecast-line|ring-pace-mark/);
});

test('the card heading counts down to the only known quota reset', () => {
  const heading = options => render(options).match(/class="heading-reset"[^>]*>([^<]*)</)[1];
  assert.equal(heading({}), '3h 0m');
  assert.equal(heading({quota: {kind: 'weekly'}}), '3h 0m');
  assert.equal(heading({quota: {resets_at: null}}), 'RESET UNKNOWN');
  assert.equal(heading({provider: {id: 'openrouter', windows: [], meters: [{label: 'Credit balance', unit: 'USD', remaining: 4}]}}), '');
});
