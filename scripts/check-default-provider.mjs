// Run with check-default-provider.sh. No TLS handshake: Miniflare intercepts every subrequest.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { Miniflare } from 'miniflare';
import { chromium } from 'playwright';
import { TestProvider } from './check-provider.mjs';

const site = 'https://moot.example';
const text = value => ({ type: 'text', value });
const setup = { token: randomBytes(32).toString('base64url'), workspace_name: 'First', workspace_address: 'first',
  name: 'Owner', handle: 'owner' };
const bindings = {
  MOOT_OIDC_ISSUER: text('https://id.example'), MOOT_OIDC_CLIENT_ID: text('moot'),
  MOOT_OIDC_CLIENT_SECRET: text('not-a-real-secret'), MOOT_OIDC_NAME: text('Harbour ID'),
};
const version = '00000000-0000-4000-8000-000000000001';
const esm = path => ({ type: 'esm', contents: readFileSync(path, 'utf8') });
const base = Object.fromEntries(['worker', 'push', 'memory', 'storage', 'r2', 'streams', 'presence'].map(name =>
  [`${name}.mjs`, esm(`../../crates/moot-cloudflare/${name}.mjs`)]));
function config(login = {}, protocolOnly = false) {
  const dir = protocolOnly ? 'provider-checks' : 'provider-default';
  const modules = { ...base, 'moot_cloudflare.js': esm(`${dir}/moot_cloudflare.js`),
    'moot_cloudflare_bg.wasm': { type: 'wasm', contents: readFileSync(`${dir}/moot_cloudflare_bg.wasm`) } };
  if (protocolOnly) {
    modules['check-provider.mjs'] = esm(`${dir}/check-provider.mjs`);
    modules['entry.mjs'] = { type: 'esm', contents: `
      export { default, Workspace } from './worker.mjs';
      import { Server as Base } from './worker.mjs';
      import { provider } from './check-provider.mjs';
      export class Server extends Base { protocol() { return provider(); } }` };
  } else assert.doesNotMatch(modules['moot_cloudflare.js'].contents, /\bcheck_provider\(/);
  const object = exportName => ({ type: 'durable-object', worker: 'check', exportName });
  return { name: 'check', compatibilityDate: '2026-12-17', compatibilityFlags: ['global_fetch_strictly_public'],
    manifest: { mainModule: protocolOnly ? 'entry.mjs' : 'worker.mjs', modules },
    exports: { Server: { type: 'durable-object', storage: 'sqlite' }, Workspace: { type: 'durable-object', storage: 'sqlite' } },
    env: { MOOT_URL: text(site), VERSION: { type: 'json', value: { id: version } }, MOOT_SETUP_KEY: text(setup.token),
      SERVER: object('Server'), WORKSPACES: object('Workspace'), FILES: { type: 'r2' }, ...login } };
}

const root = mkdtempSync(resolve('provider-'));
const logs = [], secrets = [setup.token, btoa('moot:not-a-real-secret')];
function redacted(value) {
  const output = JSON.stringify(value);
  assert.ok(!/not-a-real|__Host-|id\.example|private-subject|Harbour ID|\/oidc\//.test(output));
  for (const secret of secrets) assert.ok(!output.includes(secret), 'Private sign-in data reached diagnostics');
}
async function run(config, check, provider) {
  let unexpected = 0;
  const outboundService = { type: 'fetcher', async handler(request) {
    if (provider && request.headers.get('host') === new URL(request.url).host) {
      try { return await provider.answer(request); } catch { /* Never log the request or forward it. */ }
    }
    unexpected++;
    return new Response(null, { status: 403 });
  } };
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath: resolve(root, config.manifest.mainModule), handleStructuredLogs: line => logs.push(line.message),
    workers: [{ config, dev: { outboundService } }] });
  const post = (op, cookie = '', input = {}) => mf.dispatchFetch(`${site}/api/v1/${op}`, { method: 'POST', redirect: 'manual',
    headers: { origin: site, cookie, 'content-type': 'application/json' }, body: JSON.stringify(input) });
  const get = (path, cookie, origin = site) => mf.dispatchFetch(origin + path, {
    redirect: 'manual', headers: { cookie, origin: site, authorization: 'Bearer not-a-real-token', 'user-agent': 'not-a-real-agent' },
    signal: AbortSignal.timeout(15_000),
  });
  try { await check(post, get, mf); } finally { await mf.dispose(); }
  assert.equal(unexpected, 0, 'Unexpected outbound request');
}

async function defaults() {
  await run(config(), async (post, get) => {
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
  for (const login of [partial, { ...bindings, MOOT_OIDC_CLIENT_SECRET: text('') },
    { ...bindings, MOOT_OIDC_ISSUER: text('http://localhost') }, { ...bindings, MOOT_OIDC_ISSUER: text('https://user@id.example') }]) {
    await run(config(login), async post => {
      for (const op of ['server.info', 'auth.use_provider']) {
        const reply = await post(op);
        assert.equal(reply.status, 503);
        assert.equal(reply.headers.has('set-cookie'), false);
        assert.equal(reply.headers.has('moot-deployment'), false);
        const body = await reply.json();
        assert.equal(body.error.code, 'unavailable');
        redacted([body, [...reply.headers]]);
      }
    });
  }
  console.log('PASS: default Worker without a provider and refusal of invalid settings before any Fetch');
}

function cookie(response, name) {
  const value = response.headers.getSetCookie().find(s => s.startsWith(`__Host-moot_${name}=`));
  assert.ok(value?.endsWith('; Secure') && value.includes('; Path=/; HttpOnly; SameSite=Lax;'));
  const pair = value.split(';')[0];
  secrets.push(pair.split('=')[1]);
  return pair;
}

// Register on the actual default Worker. Chromium supplies only the virtual authenticator.
async function register(post) {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    await page.route('**/*', route => route.request().url() === site + '/'
      ? route.fulfill({ contentType: 'text/html', body: '<title>moot</title>' }) : route.abort());
    await page.goto(site);
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('WebAuthn.enable');
    await cdp.send('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true,
      hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } });
    const { attempt, options } = await (await post('setup.start', '', setup)).json();
    const credential = await page.evaluate(async options => {
      const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(options.publicKey);
      return (await navigator.credentials.create({ publicKey })).toJSON();
    }, options);
    const done = await post('setup.finish', '', { attempt, credential });
    assert.ok((await done.json()).account.server_admin);
    return cookie(done, 'session');
  } finally { await browser.close(); }
}

async function begin(post, get, session = '', op = 'auth.use_provider') {
  const start = await post(op, session);
  assert.equal(start.status, 200);
  assert.equal(start.headers.has('moot-deployment'), false);
  const tied = [session, cookie(start, 'oidc')].filter(Boolean).join('; ');
  const { url } = await start.json();
  assert.match(url, /^\/oidc\/start\?attempt=[A-Za-z0-9_-]{43}$/);
  secrets.push(new URL(url, site).searchParams.get('attempt'));
  const at = Date.now();
  const reply = await get(url, tied);
  assert.equal(reply.status, 303);
  return { reply, tied, elapsed: Date.now() - at };
}
function authorize(provider, reply, test = 'ok', op = 'auth.use_provider') {
  const location = reply.headers.get('location');
  assert.ok(!location.includes('not-a-real-secret'));
  const callback = provider.authorize(location, test, test === 'unknown' ? 'private-subject-other' : 'private-subject', op);
  const params = new URL(location).searchParams;
  secrets.push(params.get('nonce'), params.get('state'), new URL(callback, site).searchParams.get('code'));
  return callback;
}
async function diagnostics(post, owner) {
  const info = await (await post('server.check', owner)).json();
  const problems = await (await post('server.list_problems', owner)).json();
  redacted([info, problems]);
  assert.deepEqual(info.settings.settings.filter(s => s.name.startsWith('oidc_')),
    ['oidc_issuer', 'oidc_client_id', 'oidc_client_secret', 'oidc_name'].map(name => ({ name, source: `MOOT_${name.toUpperCase()}` })));
  return info;
}

async function connect() {
  const provider = new TestProvider();
  let owner;
  await run(config(bindings), async (post, get) => {
    const info = await post('server.info');
    assert.equal(info.headers.get('moot-deployment'), version);
    const settings = await info.json();
    assert.equal(settings.provider, 'Harbour ID');
    assert.doesNotMatch(JSON.stringify(settings), /not-a-real|id\.example|MOOT_OIDC/);
    owner = await register(post);
    assert.equal((await diagnostics(post, owner)).provider.begun, 0);
    assert.equal((await post('auth.use_provider', '', { issuer: 'https://elsewhere.example' })).status, 400);
    assert.equal(provider.calls.length, 0);
    const { reply, tied } = await begin(post, get, owner, 'provider.start');
    const callback = authorize(provider, reply, 'ok', 'provider.start');
    const done = await get(callback, tied);
    assert.equal(done.headers.get('location'), site + '/');
    const shown = await (await post('account.show', owner)).json();
    assert.ok(shown.connected);
    assert.equal(shown.server_wrong, false);
    assert.deepEqual(provider.calls, ['/.well-known/openid-configuration', '/keys', '/token']);
    assert.equal((await diagnostics(post, owner)).provider.done, 1);
  }, provider);
  console.log('PASS: default Worker passkey setup, private settings, provider connection and signed exchange');
  return owner;
}

async function exchange(fault, calls, reason = 'unreachable') {
  const provider = new TestProvider(fault);
  await run(config(bindings), async (post, get) => {
    let { reply, tied, elapsed } = await begin(post, get);
    if (calls === 3 || fault === 'http-token' || fault === 'callback-issuer') {
      let callback = authorize(provider, reply, fault === 'redirect-token' ? 'redirect' : fault);
      if (fault === 'callback-issuer') {
        const wrong = new URL(callback, site);
        wrong.searchParams.set('iss', 'https://id.example/');
        callback = wrong.pathname + wrong.search;
      }
      assert.equal((await get(callback, tied, 'https://elsewhere.example')).status, 404);
      reply = await get(callback, tied);
      assert.equal(reply.status, 303);
      assert.equal((await get(callback, tied)).headers.get('location'), '/login?provider=late');
    }
    assert.deepEqual(provider.calls, ['/.well-known/openid-configuration', '/keys', '/token'].slice(0, calls));
    assert.equal(reply.headers.get('cache-control'), 'no-store');
    assert.equal(reply.headers.get('referrer-policy'), 'no-referrer');
    if (fault === 'timeout') {
      assert.ok(elapsed >= 9900 && elapsed < 13000, `Stalled body took ${elapsed} ms`);
    }
    if (fault) {
      assert.equal(reply.headers.get('location'), site + '/login?provider=' + reason);
      assert.equal(reply.headers.has('set-cookie'), false);
    } else {
      assert.equal(reply.headers.get('location'), site + '/');
      const session = cookie(reply, 'session');
      const me = await (await post('account.show', session)).json();
      assert.ok(me.connected && me.account.handle === 'owner');
      assert.equal(me.server_wrong, false);
      const proof = await post('provider.again', session);
      assert.equal(proof.status, 403);
      assert.equal((await proof.json()).error.prove, 'passkey');
      const check = await diagnostics(post, session);
      assert.equal(check.provider.done, 3); // Connect, verified unknown subject, sign-in.
      assert.deepEqual(check.wrong, []);
      // A logout during code exchange wins. No new cookie can revive the old session.
      const next = await begin(post, get, session);
      const pending = get(authorize(provider, next.reply, 'pause'), next.tied);
      try {
        for (let i = 0; i < 100 && !provider.resume; i++) await wait(10);
        assert.ok(provider.resume);
        assert.equal((await post('auth.logout', session)).status, 200);
      } finally { provider.resume?.(); }
      const lost = await pending;
      assert.equal(lost.headers.get('location'), '/login?provider=late');
      assert.equal(lost.headers.has('set-cookie'), false);
      assert.equal((await post('account.show', session)).status, 401);
    }
  }, provider);
}

try {
  await run(config({}, true), async (_, __, mf) => {
    const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
    assert.equal(await server.protocol(), true);
  });
  await defaults();
  const owner = await connect();
  await exchange('unknown', 3, 'unknown');
  await exchange('callback-issuer', 2, 'failed');
  await exchange('signature', 3, 'failed');
  for (const [fault, calls] of [['issuer', 1], ['redirect', 1], ['redirect-keys', 2], ['redirect-token', 3],
    ['http-keys', 1], ['http-token', 2], ['http-authorize', 2], ['oversized', 1], ['timeout', 1]]) await exchange(fault, calls);
  await run(config(bindings), async post => {
    const down = await diagnostics(post, owner);
    assert.deepEqual(down.wrong.map(w => w.what), ['provider_fails']);
    assert.equal((await (await post('account.show', owner)).json()).server_wrong, true);
    assert.equal(down.provider.failed, 11);
  });
  await exchange(null, 3);
  await run(config(bindings), async post => {
    assert.equal((await post('provider.disconnect', owner)).status, 200);
    assert.equal((await (await post('account.show', owner)).json()).connected, false);
  });
  redacted(logs);
  for (const event of ['auth.provider_failed', 'auth.provider_works_again', 'auth.signed_in']) {
    assert.ok(logs.some(line => line.includes(`event: '${event}'`)), event);
  }
  console.log('PASS: default global Fetch, signed login, identity and session rechecks, redirects, HTTPS, size, timeout and redacted diagnostics');
} finally { rmSync(root, { recursive: true, force: true }); }
