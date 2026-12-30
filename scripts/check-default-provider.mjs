// Run with check-default-provider.sh. No TLS handshake: Miniflare intercepts every subrequest.
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';
import { Miniflare } from 'miniflare';
import { TestProvider } from './check-provider.mjs';

const site = 'https://moot.example';
const root = mkdtempSync(resolve('provider-'));
const text = value => ({ type: 'text', value });
const bindings = {
  MOOT_OIDC_ISSUER: text('https://id.example'), MOOT_OIDC_CLIENT_ID: text('moot'),
  MOOT_OIDC_CLIENT_SECRET: text('not-a-real-secret'), MOOT_OIDC_NAME: text('Harbour ID'),
};
const esm = path => ({ type: 'esm', contents: readFileSync(path, 'utf8') });
const base = Object.fromEntries(['worker', 'push', 'memory', 'storage', 'r2', 'streams', 'presence'].map(name =>
  [`${name}.mjs`, esm(`../../crates/moot-cloudflare/${name}.mjs`)]));
function config(build, entry, login = {}, fixtures = false) {
  const dir = `provider-${build}`;
  const modules = { ...base, 'moot_cloudflare.js': esm(`${dir}/moot_cloudflare.js`),
    'moot_cloudflare_bg.wasm': { type: 'wasm', contents: readFileSync(`${dir}/moot_cloudflare_bg.wasm`) } };
  if (entry) modules['entry.mjs'] = { type: 'esm', contents: entry };
  if (fixtures) {
    modules['check-provider.mjs'] = esm(`${dir}/check-provider.mjs`);
    modules['check-routing-objects.mjs'] = esm('../../crates/moot-server/src/store/check-routing-objects.mjs');
  }
  const object = exportName => ({ type: 'durable-object', worker: 'check', exportName });
  return { name: 'check', compatibilityDate: '2026-12-17', manifest: { mainModule: entry ? 'entry.mjs' : 'worker.mjs', modules },
    exports: { Server: { type: 'durable-object', storage: 'sqlite' }, Workspace: { type: 'durable-object', storage: 'sqlite' } },
    env: { MOOT_URL: text(site), SERVER: object('Server'), WORKSPACES: object('Workspace'), FILES: { type: 'r2' }, ...login } };
}

// Only this fixture supplies global Fetch to the existing private Server adapter. The default
// Wasm must still refuse it, even if a future JS change accidentally passes the function.
const intercepted = `
  export { default, Workspace } from './worker.mjs';
  import { Server as Base } from './worker.mjs';
  export class Server extends Base {
    constructor(ctx, env) {
      super(ctx, env, request => {
        if (request.redirect !== 'manual') throw Error('redirect mode');
        return fetch(request);
      });
    }
  }`;
const fixture = config('checks', `
  export { default } from './worker.mjs';
  export { CheckWorkspace as Workspace } from './check-routing-objects.mjs';
  import { CheckServer } from './check-routing-objects.mjs';
  import { provider } from './check-provider.mjs';
  export class Server extends CheckServer { protocol() { return provider(); } }`, {}, true);

async function run(config, check, provider) {
  let unexpected = 0;
  const outboundService = { type: 'fetcher', async handler(request) {
    if (provider) {
      try { return await provider.answer(request); } catch { /* Never log the request or forward it. */ }
    }
    unexpected++;
    return new Response(null, { status: 403 });
  } };
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath: resolve(root, 'fetch'), workers: [{ config, dev: { outboundService } }] });
  const post = (op, cookie = '') => mf.dispatchFetch(`${site}/api/v1/${op}`, { method: 'POST', redirect: 'manual',
    headers: { origin: site, cookie, 'content-type': 'application/json' }, body: '{}' });
  const get = (path, cookie) => mf.dispatchFetch(site + path, {
    redirect: 'manual', headers: { cookie, origin: site }, signal: AbortSignal.timeout(15_000),
  });
  try { await check(post, get, mf); } finally { await mf.dispose(); }
  assert.equal(unexpected, 0, 'Unexpected outbound request');
}

async function defaults() {
  await run(config('default'), async (post, get) => {
    const info = await post('server.info');
    assert.equal(info.status, 200);
    const settings = await info.json();
    assert.equal(settings.needs_setup, true);
    assert.equal(settings.provider, null);
    assert.equal((await post('auth.use_provider')).status, 404);
    assert.equal((await get('/oidc/start', '')).status, 404);
    const late = await get('/oidc/callback?code=not-a-real-code', '');
    assert.equal(late.status, 303);
    assert.equal(late.headers.get('location'), '/login?provider=late');
  });
  const partial = { MOOT_OIDC_ISSUER: bindings.MOOT_OIDC_ISSUER };
  for (const [entry, login] of [[undefined, partial], [undefined, bindings], [intercepted, bindings]]) {
    await run(config('default', entry, login), async post => {
      for (const op of ['server.info', 'auth.use_provider']) {
        const reply = await post(op);
        assert.equal(reply.status, 503);
        assert.equal(reply.headers.has('set-cookie'), false);
        assert.equal(reply.headers.has('moot-deployment'), false);
        const body = await reply.json();
        assert.equal(body.error.code, 'unavailable');
        assert.doesNotMatch(JSON.stringify([body, [...reply.headers]]), /MOOT_OIDC|not-a-real|id\.example|Harbour ID/);
      }
    });
  }
  console.log('PASS: default Worker without a provider; configured default refuses even a supplied transport before any Fetch');
}

async function exchange(fault, calls) {
  const provider = new TestProvider(fault);
  await run(config('checks', intercepted, bindings), async (post, get, mf) => {
    const info = await post('server.info');
    assert.equal((await info.json()).provider, 'Harbour ID');
    const start = await post('auth.use_provider');
    assert.equal(start.status, 200);
    assert.equal(provider.calls.length, 0);
    const cookie = start.headers.get('set-cookie').split(';')[0];
    const at = Date.now();
    let reply = await get((await start.json()).url, cookie);
    assert.equal(reply.status, 303);
    if (calls === 3 || fault === 'http-token') {
      const callback = provider.authorize(reply.headers.get('location'), fault === 'redirect-token' ? 'redirect' : 'ok');
      const wrongHost = await mf.dispatchFetch('https://elsewhere.example' + callback, { redirect: 'manual', headers: { cookie } });
      assert.equal(wrongHost.status, 404);
      reply = await get(callback, cookie);
      assert.equal(reply.status, 303);
      assert.equal((await get(callback, cookie)).headers.get('location'), '/login?provider=late');
    }
    assert.deepEqual(provider.calls, ['/.well-known/openid-configuration', '/keys', '/token'].slice(0, calls));
    assert.equal(reply.headers.get('cache-control'), 'no-store');
    assert.equal(reply.headers.get('referrer-policy'), 'no-referrer');
    if (fault === 'timeout') {
      const elapsed = Date.now() - at;
      assert.ok(elapsed >= 9900 && elapsed < 13000, `Stalled body took ${elapsed} ms`);
    }
    if (fault) {
      assert.equal(reply.headers.get('location'), site + '/login?provider=unreachable');
      assert.equal(reply.headers.has('set-cookie'), false);
    } else {
      assert.equal(reply.headers.get('location'), site + '/');
      const session = reply.headers.get('set-cookie').split(';')[0];
      const me = await (await post('account.show', session)).json();
      assert.ok(me.connected && me.account.handle === 'ana');
    }
  }, provider);
}

try {
  await defaults();
  await run(fixture, async (_, __, mf) => {
    const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
    assert.equal(await server.protocol(), true);
    await server.seed();
    await server.connectProvider();
  });
  for (const [fault, calls] of [[null, 3], ['issuer', 1], ['redirect', 1], ['redirect-keys', 2], ['redirect-token', 3],
    ['http-keys', 1], ['http-token', 2], ['http-authorize', 2], ['oversized', 1], ['timeout', 1]]) await exchange(fault, calls);
  console.log('PASS: checks-only intercepted Fetch, signed login, redirects, HTTPS, size and time limits');
} finally { rmSync(root, { recursive: true, force: true }); }
