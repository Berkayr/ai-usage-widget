import assert from 'node:assert/strict';
import test from 'node:test';
import {browser} from './helpers/browser.mjs';

const reach = 9.5;
const edges = {left: [-reach, 0], right: [reach, 0], top: [0, -reach], bottom: [0, reach]};
const controls = {
  gear: '#gear', limits: '.all-limits-trigger', close: '.all-limits-panel button', range: '.history-controls button:nth-of-type(2)',
};
// The window of each shape at the smallest size.
const windows = {portrait: [145, 585], landscape: [289, 145], strip: [803, 139], square: [145, 145], circle: [145, 145], pill: [204, 51]};
const drawnOnly = '#widget button::before { content: none !important }';

for (const [shape, size] of Object.entries(windows)) {
  test(`Smallest ${shape} buttons take clicks across a 20px square`, async t => {
    const b = await browser();
    t.after(() => b.close());
    await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
    await b.evaluate(`addEventListener('click', event => {
      window.clicked = event.target;
      if (window.recording) event.stopImmediatePropagation();
    }, true)`);
    for (const view of ['no history', 'closed', 'history', 'limits']) {
      const [width, height] = view === 'history' ? [1200, 800] : size;
      await b.cdp('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
      await b.call(async function (shape, view) {
        window.recording = false;
        // Terminal's wide letters leave the least room between the header buttons.
        await window.__AI_USAGE_DEMO__.setSettings({shape, theme: 'terminal', sizeMode: 'fixed', sizePreset: 'Small', fineTune: 50,
          showExtraWindows: true, historyEnabled: view !== 'no history', historyMode: 'panel', historyPanelOpen: view === 'history'});
        if (view === 'limits') document.querySelector('.all-limits-trigger').click();
        await document.fonts.ready;
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        await Promise.all(document.getAnimations().map(animation => animation.finished));
        window.recording = true;
      }, shape, view);
      const names = {'no history': ['gear', 'limits'], closed: ['gear', 'limits'], history: ['gear', 'range'], limits: ['close']}[view];
      for (const name of names) {
        const box = await b.call(selector => {
          const {left, top, width, height} = document.querySelector(selector).getBoundingClientRect();
          return {x: left + width / 2, y: top + height / 2};
        }, controls[name]);
        const results = {};
        for (const [edge, [dx, dy]] of Object.entries(edges)) {
          const point = {x: box.x + dx, y: box.y + dy};
          await b.evaluate('window.clicked = null');
          await b.cdp('Input.dispatchMouseEvent', {type: 'mousePressed', buttons: 1, button: 'left', clickCount: 1, ...point});
          await b.cdp('Input.dispatchMouseEvent', {type: 'mouseReleased', buttons: 0, button: 'left', clickCount: 1, ...point});
          results[edge] = await b.call((selector, {x, y}, css) => {
            const own = document.querySelector(selector);
            const style = Object.assign(document.createElement('style'), {textContent: css});
            document.head.append(style);
            const drawn = document.elementFromPoint(x, y);
            style.remove();
            const button = drawn?.closest('button');
            // Only another button, or the end of the widget or its header, may take a side away.
            const header = own.closest('.header');
            const blocked = !drawn?.closest('#widget') || Boolean(button && button !== own) || Boolean(header && x > header.getBoundingClientRect().right);
            return window.clicked === own ? 'clicked' : blocked ? 'blocked' : 'missed';
          }, controls[name], point, drawnOnly);
        }
        const values = Object.values(results);
        assert.ok(!values.includes('missed') && values.filter(value => value === 'clicked').length >= 3,
          `${view} ${name}: ${JSON.stringify(results)}`);
      }
      const changed = await b.call(css => {
        const buttons = [...document.querySelectorAll('#widget :is(button, select, a)')].filter(el => el.checkVisibility({visibilityProperty: true}));
        const read = () => buttons.map(el => {
          const {left, top, right, bottom} = el.getBoundingClientRect();
          const owners = [];
          for (const x of [left + .25, (left + right) / 2, right - .25]) for (const y of [top + .25, (top + bottom) / 2, bottom - .25]) {
            owners.push(document.elementFromPoint(x, y) === el);
          }
          return {name: el.id || el.className || el.textContent, box: [left, top, right, bottom], owners};
        });
        const grown = read();
        const style = Object.assign(document.createElement('style'), {textContent: css});
        document.head.append(style);
        const drawn = read();
        style.remove();
        return grown.flatMap((after, index) => {
          const before = drawn[index];
          const lost = before.owners.some((own, point) => own && !after.owners[point]);
          return lost || String(before.box) !== String(after.box) ? [{before, after}] : [];
        });
      }, drawnOnly);
      assert.deepEqual(changed, [], `${view}: the wider area moved or covered another button`);
    }
  });
}
