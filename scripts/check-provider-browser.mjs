// Drive only the loopback Worker. The provider is a private in-memory Fetch fixture inside CheckServer.
import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';
import { Miniflare } from 'miniflare';

const site = 'https://moot.example', other = 'https://elsewhere.example';
const late = '/login?provider=late', unreachable = site + '/login?provider=unreachable';
const use = 'auth.use_provider', session = '__Host-moot_session=', tie = '__Host-moot_oidc=';
const ana = session + 'not-a-real-session-ana', ben = session + 'not-a-real-session-ben';
const to = '/harbour/c/general?m=2';

function cookie(response, prefix, age) {
  const value = response.headers.getSetCookie().find(s => s.startsWith(prefix));
  assert.ok(value?.endsWith(`; Path=/; HttpOnly; SameSite=Lax; Max-Age=${age}; Secure`), 'Missing secure cookie');
  const pair = value.split(';')[0];
  assert.ok(/^[A-Za-z0-9_-]{43}$/.test(pair.slice(prefix.length)));
  return pair;
}

export async function providerBrowser(config, resourcePersistencePath) {
  let mf, server;
  async function deploy(fault) {
    await mf?.dispose();
    const env = { ...config.env, TEST_PROVIDER: { type: 'text', value: fault } };
    mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
      resourcePersistencePath, workers: [{ config: { ...config, env } }] });
    server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
  }
  async function post(op, input = {}, browser = '', status = 200, headers = {}) {
    const response = await mf.dispatchFetch(`${site}/api/v1/${op}`, { method: 'POST',
      headers: { 'content-type': 'application/json', origin: site, cookie: browser, ...headers }, body: JSON.stringify(input) });
    assert.equal(response.status, status, `${op}: HTTP ${response.status}`);
    if (status !== 200) assert.ok(!response.headers.get('set-cookie')?.includes(tie));
    return response;
  }
  const providerState = async () => JSON.parse(await server.providerState());
  const sessionOf = async (browser, age) => JSON.parse(await server.providerSession(browser, age));
  async function begin(session = '') {
    const response = await post(use, { to }, session);
    assert.equal(response.headers.has('moot-deployment'), false);
    const tied = cookie(response, tie, 300);
    const { url } = await response.json();
    assert.ok(/^\/oidc\/start\?attempt=[A-Za-z0-9_-]{43}$/.test(url));
    return { start: url, browser: [session, tied].filter(Boolean).join('; '), response };
  }
  async function get(path, browser = '', target = site) {
    return mf.dispatchFetch(target + path, { redirect: 'manual', headers: { cookie: browser, 'sec-fetch-site': 'cross-site',
      'user-agent': 'test browser', origin: other, authorization: 'Bearer moot_server_not-a-real-token' } });
  }
  async function follow(path, browser, expected) {
    const response = await get(path, browser);
    assert.equal(response.status, 303);
    assert.equal(response.headers.get('cache-control'), 'no-store');
    assert.equal(response.headers.get('referrer-policy'), 'no-referrer');
    assert.equal(await response.text(), '');
    const location = response.headers.get('location');
    if (expected) assert.ok(location === expected, `Unexpected redirect, expected ${expected}`);
    if (expected !== site + to) assert.equal(response.headers.has('set-cookie'), false);
    return { location, response };
  }
  async function authorize(session = '', test = 'ok') {
    const { start, browser, response } = await begin(session);
    const { location } = await follow(start, browser);
    assert.ok(location.startsWith('https://id.example/authorize?tenant=1&'));
    assert.ok(!location.includes('not-a-real-secret') && !location.includes('harbour'));
    const callback = await server.authorize(location, test);
    return { start, browser, callback, response };
  }
  const finish = async ({ callback, browser }) => cookie((await follow(callback, browser, site + to)).response, session, 7776000);
  try {
    await deploy('');
    await server.seed();
    await server.connectProvider();
    assert.equal((await (await post('server.info')).json()).provider, null);
    await post(use, {}, '', 404);
    for (const path of ['/oidc/start', '/oidc/callback']) assert.equal((await get(path)).status, 404);
    await server.faultAt('previous server.info');
    const previous = await post('server.info');
    assert.equal(previous.headers.get('moot-deployment'), 'previous-deployment');
    assert.equal(previous.headers.has('set-cookie'), false);
    await deploy('on');
    assert.equal((await (await post('server.info')).json()).provider, 'Harbour ID');
    // An older ingress reads only the first four fields, exposing the fourth as a public header.
    const wire = JSON.parse(await server.request(JSON.stringify({ site, origin: site, op: use,
      content_type: 'application/json', body: '{}' })));
    assert.ok(wire[0] === 200 && wire[3] === null && /^[A-Za-z0-9_-]{43}$/.test(wire[4]));
    for (const invalid of ['//bad.example', '/\\wrong', '/x#fragment', 'https://elsewhere.example', '/' + 'x'.repeat(1000)]) {
      assert.equal((await (await post(use, { to: invalid }, '', 400)).json()).error.field, 'to');
    }
    await post(use, { issuer: other }, '', 400);
    await post(use, {}, '', 403, { origin: other });
    await post(use, {}, '', 403, { 'sec-fetch-site': 'cross-site' });
    await post(use, {}, ana, 403, { authorization: 'Bearer moot_server_not-a-real-token' });
    await post('provider.connect', {}, ana, 503);
    await post('provider.disconnect', {}, ana, 503);
    await post('provider.start', {}, ana, 503);
    await post('provider.again', {}, ana, 503);
    assert.deepEqual((await providerState()).calls, []);
    const invite = await mf.dispatchFetch(`${site}/team/api/v1/invite.use_provider`, { method: 'POST',
      headers: { origin: site, 'content-type': 'application/json' }, body: JSON.stringify({ token: 'test', name: 'Test', handle: 'test' }) });
    assert.equal(invite.status, 404);
    const expired = await begin();
    assert.ok(await server.expiredProvider(expired.start, expired.browser) === late);
    await follow(expired.start, expired.browser, late);
    const wrong = await begin();
    await follow(wrong.start, '', late);
    await follow(wrong.start, wrong.browser, late);
    const original = await authorize();
    await follow(original.start, original.browser, late);
    assert.equal((await get(original.callback, original.browser, other)).status, 404);
    assert.equal((await mf.dispatchFetch(site + original.callback, { method: 'POST', redirect: 'manual' })).status, 404);
    const signed = await finish(original);
    await follow(original.callback, original.browser, late);
    assert.deepEqual((await providerState()).calls, ['/.well-known/openid-configuration', '/keys', '/token']);
    const expiredState = await authorize();
    assert.ok(await server.expiredProvider(expiredState.callback, expiredState.browser) === late);
    await follow(expiredState.callback, expiredState.browser, late);
    const shown = await (await post('account.show', {}, signed)).json();
    assert.ok(shown.connected && shown.account.handle === 'ana');
    assert.equal((await (await post('account.show', {}, ben)).json()).connected, false);
    const first = await sessionOf(signed, true);
    assert.ok(first.verified_at > 0);
    const refresh = await authorize(signed);
    assert.ok(cookie(refresh.response, session, 7776000) === signed, 'Touch and tie cookies must both survive');
    const renewed = await finish(refresh);
    assert.ok(renewed !== signed);
    assert.equal((await sessionOf(renewed)).id, first.id);
    await post('account.show', {}, signed, 401);
    const switchToAna = await finish(await authorize(ben));
    assert.equal((await sessionOf(switchToAna)).account_id, 11);
    await post('account.show', {}, ben);
    const counts = async () => { const { accounts, sessions } = await server.access(); return [accounts, sessions]; };
    const before = await counts();
    for (const [test, failure] of [['unknown', 'unknown'], ['redirect', 'unreachable'], ['signature', 'failed']]) {
      const attempt = await authorize('', test);
      await follow(attempt.callback, attempt.browser, `${site}/login?provider=${failure}`);
      await follow(attempt.callback, attempt.browser, late);
    }
    const cancelled = await authorize();
    await follow(cancelled.callback + '&error=access_denied', cancelled.browser, site + '/login?provider=cancelled');
    for (const session of ['', renewed]) {
      const attempt = await authorize(session);
      const wrong = session ? attempt.browser.replace(session, ben) : (await begin()).browser;
      await follow(attempt.callback, wrong, late);
      await follow(attempt.callback, attempt.browser, late);
    }
    assert.deepEqual(await counts(), before);
    const missing = await finish(await authorize('', 'missing'));
    assert.equal((await sessionOf(missing)).verified_at, 0);
    assert.equal((await (await post('passkey.start', {}, missing, 403)).json()).error.prove, 'provider');
    await server.providerPasskey();
    const withKey = await finish(await authorize());
    assert.equal((await sessionOf(withKey)).verified_at, 0);
    assert.equal((await (await post('passkey.start', {}, withKey, 403)).json()).error.prove, 'passkey');
    const racing = await authorize(renewed, 'pause');
    const pending = follow(racing.callback, racing.browser, late);
    for (let i = 0; i < 100 && !(await providerState()).paused; ++i) await wait(10);
    assert.ok((await providerState()).paused);
    await follow(racing.callback, racing.browser, late);
    await post('auth.logout', {}, renewed);
    await server.resumeProvider();
    await pending;
    await post('account.show', {}, renewed, 401);
    const lost = await authorize();
    await deploy('on');
    await follow(lost.callback, lost.browser, late);
    console.log('PASS: provider browser and session binding, one-use redirects, sign-in, unknown accounts, rotation, freshness, eviction and concurrent logout');
    for (const when of ['before', 'after']) {
      const attempt = await authorize();
      await server.faultAt(`${when} redirect`);
      await follow(attempt.callback, attempt.browser, '/login?provider=failed');
      await server.faultAt(null);
      if (when === 'after') await follow(attempt.callback, attempt.browser, late);
    }
    const removed = await authorize();
    await deploy('');
    await follow(removed.callback, removed.browser, late);
    assert.equal((await get('/oidc/callback')).status, 404);
    console.log('PASS: interrupted provider callbacks leave the code URL without cookies; deployment receipts keep their prior slot');
    for (const [fault, calls] of [['issuer', 1], ['redirect', 1], ['redirect-keys', 2], ['http-keys', 1],
      ['http-authorize', 2], ['http-token', 2], ['oversized', 1], ['exception', 1], ['timeout', 1]]) {
      await deploy(fault);
      if (fault === 'http-token') {
        const { callback, browser } = await authorize();
        await follow(callback, browser, unreachable);
      } else {
        const { start, browser } = await begin();
        await follow(start, browser, unreachable);
      }
      const state = await providerState();
      assert.equal(state.calls.length, calls, fault);
      if (fault === 'timeout') assert.ok(state.aborted);
    }
    console.log('PASS: private provider transport, HTTPS destinations, manual redirects, bounded bodies, deadline through body reads and sanitized failures');
  } finally { await mf?.dispose(); }
}
