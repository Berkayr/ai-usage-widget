import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import test from 'node:test';
import {browser} from './helpers/browser.mjs';
import {sampleWindow} from '../app/src/sample-window.js';

const sample = JSON.parse(await readFile(new URL('../app/src/sample-snapshot.json', import.meta.url)));
const claude = sample.providers.find(provider => provider.id === 'claude');
const shapes = ['portrait', 'landscape', 'square'];

test('Even-pace marker in rendered quota bars', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.navigate('/?sample', 'window.__AI_USAGE_DEMO__');
  const now = Date.now();
  const snapshot = {
    generated_at: new Date(now).toISOString(),
    providers: [{...claude, windows: claude.windows.filter(window => window.forecast).map(window => sampleWindow(window, now))}],
  };
  await b.evaluate(`__AI_USAGE_DEMO__.setSnapshot(${JSON.stringify(snapshot)})`);
  const themes = await b.evaluate('__AI_USAGE_DEMO__.themes.map(theme => theme.id)');
  assert.equal(themes.length, 17);
  const barSelector = '.quota-window :is(.meter,.segments,.dot-bar)';
  const markerSelector = '[data-pace-mark],.meter-pace-mark';

  for (const [mode, colorMode, forcedColors] of [
    ['default', 'calm', 'none'],
    ['mono', 'mono', 'none'],
    ['forced colors', 'calm', 'active'],
  ]) {
    await t.test(mode, async () => {
      await b.cdp('Emulation.setEmulatedMedia', {features: [{name: 'forced-colors', value: forcedColors}]});
      const {failures, checked} = await b.evaluate(`(async () => {
        const api = window.__AI_USAGE_DEMO__;
        const failures = [];
        let checked = 0;
        const visible = element => element.checkVisibility({opacityProperty: true, visibilityProperty: true});
        for (const theme of ${JSON.stringify(themes)}) for (const shape of ${JSON.stringify(shapes)}) {
          await api.setSettings({theme, shape, sizePreset: 'Medium', appearance: 'dark', colorMode: '${colorMode}', showPaceMarker: true, showExtraWindows: false});
          const bars = [...document.querySelectorAll('${barSelector}')].filter(visible);
          if (!bars.length) failures.push(theme + '/' + shape + ': no bars');
          checked += bars.length;
          for (const bar of bars) {
            const label = theme + '/' + shape + '/' + bar.closest('.quota-window').dataset.kind;
            const markers = [...bar.querySelectorAll('${markerSelector}')].filter(visible);
            if (markers.length !== 1) {
              failures.push(label + ': expected one visible marker, found ' + markers.length);
              continue;
            }
            const bounds = bar.getBoundingClientRect();
            const mark = markers[0].getBoundingClientRect();
            const tolerance = 0.5;
            if (!(mark.width > 0 && mark.height > 0 && mark.left >= bounds.left - tolerance &&
              mark.right <= bounds.right + tolerance && mark.top >= bounds.top - tolerance &&
              mark.bottom <= bounds.bottom + tolerance)) failures.push(label + ': marker outside bar or has zero size');
          }
        }
        return {failures, checked};
      })()`);
      assert.equal(checked, 102, 'Two quota bars in each of 51 theme/shape combinations');
      assert.equal(failures.length, 0, failures.join('\n'));
    });
  }

  await t.test('circle hides only the marks its buttons would cut', async () => {
    const {failures, shown, hidden} = await b.evaluate(`(async () => {
      const api = window.__AI_USAGE_DEMO__, snapshot = ${JSON.stringify(snapshot)}, failures = [];
      let shown = 0, hidden = 0;
      for (const theme of ${JSON.stringify(themes)}) for (const pace of [0, 25, 45, 50, 75]) {
        for (const window of snapshot.providers[0].windows) window.forecast.pace_expected = pace;
        await api.setSettings({theme, shape: 'circle', showPaceMarker: true, showExtraWindows: true, quoteEnabled: true});
        await api.setSnapshot(snapshot);
        const buttons = [...document.querySelectorAll('.header button,.quote-toggle,.all-limits-trigger')].map(el => el.getBoundingClientRect());
        for (const mark of document.querySelectorAll('.ring-pace-mark')) {
          const m = mark.getBoundingClientRect();
          const cut = buttons.some(r => m.right > r.left && m.left < r.right && m.bottom > r.top && m.top < r.bottom);
          const visible = getComputedStyle(mark).visibility === 'visible';
          if (visible === cut) failures.push(theme + '/' + pace + ': ' + (cut ? 'cut mark shown' : 'free mark hidden'));
          visible ? shown++ : hidden++;
        }
      }
      return {failures, shown, hidden};
    })()`);
    assert.equal(failures.length, 0, failures.join('\n'));
    assert.ok(shown && hidden, `${shown} shown, ${hidden} hidden`);
  });

  await t.test('disabled, unknown and stale forecasts omit markers', async () => {
    await b.cdp('Emulation.setEmulatedMedia', {features: []});
    const markers = () => b.evaluate(`document.querySelectorAll('${markerSelector},.ring-pace-mark').length`);
    await b.evaluate("__AI_USAGE_DEMO__.setSettings({theme:'liquid-glass', shape:'portrait', showPaceMarker:false})");
    assert.equal(await markers(), 0, 'disabled');
    await b.evaluate("__AI_USAGE_DEMO__.setSettings({showPaceMarker:true})");
    assert.ok(await markers(), 'fresh forecast');
    for (const [label, provider] of [
      ['unknown usage', {...snapshot.providers[0], windows: snapshot.providers[0].windows.map(window => ({...window, used_percent: null}))}],
      ['stale provider', {...snapshot.providers[0], stale: true}],
    ]) {
      await b.evaluate(`__AI_USAGE_DEMO__.setSnapshot(${JSON.stringify({...snapshot, providers: [provider]})})`);
      assert.equal(await markers(), 0, label);
    }
  });
});
