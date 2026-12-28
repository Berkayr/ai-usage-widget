import {spawnSync} from 'node:child_process';
import {existsSync, readFileSync, mkdtempSync, mkdirSync, writeFileSync} from 'node:fs';
import {createRequire} from 'node:module';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import test from 'node:test';
import assert from 'node:assert/strict';

const workflow = readFileSync(new URL('../.github/workflows/build.yml', import.meta.url), 'utf8');
const sums = 'SHA256SUMS.txt';

// Runs the script of the attach job against an in-memory release.
async function attach(release, {failOn} = {}) {
  const block = workflow.split('          script: |\n')[1].split('\n  install-smoke:')[0].replace(/^ {12}/gm, '');
  const folder = mkdtempSync(join(tmpdir(), 'release-upload-'));
  mkdirSync(join(folder, 'release-artifacts'));
  for (const name of ['a.deb', 'b.rpm', sums]) writeFileSync(join(folder, 'release-artifacts', name), `new ${name}`);
  let id = 100;
  const repos = {
    getReleaseByTag: async () => ({data: release}),
    listReleaseAssets: 'list',
    deleteReleaseAsset: async ({asset_id}) => {
      const index = release.assets.findIndex(asset => asset.id === asset_id);
      assert.notEqual(index, -1, 'deleted an asset twice');
      release.assets.splice(index, 1);
    },
    uploadReleaseAsset: async ({name, data}) => {
      if (name === failOn) throw new Error('connection lost');
      release.assets.push({id: id++, name, data: String(data)});
    },
  };
  const github = {rest: {repos}, paginate: async () => [...release.assets]};
  const context = {repo: {owner: 'o', repo: 'r'}};
  const require = createRequire(import.meta.url);
  const fs = {readdirSync: path => require('fs').readdirSync(join(folder, path)), readFileSync: path => require('fs').readFileSync(join(folder, path))};
  const run = Object.getPrototypeOf(async () => {}).constructor('github', 'context', 'core', 'require', 'process', block);
  await run(github, context, {setFailed: assert.fail}, () => fs, {env: {RELEASE_TAG: 'v1.0.0'}});
}
const old = draft => ({id: 1, draft, assets: ['a.deb', 'b.rpm', sums].map((name, index) => ({id: index, name, data: `old ${name}`}))});

test('an interrupted draft upload leaves no checksums behind', async () => {
  const release = old(true);
  await assert.rejects(attach(release, {failOn: 'b.rpm'}), /connection lost/);
  assert.ok(!release.assets.some(asset => asset.name === sums));
  await attach(release);
  assert.deepEqual(release.assets.map(asset => asset.data), ['new a.deb', 'new b.rpm', `new ${sums}`]);
});

test('an empty checksum file from a failed upload does not count as published', async () => {
  const release = old(false);
  Object.assign(release.assets[2], {data: '', state: 'starter'});
  await attach(release);
  assert.deepEqual(release.assets.map(asset => asset.data), ['new a.deb', 'new b.rpm', `new ${sums}`]);
});

test('checksums need one installer of every format', () => {
  const script = workflow.split('- name: Generate SHA-256 checksums')[1].split("python - <<'PY'\n")[1].split('\n          PY')[0].replace(/^ {10}/gm, '');
  const run = names => {
    const folder = mkdtempSync(join(tmpdir(), 'release-sums-'));
    mkdirSync(join(folder, 'release-artifacts'));
    for (const name of names) writeFileSync(join(folder, 'release-artifacts', name), name);
    const {status} = spawnSync('python3', ['-c', script], {cwd: folder});
    const list = join(folder, 'release-artifacts', sums);
    return {status, lines: existsSync(list) ? readFileSync(list, 'utf8').trim().split('\n').map(line => line.split('  ')[1]) : null};
  };
  const all = ['linux-x86_64-AI Usage_1.0.0_amd64.AppImage', 'linux-x86_64-AI Usage_1.0.0_amd64.deb', 'linux-x86_64-AI Usage-1.0.0-1.x86_64.rpm',
    ...['slim', 'with-python'].flatMap(edition => ['_x64-setup.exe', '_x64_en-US.msi'].map(end => `windows-x86_64-${edition}-AI Usage_1.0.0${end}`))];
  assert.deepEqual(run(all), {status: 0, lines: all.map(name => name.replaceAll(' ', '.')).sort()});
  assert.deepEqual(run(all.slice(0, -1)), {status: 1, lines: null});
  // Seven files, but one format twice and another not at all.
  assert.deepEqual(run([...all.slice(0, -1), 'windows-x86_64-slim-other.msi']), {status: 1, lines: null});
  assert.deepEqual(run([...all.slice(0, -1), 'linux-x86_64-AI.Usage_1.0.0_amd64.deb']), {status: 1, lines: null});
});

test('a published release with checksums stays untouched', async () => {
  const release = old(false);
  await assert.rejects(attach(release), /is published/);
  assert.deepEqual(release, old(false));
});
