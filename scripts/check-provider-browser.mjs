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
  async function post(op, input = {}, browser = '', status = 200, headers = {}, workspace = '') {
    const response = await mf.dispatchFetch(`${site}${workspace}/api/v1/${op}`, { method: 'POST',
      headers: { 'content-type': 'application/json', origin: site, cookie: browser, ...headers }, body: JSON.stringify(input) });
    assert.equal(response.status, status, `${op}: HTTP ${response.status}`);
    if (status !== 200) assert.ok(!response.headers.get('set-cookie')?.includes(tie));
    return response;
  }
  const providerState = async () => JSON.parse(await server.providerState());
  const sessionOf = async (browser, age) => JSON.parse(await server.providerSession(browser, age));
  async function begin(session = '', invite) {
    const response = invite ? await post('invite.use_provider', invite, session, 200, {}, '/team') : await post(use, { to }, session);
    assert.equal(response.headers.has('moot-deployment'), false);
    const tied = cookie(response, tie, 300);
    const body = await response.json();
    assert.deepEqual(Object.keys(body), ['url']);
    const { url } = body;
    assert.ok(!url.includes(tied.slice(tie.length)));
    assert.ok(/^\/oidc\/start\?attempt=[A-Za-z0-9_-]{43}$/.test(url));
    return { start: url, browser: [session, tied].filter(Boolean).join('; '), response };
  }
  async function get(path, browser = '', target = site) {
    return mf.dispatchFetch(target + path, { redirect: 'manual', headers: { cookie: browser, 'sec-fetch-site': 'cross-site',
      'user-agent': 'test browser', origin: other, authorization: 'Bearer moot_server_not-a-real-token' } });
  }
  async function follow(path, browser, expected, signed = expected === site + to) {
    const response = await get(path, browser);
    assert.equal(response.status, 303);
    assert.equal(response.headers.get('cache-control'), 'no-store');
    assert.equal(response.headers.get('referrer-policy'), 'no-referrer');
    assert.equal(await response.text(), '');
    const location = response.headers.get('location');
    if (expected) assert.ok(location === expected, `Unexpected redirect, expected ${expected}`);
    if (signed !== null) assert.equal(response.headers.has('set-cookie'), signed);
    assert.equal(response.headers.has('moot-deployment'), false);
    return { location, response };
  }
  async function authorize(session = '', test = 'ok', invite, subject) {
    const { start, browser, response } = await begin(session, invite);
    const { location } = await follow(start, browser);
    assert.ok(location.startsWith('https://id.example/authorize?tenant=1&'));
    assert.ok(!location.includes('not-a-real-secret') && !location.includes('harbour'));
    if (invite) {
      const params = new URL(location).searchParams;
      assert.deepEqual([...params.keys()].sort(), ['client_id', 'code_challenge', 'code_challenge_method', 'nonce',
        'redirect_uri', 'response_type', 'scope', 'state', 'tenant']);
      for (const secret of [invite.token, invite.name, invite.handle, browser.split(tie)[1]]) {
        assert.ok(!decodeURIComponent(location).includes(secret), 'Invitation data escaped to provider');
      }
    }
    const callback = await server.authorize(location, test, subject);
    return { start, browser, callback, response };
  }
  const finish = async ({ callback, browser }) => cookie((await follow(callback, browser, site + to)).response, session, 7776000);
  async function waitForExchange() {
    for (let i = 0; i < 100 && !(await providerState()).paused; ++i) await wait(10);
    assert.ok((await providerState()).paused);
  }
  async function invitations(anotherAna) {
    await post('workspace.create', { name: 'Team', address: 'team' }, session + 'not-a-real-session-cal');
    const team = async () => (await mf.getDurableObjectNamespace('WORKSPACES')).getByName('1');
    const state = async () => JSON.parse(await (await team()).state());
    const make = async handle => {
      const token = `not-a-real-invite-${handle}`;
      await (await team()).invitation(token);
      return { handle, name: 'Private visitor', token };
    };
    const rejected = async (invite, status, headers) => {
      const response = await post('invite.use_provider', invite, '', status, headers, '/team');
      assert.ok(!(await response.text()).includes(invite.token));
    };
    const account = async browser => (await post('account.show', {}, browser)).json();
    const page = site + '/team/invite', failed = page + '?provider=failed', joined = site + '/team/c/general';
    const attempt = (invite, subject = '8', session = '', test = 'ok') => authorize(session, test, invite, subject);
    const back = ({ callback, browser }, expected, signed = false) => follow(callback, browser, expected, signed);
    const invite = await make('visitor');
    await rejected(invite, 403, { origin: other });
    await rejected(invite, 403, { 'sec-fetch-site': 'cross-site' });
    await rejected({ ...invite, handle: 'ana' }, 409);
    await rejected({ ...invite, token: 'not-a-real-missing', handle: 'ana' }, 404);
    await rejected({ ...invite, subject: '7' }, 400);
    const totals = async () => {
      const { accounts, sessions } = await server.access();
      return { accounts, sessions };
    };
    const before = await totals();
    const wrongSite = await attempt(invite);
    assert.equal((await get(wrongSite.callback, wrongSite.browser, other)).status, 404);
    await deploy('on');
    await back(wrongSite, late);
    for (const change of [anotherAna, ben, '']) {
      const bound = await attempt(invite, '8', ana);
      await follow(bound.callback, bound.browser.replace(ana, change), late);
      await back(bound, late);
    }
    const anonymous = await attempt(invite);
    await follow(anonymous.callback, `${ana}; ${anonymous.browser}`, late);
    await back(anonymous, late);
    const bad = await attempt(invite, '8', '', 'signature');
    await back(bad, failed);
    await back(bad, late);
    const refused = await attempt(invite);
    await follow(refused.callback + '&error=access_denied', refused.browser, page + '?provider=cancelled');
    const expired = await make('expired');
    const ending = await attempt(expired);
    await (await team()).expireInvitation(expired.token);
    await back(ending, page);
    await rejected(expired, 410);
    const bot = await make('robot');
    const occupied = await attempt(bot);
    await (await team()).bot(bot.handle);
    await back(occupied, failed);
    for (const [where, target] of [['arm', '/login?provider=failed'], ['MayJoin', failed]]) {
      const interrupted = await attempt(invite);
      await server.faultAt(`before ${where}`);
      await back(interrupted, target);
      await server.faultAt(null);
      await back(interrupted, late);
    }
    assert.deepEqual(await totals(), before);
    assert.equal((await state()).used, 0);
    // While the provider waits, logout must still win, even for an identity that has no account yet.
    const pause = await attempt(invite, '8', ben, 'pause');
    const pending = back(pause, late);
    await waitForExchange();
    await back(pause, late);
    await post('auth.logout', {}, ben);
    await server.resumeProvider();
    await pending;
    assert.equal((await server.access()).accounts, before.accounts);
    console.log('PASS: provider invitation admission, session and site changes, expiry, handle conflict, invalid proofs, replay and logout during exchange');

    // A verified, connected identity signs in normally. No automatic membership or second account.
    const existing = await back(await attempt(invite, '7'), page, true);
    const known = cookie(existing.response, session, 7776000);
    const connected = await account(known);
    assert.equal(connected.account.handle, 'ana');
    assert.equal(connected.workspaces.length, 0);
    assert.equal((await sessionOf(known)).verified_at, 0);
    assert.equal((await server.access()).accounts, before.accounts);
    assert.equal((await state()).used, 0);
    const winning = await attempt(invite);
    const duplicate = await attempt({ ...invite, handle: 'duplicate' }, '8', '', 'pause');
    const otherSubject = await attempt({ ...invite, handle: 'second' }, 'private-subject-second');
    const otherInvite = await make('unused');
    const nowTaken = await attempt({ ...otherInvite, handle: invite.handle }, 'private-subject-second');
    // Two callbacks for one state, while another state for the same identity waits on Fetch.
    const competing = back(duplicate, page, true);
    await waitForExchange();
    const race = await Promise.all([back(winning, null, null), back(winning, null, null)]);
    assert.ok(race.some(r => r.location === late) && race.some(r => r.location === joined));
    assert.ok(!race.find(r => r.location === late).response.headers.has('set-cookie'));
    const visitor = cookie(race.find(r => r.location === joined).response, session, 7776000);
    const shown = await account(visitor);
    assert.ok(shown.connected && !shown.account.server_admin && shown.account.handle === invite.handle);
    assert.equal(shown.account.name, invite.name);
    assert.deepEqual(shown.workspaces.map(w => w.address), ['team']);
    assert.ok((await sessionOf(visitor)).verified_at > 0);
    await server.resumeProvider();
    const same = cookie((await competing).response, session, 7776000);
    assert.equal((await account(same)).account.id, shown.account.id);
    await back(otherSubject, page);
    await back(nowTaken, failed);
    await rejected(invite, 410);
    assert.equal((await server.access()).accounts, before.accounts + 1);
    assert.equal((await state()).used, 1);
    assert.equal((await server.info('team')).memberships, 2);
    console.log('PASS: connected identities sign in without joining; new provider registration, exact issuer, one-use invitation and concurrent callbacks');

    for (const when of ['before', 'after']) {
      const input = await make(when), subject = `private-subject-${when}`;
      const joining = await attempt(input, subject);
      await server.disarm();
      await server.faultAt(`${when} Join`);
      await back(joining, failed);
      await back(joining, late);
      assert.equal(await server.armed(), true);
      assert.equal((await server.info('team')).dirty, 1);
      await deploy('on');
      assert.equal(await server.runRepair(), true);
      assert.equal((await server.info('team')).dirty, 0);
      const recovered = await finish(await authorize('', 'ok', undefined, subject));
      const me = await account(recovered);
      assert.equal(me.account.handle, when);
      assert.ok(me.connected && !JSON.stringify(me).includes(subject));
      assert.equal(me.workspaces.length, when === 'after' ? 1 : 0);
      await post('invite.join', { url: `${page}#${input.token}` }, recovered);
      assert.equal((await account(recovered)).workspaces.length, 1);
    }
    assert.equal((await server.access()).accounts, before.accounts + 3);
    assert.equal((await state()).used, 3);
    assert.equal((await server.info('team')).memberships, 4);
    await deploy('http-authorize');
    const unsafe = await begin('', otherInvite);
    await follow(unsafe.start, unsafe.browser, page + '?provider=unreachable');
    await deploy('on');
    console.log('PASS: provider credentials survive interruptions before and after Join, alarm repair and retry without double use or secret disclosure');
  }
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
    await waitForExchange();
    await follow(racing.callback, racing.browser, late);
    await post('auth.logout', {}, renewed);
    await server.resumeProvider();
    await pending;
    await post('account.show', {}, renewed, 401);
    const lost = await authorize();
    await deploy('on');
    await follow(lost.callback, lost.browser, late);
    console.log('PASS: provider browser and session binding, one-use redirects, sign-in, unknown accounts, rotation, freshness, eviction and concurrent logout');
    await invitations(switchToAna);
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
