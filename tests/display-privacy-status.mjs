import assert from 'node:assert/strict';
import test from 'node:test';
import {displayProviders} from '../app/src/display-privacy.js';
import {renderTrayPopup} from '../app/src/tray-popup.js';
import {createRenderer} from '../app/src/themes/shared/render.js';
import {renderRound} from '../app/src/themes/shared/round.js';

const now = Date.parse('2026-12-02T18:00:00Z');
const email = 'fictional-owner@example.invalid';
const account = {name: 'Fictional Owner', email, organization: 'Fictional Org'};
const snapshot = {
  generated_at: new Date(now).toISOString(),
  providers: [{
    id: 'claude', state: 'OK', label: email, captured_at: new Date(now).toISOString(),
    account, plan: Object.values(account).join(' · '),
    windows: [{id:'custom', kind:'other', label:email, used_percent:12}],
    service_status: {indicator:'minor', checked_at:now / 1000, url:'https://example.invalid'},
  }, {
    id: 'codex', state: 'OK', label: 'Codex', captured_at: new Date(now).toISOString(),
    service_status: {indicator:'major', checked_at:now / 1000, url:'https://example.invalid'},
  }],
};
const widget = (settings, data = snapshot) => {
  const root = {};
  createRenderer('system')(root, data, {settings, now});
  return root.innerHTML;
};
const popup = (settings, data = snapshot) => renderTrayPopup(data, settings, 'claude', now);

test('service status is opt-in and uses canonical links in cards and both popup rows', () => {
  const settings = {status_badge:{enabled:true}};
  for (const render of [widget, popup]) {
    assert.doesNotMatch(render({}), /Service degraded/);
    const html = render(settings);
    assert.match(html, /href="https:\/\/status\.claude\.com"/);
    assert.match(html, /href="https:\/\/status\.openai\.com"/);
    assert.doesNotMatch(html, /https:\/\/example\.invalid/);
    const data = structuredClone(snapshot);
    data.providers[0].service_status.indicator = 'none';
    data.providers[1].service_status.checked_at -= 15 * 60;
    assert.doesNotMatch(render(settings, data), /Service degraded/);
  }
  const root = {};
  renderRound(root, snapshot, {...settings, shape:'circle'}, now);
  assert.match(root.innerHTML, /href="https:\/\/status\.claude\.com"/);
});

test('privacy controls account strings in widget, tray and Settings data, including attributes', () => {
  const hidden = {privacy:{hide_account:true}};
  for (const render of [widget, popup]) {
    assert.ok(render({}).includes(email));
    const html = render(hidden);
    for (const value of Object.values(account)) assert.ok(!html.includes(value));
    assert.match(html, /Account 1/);
  }
  const projected = displayProviders(snapshot.providers, hidden);
  assert.equal(projected[0].account, null);
  assert.ok(!JSON.stringify(projected).includes(email));
  assert.equal(snapshot.providers[0].account.email, email);
});

test('privacy hides standalone plans and scoped quota text without account metadata', () => {
  const hidden = {privacy:{hide_account:true}, showExtraWindows:true};
  const data = structuredClone(snapshot);
  const provider = data.providers[0];
  delete provider.account;
  provider.label = 'FictionalTeam';
  provider.plan = 'FictionalTeam enterprise';
  provider.windows[0].pool = {id:'fictionalteam', label:'FictionalTeam'};
  provider.windows[0].label = 'FictionalTeam model';
  for (const render of [widget, popup]) {
    assert.match(render({...hidden, privacy:{}}, data), /FictionalTeam/);
    assert.doesNotMatch(render(hidden, data), /fictionalteam/i);
  }
});

test('private round widget keeps derived provider identifiers out of HTML attributes', () => {
  const data = structuredClone(snapshot);
  const provider = data.providers[0];
  Object.assign(provider, {id:'claude~fictionalteam', baseId:'claude', label:'FictionalTeam'});
  provider.windows[0].kind = 'session';
  const root = {};
  renderRound(root, data, {shape:'circle', privacy:{hide_account:true}}, now);
  assert.doesNotMatch(root.innerHTML, /fictionalteam/i);
});
