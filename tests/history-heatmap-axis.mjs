import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdtemp, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import test from 'node:test';
import {pathToFileURL} from 'node:url';
import {promisify} from 'node:util';

const run = promisify(execFile);

test('Activity hour labels align with their actual data columns', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'history-heatmap-'));
  try {
    const page = join(dir, 'index.html');
    const src = name => new URL(`../app/src/${name}`, import.meta.url).href;
    await writeFile(page, `<!doctype html><meta charset="utf-8">
      <link rel="stylesheet" href="${src('history.css')}">
      <style>body{font-family:sans-serif}.widget{height:400px;--history-label-size:var(--test-font)}</style>
      <pre id="result">pending</pre>
      <script type="module">
        import {mountHistory, historyDefaults} from ${JSON.stringify(src('history.js'))};
        const day = '2026-12-07', now = new Date(2026, 11, 7, 20);
        const hours = [0, 6, 12, 18];
        const heatmap = Array.from({length:7}, () => Array(24).fill(0));
        hours.forEach((hour, i) => {heatmap[0][hour] = 111 * (i + 1);});
        const provider = {id:'claude', label:'Claude', history:{scope:'local', daily:[{date:day,tokens:1110}], heatmap}};
        const results = [[180,13,true], [260,13,true], [360,13,true], [260,18,true], [260,13,false]].map(([width,font,enabled]) => {
          const widget = document.createElement('div');
          widget.id = 'widget'; widget.className = 'widget';
          widget.style.setProperty('--history-panel-width', width + 'px');
          widget.style.setProperty('--test-font', font + 'px');
          widget.innerHTML = '<header><button id="gear">Settings</button></header><main></main>';
          document.body.append(widget);
          mountHistory(widget, widget.querySelector('main'), [provider], {
            ...historyDefaults, historyMode:'panel', historyPanelLayout:'single', historyPanelOpen:true, historyHeatmap:enabled,
          }, {days:7}, () => {}, () => {}, now);
          const grid = widget.querySelector('.history-heat'), axis = grid?.querySelector('.history-hours');
          const cells = [...(grid?.querySelectorAll('i') ?? [])], labels = [];
          if (axis) {
            const clip = (getComputedStyle(axis).overflowX === 'hidden' ? axis : axis.closest('.history-body')).getBoundingClientRect();
            const walker = document.createTreeWalker(axis, NodeFilter.SHOW_TEXT);
            while (walker.nextNode()) for (const match of walker.currentNode.data.matchAll(/\\d\\d/g)) {
              const range = document.createRange();
              range.setStart(walker.currentNode, match.index);
              range.setEnd(walker.currentNode, match.index + 2);
              const text = range.getBoundingClientRect(), cell = cells[Number(match[0])].getBoundingClientRect();
              labels.push({hour:match[0], offset:text.x + text.width / 2 - cell.x - cell.width / 2,
                visible:text.width > 0 && text.left >= clip.left - .5 && text.right <= clip.right + .5});
            }
          }
          const firstRow = cells.slice(0,24).every(cell => cell.offsetTop === cells[0].offsetTop);
          const result = {width,font,axis:Boolean(axis), labels, firstRow, cells:cells.length, titles:hours.map(hour => cells[hour]?.title)};
          widget.remove();
          return result;
        });
        document.querySelector('#result').textContent = JSON.stringify(results);
      </script>`);
    const {stdout} = await run(process.env.CHROME_BIN || '/opt/google/chrome/chrome', [
      '--headless', ...(process.env.CHROME_NO_SANDBOX === '1' ? ['--no-sandbox'] : []),
      '--disable-gpu', '--disable-dev-shm-usage', '--disable-background-networking', '--allow-file-access-from-files',
      `--user-data-dir=${dir}/profile`, '--dump-dom', pathToFileURL(page).href,
    ], {timeout:20_000});
    const results = JSON.parse(stdout.match(/<pre id="result">([^<]+)<\/pre>/)[1]);
    assert.equal(results.length, 5);
    const disabled = results.pop();
    assert.equal(disabled.axis, false);
    assert.equal(disabled.cells, 0);
    for (const row of results) {
      assert.equal(row.cells, 168);
      assert.equal(row.firstRow, true, 'All 24 Monday cells must remain on one row');
      assert.deepEqual(row.titles, ['Mon 0:00 · 111', 'Mon 6:00 · 222', 'Mon 12:00 · 333', 'Mon 18:00 · 444']);
      assert.deepEqual(row.labels.map(label => label.hour), ['00', '06', '12', '18']);
    }
    const misaligned = results.flatMap(({width,font,labels}) => labels.filter(label => !label.visible || Math.abs(label.offset) > 1)
      .map(label => `${width}px/${font}px @ ${label.hour}: offset ${label.offset.toFixed(1)}px, visible ${label.visible}`));
    assert.deepEqual(misaligned, [], 'Every hour label should be visible and centered within 1px of its data column');
  } finally {
    await rm(dir, {recursive:true, force:true, maxRetries:5, retryDelay:100});
  }
});
