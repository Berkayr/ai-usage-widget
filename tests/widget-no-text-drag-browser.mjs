import assert from 'node:assert/strict';
import test from 'node:test';
import {browser} from './helpers/browser.mjs';

test('dragging a quota row does not select or natively drag widget text', async t => {
  const b = await browser();
  t.after(() => b.close());
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__ && document.querySelector(".quota-window")');
  const point = await b.evaluate(`(() => {
    const row = document.querySelector('.quota-window');
    const bounds = row.getBoundingClientRect();
    return {x: bounds.left + bounds.width / 2, y: bounds.top + bounds.height / 2};
  })()`);
  await b.cdp('Input.dispatchMouseEvent', {type: 'mousePressed', x: point.x, y: point.y, button: 'left', buttons: 1});
  await b.cdp('Input.dispatchMouseEvent', {type: 'mouseMoved', x: point.x - 80, y: point.y, button: 'left', buttons: 1});
  await b.cdp('Input.dispatchMouseEvent', {type: 'mouseReleased', x: point.x - 80, y: point.y, button: 'left', buttons: 0});
  assert.equal(await b.evaluate('getSelection().toString()'), '');
  assert.equal(await b.evaluate(`(() => {
    const row = document.querySelector('.quota-window');
    return row.dispatchEvent(new DragEvent('dragstart', {bubbles: true, cancelable: true}));
  })()`), false);
});
