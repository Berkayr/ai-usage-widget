import assert from 'node:assert/strict';
import {countdown} from '../app/src/themes/dot-matrix/render.js';
import {dialStyles,renderRound} from '../app/src/themes/shared/round.js';
assert.equal(countdown(new Date(Date.now()-60000).toISOString()),'Awaiting refresh');
assert.equal(countdown(null),'RESET UNKNOWN');
const snapshot={providers:[{id:'claude',state:'OK',windows:[{kind:'session',used_percent:21,resets_at:new Date(Date.now()-60000).toISOString()},{kind:'weekly',used_percent:33}]}]};
for(const theme of Object.keys(dialStyles)){
 const root={innerHTML:''};
 renderRound(root,snapshot,{shape:'circle',theme,featuredProvider:'claude',colorMode:'calm'});
 assert.match(root.innerHTML,/Weekly 33%/);
 assert.match(root.innerHTML,/Awaiting refresh/);
 assert.ok(!root.innerHTML.includes('dial-elapsed'));
}
console.log('PASS: expired resets await refresh; all 10 circle themes retain Weekly and omit elapsed ticks');

const {test} = await import('node:test');
test('all limits is keyboard accessible beyond the widget row caps', {
  skip: !process.env.AI_USAGE_BROWSER_TESTS && 'enable browser acceptance on i9',
}, async t => {
  const {browser} = await import('../docs/tools/browser-harness.mjs');
  const b = await browser();
  t.after(() => b.close());
  await b.navigate('/?sample', 'window.__AI_USAGE_DEMO__');
  await b.cdp('Page.bringToFront');
  const fixture = {schema: 1, generated_at: new Date().toISOString(),
    providers: Array.from({length: 5}, (_, provider) => ({
      id: 'provider-' + provider, label: 'Provider ' + provider, state: 'OK',
      windows: Array.from({length: 8}, (_, row) => ({
        id: 'window-' + row, label: 'Quota ' + provider + ' · ' + row,
        kind: row === 0 ? 'session' : 'other', used_percent: row * 10, hidden_by_default: row > 0,
      })),
    })),
  };
  const getProviders = "document.querySelector('#providers').innerHTML";
  for (const [shape, width, height] of [['portrait', 700, 1600], ['portrait', 145, 700],
    ['circle', 260, 260], ['pill', 340, 100], ['square', 330, 330]]) {
    await b.cdp('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    await b.evaluate(`__AI_USAGE_DEMO__.setSettings({shape:'${shape}', showExtraWindows:false, historyEnabled:false, scale:100})`);
    await b.evaluate(`__AI_USAGE_DEMO__.setSnapshot(${JSON.stringify(fixture)})`);
    const before = await b.evaluate(getProviders);
    await b.evaluate('__AI_USAGE_DEMO__.setSettings({showExtraWindows:true})');
    assert.equal(await b.evaluate(getProviders), before, shape + ' summary bytes');
    await b.evaluate("document.querySelector('.all-limits-trigger').focus()");
    await b.cdp('Input.dispatchKeyEvent', {type:'keyDown',key:'Enter',code:'Enter',text:'\r',windowsVirtualKeyCode:13});
    await b.cdp('Input.dispatchKeyEvent', {type:'keyUp',key:'Enter',code:'Enter',windowsVirtualKeyCode:13});
    assert.deepEqual(await b.evaluate(`(() => {
      const panel = document.querySelector('.all-limits-panel');
      const list = panel.querySelector('.all-limits-list');
      list.scrollTop = list.scrollHeight;
      const last = list.querySelector('section:last-child li:last-child strong');
      const trigger = document.querySelector('.all-limits-trigger');
      return {label:last.textContent, rows:list.querySelectorAll('li').length, focused:panel.contains(document.activeElement),
        expanded:trigger.getAttribute('aria-expanded'), controls:trigger.getAttribute('aria-controls') === panel.id,
        reachable:last.getBoundingClientRect().bottom <= list.getBoundingClientRect().bottom + 1};
    })()`), {label: 'Quota 4 · 7', rows: 40, focused: true, expanded: 'true', controls: true, reachable: true});
    if (width === 145) {
      assert.deepEqual(await b.evaluate(`(() => {
        const panel = document.querySelector('dialog.all-limits-panel');
        const trigger = document.querySelector('.all-limits-trigger');
        const widget = document.querySelector('#widget').getBoundingClientRect();
        const bounds = panel.getBoundingClientRect();
        return {modal:panel.matches(':modal'), cardsHidden:!document.querySelector('#providers').checkVisibility({visibilityProperty:true}),
          triggerHidden:!trigger.checkVisibility({visibilityProperty:true}),
          coversWidget:bounds.left <= widget.left && bounds.right >= widget.right &&
            bounds.top <= widget.top && bounds.bottom + 1 >= Math.min(widget.bottom, innerHeight)};
      })()`), {modal: true, cardsHidden: true, triggerHidden: true, coversWidget: true});
    }
    await b.cdp('Input.dispatchKeyEvent', {type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27});
    await b.cdp('Input.dispatchKeyEvent', {type:'keyUp',key:'Escape',code:'Escape',windowsVirtualKeyCode:27});
    const closedWithFocus = `!document.querySelector('.all-limits-panel') &&
      document.activeElement.matches('.all-limits-trigger[aria-expanded="false"]:not([aria-controls])')`;
    assert.equal(await b.evaluate(closedWithFocus), true);
    await b.evaluate("document.querySelector('.all-limits-trigger').click(); document.querySelector('.all-limits-panel button').click()");
    assert.equal(await b.evaluate(closedWithFocus), true);
    await b.evaluate('__AI_USAGE_DEMO__.setSettings({showExtraWindows:false})');
    assert.equal(await b.evaluate(getProviders), before);
    assert.equal(await b.evaluate("document.querySelectorAll('.all-limits-trigger, #menu-all-limits').length"), 0);
  }
});
