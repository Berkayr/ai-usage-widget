import {readFileSync, mkdtempSync, mkdirSync, writeFileSync} from 'node:fs';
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

test('a published release with checksums stays untouched', async () => {
  const release = old(false);
  await assert.rejects(attach(release), /is published/);
  assert.deepEqual(release, old(false));
});
