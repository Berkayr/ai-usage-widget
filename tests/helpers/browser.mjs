import {exec} from 'node:child_process';
import {statSync} from 'node:fs';
import {mkdtemp, readFile, readdir, rename, rm, rmdir, stat, writeFile} from 'node:fs/promises';
import {basename, isAbsolute, join, relative, resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {promisify} from 'node:util';

const app = new URL('../../app/', import.meta.url);
const run = promisify(exec);

async function outputsComplete(directory, publicFiles) {
  try {
    const html = await readFile(join(directory, 'index.html'), 'utf8');
    const manifest = JSON.parse(await readFile(join(directory, '.vite/manifest.json'), 'utf8'));
    if (!manifest['index.html']?.isEntry) return false;
    const refs = [...html.matchAll(/\b(?:src|href)=["'](?:\/|\.\/)?(assets\/[^"']+)["']/g)]
      .map(match => match[1]);
    const paths = new Set([...publicFiles, ...refs]);
    for (const entry of Object.values(manifest)) {
      paths.add(entry.file);
      for (const path of [...(entry.css ?? []), ...(entry.assets ?? [])]) paths.add(path);
    }
    return [...paths].every(path => {
      if (typeof path !== 'string' || isAbsolute(path)) return false;
      const full = resolve(directory, path);
      return !relative(directory, full).startsWith('..') && statSync(full, {throwIfNoEntry:false})?.isFile();
    });
  } catch (error) {
    if (error.code === 'ENOENT' || error instanceof SyntaxError || error instanceof TypeError) return false;
    throw error;
  }
}

async function buildIsCurrent(root, output, publicFiles, sourceEntries) {
  const index = statSync(join(output, 'index.html'), {throwIfNoEntry:false});
  if (!index?.isFile()) return false;
  const inputs = ['src', 'public', 'vite.config.js', 'package.json',
    'package-lock.json', 'scripts/copy-fonts.mjs'].map(path => join(root, path));
  inputs.push(...sourceEntries.map(entry => join(entry.parentPath, entry.name)));
  const sources = await Promise.all(inputs.map(path => stat(path)));
  return sources.every(source => source.mtimeMs <= index.mtimeMs) && await outputsComplete(output, publicFiles);
}

function ownerAlive(marker) {
  const [, pid] = /^(\d+)-/.exec(marker) ?? [];
  if (!pid || Number(pid) < 1 || Number(pid) > 2 ** 31 - 1) return true;
  try {
    process.kill(Number(pid), 0);
    return true;
  } catch (error) {
    return error.code !== 'ESRCH';
  }
}

async function reapLock(lock) {
  const entries = await readdir(lock).catch(error => {
    if (error.code === 'ENOENT') return [];
    throw error;
  });
  if (entries.length > 1 || (entries.length === 1 && ownerAlive(entries[0]))) return;
  if (entries.length) await rm(join(lock, entries[0]), {force:true});
  // A concurrent owner always publishes a nonempty directory in one rename.
  await rmdir(lock).catch(error => {
    if (!['ENOENT', 'ENOTEMPTY', 'EEXIST'].includes(error.code)) throw error;
  });
}

export async function ensureBuild(root = app, {
  build = async out => run(`npm run build -- --configLoader runner --manifest --outDir ../${basename(fileURLToPath(out))}`,
    {cwd:root, timeout:120_000}),
  timeout = 130_000,
} = {}) {
  const base = fileURLToPath(root);
  const output = join(base, 'dist');
  const lock = join(base, '.test-build.lock');
  const candidate = await mkdtemp(join(base, '.test-build-'));
  const marker = `${process.pid}-${basename(candidate)}`;
  const deadline = Date.now() + timeout;
  let owned = false;
  try {
    await writeFile(join(candidate, marker), '');
    while (!owned) {
      try {
        await rename(candidate, lock);
        owned = true;
      } catch (error) {
        if (!['EEXIST', 'ENOTEMPTY', 'EPERM', 'EACCES'].includes(error.code)) throw error;
        await reapLock(lock);
        if (Date.now() >= deadline) throw new Error('Timed out waiting for app/.test-build.lock.');
        await delay(50);
      }
    }
    const list = dir => readdir(join(base, dir), {recursive:true, withFileTypes:true});
    const [sources, publicEntries] = await Promise.all([list('src'), list('public')]);
    const publicFiles = publicEntries.filter(entry => !entry.isDirectory())
      .map(entry => relative(join(base, 'public'), join(entry.parentPath, entry.name)));
    if (await buildIsCurrent(base, output, publicFiles, [...sources, ...publicEntries])) return;

    console.log('Building app/dist for browser tests');
    const stage = await mkdtemp(join(base, '.test-build-'));
    try {
      // A killed test runner may leave its npm child alive. It can only write the staging directory.
      await build(pathToFileURL(stage + '/'));
      if (!await outputsComplete(stage, publicFiles)) throw new Error('The frontend build produced incomplete app/dist output.');
      await rm(output, {recursive:true, force:true});
      await rename(stage, output);
    } finally {
      await rm(stage, {recursive:true, force:true});
    }
  } finally {
    if (owned) {
      await rm(join(lock, marker), {force:true});
      await reapLock(lock);
    } else {
      await rm(candidate, {recursive:true, force:true});
    }
  }
}

export async function browser() {
  await ensureBuild();
  const harness = await import('../../docs/tools/browser-harness.mjs');
  return harness.browser({configLoader:'runner'});
}
