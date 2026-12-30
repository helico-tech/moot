// Drive only the loopback Worker. The provider is a private in-memory Fetch fixture inside CheckServer.
import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';
import { Miniflare } from 'miniflare';
import { browser as subscription } from './check-push-refresh.mjs';

const site = 'https://moot.example', other = 'https://elsewhere.example';
const late = '/login?provider=late', unreachable = site + '/login?provider=unreachable';
const use = 'auth.use_provider', session = '__Host-moot_session=', tie = '__Host-moot_oidc=';
const ana = session + 'not-a-real-session-ana', ben = session + 'not-a-real-session-ben';
const to = '/harbour/c/general?m=2';

const text = value => ({ type: 'text', value });
export function providerBindings(fault = 'on') {
  return fault ? {
    TEST_PROVIDER: text(fault), MOOT_OIDC_ISSUER: text('https://id.example'), MOOT_OIDC_CLIENT_ID: text('moot'),
    MOOT_OIDC_CLIENT_SECRET: text('not-a-real-secret'), MOOT_OIDC_NAME: text('  Harbour ID  '),
  } : {};
}

function cookie(response, prefix, age) {
  const value = response.headers.getSetCookie().find(s => s.startsWith(prefix));
  assert.ok(value?.endsWith(`; Path=/; HttpOnly; SameSite=Lax; Max-Age=${age}; Secure`), 'Missing secure cookie');
  const pair = value.split(';')[0];
  assert.ok(/^[A-Za-z0-9_-]{43}$/.test(pair.slice(prefix.length)));
  return pair;
}

export async function providerBrowser(config, resourcePersistencePath) {
  let mf, server, outbound = 0;
  const outboundService = { type: 'fetcher', handler() { outbound++; return new Response(null, { status: 403 }); } };
  async function deploy(fault, storage = resourcePersistencePath, bindings = providerBindings(fault)) {
    await mf?.dispose();
    const env = { ...config.env, ...bindings };
    mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
      resourcePersistencePath: storage, workers: [{ config: { ...config, env }, dev: { outboundService } }] });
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
    return started(response, session);
  }
  async function started(response, session) {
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
    assert.ok(!/not-a-real-secret|MOOT_OIDC/.test(JSON.stringify([...response.headers])));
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
  // A completed answer survives grant loss. The retry now belongs to the address, not a bad-key bucket.
  async function collectRevoked(poll, expected) {
    const from = { 'cf-connecting-ip': '192.0.2.9' };
    await post('server.info', {}, '', 200, from);
    assert.equal(await server.addressBucket('anonymous', from['cf-connecting-ip']), 1);
    const limited = await poll(429, from);
    const { error } = await limited.json();
    assert.equal(error.code, 'rate_limited');
    assert.equal(limited.headers.get('retry-after'), String(error.retry_after));
    assert.ok(JSON.stringify(await (await poll(200, {})).json()) === JSON.stringify(expected), 'Lost the completed answer');
  }
  async function rejectedDestination() {
    await deploy('http-authorize', resourcePersistencePath + '-refused-destination');
    await server.seed();
    await server.healthMode();
    for (let i = 0; i < 3; i++) {
      const { start, browser } = await begin();
      await follow(start, browser, unreachable);
    }
    const check = await (await post('server.check', {}, ana)).json();
    assert.deepEqual(check.provider, { begun: 0, returned: 0, done: 0, failed: 3, last_done_at: null });
    assert.deepEqual(check.wrong.map(w => w.what), ['provider_fails']);
    const history = await (await post('server.list_problems', {}, ana)).json();
    assert.deepEqual(history.items.map(p => [p.event, p.count, p.requests]), [['auth.provider_failed', 3, []]]);
    assert.match(history.items[0].line, /discovery/);
    await post('workspace.create', { name: 'Team', address: 'team' }, ana);
    const outside = async () => (await (await post('account.show', {}, session + 'not-a-real-session-cal')).json()).server_wrong;
    assert.equal(await outside(), true);
    assert.equal(await server.lastLookup(), undefined); // A known provider warning needs no non-member calls.
    await server.serverVersion('00000000-0000-4000-8000-000000000002');
    assert.equal(await outside(), false);
    assert.equal(await server.lastLookup(), '1:DeliveryWarning');
    assert.doesNotMatch(JSON.stringify(history), /id\.example|http:|not-a-real|authorize\?/);
    console.log('PASS: rejected provider destinations count as redacted discovery failures, not successful starts');
  }
  async function diagnostics() {
    const storage = resourcePersistencePath + '-diagnostics';
    const deployment = '00000000-0000-4000-8000-000000000001';
    const start = async () => {
      await deploy('on', storage, { ...providerBindings(), VERSION: { type: 'json', value: { id: deployment } } });
      await server.healthMode();
      await server.producerMode('info');
    };
    await start();
    await server.seed();
    await server.connectProvider();
    const check = async () => (await post('server.check', {}, ana)).json();
    const problems = async () => (await (await post('server.list_problems', {}, ana)).json()).items;
    const take = async () => JSON.parse(await server.takeReports());
    const privateText = /not-a-real|__Host|private-subject|id\.example|Harbour ID|moot\.example|MOOT_RESCUE|MOOT_SETUP|test browser/;
    const shown = async (browser = ana) => (await post('account.show', {}, browser)).json();
    const initial = await check();
    assert.equal((await shown()).server_wrong, false);
    assert.equal((await post('server.info')).headers.get('moot-deployment'), deployment);
    assert.deepEqual(initial.provider, { begun: 0, returned: 0, done: 0, failed: 0, last_done_at: null });
    assert.deepEqual(initial.settings.settings.filter(s => s.name.startsWith('oidc_')),
      ['oidc_issuer', 'oidc_client_id', 'oidc_client_secret', 'oidc_name'].map(name => ({ name, source: `MOOT_${name.toUpperCase()}` })));
    const denied = await post('auth.finish', { attempt: 'not-a-real-attempt', credential: {} }, '', 400);
    const refusal = (await take()).find(line => line.event === 'auth.not_signed_in');
    assert.deepEqual([refusal.with, refusal.reason, refusal.request], ['passkey', 'late', denied.headers.get('x-request-id')]);
    const made = await (await post('account.sign_in_link', { account: 'ben' }, ana)).json();
    const link = new URL(made.url).hash.slice(1);
    const accepted = await post('auth.use_link', { token: link });
    cookie(accepted, session, 7776000);
    const lines = await take();
    const signed = lines.find(line => line.event === 'auth.signed_in');
    assert.deepEqual([signed.with, signed.account, signed.request], ['link', 12, accepted.headers.get('x-request-id')]);
    for (let i = 0; i < 3; i++) {
      const attempt = await authorize('', 'signature', undefined, 'private-subject');
      await follow(attempt.callback, attempt.browser, site + '/login?provider=failed');
      await follow(attempt.callback, attempt.browser, late);
    }
    const down = await check();
    assert.equal((await shown()).server_wrong, true);
    assert.ok(!Object.hasOwn(await shown(ben), 'server_wrong'));
    assert.deepEqual(down.provider, { begun: 3, returned: 3, done: 0, failed: 3, last_done_at: null });
    assert.deepEqual(down.wrong.map(w => w.what), ['provider_fails']);
    assert.match(down.report, /Login provider: 3 begun, 3 returned, 0 signed in, 3 failed/);
    const history = await problems();
    assert.deepEqual(history.map(p => [p.event, p.count, p.requests]), [['auth.provider_failed', 3, []]]);
    const failures = await take();
    assert.deepEqual(failures.filter(l => l.event === 'auth.provider_failed').map(l => [l.step, l.reason]), [['id_token', 'bad_signature']]);
    await start();
    assert.deepEqual((await check()).provider, down.provider);
    const good = await authorize();
    assert.ok(await server.memoryUntil() > Date.now());
    const browser = await finish(good);
    assert.equal((await shown(browser)).server_wrong, false);
    const up = await check();
    assert.deepEqual(up.wrong, []);
    assert.ok(up.provider.last_done_at > 0);
    assert.deepEqual(up.provider, { begun: 4, returned: 4, done: 1, failed: 3, last_done_at: up.provider.last_done_at });
    const recovered = await take();
    assert.equal(recovered.find(l => l.event === 'auth.provider_works_again').failed, 3);
    assert.equal(recovered.find(l => l.event === 'auth.signed_in').with, 'provider');
    const saved = JSON.stringify([initial, refusal, lines, down, history, failures, up, recovered, await server.reportFields(), await server.savedProviderCounts()]);
    assert.doesNotMatch(saved, privateText);
    for (const secret of [link, browser.split('=')[1], good.browser.split('=')[1], ...new URL(site + good.callback).searchParams.values()]) {
      assert.ok(!saved.includes(secret), 'Private sign-in data reached diagnostics');
    }
    await server.diagnosticFault('provider counts');
    assert.ok(!Object.hasOwn(await shown(), 'server_wrong'));
    await finish(await authorize());
    await post('server.check', {}, ana, 503);
    await server.diagnosticFault(null);
    assert.deepEqual((await check()).provider, up.provider);
    const delayed = await authorize('', 'pause');
    const pending = finish(delayed);
    await waitForExchange();
    await server.serverVersion('00000000-0000-4000-8000-000000000002');
    assert.deepEqual((await check()).provider, initial.provider);
    await server.serverVersion(deployment);
    assert.deepEqual((await check()).provider, initial.provider);
    await server.resumeProvider();
    await pending;
    assert.deepEqual((await check()).provider, initial.provider);
    assert.deepEqual(await problems(), []);
    console.log('PASS: real passkey, link and provider diagnostics, private counters, redaction, recovery, eviction, failed storage and stale callback');
  }
  async function duringDiscovery() {
    for (const change of ['revoke', 'logout', 'disconnect', 'rollback', 'lost', 'unknown']) {
      await deploy('pause-discovery', resourcePersistencePath + '-discovery-' + change);
      await server.seed();
      await server.connectProvider();
      const program = { authorization: 'Bearer moot_server_not-a-real-token-manage' };
      let step, deadline;
      if (change === 'revoke') {
        const { error } = await (await post('account.sign_in_link', {}, '', 403, program)).json();
        const secret = new URL(error.open_url).hash.slice(1);
        step = await started(await post('provider.again', { secret }, ana), ana);
        await post('provider.again', { secret }, ana); // A second, unstarted proof depends on the same question.
      } else if (change === 'logout') {
        step = await begin(ana);
        await begin(ana);
      } else {
        // Ben can replace the earlier issuer. A disconnect in the same session invalidates this generation.
        await server.providerPasskey('moot.example', 12);
        const member = { authorization: 'Bearer moot_server_not-a-real-token-member' };
        const question = await (await post('passkey.create', {}, '', 403, member)).json();
        deadline = question.error.expires_at;
        assert.ok(deadline > Date.now());
        step = await started(await post('provider.start', {}, ben), ben);
      }
      const pending = follow(step.start, step.browser, change === 'rollback' ? null : late);
      await waitForExchange();
      if (change === 'revoke') await post('account.revoke_token', { sure: true }, '', 200, program);
      else if (change === 'logout') await post('auth.logout', {}, ana);
      else {
        const fault = { rollback: 'before', lost: 'after', unknown: 'unknown' }[change];
        if (fault) await server.failCommit(fault);
        await post('provider.disconnect', {}, ben, change === 'disconnect' ? 200 : 500);
      }
      await server.resumeProvider();
      const { location } = await pending;
      if (change === 'rollback') assert.ok(location.startsWith('https://id.example/authorize?'));
      // An uncertain disconnect blocks reconnection but cannot retire the token's question.
      assert.equal(await server.memoryUntil(), ['rollback', 'unknown'].includes(change) ? deadline : 0);
    }
    console.log('PASS: provider discovery rechecks requester, session and connection generation after revocation, rollback and lost commit reply');
  }
  async function lostRevocations() {
    await deploy('on', resourcePersistencePath + '-lost-revocations');
    await server.seed();
    await server.connectProvider();
    const other = await finish(await authorize());
    const program = { authorization: 'Bearer moot_server_not-a-real-token-manage' };
    const change = async (op, input) => {
      const deadline = await server.memoryUntil();
      assert.ok(deadline > Date.now());
      await server.failCommit('before');
      await post(op, input, ana, 500);
      assert.equal(await server.memoryUntil(), deadline);
      await server.failCommit('after');
      await post(op, input, ana, 500);
      assert.equal(await server.memoryUntil(), 0);
    };
    await post('passkey.create', {}, '', 403, program);
    await change('account.set_admin', { account: 'ana', server_admin: false });
    await post('account.list_tokens', {}, '', 200, program); // Management ended, not read access.
    await server.providerPasskey();
    await server.providerPasskey('elsewhere.example');
    const keys = await (await post('passkey.list', {}, ana)).json();
    await post('passkey.create', {}, other, 403);
    await change('passkey.delete', { passkey_id: keys.items.find(key => !key.works_here).id });
    await post('auth.list_sessions', {}, other, 401);
    await post('auth.list_sessions', {}, ana);
    console.log('PASS: role and passkey readbacks distinguish rollback from a lost commit receipt without claiming success');
  }
  async function sessionLimit() {
    await deploy('on', resourcePersistencePath + '-session-limit');
    await server.seed();
    await server.connectProvider();
    const next = await finish(await authorize());
    for (let count = 2; count < 50; count++) await finish(await authorize());
    const sessions = async browser => (await (await post('auth.list_sessions', {}, browser)).json()).count;
    assert.equal(await sessions(ana), 50);
    const pending = async browser => {
      const { error } = await (await post('passkey.create', {}, browser, 403)).json();
      await post('passkey.start', {}, browser);
      assert.ok(error.expires_at > Date.now());
      return error.expires_at;
    };
    const retained = await pending(next);
    await wait(5);
    const oldest = await pending(ana);
    assert.ok(oldest > retained);
    await sessionOf(ana, true); // Make this session least recently used after it asked.
    const interrupted = async fault => {
      const { callback, browser } = await authorize();
      await server.failCommit(fault);
      await follow(callback, browser, site + '/login?provider=failed');
    };
    await interrupted('before');
    assert.equal(await server.memoryUntil(), oldest);
    const newest = await finish(await authorize());
    assert.equal(await server.memoryUntil(), retained);
    assert.equal(await sessions(newest), 50);
    await post('auth.list_sessions', {}, ana, 401);
    await sessionOf(next, true);
    await interrupted('after');
    assert.equal(await server.memoryUntil(), 0);
    assert.equal(await sessions(newest), 50);
    await post('auth.list_sessions', {}, next, 401);
    console.log('PASS: 51st session retires only the evicted session’s question and passkey attempt, including rollback and lost receipt');
  }
  async function approveInvite() {
    await deploy('on', resourcePersistencePath + '-invite-approval');
    await server.seed();
    await server.connectProvider();
    await post('workspace.create', { name: 'Team', address: 'team' }, ana);
    const team = (await mf.getDurableObjectNamespace('WORKSPACES')).getByName('1');
    const ask = async (label, op = 'invite.create', input = {}) => {
      const token = 'moot_not-a-real-' + label;
      const id = await team.token(token, 'manage');
      const program = { authorization: 'Bearer ' + token };
      const create = (input, status, from) => post(op, input, '', status, { ...program, ...from }, '/team');
      const { error } = await (await create(input, 403)).json();
      const page = { secret: new URL(error.open_url).hash.slice(1) };
      return { id, page, poll: (status, from) => create({ ...input, question: error.question }, status, from) };
    };
    const step = async (q, current, test) => {
      const path = '/account/allow';
      const { start, browser } = await started(await post('provider.again', { ...q.page, to: path }, current), current);
      const { location } = await follow(start, browser);
      assert.ok(!decodeURIComponent(location).includes(q.page.secret));
      const callback = await server.authorize(location, test, '7', 'provider.again');
      return follow(callback, browser, test === 'pause' ? late : site + path, test !== 'pause');
    };
    const one = await ask('approved'), two = await ask('withdrawn');
    const show = async (q, browser) => (await post('allow.show', q.page, browser)).json();
    const yes = async (q, browser, status) => (await post('allow.answer', { ...q.page, allow: true }, browser, status)).json();
    assert.equal((await show(one, ana)).prove, 'provider');
    const current = cookie((await step(one, ana, 'ok')).response, session, 7776000);
    await post('allow.show', one.page, ana, 401);
    await yes(one, current, 409); // A new preview in the proving session is required.
    assert.equal((await show(two, current)).prove, 'provider');
    await yes(two, current, 403);
    assert.equal((await show(one, current)).prove, null);
    assert.equal((await yes(one, current, 200)).outcome, 'done');
    const result = await (await one.poll(200)).json();
    assert.ok(result.url.startsWith(site + '/team/invite#'));
    await team.changeGrant(one.id, 'revoke');
    await collectRevoked(one.poll, result);
    const revoked = step(two, current, 'pause');
    await waitForExchange();
    await team.changeGrant(two.id, 'revoke');
    await server.resumeProvider();
    await revoked;
    await post('allow.show', two.page, current, 410);
    await two.poll(401);
    const third = await ask('abandoned');
    const leaving = step(third, current, 'pause');
    await waitForExchange();
    await post('auth.logout', {}, current);
    await server.resumeProvider();
    await leaving;
    await post('allow.show', third.page, current, 401);
    const other = await finish(await authorize());
    assert.equal((await show(third, other)).prove, 'provider');
    await yes(third, other, 403);
    assert.deepEqual(JSON.parse(await team.invites()), [[1, 32, 1, 'session', null, one.id]]);
    const issue = await ask('workspace-key', 'token.create', { name: 'Workspace key', may: 'read' });
    const proved = cookie((await step(issue, other, 'ok')).response, session, 7776000);
    await yes(issue, proved, 409);
    const preview = await show(issue, proved);
    assert.deepEqual(preview.lines, ['“Workspace key”, for @ana, may read']);
    assert.equal((await yes(issue, proved, 200)).outcome, 'done');
    const made = await (await issue.poll(200)).json();
    assert.ok(/^moot_[\w-]{43}$/.test(made.secret) && !JSON.stringify(await show(issue, proved)).includes(made.secret));
    await post('channel.show', { channel: 'general' }, '', 200, { authorization: 'Bearer ' + made.secret }, '/team');
    await post('invite.join', { url: result.url }, ben);
    await post('webhook.create', { kind: 'incoming', name: 'Cal', channel: 'general' }, ben, 403, {}, '/team');
    const promote = await ask('promote', 'user.set_role', { user: '@ben', role: 'admin' });
    const confirming = cookie((await step(promote, proved, 'ok')).response, session, 7776000);
    await yes(promote, confirming, 409);
    assert.deepEqual((await show(promote, confirming)).lines, ['@ben, “ben”: from member to admin']);
    assert.equal((await yes(promote, confirming, 200)).outcome, 'done');
    const admin = await (await promote.poll(200)).json();
    assert.deepEqual([admin.id, admin.role], [2, 'admin']);
    const program = { authorization: 'Bearer moot_server_not-a-real-token-manage' };
    let browser = confirming;
    const hook = 'webhook.create';
    const into = { kind: 'incoming', name: 'Cal', channel: 'general' };
    const outgoing = { kind: 'outgoing', url: 'https://hooks.example/receive' };
    const list = async () => (await (await post('webhook.list', {}, browser, 200, {}, '/team')).json()).items;
    const direct = (input, status = 200) => post(hook, input, browser, status, {}, '/team');
    await post(hook, into, session + 'not-a-real-session-cal', 404, {}, '/team');
    for (const url of ['http://hooks.example/receive', 'https://hooks.example.evil/receive', 'https://127.0.0.1/',
      'https://hooks.example/other', outgoing.url + '?query', 'https://user@hooks.example/receive']) {
      assert.equal((await (await direct({ ...outgoing, url }, 400)).json()).error.field, 'url');
    }
    assert.deepEqual(await list(), []);
    await server.faultAt('after webhook request');
    const lost = await (await direct(into, 503)).json();
    await server.faultAt(null);
    assert.match(lost.error.message, /webhook may have been created.*question.*Check your webhooks/);
    assert.doesNotMatch(JSON.stringify(lost), /\/hooks\/|whsec_/);
    const [unconfirmed] = await list();
    assert.equal((await list()).length, 1);
    await post('webhook.delete', { webhook_id: unconfirmed.id, sure: true }, browser, 200, {}, '/team');
    const local = await (await direct(into)).json();
    assert.ok(local.post_url.startsWith(site + '/team/hooks/') && local.secret === null);
    const bot = await (await post('user.show', { user: local.webhook.user_id }, browser, 200, {}, '/team')).json();
    assert.notEqual(bot.handle, 'cal', 'account handles outside the workspace are reserved');
    const key = 'moot_not-a-real-hooks';
    const requester = await team.token(key, 'manage');
    const rpc = async (name, args, token = key) => {
      const response = await mf.dispatchFetch(site + '/team/mcp', { method: 'POST', headers: {
        authorization: 'Bearer ' + token, 'content-type': 'application/json', accept: 'application/json, text/event-stream' },
        body: JSON.stringify({ jsonrpc: '2.0', method: 'tools/call', id: 1, params: { name, arguments: args } }) });
      assert.equal(response.status, 200);
      return (await response.json()).result.structuredContent;
    };
    const question = async (name, args) => {
      const { error } = await rpc(name, args);
      assert.equal(error.code, 'needs_person');
      const page = { secret: new URL(error.open_url).hash.slice(1) };
      const again = { ...args, question: error.question };
      const poll = () => rpc(name, again);
      const q = { page, poll, again };
      const shown = await show(q, browser);
      assert.equal(shown.asked_how, 'mcp');
      assert.equal(shown.asked_with.token_id, requester);
      assert.doesNotMatch(JSON.stringify(shown), /\/receive|whsec_|\/hooks\//);
      return q;
    };
    const push = await question('push_subscribe', {});
    assert.equal((await yes(push, browser, 200)).outcome, 'go');
    await post('push.keep', { ...subscription('from-mcp'), ...push.page }, browser, 200, {}, '/team');
    assert.deepEqual(await push.poll(), {});
    const approve = async (q, fault) => {
      browser = cookie((await step(q, browser, 'ok')).response, session, 7776000);
      assert.equal((await show(q, browser)).prove, null);
      if (fault) await server.faultAt(fault);
      const reply = await yes(q, browser, 200);
      await server.faultAt(null);
      assert.equal(reply.outcome, fault ? 'refused' : 'done');
      assert.doesNotMatch(JSON.stringify([reply, await show(q, browser)]), /\/receive|whsec_|\/hooks\//);
      await yes(q, browser, 410);
    };
    const incoming = await question('webhook_create', into);
    assert.equal((await rpc('webhook_create', { ...incoming.again, name: 'Elsewhere' })).error.code, 'invalid');
    await approve(incoming);
    const posted = await incoming.poll();
    assert.ok(posted.post_url.startsWith(site + '/team/hooks/') && posted.secret === null);
    await server.enablePush(null, true); // Only the local synthetic receiver, with real presence.
    const response = await mf.dispatchFetch(posted.post_url, {
      method: 'POST', body: JSON.stringify({ text: 'Synthetic delivery' }) });
    assert.equal(response.status, 200);
    const sent = await question('webhook_create', outgoing);
    await approve(sent);
    const debt = await team.primeAllowance('token', requester, 5_000);
    const signed = await sent.poll();
    assert.equal((await team.tokenAllowances(requester, false)).token - debt, 50, 'charge the completed MCP poll once');
    assert.ok(signed.secret.startsWith('whsec_') && signed.post_url === null);
    assert.equal(signed.webhook.host, 'hooks.example');
    assert.doesNotMatch(JSON.stringify(await list()), /\/receive|whsec_|\/hooks\//);
    assert.equal((await list()).length, 3);
    const ambiguous = await question('webhook_create', into);
    await approve(ambiguous, 'after CreateWebhook');
    for (let i = 0; i < 2; i++) assert.equal((await ambiguous.poll()).error.code, 'internal');
    assert.equal((await list()).length, 4);
    const malformed = await question('webhook_create', outgoing);
    await approve(malformed, 'malformed CreateWebhook');
    assert.equal((await malformed.poll()).error.code, 'internal');
    assert.equal((await list()).length, 5);
    const another = 'moot_not-a-real-different';
    await team.token(another, 'manage');
    assert.equal((await rpc('webhook_create', sent.again, another)).error.code, 'gone');
    const revokedHook = await question('webhook_create', outgoing);
    await approve(revokedHook, 'revoke at commit');
    assert.equal((await list()).length, 5);
    const peer = '2001:db8:20:7::';
    await server.setPeer(peer + '1');
    await server.keyMode('info');
    assert.ok((await sent.poll()).secret === signed.secret);
    assert.deepEqual(await push.poll(), {});
    assert.equal(await server.addressBucket('anonymous', peer), 1);
    assert.equal((await sent.poll()).error.code, 'rate_limited');
    assert.equal((await server.guesses(peer)).tries, null, 'a completed answer is not a wrong token');
    const limited = JSON.parse(await server.takeReports());
    assert.deepEqual(limited.map(l => [l.event, l.limit, l.ip, l.request, l.op]),
      [['http.limited', 'others', peer, undefined, undefined]]);
    const denied = await rpc('webhook_create', { ...sent.again, url: outgoing.url + '?other' });
    assert.equal(denied.error.code, 'unauthorized');
    assert.match(denied.error.request, /^[0-9a-hjkmnp-tv-z]{8}$/);
    assert.equal((await rpc('webhook_list', {})).error.code, 'unauthorized');
    assert.equal((await server.guesses(peer)).tries, 2);
    const wrong = JSON.parse(await server.takeReports());
    assert.deepEqual(wrong.map(l => [l.event, l.kind, l.op, l.via, l.request]),
      [['auth.bad_key', 'token', 'webhook.create', 'mcp', denied.error.request]]);
    await server.setPeer('2001:db8::1');
    console.log('PASS: HTTP and real MCP approvals, browser-only push, synthetic webhook destinations, one-time secrets, grant loss and lost receipt');
    for (const fault of ['fail deletion arm', 'expire deletion requester']) {
      const remove = (question, status) => post('workspace.delete', { address: 'team', question }, '', status, program);
      const { error } = await (await remove(undefined, 403)).json();
      const q = { page: { secret: new URL(error.open_url).hash.slice(1) } };
      browser = cookie((await step(q, browser, 'ok')).response, session, 7776000);
      assert.equal((await show(q, browser)).prove, null);
      await server.faultAt(fault, fault === 'expire deletion requester' ? Date.now() + 60_000 : undefined);
      const result = await yes(q, browser, 200);
      await server.faultAt(null);
      assert.equal(result.outcome, 'refused');
      assert.equal((await server.info('team')).deletions, 0);
      assert.equal((await show(q, browser)).outcome, 'refused');
      const poll = await remove(error.question, fault === 'fail deletion arm' ? 503 : 410);
      assert.equal((await poll.json()).error.message, result.message);
    }
    console.log('PASS: failed deletion prearm and requester expiry during prearm leave the workspace intact and the answer collectible');
    await deploy('on', resourcePersistencePath + '-invite-approval');
    await promote.poll(410);
    await issue.poll(410);
    await one.poll(401); // No grant and, after eviction, no completed answer.
    await third.poll(410);
    console.log('PASS: provider Workspace approval binds proof to the question and browser, rechecks revoked grant and logout after Fetch, loses questions and answers on restart');
  }
  async function management() {
    await deploy('on', resourcePersistencePath + '-management');
    await server.seed();
    await server.connectProvider();
    const cal = session + 'not-a-real-session-cal';
    const start = 'provider.start', again = 'provider.again', connect = 'provider.connect', disconnect = 'provider.disconnect';
    const program = { authorization: 'Bearer moot_server_not-a-real-token-manage' };
    const path = '/account/settings?section=login', page = site + path;
    const call = async (...args) => (await post(...args)).json();
    const account = browser => call('account.show', {}, browser);
    async function go(op, current, subject, test = 'ok', secret) {
      const response = await post(op, { to: path, secret }, current);
      const { start, browser } = await started(response, current);
      const { location } = await follow(start, browser);
      for (const value of [secret, current.split('=')[1], browser.split(tie)[1], 'not-a-real-secret', path].filter(Boolean)) {
        assert.ok(!decodeURIComponent(location).includes(value), 'Private management data escaped to the provider');
      }
      const callback = await server.authorize(location, test, subject, op);
      return { callback, browser };
    }
    const back = ({ callback, browser }, expected, signed = false) => follow(callback, browser, expected, signed);
    const prove = async step => cookie((await back(step, page, true)).response, session, 7776000);
    for (const op of [start, again]) {
      await post(op, {}, '', 401);
      await post(op, {}, ana, 403, program);
      await post(op, {}, ana, 403, { origin: other });
      await post(op, { to: '//elsewhere.example' }, ana, 400);
    }
    await post(connect, {}, '', 401);
    await post(disconnect, {}, '', 401);
    await post(disconnect, {}, cal);
    await post(again, {}, cal, 409);
    await post(start, { secret: 'not-a-real-question' }, cal, 410);
    await back(await go(start, cal, '7'), page + '&provider=taken');
    assert.equal((await account(cal)).connected, false);
    // The old issuer may be replaced, but not after the original session loses freshness.
    const stale = await go(start, ben, '9', 'pause');
    const pending = back(stale, late);
    await waitForExchange();
    await server.staleProviderSession(ben);
    await server.resumeProvider();
    await pending;
    await post(start, {}, ben, 403);
    assert.equal((await account(ben)).connected, false);
    const recovery = await call('account.sign_in_link', { account: 'ben' }, ana);
    const restored = cookie(await post('auth.use_link', { token: new URL(recovery.url).hash.slice(1) }), session, 7776000);
    const replacing = await go(start, restored, '8');
    assert.equal((await get(replacing.callback, replacing.browser, other)).status, 404);
    await back(replacing, page);
    assert.equal((await account(restored)).connected, true);
    assert.equal((await account(await finish(await authorize('', 'ok', undefined, '8')))).account.handle, 'ben');
    const ask = async () => {
      const { error } = await call(connect, {}, cal, 403);
      assert.deepEqual(error.about.lines, ['Harbour ID']);
      const secret = new URL(error.open_url).hash.slice(1);
      await post(start, { secret }, cal, 410);
      await post('allow.show', { secret }, cal);
      assert.equal((await call('allow.answer', { secret, allow: true }, cal)).outcome, 'go');
      return { secret, question: error.question };
    };
    const cancelled = await ask();
    const stopped = await go(start, cal, '9', 'pause', cancelled.secret);
    const blocked = back(stopped, late);
    await waitForExchange();
    await post('allow.answer', { secret: cancelled.secret, allow: false }, cal);
    await server.resumeProvider();
    await blocked;
    assert.equal((await account(cal)).connected, false);
    const accepted = await ask();
    const losing = await go(start, cal, 'private-subject-loser');
    const winning = await go(start, cal, '9', 'ok', accepted.secret);
    await back(winning, page);
    await back(winning, late);
    await back(losing, page + '&provider=failed');
    await post(connect, { question: accepted.question }, cal);
    await post(connect, {}, cal, 409);
    await post(start, {}, cal, 409);
    assert.equal((await account(cal)).connected, true);
    assert.equal((await account(await finish(await authorize('', 'ok', undefined, '9')))).account.handle, 'cal');
    console.log('PASS: provider linking, trusted return path, taken identity, freshness, cancellation during Fetch, one-use approval and competing links');

    const missing = await finish(await authorize('', 'missing'));
    assert.equal((await call(start, {}, missing, 403)).error.prove, 'provider');
    for (const [subject, test, reason] of [['9', 'ok', 'other'], ['7', 'old', 'stale'], ['7', 'missing', 'stale'], ['7', 'signature', 'failed']]) {
      await back(await go(again, missing, subject, test), page + '&provider=' + reason);
      assert.equal((await sessionOf(missing)).verified_at, 0);
    }
    const wrong = await go(again, missing, '7');
    await follow(wrong.callback, wrong.browser.replace(missing, ana), late);
    await back(wrong, late);
    const rotating = await go(again, missing, '7', 'pause');
    const rotation = back(rotating, late);
    await waitForExchange();
    const fresh = await prove(await go(again, missing, '7', 'ahead'));
    await server.resumeProvider();
    await rotation;
    await post('account.show', {}, missing, 401);
    const verified = (await sessionOf(fresh)).verified_at;
    assert.ok(verified > 0 && verified <= Date.now());
    await post('passkey.start', {}, fresh);
    console.log('PASS: provider reauthentication rejects wrong or stale proofs, binds the original session through Fetch, rotates and caps freshness');

    const link = 'account.sign_in_link';
    const question = async () => {
      const { error } = await call(link, {}, '', 403, program);
      return { secret: new URL(error.open_url).hash.slice(1), question: error.question };
    };
    const show = (q, browser) => call('allow.show', { secret: q.secret }, browser);
    const yes = (q, browser, status) => call('allow.answer', { secret: q.secret, allow: true }, browser, status);
    const first = await question(), second = await question();
    assert.equal((await show(first, fresh)).prove, 'provider');
    assert.equal((await yes(first, fresh, 403)).error.prove, 'provider');
    const approved = await prove(await go(again, fresh, '7', 'ok', first.secret));
    assert.equal((await show(first, ana)).prove, 'provider');
    assert.equal((await show(second, approved)).prove, 'provider');
    assert.equal((await yes(second, approved, 403)).error.prove, 'provider');
    await yes(first, approved, 409); // a preview after the proof is still required
    assert.equal((await show(first, approved)).prove, null);
    const result = await yes(first, approved, 200);
    assert.equal(result.outcome, 'done');
    const made = await call(link, { question: first.question }, '', 200, program);
    assert.ok(made.url.startsWith(site + '/link#') && !JSON.stringify(result).includes(made.url));
    const waitingProof = await go(again, approved, '7', 'ok', second.secret);
    const revoked = await go(again, approved, '7', 'pause', second.secret);
    const awaiting = back(revoked, late);
    await waitForExchange();
    await post('account.revoke_token', { sure: true }, '', 200, program);
    await server.resumeProvider();
    await awaiting;
    const beforeReplay = (await providerState()).calls.length;
    await back(waitingProof, late);
    assert.equal((await providerState()).calls.length, beforeReplay);
    await post('allow.show', { secret: second.secret }, approved, 410);
    await collectRevoked((status, from) => post(link, { question: first.question }, '', status, { ...program, ...from }), made);
    console.log('PASS: provider Allow proof is for one question and session, requires a new preview and fails closed on requester revocation');

    await post(disconnect, {}, approved, 409);
    await server.providerPasskey('elsewhere.example');
    await post(disconnect, {}, approved, 409);
    const replaced = await go(again, approved, '7', 'pause');
    const stronger = back(replaced, late);
    await waitForExchange();
    await server.providerPasskey();
    await server.resumeProvider();
    await stronger;
    assert.equal((await call(again, {}, approved, 403)).error.prove, 'passkey');
    const weak = await finish(await authorize());
    assert.equal((await call(disconnect, {}, weak, 403)).error.prove, 'passkey');
    await post(disconnect, {}, approved);
    assert.equal((await account(approved)).connected, false);
    await post(disconnect, {}, approved);
    await post('account.show', {}, weak, 401);
    await post('account.show', {}, ana, 401);
    await post('account.show', {}, '', 401, { authorization: 'Bearer moot_server_not-a-real-token' });
    await post('auth.use_link', { token: new URL(made.url).hash.slice(1) }, '', 404);
    await back(await authorize(), site + '/login?provider=unknown');
    console.log('PASS: final-credential and host protections, passkey priority after Fetch, unlink revokes other sessions, links and account tokens');

    // All starts use the same retained session, with the tie from each separate response.
    const retained = await sessionOf(approved);
    const waiting = await started(await post(start, { to: path }, approved), approved);
    const ready = await go(start, approved, 'private-subject-ready');
    const exchanging = await go(start, approved, 'private-subject-paused', 'pause');
    const paused = back(exchanging, late);
    await waitForExchange();
    await back(await go(start, approved, 'private-subject-winner'), page);
    assert.equal((await account(approved)).connected, true);
    const removed = await post(disconnect, {}, approved);
    assert.equal(removed.headers.has('set-cookie'), false);
    await server.resumeProvider();
    await paused;
    const calls = (await providerState()).calls.length;
    await follow(waiting.start, waiting.browser, late);
    await back(ready, late);
    await back(exchanging, late);
    assert.equal((await providerState()).calls.length, calls);
    assert.deepEqual(await sessionOf(approved), retained);
    assert.equal((await account(approved)).connected, false);
    for (const suffix of ['ready', 'paused', 'winner']) {
      await back(await authorize('', 'ok', undefined, `private-subject-${suffix}`), site + '/login?provider=unknown');
    }
    await back(await go(start, approved, 'private-subject-new'), page);
    assert.equal((await account(approved)).connected, true);
    console.log('PASS: disconnect cancels unstarted, pending and exchanging links without changing the retained session or blocking a new link');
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
    for (const where of ['arm', 'MayJoin']) {
      const interrupted = await attempt(invite);
      await server.faultAt(`before ${where}`);
      await back(interrupted, failed);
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
  async function settings() {
    // CheckServer must explicitly omit transport rather than falling back to global Fetch.
    const storage = resourcePersistencePath + '-bindings';
    const key = n => text(Buffer.alloc(32, n).toString('base64url'));
    const previous = { MOOT_SETUP_KEY: key(1), MOOT_OIDC_CLIENT_SECRET_FILE: text('/not-a-real-file') };
    await deploy('', storage, previous);
    assert.equal((await (await post('server.info')).json()).provider, null);
    assert.deepEqual({ ...await server.operatorKeyCounts() }, { total: 1, active: 1 });
    const partial = providerBindings();
    delete partial.MOOT_OIDC_CLIENT_SECRET;
    partial.MOOT_OIDC_CLIENT_SECRET_FILE = text('/not-a-real-file');
    const missingTransport = providerBindings();
    delete missingTransport.TEST_PROVIDER;
    for (const bindings of [partial, missingTransport, providerBindings('throwing-getter'),
      { ...providerBindings(), MOOT_OIDC_CLIENT_ID: { type: 'json', value: 7 } },
      { ...providerBindings(), MOOT_OIDC_CLIENT_SECRET: text('not-a-real-secret\nsecond') },
      { ...providerBindings(), MOOT_OIDC_NAME: text(' ') },
      { ...providerBindings(), MOOT_OIDC_CLIENT_SECRET: text('') },
      ...['http://localhost', 'https://not-a-real-secret@id.example', 'https://id.example?query',
        'https://@id.example', 'https:///id.example', 'https://id.example#fragment']
        .map(issuer => ({ ...providerBindings(), MOOT_OIDC_ISSUER: text(issuer) })),
    ]) {
      await deploy('', storage, { ...bindings, MOOT_SETUP_KEY: key(2), MOOT_RESCUE_KEY: key(3) });
      const response = await post('server.info', {}, '', 503);
      assert.equal(response.headers.has('moot-deployment'), false);
      assert.equal(response.headers.has('set-cookie'), false);
      const result = await response.json();
      assert.ok(result.error.code === 'unavailable' && result.error.message === 'That didn’t work. Try again.');
      assert.ok(!/not-a-real|id\.example|MOOT_OIDC|Harbour ID/.test(JSON.stringify([result, [...response.headers]])));
    }
    // A refused deployment must neither retire the existing setup key nor record a replacement.
    await deploy('', storage, previous);
    assert.deepEqual({ ...await server.operatorKeyCounts() }, { total: 1, active: 1 });
    console.log('PASS: constructor-only provider bindings, missing fixture transport and malformed values leave operator keys intact; no fallback');
  }
  try {
    await rejectedDestination();
    await diagnostics();
    await settings();
    await deploy('');
    await server.seed();
    await server.connectProvider();
    assert.equal((await (await post('server.info')).json()).provider, null);
    await post(use, {}, '', 404);
    for (const op of ['provider.connect', 'provider.disconnect', 'provider.start', 'provider.again']) {
      assert.equal((await (await post(op, {}, ana, 404)).json()).error.message, 'This server has no login provider.');
    }
    for (const path of ['/oidc/start', '/oidc/callback']) assert.equal((await get(path)).status, 404);
    await server.faultAt('previous server.info');
    const previous = await post('server.info');
    assert.equal(previous.headers.get('moot-deployment'), 'previous-deployment');
    assert.equal(previous.headers.has('set-cookie'), false);
    await deploy('on');
    const configured = await post('server.info');
    const info = await configured.json();
    assert.equal(info.provider, 'Harbour ID');
    assert.ok(!/not-a-real-secret|id\.example|MOOT_OIDC/.test(JSON.stringify([info, [...configured.headers]])));
    // An older ingress reads only the first four fields, exposing the fourth as a public header.
    const wire = JSON.parse(await server.request(JSON.stringify({ site, origin: site, op: use,
      content_type: 'application/json', body: '{}' })));
    assert.ok(wire[0] === 200 && wire[3] === null && /^[A-Za-z0-9_-]{43}$/.test(wire[4]));
    assert.ok(await server.memoryUntil() > Date.now());
    await follow(JSON.parse(wire[1]).url, '', late);
    assert.equal(await server.memoryUntil(), 0);
    for (const invalid of ['//bad.example', '/\\wrong', '/x#fragment', 'https://elsewhere.example', '/' + 'x'.repeat(1000)]) {
      assert.equal((await (await post(use, { to: invalid }, '', 400)).json()).error.field, 'to');
    }
    await post(use, { issuer: other }, '', 400);
    await post(use, {}, '', 403, { origin: other });
    await post(use, {}, '', 403, { 'sec-fetch-site': 'cross-site' });
    await post(use, {}, ana, 403, { authorization: 'Bearer moot_server_not-a-real-token' });
    await post('provider.connect', {}, ana, 409);
    await post('provider.disconnect', {}, ana, 409);
    await post('provider.start', {}, ana, 409);
    await post('provider.again', {}, ben, 409);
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
    assert.ok(await server.memoryUntil() > Date.now());
    await follow(original.start, original.browser, late);
    assert.equal((await get(original.callback, original.browser, other)).status, 404);
    assert.equal((await mf.dispatchFetch(site + original.callback, { method: 'POST', redirect: 'manual' })).status, 404);
    const signed = await finish(original);
    assert.equal(await server.memoryUntil(), 0);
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
    assert.ok(await server.memoryUntil() > Date.now());
    await deploy('on');
    assert.equal(await server.memoryUntil(), 0);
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
      ['http-authorize', 2], ['http-token', 2], ['oversized', 1], ['length', 1], ['headers', 1], ['exception', 1], ['timeout', 1]]) {
      await deploy(fault, resourcePersistencePath + '-transport-' + fault);
      await server.healthMode();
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
      const reason = { timeout: 'timeout', oversized: 'too_large', length: 'too_large', headers: 'other', exception: 'other' }[fault];
      if (reason) {
        const lines = JSON.parse(await server.takeReports());
        assert.deepEqual(lines.filter(line => line.event === 'auth.provider_failed').map(line => line.reason), [reason]);
        assert.doesNotMatch(JSON.stringify(lines), /not-a-real|id\.example|__Host/);
      }
    }
    console.log('PASS: private provider transport, HTTPS destinations, manual redirects, bounded bodies, deadline through body reads and sanitized failures');
    await duringDiscovery();
    await lostRevocations();
    await sessionLimit();
    await approveInvite();
    await management();
  } finally { await mf?.dispose(); }
  assert.equal(outbound, 0, 'In-memory provider checks must not contact the network');
}
