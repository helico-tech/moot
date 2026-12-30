// Run from target/check-worker with the default build. No R2 binding or external network.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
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
}

const ids = new Set(['00000000']);
const live = '/healthz', full = '/healthz/full';
async function probe(mf, path, status, method = 'GET') {
  const response = await mf.dispatchFetch(site + path + '?workspace=other', { method, headers: {
    'x-request-id': '00000000', authorization: 'Bearer mtp_not-a-real-token', cookie: 'not-a-real-cookie',
  } });
  assert.equal(response.status, status, `${method} ${path}`);
  assert.equal(await response.text(), method === 'HEAD' ? '' : status === 200 ? 'ok' : 'not well');
  assert.equal(response.headers.get('cache-control'), 'no-store');
  assert.equal(response.headers.get('content-type').split(';')[0], 'text/plain');
  assert.ok(!response.headers.has('set-cookie') && !response.headers.has('moot-deployment'));
  const id = response.headers.get('x-request-id');
  assert.match(id, /^[0-9abcdefghjkmnpqrstvwxyz]{8}$/);
  assert.ok(!ids.has(id));
  ids.add(id);
}

const unbound = start('unbound');
try {
  await probe(unbound, live, 200);
  await probe(unbound, full, 503);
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

const mf = start('fixture');
try {
  await install(mf);
  const control = (namespace, name) => async action => {
    const reply = await namespace.getByName(name).fetch(`http://127.0.0.1/${action}`);
    assert.equal(reply.status, 200, action);
    return reply.json();
  };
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
  await probe(mf, full, 200);
  await server('advance');
  await probe(mf, full, 503);
  await server('allow');
  await probe(mf, full, 503, 'HEAD');
  await probe(mf, live, 200);
  await writes(1, 1, 1);
  await server('advance');
  await probe(mf, full, 200);
  await writes(2, 2, 2);
  await two('refuse');
  await server('advance');
  await probe(mf, full, 503, 'HEAD');
  await two('allow');
  await probe(mf, full, 503);
  await writes(3, 3, 2);
  await server('advance');
  await probe(mf, full, 200);
  await writes(4, 4, 3);
  console.log('PASS: committed schema writes, cached success and both SQL failures, recovery, no alarm, fence, action or event changes');
  await server('slow');
  await server('advance');
  await probe(mf, full, 503);
  await server('fast');
  await probe(mf, full, 503);
  await writes(5, 5, 4);
  await one('wrong-kind');
  await server('advance');
  await probe(mf, full, 503);
  await one('restore');
  await writes(6, 5, 4);
  console.log('PASS: one deadline across both workspaces, cached timeout and refused zero-row update');
  await two('replace');
  await server('advance');
  await probe(mf, full, 503);
  await server('closed');
  await server('advance');
  await probe(mf, full, 200);
  await writes(8, 7, 4);
  await server('opening');
  await server('advance');
  await probe(mf, full, 503);
  console.log('PASS: mismatched generation and incomplete directory fail closed; retained closed workspace skipped');
} finally { await mf.dispose(); }
assert.ok(!logs.some(line => line.includes('private storage fault') || [...ids].some(id => line.includes(`request: '${id}'`))));
