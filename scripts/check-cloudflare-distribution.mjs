// An empty local destination and synthetic packages only. Never read a checkout's Git settings or credentials.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { checkPublished, checkRelease, prepare, publish } from './distribute-cloudflare.mjs';

process.env.GIT_ALLOW_PROTOCOL = 'file';
const target = resolve(import.meta.dirname, '../target');
mkdirSync(target, { recursive: true });
const root = mkdtempSync(join(target, 'distribution test-'));
const remote = join(root, 'destination.git');
const env = { PATH: process.env.PATH, HOME: root, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1',
  GIT_CEILING_DIRECTORIES: root, GIT_ALLOW_PROTOCOL: 'file', COPYFILE_DISABLE: '1' };
const git = (...args) => execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@example.com', ...args],
  { cwd: remote, env });
const ref = name => git('rev-parse', name).toString().trim();
const prompts = 'MOOT_URL=\nMOOT_SETUP_KEY=\n';
const binary = Buffer.from([0, 255, 13, 10, 10, 128]);

function candidate(version, content) {
  const tag = `v${version}`;
  const name = `moot-${version}-cloudflare`;
  const dir = mkdtempSync(join(root, 'build-'));
  const source = join(dir, 'repository');
  mkdirSync(join(source, 'assets'), { recursive: true });
  writeFileSync(join(source, 'package.json'), JSON.stringify({ name: 'moot-cloudflare', version }));
  writeFileSync(join(source, '.dev.vars.example'), prompts);
  writeFileSync(join(source, '.gitattributes'), '* -text\n');
  writeFileSync(join(source, 'assets/app.js'), content);
  writeFileSync(join(source, 'moot_cloudflare_bg.wasm'), binary);
  cpSync(source, join(dir, name), { recursive: true });
  execFileSync('tar', ['-czf', `${name}.tar.gz`, name], { cwd: dir, env });
  const expected = prepare(dir, tag);
  const archive = join(dir, expected.archive);
  assert.equal(expected.sha256, createHash('sha256').update(readFileSync(archive)).digest('hex'));
  const { repo } = prepare(dir, tag, expected);
  return { dir, tag, archive, expected, send: () => publish(repo, tag, expected.tree, remote),
    check: () => checkPublished(dir, tag, expected, remote) };
}

try {
  mkdirSync(remote);
  git('init', '--bare', '--template=', '--initial-branch=main', '.');
  const first = candidate('1.2.9', 'original');
  assert.throws(first.check, /not published/);
  assert.equal(git('for-each-ref').length, 0);
  first.send();
  first.check();
  const sums = join(first.dir, 'SHA256SUMS');
  const line = `${first.expected.sha256}  ${first.expected.archive}\n`;
  const receipt = `button server.info=1.2.9 sha256=${first.expected.sha256}\n`;
  const released = note => checkRelease(first.dir, first.tag, first.expected.tree, note, remote);
  writeFileSync(sums, line + line);
  assert.throws(() => released(receipt), /one Worker checksum/);
  writeFileSync(sums, line);
  for (const note of ['', receipt.replace('1.2.9', '1.2.8'), receipt.replace(first.expected.sha256, '0'.repeat(64))]) {
    assert.throws(() => released(note), /browser first/);
  }
  released(receipt);
  // A local tag may already exist on a retry. The pre-check push must send only main,
  // even when the release Mac normally follows all reachable annotated tags.
  const origin = join(root, 'release.git');
  git('init', '--bare', '--template=', '--initial-branch=main', origin);
  git('remote', 'add', 'origin', origin);
  const script = readFileSync(new URL('./release.sh', import.meta.url), 'utf8');
  const pushes = script.trim().split('\n').map(line => line.trim()).filter(line => line.startsWith('git push '));
  const push = ['push', '--quiet', '--no-follow-tags', 'origin'];
  assert.deepEqual(pushes, ['main', '"refs/tags/$tag"', 'main'].map(ref => ['git', ...push, ref].join(' ')));
  git('-c', 'push.followTags=true', ...push, 'main');
  assert.ok(git('ls-remote', '--heads', 'origin').toString().includes(ref('main')));
  assert.equal(git('ls-remote', '--tags', 'origin').length, 0, 'Main push published a tag before verification');
  git('-c', 'push.followTags=true', ...push, `refs/tags/${first.tag}`);
  assert.ok(git('ls-remote', '--tags', 'origin').toString().includes(`refs/tags/${first.tag}^{}`));
  const original = ref(first.tag);
  const initial = ref('main');
  assert.equal(ref(`${first.tag}^{commit}`), initial);
  assert.equal(ref('main^{tree}'), first.expected.tree);
  assert.deepEqual(git('show', 'main:moot_cloudflare_bg.wasm'), binary);
  assert.equal(git('show', 'main:.dev.vars.example').toString(), prompts);
  candidate('1.2.9', 'original').send();
  const changed = candidate('1.2.9', 'edited');
  assert.throws(changed.send, /Existing distribution differs/);
  assert.throws(changed.check, /Existing distribution differs/);
  assert.equal(ref(first.tag), original);
  assert.equal(ref('main'), initial);

  const next = candidate('1.2.10', 'updated');
  assert.throws(next.check, /not published/);
  assert.equal(ref('main'), initial);
  next.send();
  next.check();
  assert.equal(ref('main^'), initial);
  assert.equal(ref('main^{tree}'), next.expected.tree);
  const latest = ref('main');
  assert.throws(first.send, /older distribution/);
  assert.throws(first.check, /older distribution/);
  assert.throws(() => released(receipt), /older distribution/);
  assert.equal(ref(first.tag), original);
  assert.equal(ref('main'), latest);

  const edited = git('commit-tree', next.expected.tree, '-p', latest, '-m', 'hand edit').toString().trim();
  git('update-ref', 'refs/heads/main', edited);
  assert.throws(next.send, /latest annotated release/);
  assert.throws(next.check, /latest annotated release/);
  assert.throws(candidate('1.3.0', 'new').send, /latest annotated release/);
  assert.equal(ref('main'), edited);
  assert.equal(ref(`${next.tag}^{commit}`), latest);
  git('tag', 'v1.2.11', edited); // A lightweight tag at main is not a release.
  assert.throws(next.check, /latest annotated release/);

  const { dir, tag, archive, expected } = first;
  assert.throws(() => checkPublished(dir, tag, { tree: expected.tree }, remote), /Missing Worker build outputs/);
  assert.throws(() => checkPublished(dir, tag, { sha256: expected.sha256 }, remote), /Missing Worker build outputs/);
  writeFileSync(join(dir, 'repository/.git'), 'not a repository');
  assert.throws(() => prepare(dir, tag), /Unexpected Git files/);
  rmSync(join(dir, 'repository/.git'));
  rmSync(join(dir, 'repository/.dev.vars.example'));
  const mismatch = prepare(dir, tag);
  assert.throws(() => checkPublished(dir, tag, mismatch, remote), /Archive differs/);
  writeFileSync(join(dir, 'repository/package.json'), '{}');
  assert.throws(() => prepare(dir, tag), /Wrong Worker version/);
  writeFileSync(archive, 'changed');
  assert.throws(first.check, /archive changed/);
  rmSync(archive);
  assert.throws(first.check, { code: 'ENOENT' });
  console.log('Checked Worker archive, checksum, Git bytes, upgrades, retries and drift in a local fixture.');
} finally {
  rmSync(root, { recursive: true, force: true });
}
