import {test} from 'node:test';
import assert from 'node:assert/strict';
import {formatTokens,formatMoney,hasHistory,splitMachines,dailySeries,bars,dayDetails,panelOnLeft,historyGeometry} from '../app/src/history.js';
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
  assert.match(fallback, /<dt>OpenAI Codex<\/dt><dd>101 tokens · local only<\/dd>/);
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
