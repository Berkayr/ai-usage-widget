import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mountHistory} from '../app/src/history.js';

class FakeClassList {
  constructor(owner) {
    this._owner = owner;
    this._set = new Set();
  }
  add(...names) {
    for (const name of names) {
      if (name) this._set.add(name);
    }
  }
  remove(...names) {
    for (const name of names) this._set.delete(name);
  }
  contains(name) {
    return this._set.has(name);
  }
  toggle(name, force) {
    const on = force === undefined ? !this._set.has(name) : Boolean(force);
    if (on) this._set.add(name);
    else this._set.delete(name);
    return on;
  }
}

function matchesSingle(el, selector, scopeRoot) {
  if (selector.startsWith(':scope > ')) {
    if (!scopeRoot || el.parentNode !== scopeRoot) return false;
    return matchesSingle(el, selector.slice(':scope > '.length), scopeRoot);
  }
  if (selector.startsWith('.')) return el.classList.contains(selector.slice(1));
  if (selector.startsWith('#')) return el.id === selector.slice(1);
  return el.tagName === selector.toUpperCase();
}

function matchesAny(el, selector, scopeRoot) {
  return selector.split(',').some(part => matchesSingle(el, part.trim(), scopeRoot));
}

class FakeElement {
  constructor(tagName) {
    this.tagName = tagName.toUpperCase();
    this.children = [];
    this.parentNode = null;
    this.attributes = {};
    this.dataset = {};
    this.classList = new FakeClassList(this);
    this.options = [];
    this.value = '';
    this.textContent = '';
    this.innerHTML = '';
    this.tabIndex = -1;
    this.onclick = null;
    this.onkeydown = null;
    this.onchange = null;
    this._id = '';
  }
  get id() {
    return this._id;
  }
  set id(value) {
    this._id = String(value);
    this.attributes.id = this._id;
  }
  get className() {
    return [...this.classList._set].join(' ');
  }
  set className(value) {
    this.classList._set = new Set(String(value).split(/\s+/).filter(Boolean));
  }
  setAttribute(name, value) {
    const str = String(value);
    this.attributes[name] = str;
    if (name === 'id') this._id = str;
    if (name === 'class') this.className = str;
  }
  getAttribute(name) {
    return this.attributes[name] ?? null;
  }
  append(...nodes) {
    for (const node of nodes) {
      if (node.parentNode) node.remove();
      node.parentNode = this;
      this.children.push(node);
    }
  }
  insertBefore(node, ref) {
    if (node.parentNode) node.remove();
    node.parentNode = this;
    const index = ref ? this.children.indexOf(ref) : -1;
    if (index >= 0) this.children.splice(index, 0, node);
    else this.children.push(node);
  }
  before(...nodes) {
    if (!this.parentNode) return;
    for (const node of nodes) this.parentNode.insertBefore(node, this);
  }
  remove() {
    if (!this.parentNode) return;
    const index = this.parentNode.children.indexOf(this);
    if (index >= 0) this.parentNode.children.splice(index, 1);
    this.parentNode = null;
  }
  add(option) {
    this.options.push(option);
    this.append(option);
  }
  focus() {}
  closest(selector) {
    let current = this;
    while (current) {
      if (matchesAny(current, selector, null)) return current;
      current = current.parentNode;
    }
    return null;
  }
  querySelectorAll(selector) {
    const result = [];
    const seen = new Set();
    const visit = node => {
      for (const child of node.children) {
        if (!seen.has(child) && matchesAny(child, selector, this)) {
          seen.add(child);
          result.push(child);
        }
        visit(child);
      }
    };
    visit(this);
    return result;
  }
  querySelector(selector) {
    return this.querySelectorAll(selector)[0] ?? null;
  }
}

class FakeOption extends FakeElement {
  constructor(text = '', value = text) {
    super('option');
    this.text = String(text);
    this.textContent = String(text);
    this.value = String(value);
  }
}

function withFakeDom(fn) {
  const prevDoc = globalThis.document;
  const prevOption = globalThis.Option;
  const prevRaf = globalThis.requestAnimationFrame;
  globalThis.document = {createElement: tag => new FakeElement(tag)};
  globalThis.Option = FakeOption;
  globalThis.requestAnimationFrame = cb => { cb(); return 0; };
  try {
    return fn();
  } finally {
    globalThis.document = prevDoc;
    globalThis.Option = prevOption;
    globalThis.requestAnimationFrame = prevRaf;
  }
}

function buildShell(pagedProviders) {
  const widget = document.createElement('main');
  const root = document.createElement('div');
  const gear = document.createElement('button');
  gear.id = 'gear';
  widget.append(root, gear);
  for (const p of pagedProviders) {
    const card = document.createElement('article');
    card.className = 'provider-card';
    card.dataset.providerId = p.id;
    root.append(card);
  }
  return {widget, root};
}

const NOW = new Date(2026, 10, 24, 5, 0);
const ALL_PROVIDERS = [
  {id: 'claude', label: 'Claude Code', history: {scope: 'local', daily: [{date: '2026-11-24', tokens: 100}]}},
  {id: 'gemini', label: 'Gemini'},
  {id: 'copilot', label: 'Copilot'},
  {id: 'jetbrains', label: 'JetBrains'},
  {id: 'codex', label: 'OpenAI Codex', history: {scope: 'account', daily: [{date: '2026-11-24', tokens: 200}]}},
];
const PAGE_1 = ALL_PROVIDERS.slice(0, 4);
const PAGE_2 = ALL_PROVIDERS.slice(4, 8);

function sectionHtml(bodyHtml, id) {
  const match = bodyHtml.match(new RegExp(`<section class="history-section" data-history-provider="${id}"[\\s\\S]*?</section>`));
  return match ? match[0] : '';
}

test('stacked and single panel keep 300 Today total and Claude+Codex scope across pages 1 -> 2 -> 1', () => {
  withFakeDom(() => {
    const state = {days: 30, provider: 'all'};
    const mountStacked = paged => {
      const {widget, root} = buildShell(paged);
      const open = mountHistory(
        widget,
        root,
        paged,
        {historyMode: 'panel', historyPanelLayout: 'stacked', historyPanelOpen: true},
        state,
        () => {},
        () => {},
        NOW,
        ALL_PROVIDERS,
      );
      assert.equal(open, true);
      const body = widget.querySelector('.history-panel').children[1].innerHTML;
      assert.match(sectionHtml(body, 'all'), /<span>Today<b>300<\/b><\/span>/);
      assert.ok(sectionHtml(body, 'claude'), 'Claude section present');
      assert.ok(sectionHtml(body, 'codex'), 'Codex section present');
      for (const omitted of ['gemini', 'copilot', 'jetbrains']) {
        assert.equal(sectionHtml(body, omitted), '', `${omitted} must stay excluded`);
      }
    };

    mountStacked(PAGE_1);
    mountStacked(PAGE_2);
    mountStacked(PAGE_1);

    // Single layout preserves Codex selection across page changes and totals 300 for All tools.
    const singleState = {days: 30, provider: 'codex'};
    for (const paged of [PAGE_1, PAGE_2, PAGE_1]) {
      const {widget, root} = buildShell(paged);
      mountHistory(
        widget,
        root,
        paged,
        {historyMode: 'panel', historyPanelLayout: 'single', historyPanelOpen: true},
        singleState,
        () => {},
        () => {},
        NOW,
        ALL_PROVIDERS,
      );
      const panel = widget.querySelector('.history-panel');
      const select = panel.children[0].children[0];
      assert.deepEqual(select.options.map(o => o.value), ['all', 'claude', 'codex']);
      assert.equal(select.value, 'codex');
      assert.match(panel.children[1].innerHTML, /<span>Today<b>200<\/b><\/span>/);
    }

    singleState.provider = 'all';
    for (const paged of [PAGE_1, PAGE_2]) {
      const {widget, root} = buildShell(paged);
      mountHistory(
        widget,
        root,
        paged,
        {historyMode: 'panel', historyPanelLayout: 'single', historyPanelOpen: true},
        singleState,
        () => {},
        () => {},
        NOW,
        ALL_PROVIDERS,
      );
      const body = widget.querySelector('.history-panel').children[1].innerHTML;
      assert.match(body, /<span>Today<b>300<\/b><\/span>/);
    }
  });
});

test('under and card modes keep full total scope while mapping cards to the paged list', () => {
  withFakeDom(() => {
    // Page 1 in under mode: only Claude (card 0) gets mini history; top total is 300.
    const p1 = buildShell(PAGE_1);
    mountHistory(p1.widget, p1.root, PAGE_1, {historyMode: 'under'}, {}, () => {}, () => {}, NOW, ALL_PROVIDERS);
    assert.equal(p1.widget.querySelector('.history-total').innerHTML, 'All tools · Today 300 · 7d 300 · partial');
    const p1Cards = p1.root.querySelectorAll('.provider-card');
    assert.equal(p1Cards[0].querySelectorAll('.usage-history').length, 1);
    assert.match(p1Cards[0].querySelector('.usage-history').innerHTML, /Today 100/);
    assert.match(p1Cards[0].querySelector('.usage-history').innerHTML, /<b>LOCAL<\/b>/);
    for (let i = 1; i < p1Cards.length; i++) {
      assert.equal(p1Cards[i].querySelectorAll('.usage-history').length, 0);
    }

    // Page 2 in under mode: Codex (card 0 on page 2) gets Codex mini history; top total remains 300.
    const p2 = buildShell(PAGE_2);
    mountHistory(p2.widget, p2.root, PAGE_2, {historyMode: 'under'}, {}, () => {}, () => {}, NOW, ALL_PROVIDERS);
    assert.equal(p2.widget.querySelector('.history-total').innerHTML, 'All tools · Today 300 · 7d 300 · partial');
    const p2Cards = p2.root.querySelectorAll('.provider-card');
    assert.equal(p2Cards.length, 1);
    assert.equal(p2Cards[0].querySelectorAll('.usage-history').length, 1);
    assert.match(p2Cards[0].querySelector('.usage-history').innerHTML, /Today 200/);
    assert.match(p2Cards[0].querySelector('.usage-history').innerHTML, /<b>ACCOUNT<\/b>/);

    // Card mode on page 2: clicking card 0 opens Codex (not Claude), with top total 300.
    const cardState = {open: null};
    let redraws = 0;
    const c2 = buildShell(PAGE_2);
    mountHistory(c2.widget, c2.root, PAGE_2, {historyMode: 'card'}, cardState, () => { redraws++; }, () => {}, NOW, ALL_PROVIDERS);
    const codexCard = c2.root.querySelectorAll('.provider-card')[0];
    assert.equal(codexCard.dataset.historyProvider, 'codex');
    assert.equal(codexCard.getAttribute('aria-label'), 'OpenAI Codex usage history');
    codexCard.onclick({target: codexCard});
    assert.equal(cardState.open, 'codex');
    assert.equal(redraws, 1);

    const c2Open = buildShell(PAGE_2);
    mountHistory(c2Open.widget, c2Open.root, PAGE_2, {historyMode: 'card'}, cardState, () => {}, () => {}, NOW, ALL_PROVIDERS);
    assert.equal(c2Open.widget.querySelector('.history-total').innerHTML, 'All tools · Today 300 · 7d 300 · partial');
    assert.match(c2Open.root.querySelectorAll('.provider-card')[0].querySelector('.usage-history').innerHTML, /<span>Today<b>200<\/b><\/span>/);
  });
});

test('panel scope respects caller-selected subset for round shapes', () => {
  withFakeDom(() => {
    const selectedProviders = ALL_PROVIDERS.slice(0, 3);
    const {widget, root} = buildShell(selectedProviders);
    mountHistory(
      widget,
      root,
      selectedProviders,
      {historyMode: 'panel', historyPanelLayout: 'single', historyPanelOpen: true},
      {days: 30},
      () => {},
      () => {},
      NOW,
      selectedProviders,
    );
    const panel = widget.querySelector('.history-panel');
    const select = panel.children[0].children[0];
    assert.deepEqual(select.options.map(o => o.value), ['claude']);
    assert.match(panel.children[1].innerHTML, /<span>Today<b>100<\/b><\/span>/);
  });
});

test('3 and 6 month panel views include older records and keep missing days blank', () => {
  withFakeDom(() => {
    const codex = {id:'codex', label:'OpenAI Codex', history:{scope:'account', local:{}, daily:[
      {date:'2026-06-01', tokens:600},
      {date:'2026-09-01', tokens:300},
      {date:'2026-11-24', tokens:100, source:'local', partial:true},
    ]}};
    const providers = [ALL_PROVIDERS[0], codex];
    const state = {days:30};
    for (const [days, label] of [[90,'3 months'],[180,'6 months']]) {
      const {widget,root} = buildShell(providers);
      const mount = () => mountHistory(widget,root,providers,
        {historyMode:'panel',historyPanelOpen:true},state,()=>{},()=>{},NOW);
      mount();
      widget.querySelector('.history-controls').children.find(b=>b.textContent === label).onclick();
      assert.equal(state.days,days);
      mount();
      const body = widget.querySelector('.history-body').innerHTML;
      const all = sectionHtml(body,'all');
      const section = sectionHtml(body,'codex');
      assert.equal((all.match(/class="history-bar"/g)||[]).length,days);
      assert.match(all,/2026-09-01 · 300/);
      assert.equal(all.includes('2026-06-01 · 600'),days === 180);
      assert.match(section,/Today<b>100 <small class="history-stat-note">local only/);
      assert.match(section,/2026-11-23 · No data/);
    }
  });
});

test('Codex Today distinguishes missing local records from an observed zero', () => {
  withFakeDom(() => {
    const history = {scope:'account',local:{},daily:[]};
    const providers = [{id:'codex',history}];
    const {widget,root} = buildShell(providers);
    const render = () => {
      mountHistory(widget,root,providers,{historyMode:'panel',historyPanelLayout:'single',
        historyPanelOpen:true},{days:1},()=>{},()=>{},NOW);
      return widget.querySelector('.history-body').innerHTML;
    };
    assert.match(render(),/No local records today/);
    history.daily = [{date:'2026-11-24',tokens:0}];
    assert.match(render(),/0 tokens today/);
  });
});

test('Today identifies hourly chart coverage separately from daily totals', () => {
  withFakeDom(() => {
    const local = {id:'claude', label:'Claude Code', history:{scope:'local',
      daily:[{date:'2026-11-24', tokens:100}], today_hourly:[100]}};
    const account = {id:'codex', label:'OpenAI Codex', history:{scope:'account',
      daily:[{date:'2026-11-24', tokens:200}]}};
    const providers = [local, account];
    const state = {days:1, provider:'all'};
    const render = () => {
      const {widget,root} = buildShell(providers);
      mountHistory(widget,root,providers,{historyMode:'panel',historyPanelLayout:'single',
        historyPanelOpen:true},state,()=>{},()=>{},NOW);
      return widget.querySelector('.history-body').innerHTML;
    };
    let html = render();
    assert.match(html,/Today<b>300<\/b>/);
    assert.match(html,/Hourly chart · local logs only/);
    assert.match(html,/Daily totals may include account-wide usage/);
    assert.match(html,/OpenAI Codex · 200 · no hourly data/);
    assert.doesNotMatch(html,/OpenAI Codex · 200 · partial/);
    account.history.daily = [];
    assert.match(render(),/OpenAI Codex · No data yet today · no hourly data/);

    // A recorded local fallback belongs in the hourly chart.
    account.history.daily = [{date:'2026-11-24',tokens:42,source:'local',partial:true}];
    account.history.today_hourly = [42];
    html = render();
    assert.match(html,/OpenAI Codex · 42 · local only/);
    assert.doesNotMatch(html,/no hourly data/);
    state.provider = 'codex';
    assert.match(render(),/Hourly chart · local logs only/);
    state.days = 7;
    assert.doesNotMatch(render(),/Hourly chart · local logs only/);
  });
});

test('history price uses only the selected range and preserves a measured zero', () => {
  withFakeDom(() => {
    const today = {date:'2026-11-24', tokens:100, cost:null};
    const history = {scope:'local', daily:[{date:'2026-11-23', tokens:200, cost:1.25}, today]};
    const providers = [{id:'claude', history}];
    const {widget,root} = buildShell(providers);
    const render = days => {
      mountHistory(widget,root,providers,{historyMode:'panel',historyPanelLayout:'single',
        historyPanelOpen:true},{days},()=>{},()=>{},NOW);
      return widget.querySelector('.history-body').innerHTML;
    };
    assert.doesNotMatch(render(1), /class="history-price"/);
    assert.match(render(7), /≈ \$1\.25 at API prices/);
    today.cost = 0;
    assert.match(render(1), /≈ \$0\.00 at API prices/);
  });
});

test('history price discloses excluded tokens only in the selected range', () => withFakeDom(() => {
  const today = {date:'2026-11-24', tokens:100, cost:0, unpriced_tokens:0};
  const yesterday = {date:'2026-11-23', tokens:40, cost:null, unpriced_tokens:40};
  const history = {scope:'local', missing_days_unknown:true, daily:[today], totals:{unpriced_tokens:40}};
  const providers = [{id:'claude',history}];
  const {widget,root} = buildShell(providers);
  const priceLine = (days, historyCost = true) => {
    mountHistory(widget,root,providers,{historyMode:'panel',historyPanelLayout:'single',
      historyPanelOpen:true,historyCost},{days},()=>{},()=>{},NOW);
    return widget.querySelector('.history-body').innerHTML.match(/<p class="history-price"[^>]*>(.*?)<\/p>/)?.[1];
  };
  assert.equal(priceLine(1), '≈ $0.00 at API prices');
  assert.equal(priceLine(7), '≈ $0.00 at API prices');
  history.daily.unshift(yesterday);
  assert.equal(priceLine(7), '≈ $0.00 at API prices · priced tokens only');
  today.unpriced_tokens = 20;
  assert.equal(priceLine(1), '≈ $0.00 at API prices · priced tokens only');
  assert.equal(priceLine(1,false), undefined);
  delete today.unpriced_tokens;
  assert.equal(priceLine(1), '≈ $0.00 at API prices · coverage unknown');
  assert.equal(priceLine(7), '≈ $0.00 at API prices · priced tokens only');
  today.cost = null;
  assert.equal(priceLine(7), undefined);
}));

test('computer price estimates disclose coverage even outside the selected chart range', () => withFakeDom(() => {
  const history = {scope:'local', daily:[], machines:[
    {id:'linux',tokens:107,cost:4,unpriced_tokens:7},
    {id:'windows',tokens:1,cost:0,unpriced_tokens:0},
    {id:'macos',tokens:50,cost:2},
    {id:'unknown',tokens:5,cost:null,unpriced_tokens:5},
  ]};
  const providers = [{id:'claude',history}];
  const {widget,root} = buildShell(providers);
  const render = historyCost => {
    mountHistory(widget,root,providers,{historyMode:'panel',historyPanelLayout:'single',
      historyPanelOpen:true,historyMachines:true,historyCost},{days:1},()=>{},()=>{},NOW);
    return widget.querySelector('.history-body').innerHTML;
  };
  const html = render(true);
  assert.match(html,/linux · 107 · ≈ \$4\.00 at API prices · priced tokens only/);
  assert.match(html,/windows · 1 · ≈ \$0\.00 at API prices<\/p>/);
  assert.match(html,/macos · 50 · ≈ \$2\.00 at API prices · coverage unknown/);
  assert.match(html,/unknown · 5 · API price unavailable/);
  assert.doesNotMatch(render(false), /API price|\$/);
  history.prices_as_of = '2026-10-06';
  history.machines = history.machines.map(row=>({...row,cost:null,unpriced_tokens:row.tokens}));
  assert.match(render(true), /linux · 107 · API price unavailable/);
  history.prices_as_of = null;
  history.source = 'antigravity-cli-logs';
  assert.doesNotMatch(render(true), /API price|\$/);
}));

test('usage history keeps daily totals and valid breakdown rows beside malformed data', () => {
  withFakeDom(() => {
    const history = {scope:'local', daily:[{date:'2026-11-24', tokens:100, by_machine:{a:40, b:60}}]};
    const providers = [{id:'claude', history}];
    const {widget,root} = buildShell(providers);
    const render = () => {
      mountHistory(widget,root,providers,{historyMode:'panel',historyPanelLayout:'single',
        historyPanelOpen:true,historyMachines:true},{days:7},()=>{},()=>{},NOW);
      return widget.querySelector('.history-body').innerHTML;
    };
    history.machines = {};
    history.models = 'invalid';
    assert.match(render(), /Today<b>100<\/b>/);
    history.machines = [null, {id:'a', tokens:40}, {id:'b', tokens:60}];
    history.models = [null, {model:'fixture-model', tokens:100}];
    const html = render();
    assert.match(html, /Today<b>100<\/b>/);
    assert.match(html, /flex:40/);
    assert.match(html, /b · 60/);
    assert.match(html, /fixture-model 100%/);
  });
});

test('models without an API price say so, unlike models that cost nothing', () => {
  withFakeDom(() => {
    const history = {scope:'local', prices_as_of:'2026-10-06', daily:[{date:'2026-11-24', tokens:100}], models:[
      {model:'priced', tokens:50, cost:1.5}, {model:'unpriced', tokens:30, cost:null},
      {model:'free', tokens:20, cost:0}, {model:'unused', tokens:0, cost:null}]};
    const providers = [{id:'claude', history}];
    const {widget,root} = buildShell(providers);
    const labels = (historyCost = true) => {
      mountHistory(widget,root,providers,{historyMode:'panel',historyPanelLayout:'single',
        historyPanelOpen:true,historyCost},{days:7},()=>{},()=>{},NOW);
      const html = widget.querySelector('.history-body').innerHTML;
      return [...html.matchAll(/<span[^>]*>((?:priced|unpriced|free|unused) [^<]*)</g)].map(match => match[1]);
    };
    const plain = ['priced 50%', 'unpriced 30%', 'free 20%', 'unused 0%'];
    assert.deepEqual(labels(), ['priced 50% · ≈ $1.50', 'unpriced 30% · API price unavailable', 'free 20% · ≈ $0.00', 'unused 0%']);
    assert.deepEqual(labels(false), plain);
    history.prices_as_of = null;
    for (const model of history.models) model.cost = null;
    assert.deepEqual(labels(), plain);
  });
});
