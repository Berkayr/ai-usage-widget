import {exec} from 'node:child_process';
import {statSync} from 'node:fs';
import {mkdir, readdir, rm, rmdir, stat} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {promisify} from 'node:util';

const app = new URL('../../app/', import.meta.url);
const index = new URL('dist/index.html', app);
const lock = new URL('.test-build.lock', app);
const run = promisify(exec);

async function buildIsCurrent() {
  const output = statSync(index, {throwIfNoEntry: false});
  if (!output?.isFile()) return false;

  const inputs = ['src', 'public', 'vite.config.js', 'package.json',
    'package-lock.json', 'scripts/copy-fonts.mjs'].map(path => new URL(path, app));
  for (const dir of ['src', 'public']) {
    const entries = await readdir(new URL(dir, app), {recursive: true, withFileTypes: true});
    inputs.push(...entries.map(entry => join(entry.parentPath, entry.name)));
  }
  const sources = await Promise.all(inputs.map(path => stat(path)));
  return sources.every(source => source.mtimeMs <= output.mtimeMs);
}

async function ensureBuild() {
  // Node's test runner isolates files in child processes that share app/dist.
  const deadline = Date.now() + 130_000;
  for (;;) {
    try {
      await mkdir(lock);
      break;
    } catch (error) {
      if (error.code !== 'EEXIST') throw error;
      if (Date.now() >= deadline) {
        throw new Error('Timed out waiting for app/.test-build.lock. If no test build is running, remove the lock directory.');
      }
      await delay(50);
    }
  }
  try {
    if (await buildIsCurrent()) return;
    console.log('Building app/dist for browser tests');
    try {
      await run('npm run build -- --configLoader runner', {cwd: app, timeout: 120_000});
      if (!statSync(index, {throwIfNoEntry: false})?.isFile()) {
        throw new Error('The frontend build did not produce app/dist/index.html.');
      }
    } catch (error) {
      await rm(index, {force: true});
      throw error;
    }
  } finally {
    await rmdir(lock);
  }
}

export async function browser() {
  await ensureBuild();
  const harness = await import('../../docs/tools/browser-harness.mjs');
  return harness.browser({configLoader: 'runner'});
}
