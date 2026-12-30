// Local fixtures only. No external requests or persistent test installation.
import { producers } from './check-producers.mjs';
import { reports } from './check-report.mjs';
import { httpProblems } from './check-http-problems.mjs';
import { serverCheck } from './check-server-check.mjs';
import { checkTimings } from './check-timings.mjs';
import { temporary } from './check-temporary-log.mjs';
import { bodyAdmission, routing, workspaceExpiry } from './check-routing.mjs';
import assert from 'node:assert/strict';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Miniflare } from 'miniflare';

const migrations = '../../crates/moot-server/migrations';
const version = kind => [kind, `worker/${kind}`].flatMap(dir => readdirSync(join(migrations, dir)))
  .filter(name => name.endsWith('.sql')).length;
// The actual files that preceded a Worker migration, with a matching stamp.
function before(kind, migration) {
  const files = [kind, `worker/${kind}`].flatMap(dir => readdirSync(join(migrations, dir)).sort()
    .filter(name => name.endsWith('.sql') && (dir === kind || name < migration))
    .map(name => readFileSync(join(migrations, dir, name), 'utf8')));
  return { type: 'text', value: JSON.stringify(files) };
}
const worker = `
  export { Fixture } from './check-storage.mjs';
  export { CheckServer, CheckWorkspace } from './check-routing-objects.mjs';
  import worker, { settings } from './worker.mjs';
  import { checkLog, capture } from './check-log.mjs';
  import { check_assets, openapi, scope } from './moot_cloudflare.js';
  async function deployment() {
    const site = 'https://moot.example:8443';
    const other = 'https://other.example';
    const sent = [];
    const SERVER = { getByName: () => ({ request(message) {
      sent.push(JSON.parse(message).site);
      return JSON.stringify([200, '{"id":9007199254740993}']);
    } }) };
    const request = origin => new Request(origin + '/api/v1/server.info', { method: 'POST', headers: {
      origin: site, host: 'moot.example:8443', 'x-forwarded-host': origin === site ? 'other.example' : 'moot.example:8443',
      'x-forwarded-proto': 'https',
    } });
    const env = { SERVER, MOOT_URL: site };
    const statuses = [];
    for (const origin of [other, 'https://moot.example', 'http://moot.example:8443', site]) {
      const response = await worker.fetch(request(origin), env);
      if (response.ok && await response.text() !== '{"id":9007199254740993}') throw Error('Lost opaque integer');
      statuses.push(response.status);
    }
    const secret = 'not-a-real-secret';
    for (const bad of [
      { MOOT_URL: undefined }, { MOOT_URL: 123 }, { MOOT_URL: site + '/' }, { MOOT_URL: site + '?' + secret },
      { MOOT_LOG: secret }, { MOOT_LOG: 'http=trace' }, { MOOT_LOG_SLOW: '0ms' },
      { MOOT_MAX_UPLOAD: null }, { MOOT_MAX_UPLOAD: 5 }, { MOOT_MAX_UPLOAD: '' }, { MOOT_MAX_UPLOAD: secret },
      { get MOOT_MAX_UPLOAD() { throw Error(secret); } },
    ]) {
      const broken = Object.defineProperties({ ...env }, Object.getOwnPropertyDescriptors(bad));
      let error;
      try { settings(broken); } catch (e) { error = e.message; }
      if (error !== 'Invalid Worker settings.') throw Error('Expected a redacted configuration error');
      const response = await worker.fetch(request(site), broken);
      if (response.status !== 503 || (await response.text()).includes(secret)) throw Error('Invalid settings accepted or disclosed');
    }
    const reads = [];
    const extra = { ...env, MOOT_ADDR: secret, MOOT_DATA: secret, MOOT_DATABASE: secret, MOOT_LOG_FILE: secret,
      MOOT_OIDC_CLIENT_SECRET_FILE: secret, MOOT_SETUP_KEY: secret, MOOT_RESCUE_KEY: secret };
    const checked = settings(new Proxy(extra, { get(target, key) { reads.push(key); return target[key]; } }));
    return { sent, statuses, reads, checked,
      custom: settings({ ...env, MOOT_MAX_UPLOAD: '7 mb' }), capped: settings({ ...env, MOOT_MAX_UPLOAD: '2GB' }) };
  }
  export default {
    async fetch(request, env, ctx) {
      const path = new URL(request.url).pathname;
      if (path === '/check-assets') return Response.json(check_assets());
      if (path === '/check-log') return checkLog(env);
      if (request.headers.has('x-check-log')) return capture(request, env);
      if (path !== '/') return worker.fetch(request, env, ctx);
      const ids = await request.json();
      return Response.json({ document: openapi(), scopes: ids.map(id => scope(id)), deployment: await deployment() });
    }
  };
`;
const config = {
  name: 'check', compatibilityDate: '2026-12-17',
  manifest: {
    mainModule: 'check.mjs',
    modules: {
      'check.mjs': { type: 'esm', contents: worker },
      'worker.mjs': { type: 'esm', contents: readFileSync('worker.mjs', 'utf8') },
      'check-log.mjs': { type: 'esm', contents: readFileSync('check-log.mjs', 'utf8') },
      'check-routing-objects.mjs': { type: 'esm', contents: readFileSync('check-routing-objects.mjs', 'utf8') },
      'r2.mjs': { type: 'esm', contents: readFileSync('r2.mjs', 'utf8') },
      'storage.mjs': { type: 'esm', contents: readFileSync('storage.mjs', 'utf8') },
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
    BEFORE_SERVER: before('server', '0005_special_limits.sql'),
    BEFORE_LOG_RUN: before('server', '0012_log_run.sql'),
    BEFORE_WORKSPACE: before('workspace', '0005_special_limits.sql'),
    FIRST: { type: 'text', value: readFileSync(join(migrations, 'workspace/0001_start.sql'), 'utf8') + '\nSELECT 1;' },
  },
};
const expected = readFileSync('../../docs/openapi.json', 'utf8');
const rows = Object.entries(JSON.parse(expected).paths)
  .filter(([path, item]) => item.post && path.endsWith('/api/v1/' + item.post.operationId));
const ids = rows.map(([, item]) => item.post.operationId);
assert.ok(ids.includes('auth.start') && ids.includes('message.send'));
async function bindings(mf) {
  const response = await mf.dispatchFetch('http://127.0.0.1/', {
    method: 'POST', body: JSON.stringify([...ids, 'unknown.operation']),
  });
  assert.equal(response.status, 200);
  const { document, scopes, deployment } = await response.json();
  const site = 'https://moot.example:8443';
  assert.deepEqual(deployment, {
    sent: [site], statuses: [404, 404, 404, 200], reads: ['MOOT_URL', 'MOOT_MAX_UPLOAD', 'MOOT_LOG', 'MOOT_LOG_SLOW'],
    checked: { site, max_upload: 50_000_000 }, custom: { site, max_upload: 7_000_000 }, capped: { site, max_upload: 1_000_000_000 },
  });
  console.log('PASS: trusted origin, direct bindings only, upload default and cap, invalid settings fail closed without disclosure');
  assert.equal(document, expected, 'Worker and native OpenAPI documents differ');
  assert.deepEqual(scopes, [...rows.map(([path]) => path.startsWith('/{workspace}/') ? 'workspace' : 'server'), null]);
  console.log(`PASS: workerd generated the native OpenAPI document and resolved ${rows.length} operations and steps`);
}

const dir = mkdtempSync(join(tmpdir(), 'moot-sql-'));
async function run(check, storage = dir) {
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath: storage, workers: [{ config }] });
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
    for (const kind of ['server', 'workspace']) {
      const upgrade = object(`upgrade-${kind}`);
      const debt = await upgrade.seedDebt(kind);
      assert.equal(await upgrade.migrate(kind, 'commit'), failed);
      assert.deepEqual(await upgrade.debt(), debt);
      assert.equal(await upgrade.migrate(kind), version(kind));
      assert.deepEqual(await upgrade.debt(), debt);
      assert.equal(await upgrade.refill(kind), true);
      const legacy = [null, 54000, 1], first = [100, 15099, 64], second = [1100, 16099, 64], last = [2100, 17099, 1];
      assert.deepEqual(JSON.parse(await object(`rate-clock-${kind}`).rateClock(kind)), [
        [1100, legacy, first, [120000, 134999, 65]],
        [2100, legacy, first, second, [120000, 134999, 1]],
        [kind === 'server' ? 15099 : 62100, legacy, first, second, last],
        [kind === 'server' ? 122100 : 63100, legacy, second, last],
        [kind === 'server' ? 182100 : 64100, legacy, last],
        [null],
      ], kind);
      const db = object(kind);
      assert.equal(await db.migrate(kind), version(kind));
      assert.equal((await state(db)).version, version(kind));
      assert.equal(await db.migrate(kind), version(kind));
    }
    console.log('PASS: both populated bucket upgrades preserve clocks, legacy debt, expiry index and exact refill');
    console.log('PASS: idle clock correction, exact refill and repeated bounded alarm batches on Server and Workspace');
    const previous = object('log-run-upgrade');
    const active = await previous.seedLogRun();
    assert.equal(await previous.migrate('server', 'commit'), failed);
    assert.equal(await previous.logRun(), active);
    assert.ok(!(await state(previous)).tables.includes('workspace_timings'));
    assert.equal(await previous.migrate('server'), version('server'));
    assert.ok((await state(previous)).tables.includes('workspace_timings'));
    assert.deepEqual(JSON.parse(await previous.logRun()), { ...JSON.parse(active), generation: 1, started_at: null });
    console.log('PASS: log run upgrade preserves an active override across rollback and retry');
    const team = object('writers');
    assert.equal(await team.values(), true);
    assert.equal(await team.nameOfTeam(), '');
    assert.ok(!(await state(team)).tables.includes('never_committed'));
    published = await writers(team, 0);
    assert.equal(await object('reentrant').ordered(), true);
    assert.equal(await object('limits').limits(false), true);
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
    assert.equal(await object('limits').limits(true), true);
    console.log('PASS: bucket debt and exact refill across a backwards clock jump, eviction and legacy rows');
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
      assert.deepEqual(JSON.parse(await db.index()), [1, 0, 0, 1, 0, 1]);
      assert.equal(await db.searchPages(), true);
    }
  });
  console.log('PASS: both schemas, refusal, rollback before and after the stamp, restart, retry, FTS triggers and shared Rust search pages');
  await routing(run);
  await run((_, mf) => bodyAdmission(mf), join(dir, 'bodies'));
  await workspaceExpiry(check => run((_, mf) => check(mf), join(dir, 'workspace-expiry')));
  await temporary(check => run((_, mf) => check(mf), join(dir, 'temporary')));
  await producers((check, group) => run((_, mf) => check(mf), join(dir, group)));
  await checkTimings((check, group) => run((_, mf) => check(mf), join(dir, group)));
  await serverCheck((check, group) => run((_, mf) => check(mf), join(dir, group)));
  await httpProblems((check, group) => run((_, mf) => check(mf), join(dir, group)));
  await reports((check, group = 'reports') => run((_, mf) => check(mf), join(dir, group)));
} finally { rmSync(dir, { recursive: true, force: true }); }
