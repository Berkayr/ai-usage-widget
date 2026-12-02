import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdir, mkdtemp, rm, stat, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import assert from 'node:assert/strict';
import test from 'node:test';
import {ensureBuild} from './helpers/browser.mjs';

async function fixture(t) {
  const folder = await mkdtemp(join(tmpdir(), 'aiu-browser-build-'));
  t.after(() => rm(folder, {recursive:true, force:true}));
  const root = pathToFileURL(folder + '/');
  for (const dir of ['src/', 'public/', 'scripts/']) await mkdir(new URL(dir, root));
  for (const name of ['vite.config.js', 'package.json', 'package-lock.json', 'scripts/copy-fonts.mjs']) {
    await writeFile(new URL(name, root), '');
  }
  return root;
}

async function outputs(out, withAssets) {
  for (const dir of ['assets/', '.vite/']) await mkdir(new URL(dir, out), {recursive:true});
  await writeFile(new URL('index.html', out), '<script type="module" src="/assets/app.js"></script>');
  await writeFile(new URL('.vite/manifest.json', out), JSON.stringify({
    'index.html': {file:'assets/app.js', isEntry:true, dynamicImports:['pane.js']},
    'pane.js': {file:'assets/pane.js', css:['assets/pane.css']},
  }));
  if (withAssets) {
    for (const path of ['app.js', 'pane.js', 'pane.css']) await writeFile(new URL('assets/' + path, out), '');
  } else {
    await writeFile(new URL('assets/app.js', out), '');
  }
}

test('browser helper rebuilds when a dynamic dist asset is missing', async t => {
  const root = await fixture(t);
  const dist = new URL('dist/', root);
  await outputs(dist, false);
  let builds = 0;
  const build = out => { builds++; return outputs(out, true); };
  await Promise.all([ensureBuild(root, {build}), ensureBuild(root, {build})]);
  assert.equal(builds, 1);
  assert.ok((await stat(new URL('assets/pane.css', dist))).isFile());
});

test('browser helper recovers dead and legacy locks while preserving a live owner', async t => {
  const root = await fixture(t);
  const lock = new URL('.test-build.lock/', root);
  const child = spawn(process.execPath, ['-e', 'process.exit(0)']);
  await once(child, 'exit');
  await mkdir(lock);
  await writeFile(new URL(`${child.pid}-legacy-owner`, lock), '');
  const build = out => outputs(out, true);
  await ensureBuild(root, {build, timeout:250});
  await mkdir(lock);
  await ensureBuild(root, {build, timeout:250});
  await mkdir(lock);
  const live = new URL(`${process.pid}-live-owner`, lock);
  await writeFile(live, '');
  await assert.rejects(ensureBuild(root, {build, timeout:100}), /Timed out/);
  assert.ok((await stat(live)).isFile());
});
