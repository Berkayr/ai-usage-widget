import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import test from 'node:test';
import {browser} from './helpers/browser.mjs';

const sample = JSON.parse(await readFile(new URL('../app/src/sample-providers-a1.json', import.meta.url)));

test('card history keeps keyboard focus through a passive snapshot redraw', async () => {
  const b = await browser();
  try {
    await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
    const result = await b.evaluate(`(async () => {
      const demo = window.__AI_USAGE_DEMO__;
      const snapshot = ${JSON.stringify(sample)};
      snapshot.providers = snapshot.providers.filter(p => ['claude', 'codex'].includes(p.id));
      await demo.setSnapshot(snapshot);
      await demo.setSettings({theme:'system', shape:'portrait', historyMode:'card', historyEnabled:true});
      const card = () => document.querySelector('[data-history-provider="codex"]');
      const press = (node, key) => node.dispatchEvent(new KeyboardEvent('keydown', {key, bubbles:true, cancelable:true}));
      const wait = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      card().focus();
      press(card(), 'Enter');
      await wait();
      const opened = card().getAttribute('aria-expanded');
      const previous = card();
      snapshot.generated_at = new Date().toISOString();
      await demo.setSnapshot(snapshot);
      const replaced = card() !== previous;
      const stillOpen = card().getAttribute('aria-expanded');
      const focused = document.activeElement === card();
      press(document.activeElement, ' ');
      await wait();
      const closed = card().getAttribute('aria-expanded');
      await demo.setSettings({providerOrder:['codex', 'claude']});
      const reordered = document.querySelector('[data-history-provider]') === card();
      const focusAfterReorder = document.activeElement === card();
      const gear = document.querySelector('#gear');
      gear.focus();
      await demo.setSnapshot(snapshot);
      const outsideUnchanged = document.activeElement === gear;
      card().focus();
      await demo.setSnapshot({...snapshot, providers:snapshot.providers.filter(p => p.id !== 'codex')});
      return {opened, replaced, stillOpen, focused, closed, reordered, focusAfterReorder,
        outsideUnchanged, removed:!card(), movedToOtherCard:document.activeElement.matches('.provider-card')};
    })()`);
    assert.deepEqual(result, {opened:'true', replaced:true, stillOpen:'true', focused:true, closed:'false',
      reordered:true, focusAfterReorder:true, outsideUnchanged:true, removed:true, movedToOtherCard:false});
  } finally {
    await b.close();
  }
});
