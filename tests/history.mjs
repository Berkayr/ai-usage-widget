import {test} from 'node:test';
import assert from 'node:assert/strict';
import {formatTokens,formatMoney,hasHistory,splitMachines,dailySeries,bars,dayDetails,panelOnLeft,historyGeometry,quotaSummary,combinedDailyScope} from '../app/src/history.js';
test('combined daily scope follows selected measurements, including fallback and measured zero', () => {
  const now = new Date(2026, 11, 6, 20), date = '2026-12-06';
  const local = {scope:'local',missing_days_unknown:true,daily:[{date,tokens:11}]};
  const empty = {scope:'account',daily:[{date,tokens:null}]};
  const zero = {scope:'account',daily:[{date,tokens:0}]};
  const fallback = {scope:'account',daily:[{date,tokens:31,source:'local'}, {date:'2026-11-15',tokens:41}]};
  const label = (histories, days = 7) => combinedDailyScope(histories.map(history => ({
    scope:history.scope, rows:dailySeries(history,days,now)
  })));
  assert.equal(label([local,empty]),'Local');
  assert.equal(label([zero]),'Account');
  assert.equal(label([local,zero]),'Local + account');
  assert.equal(label([fallback]),'Local');
  assert.equal(label([fallback],30),'Local + account');
  assert.equal(label([empty]),'No data');
});
test('history number and price formatting',()=>{
  assert.equal(formatTokens(72000000),'72M'); assert.equal(formatTokens(2500000000),'2.50B');
  assert.equal(formatTokens(0),'0'); assert.equal(formatTokens(NaN),'0');
  assert.equal(formatMoney(2.5),'$2.50');assert.equal(formatMoney(125.9),'$126');
});
test('only records with history and two distinct computers qualify',()=>{
  assert.equal(hasHistory({id:'gemini'}),false);assert.equal(hasHistory({history:{scope:'account',daily:[]}}),true);
  assert.equal(splitMachines({machines:[{id:'a'}]},true),false);
  assert.equal(splitMachines({machines:[{id:'a'},{id:'a'}]},true),false);
  assert.equal(splitMachines({machines:[{id:'a'},{id:'b'}]},false),false);
  assert.equal(splitMachines({machines:[{id:'a'},{id:'b'}]},true),true);
});
test('account gaps stay unknown while local log gaps are zero',()=>{
  const h={scope:'account',daily:[{date:'2026-10-31',tokens:100},{date:'2026-11-02',tokens:900}]};
  const rows=dailySeries(h,3,new Date(2026,10,1));
  assert.deepEqual(rows.map(r=>r.date),['2026-10-30','2026-10-31','2026-11-01']);
  assert.deepEqual(rows.map(r=>r.tokens),[null,100,null]);
  const html=bars(h,3,false,new Date(2026,10,1)); assert.match(html,/No data/); assert.match(html,/height:100%/); assert.doesNotMatch(html,/NaN|Infinity/);
  const local=dailySeries({scope:'local',daily:[{date:'2026-10-31',tokens:0}]},3,new Date(2026,10,1));
  assert.deepEqual(local.map(r=>r.tokens),[0,0,0]);
  const mixed=dailySeries({scope:'account',daily:[{date:'2026-10-30',tokens:0},{date:'2026-10-31',tokens:null},{date:'2026-11-01',tokens:12}]},3,new Date(2026,10,1));
  assert.deepEqual(mixed.map(r=>r.tokens),[0,null,12]);
  assert.match(bars({scope:'account',daily:[]},7),/No data/);
});
test('daily chart and details use the same local calendar dates across the autumn clock change', () => {
  const originalTimezone = process.env.TZ;
  const dates = ['2026-10-24', '2026-10-25', '2026-10-26'];
  const history = {scope:'account', daily:dates.map((date, i) => ({date, tokens:i + 10}))};
  try {
    for (const timezone of ['UTC', 'Europe/Warsaw', 'America/New_York']) {
      process.env.TZ = timezone;
      const now = new Date(2026, 9, 26, 0, 5);
      assert.deepEqual(dailySeries(history, 3, now), history.daily, timezone);
      const chart = bars(history, 3, false, now, true);
      assert.deepEqual([...chart.matchAll(/data-day="([^"]+)"/g)].map(match => match[1]), dates, timezone);
      assert.match(dayDetails([{id:'codex', history}], dates[1]), /datetime="2026-10-25".*Total · 11 tokens/, timezone);
    }
  } finally {
    if (originalTimezone === undefined) delete process.env.TZ;
    else process.env.TZ = originalTimezone;
  }
});
test('stacked chart preserves totals and escapes labels',()=>{
  const h={machines:[{id:'a'},{id:'b'}],daily:[{date:'2026-11-01',tokens:100,by_machine:{a:20,b:60}}]};
  assert.match(bars(h,1,true,new Date(2026,10,1)),/flex:20/);
  assert.match(bars(h,1,true,new Date(2026,10,1)),/flex:60/);
  assert.match(bars({scope:'local',daily:[]},7),/height:0%/);
});
test('day details sum reported tokens and distinguish an absent account day from measured zero',()=>{
  const date = '2026-11-01', previous = '2026-10-31';
  const tools = [
    {id:'claude',label:'Claude Code',history:{scope:'local',missing_days_unknown:true,daily:[
      {date,tokens:12000},{date:previous,tokens:1},
    ]}},
    {id:'gemini',label:'Google Gemini',history:{scope:'local',missing_days_unknown:true,daily:[
      {date,tokens:8000},{date:previous,tokens:0},
    ]}},
    {id:'codex',label:'OpenAI Codex',history:{scope:'account',daily:[{date:previous,tokens:0}]}},
  ];
  const html = dayDetails(tools,date);
  assert.match(html, /<time datetime="2026-11-01">2026-11-01<\/time>/);
  assert.match(html, /Total · 20,000 tokens · partial/);
  assert.match(html, /<dt>Claude Code<\/dt><dd>12,000 tokens<\/dd>/);
  assert.match(html, /<dt>Google Gemini<\/dt><dd>8,000 tokens<\/dd>/);
  assert.match(html, /<dt>OpenAI Codex<\/dt><dd>No data<\/dd>/);

  const complete = dayDetails(tools,previous);
  assert.match(complete, /Total · 1 token<\/p>/);
  assert.match(complete, /<dt>OpenAI Codex<\/dt><dd>0 tokens<\/dd>/);
  assert.match(dayDetails(tools,'2026-10-30'), /Total · No data<\/p>/);

  tools[2].history.daily.push({date,tokens:101,source:'local',partial:true});
  const fallback = dayDetails(tools,date);
  assert.match(fallback, /Total · 20,101 tokens · partial/);
  assert.match(fallback, /<dt>OpenAI Codex<\/dt><dd>101 tokens · partial<\/dd>/);
});
test('day details name the source of each count and flag a total that mixes them',()=>{
  const dates = ['2026-10-30','2026-10-31','2026-11-01'];
  const tools = [
    {id:'claude',history:{scope:'local',missing_days_unknown:true,daily:[{date:dates[0],tokens:5},{date:dates[1],tokens:7}]}},
    {id:'codex',history:{scope:'account',local:true,daily:[
      {date:dates[0],tokens:0},{date:dates[1],tokens:9,source:'local'},{date:dates[2],tokens:3},
    ]}},
  ];
  const read = date => {
    const html = dayDetails(tools,date);
    return {
      sources:[...html.matchAll(/<dt>(\w+)<\/dt><dd>[^<]*<\/dd>(?:<dd class="history-day-source">([^<]*)<\/dd>)?/g)]
        .map(([,name,source])=>[name,source]),
      mixed:html.includes('Total mixes account-wide and local counts.'),
    };
  };
  assert.deepEqual(read(dates[0]),{sources:[['claude','Local logs'],['codex','Account-wide']],mixed:true},'a measured zero has a source');
  assert.deepEqual(read(dates[1]),{sources:[['claude','Local logs'],['codex','Local logs']],mixed:false},'the fallback row overrides the account scope');
  assert.deepEqual(read(dates[2]),{sources:[['claude',undefined],['codex','Account-wide']],mixed:false},'a day without data has no source');
});
test('daily chart keeps valid measurements next to malformed rows', () => {
  const history = {scope: 'account', daily: [
    null,
    {date: '2026-10-30', tokens: 42},
    ['2026-10-31', 99],
    {date: '2026-11-01', tokens: 0},
  ]};
  const now = new Date(2026, 10, 1);
  assert.deepEqual(dailySeries(history, 3, now).map(row => row.tokens), [42, null, 0]);
  const chart = bars(history, 3, false, now);
  assert.match(chart, /title="2026-10-30 · 42"/);
  assert.match(chart, /title="2026-11-01 · 0"/);
});
test('daily chart reserves a hover slot without drawing missing measurements', () => {
  const history = {scope:'account', daily:[
    {date:'2026-10-29', tokens:12},
    {date:'2026-10-30', tokens:0},
    {date:'2026-10-31', tokens:null},
  ]};
  const html = bars(history, 4, false, new Date(2026, 10, 1));
  assert.match(html, /title="2026-10-29 · 12"[^>]*><div class="history-bar-fill" style="height:100%">/);
  assert.match(html, /title="2026-10-30 · 0"[^>]*><div class="history-bar-fill" style="height:0%">/);
  for (const date of ['2026-10-31', '2026-11-01']) {
    assert.ok(html.includes(`title="${date} · No data" aria-label="${date} · No data"></div>`));
  }
});

test('malformed daily token counts stay unknown and cannot replace a real reading', () => {
  const now = new Date(2026, 10, 2);
  for (const options of [{scope:'account'}, {scope:'local', missing_days_unknown:true}, {scope:'local'}]) {
    const history = {...options, daily:[
      {date:'2026-10-31', tokens:41},
      {date:'2026-10-31', tokens:'unavailable'},
      {date:'2026-11-01', tokens:0},
      {date:'2026-11-02', tokens:-1},
    ]};
    assert.deepEqual(dailySeries(history, 3, now).map(row => row.tokens), [41, 0, null]);
    const chart = bars(history, 3, false, now);
    assert.match(chart, /title="2026-11-01 · 0"/);
    assert.match(chart, /title="2026-11-02 · No data"/);
  }
});
test('selectable daily bars keep empty days focusable and preserve provider colors on measured days', () => {
  const history = {scope:'all', tools:[{id:'codex'},{id:'claude'}], daily:[
    {date:'2026-10-30', tokens:12, by_provider:{claude:7,codex:5}},
    {date:'2026-10-31', tokens:0},
    {date:'2026-11-01', tokens:null},
  ]};
  const html = bars(history, 3, false, new Date(2026, 10, 1), true);
  assert.match(html, /role="group" aria-label="[^"]*Left and Right arrow keys, Home or End/);
  assert.match(html, /<button [^>]*data-day="2026-10-30"[^>]*><span class="history-bar-fill"[^>]*height:100%/);
  assert.ok(html.includes('<i style="flex:5;--history-series:var(--history-provider-1,var(--history-accent))"></i>' +
    '<i style="flex:7;--history-series:var(--history-provider-0,var(--history-accent))"></i>'));
  assert.match(html, /data-day="2026-10-31"[^>]*><span class="history-bar-fill"[^>]*height:0%/);
  assert.match(html, /<button [^>]*data-day="2026-11-01" title="2026-11-01 · No data" aria-label="2026-11-01 · No data" aria-pressed="false" tabindex="0"><\/button>/);
});

test('day details agree with the daily chart when provider records are malformed', () => {
  const date = '2026-11-01';
  const tools = [
    {id:'claude',history:{scope:'local',daily:[null,{date,tokens:'unavailable'},{date,tokens:12}]}},
    {id:'codex',history:{scope:'account',daily:[{date,tokens:-1}]}},
    {id:'gemini',history:{scope:'account'}},
  ];
  const html = dayDetails(tools,date);
  assert.match(html, /Total · 12 tokens · partial/);
  assert.match(html, /<dt>claude<\/dt><dd>12 tokens<\/dd>/);
  assert.match(html, /<dt>codex<\/dt><dd>No data<\/dd>/);
  assert.match(html, /<dt>gemini<\/dt><dd>No data<\/dd>/);
});
test('panel opens inward at either edge and follows free placement',()=>{
  assert.equal(panelOnLeft({position:'Top right'}),true);assert.equal(panelOnLeft({position:'Bottom left'}),false);
  assert.equal(panelOnLeft({position:'Free',placement:{xRatio:.8}}),true);assert.equal(panelOnLeft({position:'Free',placement:{x_ratio:.2}}),false);
});

test('panel reserves visible space even when a strip exceeds the screen',()=>{
  assert.deepEqual(historyGeometry(340,1000),{panel:360,width:700});
  assert.deepEqual(historyGeometry(1580,776),{panel:360,width:776});
  const small=historyGeometry(340,300);assert.equal(small.width,300);assert.equal(small.panel,150);
});

test('all tools align dates, preserve local zero and mark delayed account buckets partial',async()=>{
  const {aggregateHistory}=await import('../app/src/history.js');
  const providers=[{id:'claude',history:{scope:'local',daily:[{date:'2026-11-01',tokens:10}]}},
    {id:'codex',history:{scope:'account',daily:[{date:'2026-10-31',tokens:20},{date:'2026-11-01',tokens:30}]}},{id:'gemini'}];
  const history=aggregateHistory(providers,3,new Date(2026,10,2));
  assert.deepEqual(history.daily.map(r=>[r.date,r.tokens,r.partial]),[
    ['2026-10-31',20,false],['2026-11-01',40,false],['2026-11-02',0,true]]);
  assert.deepEqual(history.daily[1].by_provider,{claude:10,codex:30});
  assert.equal(history.tools.length,2);
  assert.match(bars(history,3,false,new Date(2026,10,2)),/partial/);
  assert.match(bars(history,3,false,new Date(2026,10,2)),/flex:30/);
});
test('all tools combines local hourly providers by matching hour and omits account data',async()=>{
  const {aggregateHistory}=await import('../app/src/history.js');
  const history=aggregateHistory([
    {id:'claude',history:{scope:'local',daily:[],today_hourly:[10,20,30]}},
    {id:'copilot',history:{scope:'local',daily:[],today_hourly:[1,2]}},
    {id:'codex',history:{scope:'account',daily:[],today_hourly:undefined}}
  ],1,new Date(2026,10,2,2));
  assert.deepEqual(history.today_hourly.slice(0,4),[11,22,30,0]);
  assert.equal(history.tools.filter(p=>Array.isArray(p.history.today_hourly)).length,2);
});
test('local Today shows only elapsed local hours including zeros',async()=>{
  const {hourlyBars}=await import('../app/src/history.js');
  const html=hourlyBars({today_hourly:[0,10,20,...Array(21).fill(0)]},new Date(2026,10,2,2));
  assert.equal((html.match(/class="history-bar"/g)||[]).length,3);
  assert.match(html,/02:00 · 20/);assert.match(html,/height:0%/);
  assert.doesNotMatch(html,/NaN|Infinity/);
  assert.match(hourlyBars({}),/unavailable/);
});
test('all tools Today renders hourly HTML without an explicit now',async()=>{
  const {allHourlyBars}=await import('../app/src/history.js');
  const html=allHourlyBars({tools:[{id:'claude',history:{today_hourly:[0,12]}}]});
  assert.match(html,/Today by local hour/);
  assert.equal((html.match(/class="history-bar"/g)||[]).length,new Date().getHours()+1);
  assert.match(html,new RegExp(`${String(new Date().getHours()).padStart(2,'0')}:00`));
});
test('Today hides hourly data computed on a previous local day',async()=>{
  const {hourlyBars,aggregateHistory}=await import('../app/src/history.js');
  const now=new Date(2026,10,19,0,5), yesterday=new Date(2026,10,18,23,55).toISOString();
  const history={scope:'local',daily:[],computed_at:yesterday,today_hourly:[9,...Array(23).fill(0)]};
  assert.match(hourlyBars(history,now),/unavailable/);
  assert.equal(aggregateHistory([{id:'claude',history}],1,now).today_hourly,undefined);
  assert.doesNotMatch(hourlyBars({...history,computed_at:now.toISOString()},now),/unavailable/);
});

test('Today distinguishes an unrecorded local day from measured zero in hourly history', async () => {
  const {hourlyBars, aggregateHistory} = await import('../app/src/history.js');
  const now = new Date(2026, 10, 19, 2);
  const history = {
    scope: 'local', missing_days_unknown: true, computed_at: now.toISOString(),
    daily: [{date: '2026-11-18', tokens: 20}], today_hourly: Array(24).fill(0),
  };
  const combined = () => aggregateHistory([{id: 'claude', history}], 1, now);
  assert.match(hourlyBars(history, now), /Hourly data unavailable/);
  assert.equal(combined().today_hourly, undefined);
  history.daily.push({date: '2026-11-19', tokens: 0});
  assert.match(hourlyBars(history, now), /02:00 · 0/);
  assert.deepEqual(combined().today_hourly, Array(24).fill(0));
});

test('history formatting retains small values and treats invalid totals as zero', () => {
  assert.deepEqual([999, 1000, 1250, 1_000_000, 1_000_000_000].map(formatTokens),
    ['999', '1K', '1.3K', '1M', '1.00B']);
  assert.deepEqual([0.05, 99.5, 100.5].map(formatMoney), ['$0.05', '$99.50', '$101']);
  for (const invalid of [-1, Infinity, '1200', null]) {
    assert.equal(formatTokens(invalid), '0');
    assert.equal(formatMoney(invalid), '$0.00');
  }
});

test('daily history crosses the year boundary and preserves gaps in incomplete local logs', async () => {
  const {aggregateHistory} = await import('../app/src/history.js');
  const history = {scope:'local', missing_days_unknown:true, daily:[
    {date:'2026-12-31', tokens:0},
    {date:'2027-01-01', tokens:25, partial:true},
  ]};
  const now = new Date(2027, 0, 1, 0, 5);
  const rows = aggregateHistory([{id:'claude', history}], 3, now).daily;
  assert.deepEqual(rows.map(({date, tokens, partial}) => [date, tokens, partial]), [
    ['2026-12-30', null, true],
    ['2026-12-31', 0, false],
    ['2027-01-01', 25, true],
  ]);
});

test('quota cards and daily peaks preserve absent days and real zero', () => {
  const now = new Date(2026, 11, 2, 12);
  const summary = {
    as_of: '2026-12-02', today: null, average: 63, peak: {date: '2026-12-01', used_percent: 66},
    current_streak: 1, best_streak: 4, this_week: 63, last_week: null,
    daily_peaks: [
      {date: '2026-12-02', used_percent: null},
      {date: '2026-12-01', used_percent: 66},
      {date: '2026-11-30', used_percent: 0}
    ]
  };
  const markup = quotaSummary(summary, now);
  assert.match(markup, /aria-label="Quota usage summary"/);
  assert.match(markup, /14d avg<\/dt><dd>63%/);
  assert.match(markup, /14d peak<\/dt><dd>66% <time datetime="2026-12-01">2026-12-01/);
  assert.match(markup, /Today<\/dt><dd>No data/);
  assert.match(markup, /Streak<\/dt><dd>1 day/);
  assert.match(markup, /180d best<\/dt><dd>4 days/);
  assert.match(markup, /Average daily peak this week 63%/);
  assert.doesNotMatch(markup, /[↑↓]/);
  assert.doesNotMatch(markup, /measured day|undefined/);
  const peaks = [...markup.matchAll(/<li title="([^"]+)"[^>]*><span class="sr-only">([^<]+)<\/span><i[^>]*style="height:([^%]+)%"/g)];
  assert.equal(peaks.length, summary.daily_peaks.length);
  assert.deepEqual(peaks.map(([, title]) => title), [
    '2026-11-30: 0%', '2026-12-01: 66%', '2026-12-02: No data'
  ]);
  assert.equal(peaks[1][3], '66');
  assert.equal(peaks[2][2], '2026-12-02: No data');
  assert.equal(quotaSummary(undefined, now), '');
  assert.equal(quotaSummary({...summary, as_of: '2026-12-01'}, now), '');
});

test('weekly quota comparison uses only weekdays measured in both weeks', () => {
  // Newest first, like daily_peaks. Wednesday 2 December: this week is three days, last week seven.
  const now = new Date(2026, 11, 2, 12);
  const compare = (thisWeek, lastWeek, today = now, date = '2026-12-02') => quotaSummary({
    as_of: date, this_week: 15, this_week_days: thisWeek.filter(Number.isFinite).length,
    current_streak: 0, best_streak: 1,
    daily_peaks: [...thisWeek, ...lastWeek].map((used_percent, i) => ({date: `day-${i}`, used_percent})),
  }, today);
  const none = null;

  const markup = compare([20, 10, none], [100, 90, 80, none, none, none, 0]);
  assert.match(markup, /Average daily peak this week 15% \(2 measured days\)/);
  assert.doesNotMatch(markup, /[↑↓]|last week/, 'last week was measured on other weekdays');
  const matched = compare([20, 10, none], [none, none, none, none, 10, 0, 5]);
  assert.match(matched, /aria-label="10 percentage points higher than on the same days last week">↑10 pp vs same days last week<\/span> \(2 days\)/);
  assert.match(compare([20, 20, 20], [90, 90, 90, 90, 20, 20, 20]), /Same as the same days last week \(3 days\)/);
  assert.match(compare([0, none, none], [none, none, none, none, 40, 9, 9]), /↓40 pp vs same days last week<\/span> \(1 day\)/);
  const sunday = new Date(2026, 11, 6, 12);
  assert.match(compare(Array(7).fill(45), Array(7).fill(35), sunday, '2026-12-06'), /↑10 pp vs same days last week<\/span> \(7 days\)/);
});
