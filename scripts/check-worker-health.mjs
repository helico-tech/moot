// Run from target/check-worker with the default build. No R2 binding or external network.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { setTimeout as wait } from 'node:timers/promises';
import { Miniflare } from 'miniflare';
import { authenticator } from './check-authenticator.mjs';
import { isolated } from './check-outbound.mjs';

const site = 'https://moot.example';
const esm = path => ({ type: 'esm', contents: readFileSync(path, 'utf8') });
const modules = Object.fromEntries(['worker', 'storage', 'r2', 'push', 'streams', 'presence', 'memory'].map(name =>
  [`${name}.mjs`, esm(`../../crates/moot-cloudflare/${name}.mjs`)]));
modules['moot_cloudflare.js'] = esm('default/moot_cloudflare.js');
modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: readFileSync('default/moot_cloudflare_bg.wasm') };
const text = value => ({ type: 'text', value });
const object = exportName => ({ type: 'durable-object', worker: 'health', exportName });
const setup = randomBytes(32).toString('base64url');
const logs = [];
function start(mode) {
  const config = {
    name: 'health', compatibilityDate: '2026-12-17', compatibilityFlags: ['global_fetch_strictly_public'],
    manifest: mode === 'fixture' ? { mainModule: 'check-health.mjs', modules: { ...modules,
      'check-health.mjs': esm('../../crates/moot-server/src/store/check-health.mjs') } } : { mainModule: 'worker.mjs', modules },
    exports: Object.fromEntries(['Server', 'Workspace'].map(name => [name, { type: 'durable-object', storage: 'sqlite' }])),
    env: { MOOT_URL: text(site), MOOT_SETUP_KEY: text(setup), MOOT_LOG: text('debug'),
      SERVER: object('Server'), WORKSPACES: object('Workspace'),
      VERSION: { type: 'json', value: { id: '00000000-0000-4000-8000-000000000001' } } },
  };
  if (mode === 'unbound') delete config.env.SERVER;
  return new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    handleStructuredLogs: line => logs.push(line.message), workers: [isolated({ config })] });
}

async function install(mf) {
  const headers = { origin: site, 'content-type': 'application/json' };
  async function call(op, input) {
    const response = await mf.dispatchFetch(`${site}/api/v1/${op}`, { method: 'POST', headers, body: JSON.stringify(input) });
    assert.equal(response.status, 200, op);
    if (response.headers.has('set-cookie')) headers.cookie = response.headers.get('set-cookie').split(';')[0];
    return response.json();
  }
  const challenge = await call('setup.start', { token: setup, workspace_name: 'Local', workspace_address: 'local', name: 'Owner', handle: 'owner' });
  await call('setup.finish', authenticator(site)(challenge));
  await call('workspace.create', { name: 'Other', address: 'other' });
  return call;
}

const ids = new Set(['00000000']);
const failedAt = new Map();
const live = '/healthz', full = '/healthz/full';
async function probe(mf, path, status, method = 'GET') {
  const response = await mf.dispatchFetch(site + path + '?workspace=other', { method, headers: {
    'x-request-id': '00000000', authorization: 'Bearer mtp_not-a-real-token', cookie: 'not-a-real-cookie',
  } });
  assert.equal(response.status, status, `${method} ${path}`);
  assert.equal(await response.text(), method === 'HEAD' ? '' : status === 200 ? 'ok' : 'not well');
  assert.equal(response.headers.get('cache-control'), 'no-store');
  assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
  assert.equal(response.headers.get('referrer-policy'), 'same-origin');
  assert.equal(response.headers.get('content-type').split(';')[0], 'text/plain');
  assert.ok(!response.headers.has('set-cookie') && !response.headers.has('moot-deployment'));
  const id = response.headers.get('x-request-id');
  assert.match(id, /^[0-9abcdefghjkmnpqrstvwxyz]{8}$/);
  assert.ok(!ids.has(id));
  ids.add(id);
  return id;
}

const unbound = start('unbound');
try {
  await probe(unbound, live, 200);
  failedAt.set(await probe(unbound, full, 503), 'server_call');
  await probe(unbound, full, 503); // A binding outage cannot flood the log.
} finally { await unbound.dispose(); }

const app = start();
try {
  await install(app);
  for (const path of [live, full]) {
    for (const method of ['GET', 'HEAD']) await probe(app, path, 200, method);
    for (const origin of ['http://moot.example', 'https://wrong.example']) {
      assert.equal((await app.dispatchFetch(origin + path)).status, 404);
    }
    assert.equal((await app.dispatchFetch(site + path, { method: 'POST' })).status, 404);
    assert.equal((await app.dispatchFetch(site + '/local' + path)).status, 404);
  }
  console.log('PASS: default Worker health GET/HEAD, origin, request numbers and no R2');
} finally { await app.dispose(); }

const control = (namespace, name) => async action => {
  const reply = await namespace.getByName(name).fetch(`http://127.0.0.1/${action}`);
  assert.equal(reply.status, 200, action);
  return reply.json();
};

const mf = start('fixture');
try {
  await install(mf);
  const server = control(await mf.getDurableObjectNamespace('SERVER'), 'server');
  const rooms = await mf.getDurableObjectNamespace('WORKSPACES');
  const one = control(rooms, '1'), two = control(rooms, '2');
  const all = action => Promise.all([server, one, two].map(run => run(action)));
  await all('watch');
  const before = await all('state');
  assert.ok(before.every(state => state.alarm === null));
  const writes = async (...counts) => assert.deepEqual(await all('state'), before.map((state, i) => ({ ...state, n: counts[i] })));
  await probe(mf, live, 200);
  await writes(0, 0, 0);
  await Promise.all(['GET', 'HEAD', 'GET'].map(method => probe(mf, full, 200, method)));
  await writes(1, 1, 1);
  await server('refuse');
  await server('near');
  await probe(mf, full, 200);
  await server('back'); // Still only 40 seconds past the sample. Do not reuse the earlier success.
  failedAt.set(await probe(mf, full, 503), 'server_write');
  await server('allow');
  await probe(mf, full, 503, 'HEAD');
  await probe(mf, live, 200);
  await writes(1, 1, 1);
  await server('advance');
  await probe(mf, full, 200);
  await writes(2, 2, 2);
  await two('refuse');
  await server('advance');
  failedAt.set(await probe(mf, full, 503, 'HEAD'), 'workspace_probe');
  await two('allow');
  await probe(mf, full, 503);
  await writes(3, 3, 2);
  await server('advance');
  await probe(mf, full, 200);
  await writes(4, 4, 3);
  console.log('PASS: committed schema writes, cached success and both SQL failures, recovery, no alarm, fence, action or event changes');
  await server('advance');
  await server('reverse');
  failedAt.set(await probe(mf, full, 503), 'clock');
  await writes(5, 5, 4);
  await probe(mf, full, 200);
  await writes(6, 6, 5);
  await one('wrong-kind');
  await server('advance');
  failedAt.set(await probe(mf, full, 503), 'workspace_probe');
  await one('restore');
  await writes(7, 6, 5);
  console.log('PASS: clock rollback invalidates a cached result and a running probe; zero-row write refused');
  await two('replace');
  await server('advance');
  failedAt.set(await probe(mf, full, 503), 'workspace_probe');
  await server('closed');
  await server('retained');
  await server('advance');
  await probe(mf, full, 200);
  await writes(9, 8, 5);
  await server('opening');
  await server('advance');
  failedAt.set(await probe(mf, full, 503), 'directory');
  console.log('PASS: mismatched generation and incomplete directory fail closed; retained closed workspace skipped');
} finally { await mf.dispose(); }

const many = start('fixture');
try {
  const call = await install(many);
  for (let i = 3; i <= 11; i++) {
    await call('workspace.create', { name: `Dock ${i}`, address: `dock-${i}` });
  }
  const server = control(await many.getDurableObjectNamespace('SERVER'), 'server');
  const rooms = await many.getDurableObjectNamespace('WORKSPACES');
  const one = control(rooms, '1');
  await one('refuse');
  await server('watch');
  await probe(many, full, 200);
  assert.equal((await server('state')).n, 1);
  await server('refuse');
  await server('advance');
  failedAt.set(await probe(many, full, 503), 'server_write');
  console.log('PASS: with more than ten open workspaces, public health only checks the Server write');
} finally { await many.dispose(); }

const skewed = start('fixture');
try {
  await install(skewed);
  const server = control(await skewed.getDurableObjectNamespace('SERVER'), 'server');
  await server('skew');
  failedAt.set(await probe(skewed, full, 503), 'deadline');
  await probe(skewed, full, 503);
  await probe(skewed, full, 503, 'HEAD');
  await server('advance');
  failedAt.set(await probe(skewed, full, 503), 'deadline');
} finally { await skewed.dispose(); }

const paused = start('fixture');
try {
  const call = await install(paused);
  await call('workspace.create', { name: 'Third', address: 'third' });
  const server = control(await paused.getDurableObjectNamespace('SERVER'), 'server');
  const rooms = await paused.getDurableObjectNamespace('WORKSPACES');
  const all = action => Promise.all([server, ...['1', '2', '3'].map(id => control(rooms, id))].map(run => run(action)));
  await all('watch');
  await server('pause');
  const timedOut = await probe(paused, full, 503);
  // Either watchdog can win. The entry may stop waiting before hearing from Server.
  failedAt.set(timedOut, 'deadline|server_call');
  await call('server.info', {}); // The gate is available for unrelated work.
  await wait(1200); // Let even the delayed second reply arrive. It cannot start a third write.
  await probe(paused, full, 503);
  assert.deepEqual((await all('state')).map(state => state.n), [1, 1, 1, 0]);
  console.log('PASS: a paused clock cannot renew the Server watchdog; cached timeout and unrelated Server work');
} finally { await paused.dispose(); }
for (const id of ids) {
  const lines = logs.filter(line => line.includes(`request: '${id}'`));
  const step = failedAt.get(id);
  assert.equal(lines.length, step ? 1 : 0, `health log for ${id}`);
  if (step) {
    assert.match(lines[0], /event: 'server\.health_failed'/);
    assert.match(lines[0], new RegExp(`step: '(${step})'`));
  }
}
assert.ok(!logs.some(line => /private storage fault|not-a-real-cookie|mtp_not-a-real-token/.test(line)));
console.log('PASS: failed fresh samples log only a fixed step and a server-issued request number');
