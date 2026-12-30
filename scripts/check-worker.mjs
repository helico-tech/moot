// Local fixtures only. No external requests or persistent test installation.
import { accessExpiry } from './check-access-expiry.mjs';
import { login } from './check-login.mjs';
import { providerBrowser } from './check-provider-browser.mjs';
import { fileDelete, filePages, messageDelete, profileRetry, profileUpdate, routing, uploadCleanup, uploadLimits, workspacePurge } from './check-routing.mjs';
import { streams } from './check-streams.mjs';
import { reconnect } from './check-reconnect.mjs';
import assert from 'node:assert/strict';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Miniflare } from 'miniflare';

const migrations = '../../crates/moot-server/migrations';
const version = kind => [kind, `worker/${kind}`].flatMap(dir => readdirSync(join(migrations, dir)))
  .filter(name => name.endsWith('.sql')).length;
const worker = `
  export { Fixture } from './check-storage.mjs';
  export { CheckServer, CheckWorkspace } from './check-routing-objects.mjs';
  import worker from './worker.mjs';
  import { provider } from './check-provider.mjs';
  import { withUploadBuffers } from './r2.mjs';
  import { openapi, scope } from './moot_cloudflare.js';
  export default {
    async fetch(request, env, ctx) {
      if (env.TEST_SHELL && request.method === 'GET' && request.url === env.MOOT_URL + '/harbour/c/1') {
        return new Response(env.TEST_SHELL, { headers: { 'content-type': 'text/html' } });
      }
      if (new URL(request.url).pathname === '/socket-fixture') {
        return new Response(await env.SERVER.getByName('server').socketFixture(await request.text()));
      }
      if (new URL(request.url).pathname !== '/') return worker.fetch(request, env, ctx);
      if (request.headers.has('file-memory')) return Response.json(await env.SERVER.getByName('server').fileMemory());
      if (request.headers.has('slow-raw')) {
        const headers = { cookie: '__Host-moot_session=not-a-real-session-ana', origin: env.MOOT_URL };
        const issued = await worker.fetch(new Request(env.MOOT_URL + '/harbour/api/v1/file.upload', {
          method: 'POST', headers: { ...headers, 'content-type': 'application/json' }, body: JSON.stringify({ name: 'plan.pdf' }),
        }), env, ctx);
        const { upload_url: url } = await issued.json();
        // Supply the header independently of the stream, as a client disconnect can.
        const send = async (body, length) => {
          const headers = new Headers();
          if (length !== undefined) headers.set('content-length', length);
          const response = await worker.fetch({ url, method: 'POST', headers, body }, env, ctx);
          const value = await response.json();
          return [response.status, value.error?.message ?? value.size];
        };
        const large = await send(null, '18446744073709551615');
        let left = 50000001;
        const counted = await send(new ReadableStream({
          pull(controller) {
            const length = Math.min(65536, left);
            controller.enqueue(new Uint8Array(length));
            left -= length;
            if (!left) controller.close();
          },
        }));
        const short = await send(new Response('one').body, '4');
        const start = Date.now();
        const stalled = await send(new ReadableStream({
          start(controller) { controller.enqueue(Uint8Array.of(1)); },
          pull() { return new Promise(() => {}); },
        }, { highWaterMark: 0 }));
        const elapsed = Date.now() - start;
        const retry = await send(new Response('one').body);
        return withUploadBuffers(50 * 1024 * 1024, () => Response.json({ elapsed, replies: [large, counted, short, stalled, retry] }));
      }
      if (request.headers.has('slow-assets')) {
        const cancelled = [];
        const stall = () => new Promise(() => {});
        const late = Promise.withResolvers();
        const asset = (name, status = 200) => new Response(new ReadableStream({
          pull: stall, cancel() { cancelled.push(name); return stall(); },
        }), { status, headers: { 'content-type': 'text/html' } });
        const call = async fetch => {
          const url = env.MOOT_URL + '/harbour/files/1/a';
          const response = await worker.fetch(new Request(url, { headers: { accept: 'text/html' } }),
            { MOOT_URL: env.MOOT_URL, SERVER: env.SERVER, ASSETS: { fetch } }, ctx);
          return [response.status, (await response.json()).error.code];
        };
        const results = await Promise.all([
          call(() => { throw new Error('unavailable'); }), call(() => asset('rejected', 503)),
          call(() => late.promise), call(async () => {
            // A second deadline after acquisition would overrun the test client's 40 seconds.
            await new Promise(resolve => setTimeout(resolve, 15_000));
            return asset('slow');
          }),
        ]);
        late.resolve(asset('late'));
        await new Promise(resolve => setTimeout(resolve, 0));
        return withUploadBuffers(50 * 1024 * 1024, () => Response.json([results, cancelled.sort()]));
      }
      if (request.headers.has('slow-json')) {
        const budget = 50 * 1024 * 1024;
        let cancelled = 0;
        const callers = [{}, { authorization: 'Bearer moot_not-a-real-token' },
          { cookie: '__Host-moot_session=not-a-real-session-ana', origin: env.MOOT_URL }];
        const ready = callers.map(() => Promise.withResolvers());
        const call = (body, headers) => worker.fetch(new Request(env.MOOT_URL + '/harbour/api/v1/file.upload',
          { method: 'POST', body, headers }), env, ctx);
        const results = await withUploadBuffers(budget - callers.length * 256 * 1024, async () => {
          const pending = callers.map((headers, i) => call(new ReadableStream({
            start(controller) { controller.enqueue(Uint8Array.of(123)); },
            pull() { ready[i].resolve(); return new Promise(() => {}); },
            cancel() { cancelled++; },
          }, { highWaterMark: 0 }), headers));
          await Promise.all(ready.map(r => r.promise));
          const extra = await call('{}');
          const expired = await Promise.all(pending);
          return [extra.status, ...expired.map(r => r.status), (await expired[2].json()).error.message, cancelled];
        });
        return withUploadBuffers(budget, () => Response.json(results));
      }
      const ids = await request.json();
      return Response.json({ document: openapi(), scopes: ids.map(id => scope(id)), provider: await provider() });
    }
  };
`;
const config = {
  name: 'check', compatibilityDate: '2026-12-17',
  manifest: {
    mainModule: 'check.mjs',
    modules: {
      'check.mjs': { type: 'esm', contents: worker },
      'r2.mjs': { type: 'esm', contents: readFileSync('r2.mjs', 'utf8') },
      'worker.mjs': { type: 'esm', contents: readFileSync('worker.mjs', 'utf8') },
      'streams.mjs': { type: 'esm', contents: readFileSync('streams.mjs', 'utf8') },
      'presence.mjs': { type: 'esm', contents: readFileSync('presence.mjs', 'utf8') },
      'check-routing-objects.mjs': { type: 'esm', contents: readFileSync('check-routing-objects.mjs', 'utf8') },
      'memory.mjs': { type: 'esm', contents: readFileSync('memory.mjs', 'utf8') },
      'storage.mjs': { type: 'esm', contents: readFileSync('storage.mjs', 'utf8') },
      'check-provider.mjs': { type: 'esm', contents: readFileSync('check-provider.mjs', 'utf8') },
      'check-storage.mjs': { type: 'esm', contents: readFileSync('check-storage.mjs', 'utf8') },
      'moot_cloudflare.js': { type: 'esm', contents: readFileSync('moot_cloudflare.js', 'utf8') },
      'moot_cloudflare_bg.wasm': { type: 'wasm', contents: readFileSync('moot_cloudflare_bg.wasm') },
    },
  },
  exports: Object.fromEntries(['Fixture', 'CheckServer', 'CheckWorkspace'].map(name =>
    [name, { type: 'durable-object', storage: 'sqlite' }])),
  env: {
    MOOT_URL: { type: 'text', value: 'https://moot.example' },
    SERVER: { type: 'durable-object', worker: 'check', exportName: 'CheckServer' },
    WORKSPACES: { type: 'durable-object', worker: 'check', exportName: 'CheckWorkspace' },
    FILES: { type: 'r2' },
    OBJECTS: { type: 'durable-object', worker: 'check', exportName: 'Fixture' },
    FIRST: { type: 'text', value: readFileSync(join(migrations, 'workspace/0001_start.sql'), 'utf8') + '\nSELECT 1;' },
  },
};
const expected = readFileSync('../../docs/openapi.json', 'utf8');
const rows = Object.entries(JSON.parse(expected).paths)
  .filter(([path, item]) => item.post && path.endsWith('/api/v1/' + item.post.operationId));
const ids = rows.map(([, item]) => item.post.operationId);
assert.ok(ids.includes('auth.start') && ids.includes('message.send'));
// Build the exact two shipped prefixes independently of the current Rust list. The stamp
// counts positions on each host, not the numbers on the files.
async function upgrades(object) {
  const files = (dir, count) => readdirSync(join(migrations, dir)).filter(name => name.endsWith('.sql'))
    .sort().slice(0, count).map(name => `${dir}/${name}`);
  const sql = path => readFileSync(join(migrations, path), 'utf8');
  const server = [...files('server', 5), 'worker/server/0001_directory.sql'];
  const workspace = [...files('workspace', 12), 'worker/workspace/0001_identity.sql'];
  const integrated = [...workspace, 'workspace/0013_upload_quota.sql', 'worker/workspace/0007_membership_epoch.sql',
    'worker/workspace/0008_upload_cleanup.sql', 'worker/workspace/0002_limits.sql', 'worker/workspace/0003_bucket_clock.sql',
    'worker/workspace/0005_special_limits.sql', 'workspace/0014_invite_ids.sql', 'workspace/0015_bot_renames.sql'];
  const directory = [...server, 'worker/server/0003_limits.sql', 'worker/server/0004_bucket_clock.sql',
    'worker/server/0005_special_limits.sql'];
  const live = [...integrated, 'worker/workspace/0010_invite_index.sql', 'worker/workspace/0009_membership_expiry.sql'];
  assert.deepEqual([directory.length, live.length], [9, 23]);
  for (const [kind, prefix] of [['server', server], ['server', directory], ['workspace', workspace],
    ['workspace', integrated], ['workspace', live]]) {
    const db = object(`upgrade-${kind}-${prefix.length}`);
    await db.prefix(kind, prefix.map(sql));
    const before = await state(db);
    assert.equal(before.version, prefix.length);
    assert.equal(await db.migrate(kind, 'commit'), failed);
    assert.deepEqual(await state(db), before);
    assert.equal(await db.migrate(kind), version(kind));
    assert.equal(await db.migrate(kind), version(kind));
    if (kind === 'workspace') {
      assert.deepEqual(await db.tokenKinds(), [0, 1]);
      assert.deepEqual(await db.inviteUpgrade(), [17, 18]);
      assert.deepEqual(JSON.parse(await db.index()), [1, 0, 0, 1, 0, 1]);
    }
  }
  console.log('PASS: M5.9-04 and integrated uploads prefixes, transactional rollback, retained invites, token kinds and FTS');
}

async function bindings(mf) {
  const response = await mf.dispatchFetch('http://127.0.0.1/', {
    method: 'POST', body: JSON.stringify([...ids, 'unknown.operation']),
  });
  assert.equal(response.status, 200);
  const { document, scopes, provider } = await response.json();
  assert.equal(provider, true);
  console.log('PASS: local OIDC discovery, one-use state, PKCE, token exchange and signed ID token checks');
  assert.equal(document, expected, 'Worker and native OpenAPI documents differ');
  assert.deepEqual(scopes, [...rows.map(([path]) => path.startsWith('/{workspace}/') ? 'workspace' : 'server'), null]);
  console.log(`PASS: workerd generated the native OpenAPI document and resolved ${rows.length} operations and steps`);
}

const dir = mkdtempSync(join(tmpdir(), 'moot-sql-'));
async function run(check, root = dir, assets) {
  const env = { ...config.env, MANUAL_REPAIR: { type: 'text', value: 'yes' } };
  if (assets) env.ASSETS = { type: 'fetcher', handler: assets };
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath: root, workers: [{ config: { ...config, env } }] });
  try {
    const objects = await mf.getDurableObjectNamespace('OBJECTS');
    await check(name => objects.getByName(name), mf);
  } finally { await mf.dispose(); }
}
async function writers(team, offset) {
  const before = await team.nameOfTeam();
  assert.equal(await team.rename(32, true), false);
  assert.equal(await team.nameOfTeam(), before);
  assert.deepEqual(JSON.parse(await team.history()), []);
  const indexes = Array.from({ length: 32 }, (_, i) => i);
  const results = await Promise.all(indexes.map(i => team.rename(i, false)));
  assert.deepEqual(results, indexes.map(i => i !== 7));
  const published = JSON.parse(await team.history());
  const events = published.map(text => JSON.parse(text));
  const names = events.map(e => e.data.workspace.name);
  assert.deepEqual(events.map(e => e.seq), indexes.slice(1).map(i => offset + i));
  assert.equal(await team.nameOfTeam(), names.at(-1));
  assert.deepEqual(names.sort(), indexes.filter(i => i !== 7).map(i => `Team ${i}`).sort());
  return published;
}

const state = async obj => JSON.parse(await obj.state());
const failed = 'Could not open the database.';
try {
  const original = {};
  let published;
  await run(async (object, mf) => {
    await bindings(mf);
    await upgrades(object);
    for (const kind of ['server', 'workspace']) {
      const db = object(kind);
      assert.equal(await db.migrate(kind), version(kind));
      assert.equal((await state(db)).version, version(kind));
      assert.equal(await db.migrate(kind), version(kind));
    }
    const old = object('before-cleanup');
    await old.seed('first');
    assert.equal(await old.migrate('workspace', 'backfill'), version('workspace'));
    assert.deepEqual(JSON.parse(await old.backfill()), [
      [{ file_id: 3, created_at: 30 }], [{ sha256: 'shared', object_key: 'kept' }], ['old'],
    ]);
    const team = object('writers');
    assert.equal(await team.values(), true);
    assert.equal(await team.nameOfTeam(), '');
    assert.ok(!(await state(team)).tables.includes('never_committed'));
    published = await writers(team, 0);
    assert.equal(await object('reentrant').ordered(), true);
    const uploads = object('upload-metadata');
    assert.equal(await uploads.uploadMetadata('seed'), 'ok');
    const copies = await Promise.all([uploads.uploadMetadata('copy'), uploads.uploadMetadata('copy')]);
    assert.deepEqual(copies.sort(), ['ok', 'too_large']);
    for (const step of ['over-new', 'over-repair']) assert.equal(await uploads.uploadMetadata(step), 'too_large', step);
    assert.equal(await uploads.uploadMetadata('rollback'), 'ok');
    assert.equal(await uploads.uploadMetadata('repair', true), 'storage');
    assert.equal(await object('server').migrate('workspace'), 'This is not the expected moot database.');
    for (const fault of ['sql', 'commit']) {
      const db = object(fault);
      await db.seed('first');
      original[fault] = await state(db);
      assert.equal(await db.migrate('workspace', fault), failed);
    }
    assert.equal(await object('fresh').migrate('workspace', 'commit'), failed);
    for (const name of ['newer', 'missing', 'unknown']) {
      const db = object(name);
      await db.seed(name);
      original[name] = await state(db);
      const message = { newer: 'This database needs a newer moot.', missing: failed,
        unknown: 'This is not the expected moot database.' }[name];
      assert.equal(await db.migrate('workspace'), message);
    }
  });
  await run(async object => {
    const uploads = object('upload-metadata');
    for (const step of ['restart', 'attach', 'expire', 'delete', 'last', 'reupload']) {
      assert.equal(await uploads.uploadMetadata(step), 'ok', step);
    }
    assert.equal(await uploads.uploadMetadata('rollback removal'), 'storage');
    assert.equal(await uploads.uploadMetadata('last references'), 'ok');
    const [seq, more, frames] = JSON.parse(await uploads.replay(0));
    assert.deepEqual([seq, more, frames.map(text => JSON.parse(text).type)], [1, false, ['message.deleted']]);
    console.log('PASS: shared upload quota, rollback, repair, stale generation, expiry, upgrade and transactional retirement of files, messages and avatars');
    const team = object('writers');
    published.push(...await writers(team, published.length));
    let cursor = 0;
    for (let i = 0; i < published.length; i += 3) {
      const [seq, more, frames] = JSON.parse(await team.replay(cursor));
      assert.deepEqual(frames, published.slice(i, i + 3));
      assert.equal(seq, cursor + frames.length);
      assert.equal(more, seq < published.length);
      cursor = seq;
    }
    assert.deepEqual(JSON.parse(await team.replay(cursor)), [62, false, []]);
    console.log('PASS: typed bindings, read isolation, reentry refusal, 32 writers and rollback before and after restart, ordered replay');
    assert.deepEqual((await state(object('fresh'))).tables, []);
    for (const [name, before] of Object.entries(original)) assert.deepEqual(await state(object(name)), before);
    for (const fault of ['sql', 'commit']) {
      const db = object(fault);
      assert.equal(await db.migrate('workspace'), version('workspace'));
      assert.equal((await state(db)).version, version('workspace'));
      assert.equal(await db.migrate('workspace'), version('workspace'));
      assert.deepEqual(await db.tokenKinds(), [0, 1]);
      assert.deepEqual(await db.inviteUpgrade(), [17, 18]);
      assert.deepEqual(JSON.parse(await db.index()), [1, 0, 0, 1, 0, 1]);
      assert.equal(await db.searchPages(), true);
    }
  });
  console.log('PASS: both schemas, refusal, rollback before and after the stamp, restart, retry, FTS triggers and shared Rust search pages');
  await accessExpiry(config, join(dir, 'expiry'), migrations);
  await providerBrowser(config, join(dir, 'provider'));
  await login(config, join(dir, 'login'));
  await workspacePurge(check => run(check, join(dir, 'purge')));
  await uploadCleanup(check => run(check, join(dir, 'cleanup')));
  await uploadLimits(check => run(check, join(dir, 'upload-limits')));
  await fileDelete(check => run(check, join(dir, 'file-delete')));
  await messageDelete(check => run(check, join(dir, 'message-delete')));
  await profileRetry(check => run(check, join(dir, 'profile-retry')));
  await profileUpdate(check => run(check, join(dir, 'profile-update')));
  // Same contract value that the native pages_have_the_policy test checks against the built shell.
  const page = readFileSync('../../docs/design/contract.md', 'utf8').split('| `Content-Security-Policy` | `')[1].split('`')[0];
  await filePages((check, assets) => run(check, join(dir, 'file-pages'), assets), page);
  await routing((check, folder = '') => run(check, join(dir, folder)));
  await streams(config, join(dir, 'sockets'));
  await reconnect(config, join(dir, 'reconnect'));
} finally { rmSync(dir, { recursive: true, force: true }); }
