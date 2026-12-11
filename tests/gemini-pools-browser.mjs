import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { browser } from './helpers/browser.mjs';
import { allLimitsSnapshot } from '../docs/tools/all-limits-fixture.mjs';

const b = await browser();
const shapes = ['portrait', 'landscape', 'square', 'strip', 'pill', 'circle'];
const checks = [];
const geminiFixture = allLimitsSnapshot();
geminiFixture.providers = geminiFixture.providers.filter(provider => provider.id === 'gemini');

async function settle() {
  await document.fonts.ready;
  for (let frame = 0; frame < 5; frame++) await new Promise(requestAnimationFrame);
}

async function inspect(theme, shape, width) {
  await b.cdp('Emulation.setDeviceMetricsOverride', { width, height: 1100, deviceScaleFactor: 1, mobile: false });
  await b.evaluate(`(async () => {
    const api = window.__AI_USAGE_DEMO__;
    await api.setSettings({theme:${JSON.stringify(theme)},shape:${JSON.stringify(shape)},sizePreset:'Small',fineTune:100,appearance:'dark',showExtraWindows:true,separatePools:false,limitVisibility:{'gemini/claude-and-gpt-models':true},providerOrder:['gemini']});
    await api.setSnapshot(${JSON.stringify(geminiFixture)});
    await new Promise(requestAnimationFrame);
    const widget = document.querySelector('#widget');
    widget.style.width = '${width}px';
    widget.style.maxWidth = 'none';
    await new Promise(resolve => setTimeout(resolve, 120));
    await document.fonts.ready;
  })()`);
  await b.evaluate(`(${settle})()`);
  return b.evaluate(`(() => {
    const card = document.querySelector('#providers .provider-card') || document.querySelector('#widget');
    const rows = [...card.querySelectorAll('.quota-window')];
    const boxes = rows.map(row => {
      const texts = [...row.querySelectorAll('.window-top, .window-bottom')].flatMap(el => {
        const range = document.createRange(); range.selectNodeContents(el);
        return [...range.getClientRects()].filter(rect => rect.width && rect.height).map(rect => ({left:rect.left,right:rect.right,top:rect.top,bottom:rect.bottom}));
      });
      const rect = row.getBoundingClientRect();
      return {rect:{left:rect.left,right:rect.right,top:rect.top,bottom:rect.bottom},texts};
    });
    const overlaps = [];
    for (let i=0;i<boxes.length;i++) for (let j=i+1;j<boxes.length;j++)
      if (boxes[i].texts.some(a=>boxes[j].texts.some(b=>Math.min(a.right,b.right)>Math.max(a.left,b.left)+1 && Math.min(a.bottom,b.bottom)>Math.max(a.top,b.top)+1))) overlaps.push([i,j]);
    const verticalGaps = [];
    for (let i=0;i<boxes.length;i++) for (let j=i+1;j<boxes.length;j++) {
      const a=boxes[i].rect,b=boxes[j].rect;
      if (Math.min(a.right,b.right)-Math.max(a.left,b.left)>1 && (a.bottom<=b.top || b.bottom<=a.top))
        verticalGaps.push(Math.max(b.top-a.bottom,a.top-b.bottom));
    }
    const gap = verticalGaps.length ? Math.min(...verticalGaps) : Infinity;
    return {shape:document.documentElement.dataset.shape,theme:document.documentElement.dataset.theme,width:card.clientWidth,scrollWidth:card.scrollWidth,rows:rows.length,overlaps,gap};
  })()`);
}

try {
  await b.navigate('/?sample=a1', 'window.__AI_USAGE_DEMO__');
  const themes = await b.evaluate('window.__AI_USAGE_DEMO__.themes.map(theme => theme.id)');
  const captureMode = process.argv[2];
  if (captureMode === '--screenshots-before' || captureMode === '--screenshots-after') {
    await mkdir('gorevler', {recursive:true});
    for (const [shape, theme, width, suffix] of [
      ['portrait','system',237,'portrait-system'],['landscape','system',510,'landscape-system'],
      ['portrait','frosted-glass',237,'portrait-frosted'],['landscape','frosted-glass',510,'landscape-frosted']
    ]) {
      await inspect(theme, shape, width);
      await b.evaluate(`(async () => { const widget = document.querySelector('#widget'); widget.style.height = '410px'; await new Promise(resolve => setTimeout(resolve, 120)); })()`);
      if (captureMode === '--screenshots-before') await b.evaluate(`(() => {
        const style = document.createElement('style');
        style.textContent = ':root[data-theme] #widget.widget .provider-card .windows:has(.quota-window:nth-child(3)){display:grid!important;grid-template-columns:repeat(2,minmax(0,1fr))!important;row-gap:1px!important}';
        document.head.append(style);
      })()`);
      const png = await b.cdp('Page.captureScreenshot', {format:'png',captureBeyondViewport:false});
      const phase = captureMode === '--screenshots-before' ? 'once' : 'sonra';
      await writeFile(`gorevler/gemini-${phase}-${suffix}.png`, Buffer.from(png.data,'base64'));
    }
    console.log(`Saved ${captureMode.slice(14)} screenshots`);
  } else {
    for (const theme of themes) for (const shape of shapes) for (const width of [237, 510]) {
      const result = await inspect(theme, shape, width);
      const issues = [];
      if (result.scrollWidth > result.width) issues.push(`card overflow ${result.scrollWidth}>${result.width}`);
      if (result.overlaps.length) issues.push(`row text overlaps ${JSON.stringify(result.overlaps)}`);
      if (result.rows > 2 && result.gap !== null && result.gap < 4) issues.push(`row gap ${result.gap.toFixed(1)}px < 4px`);
      if (!['pill','circle'].includes(shape) && result.rows < 3) issues.push(`expected Gemini and extra-pool rows, got ${result.rows}`);
      checks.push({theme,shape,width,issues});
      if (issues.length) console.log(`FAIL ${theme}/${shape}/${width}: ${issues.join('; ')}`);
    }
    console.log(`Gemini pools: ${checks.length - checks.filter(check => check.issues.length).length}/${checks.length} pass`);
    if (checks.some(check => check.issues.length)) process.exitCode = 1;
  }
} finally {
  await b.close();
}
