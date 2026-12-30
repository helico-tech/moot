import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';
import { sample } from './check-report.mjs';

const site = 'https://moot.example';
const session = name => ({ cookie: `__Host-moot_session=not-a-real-session-${name}`, origin: site });
const admin = session('ana');
const member = session('ben');
const serverToken = { authorization: 'Bearer moot_server_not-a-real-token' };
const workspaceToken = { authorization: 'Bearer moot_not-a-real-token' };
const serverManager = { authorization: 'Bearer moot_server_not-a-real-manager' };
const workspaceManager = { authorization: 'Bearer moot_not-a-real-manager' };
const general = { channel: 'general' };
const link = { url: `${site}/harbour/invite#not-a-real-invite` };

export async function fixture(mf) {
  const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
  const teams = await mf.getDurableObjectNamespace('WORKSPACES');
  const team = id => teams.getByName(String(id));
  async function call(path, body, who = admin, expected = 200) {
    const url = site + '/' + path.replace(/^(.*\/)?([^/]+)$/, (_, prefix, op) => `${prefix ?? ''}api/v1/${op}`);
    const response = await mf.dispatchFetch(url, { method: 'POST', headers: { 'content-type': 'application/json', ...who },
      body: JSON.stringify(body) });
    const value = await response.json();
    const number = response.headers.get('x-request-id');
    assert.match(number, /^[0-9abcdefghjkmnpqrstvwxyz]{8}$/);
    if (response.status >= 400) assert.equal(value.error.request, number);
    assert.equal(response.status, expected, `${path}: ${JSON.stringify(value)}`);
    if (expected === 429) {
      assert.equal(value.error.code, 'rate_limited');
      if (path === 'workspace.create') assert.ok(value.error.retry_after > 0 && value.error.retry_after <= 60);
      else assert.equal(value.error.retry_after, 1);
      assert.equal(response.headers.get('retry-after'), String(value.error.retry_after));
    } else assert.equal(response.headers.get('retry-after'), null);
    return value;
  }
  const create = (address, expected = 200) => call('workspace.create', { name: `Team ${address}`, address }, admin, expected);
  return { server, call, create, team };
}

async function requestLog(mf) {
  const response = await mf.dispatchFetch(site + '/check-log');
  const { results, randomFailure } = await response.json();
  assert.doesNotMatch(JSON.stringify({ results, randomFailure }), /not-a-real|192\.0\.2|harbour|general|moot\//);
  assert.equal(randomFailure.lines.length, 1, 'Number generation failure must have exactly one outcome');
  const { time, ms } = randomFailure.lines[0][1];
  assert.equal(new Date(time).toISOString(), time);
  assert.ok(Number.isFinite(ms) && ms >= 0);
  assert.deepEqual(randomFailure, {
    status: 500, number: null, dispatched: false,
    body: { error: { code: 'internal', message: 'That didn’t work. Try again.' } },
    lines: [['error', { time, level: 'error', event: 'http.failed', message: 'Failed. This is a bug.', ms,
      cause: 'internal', op: 'account.show', via: 'web' }]],
  });
  assert.equal(new Set(results.map(r => r.number)).size, results.length);
  const expected = [
    [200], [200],
    [200, 'debug', 'http.request', 'Answered.', 'channel.show', 'web', 'ok'],
    [400, 'debug', 'http.refused', 'Refused.', 'account.show', 'web', 'invalid'],
    [401, 'debug', 'http.refused', 'Refused.', 'account.show', 'web', 'unauthorized'],
    [404, 'debug', 'http.refused', 'Refused.', '/{workspace}/api/v1/{op}', 'api', 'no_operation'],
    [413, 'debug', 'http.refused', 'Refused.', 'server.info', 'web', 'too_large'],
    [404, 'debug', 'http.refused', 'Refused.', '/{*page}', 'web', 'not_found'],
    [400, 'warn', 'http.slow', 'Answered, but slowly.', 'account.show', 'web'],
    [500, 'error', 'http.failed', 'Failed. This is a bug.', 'account.show', 'web', { cause: 'internal' }],
    [503, 'warn', 'http.unavailable', 'Could not be done now.', 'account.show', 'web', { cause: 'unavailable' }],
    [400, 'debug', 'http.refused', 'Refused.', 'account.show', 'cli', { code: 'invalid', field: 'limit' }],
    [503, 'warn', 'http.unavailable', 'Could not be done now.', 'account.show', 'web', { cause: 'invalid settings' }],
    [503],
    [404, 'debug', 'http.refused', 'Refused.', '/{workspace}/api/v1/{op}', 'web', 'no_operation'],
  ];
  assert.equal(results.length, expected.length);
  for (const [i, { status, number, lines }] of results.entries()) {
    const [wanted, level, event, message, op, via, extra] = expected[i];
    assert.equal(status, wanted, `request ${i}`);
    assert.match(number, /^[0-9abcdefghjkmnpqrstvwxyz]{8}$/);
    assert.equal(lines.length, level ? 1 : 0, `request ${i}`);
    if (!level) continue;
    const [method, line] = lines[0];
    assert.equal(lines[0].length, 2);
    assert.equal(method, level);
    const fields = { time: line.time, level, event, message, op, via, request: number };
    assert.equal(new Date(line.time).toISOString(), line.time);
    if (typeof extra === 'string') fields.code = extra;
    else Object.assign(fields, extra);
    if (event !== 'http.refused') {
      assert.ok(Number.isFinite(line.ms) && line.ms >= (event === 'http.slow' ? 1 : 0));
      fields.ms = line.ms;
    }
    assert.deepEqual(line, fields);
  }
  console.log('PASS: one structured request outcome, method refusal, random failure, level filters, precedence, numbers and redaction');
}

async function addressLimits(server, call) {
  const from = (ip, headers = {}) => ({ ...headers, 'cf-connecting-ip': ip });
  const invalid = { authorization: 'Bearer moot_not-a-real-expired-token' };
  const old = session('expired');
  const otherSite = { ...admin, origin: 'https://elsewhere.example' };
  const group = '2001:db8:1:2::';
  const here = headers => from(group + '1', headers);
  const near = headers => from(group + 'ffff', { ...headers, 'x-forwarded-for': '203.0.113.89' });
  const empty = async (kind, ip = group) => assert.equal(await server.addressBucket(kind, ip), 1, `${kind} ${ip}`);
  await call('account.show', {}, here(invalid), 401);
  for (const address of ['harbour', 'missing']) {
    await empty('token');
    const denied = await call(`${address}/message.send`, {}, near({ ...admin, ...invalid }), 429);
    assert.equal(denied.error.open_url, null);
    assert.equal(await server.lastLookup(), address === 'harbour' ? '1:Call' : '0:Call');
    await call(`${address}/message.send`, {}, here(), 401);
  }
  await call('account.show', {}, from('2001:db8:1:3::1', invalid), 401);
  await call('account.show', {}, near(old), 401);
  await empty('session');
  await call('missing/channel.show', {}, here(old), 429);
  await call('account.show', {}, here(otherSite), 403);
  await call('harbour/account.show', {}, here(otherSite), 403); // Origin precedes scope.
  await empty('site');
  await call('harbour/channel.show', {}, near(otherSite), 429);
  await empty('token');
  await call('harbour/channel.show', general, near({ ...otherSite, ...workspaceToken }));
  await call('account.show', {}, near(admin));
  await empty('token');
  await call('account.show', {}, here({ authorization: 'Bearer' }), 429);
  await call('invite.show', link, near());
  // Public operations count even malformed input and a supplied key that has expired.
  const malformed = { unknown: true };
  await call('server.info', malformed, here(invalid), 400);
  await empty('anonymous');
  await call('server.info', malformed, near(), 429);
  await call('account.show', {}, near(), 401);
  await call('server.info', malformed, near(admin), 400);
  await call('server.info', malformed, from('::ffff:192.0.2.9'), 400);
  await empty('anonymous', '192.0.2.9');
  await call('server.info', malformed, from('192.0.2.9'), 429);
  await call('server.info', malformed, from('192.0.2.10'), 400);
  await call('server.info', malformed, from('not an address'), 400);
  await empty('anonymous', '0.0.0.0');
  await call('server.info', malformed, from('also invalid'), 429);
  console.log('PASS: anonymous and wrong credentials, wrong sites, trusted IP grouping, valid keys and missing workspace privacy');
}

async function actions(call, harbour) {
  const server = 'server.list_actions', workspace = 'harbour/workspace.list_actions';
  await harbour.seedActions();
  for (const [path, read, manage, wrong, id] of [
    [server, serverToken, serverManager, workspaceManager, 11],
    [workspace, workspaceToken, workspaceManager, serverManager, 1],
  ]) {
    await call(path, {}, {}, 401);
    await call(path, {}, { ...admin, ...wrong }, 401);
    await call(path, { limit: 0 }, read, 403);
    await call(path, { cursor: 'bad' }, member, 403);
    for (const cursor of ['0', 'bad', '9223372036854775808']) {
      assert.equal((await call(path, { cursor }, admin, 400)).error.field, 'cursor');
    }
    await call(path, { limit: 0 }, admin, 400);
    for (const user of ['unknown', '9223372036854775807']) await call(path, { user }, admin, 404);
    const all = await call(path, {}, manage);
    assert.equal(all.limit, 200);
    assert.equal((await call(path, { limit: 1001 })).limit, 1000);
    assert.deepEqual(await call(path, { cursor: '9223372036854775807' }), all);
    assert.doesNotMatch(JSON.stringify(all), /not-a-real|setup-link|channel.archive/);
    const first = await call(path, { user: '@Ana', limit: 1 }, manage);
    assert.deepEqual([first.count, first.limit, first.truncated, first.next_cursor], [1, 1, true, String(first.items[0].id)]);
    const rest = await call(path, { user: id, cursor: first.next_cursor });
    assert.deepEqual([rest.truncated, rest.next_cursor], [false, null]);
    assert.deepEqual([...first.items, ...rest.items], all.items.filter(item => item.by_id === id));
  }
  await call(workspace, {}, session('cal'), 404); // A server admin, not a member here.
  await call('bikes/workspace.list_actions', {}, session('cal'), 403); // A member, not an admin there.
  await call('bikes/workspace.list_actions', {}, workspaceManager, 401);
  assert.equal((await call('bikes/workspace.list_actions', {})).count, 0);

  const history = await call(server, {});
  assert.deepEqual(history.items.map(a => [a.op, a.by_id, a.target_id]), [
    ['workspace.restore', 13, 2], ['workspace.delete', 11, 2], ['workspace.create', 11, 2], ['workspace.create', 11, 1],
  ]);
  const created = history.items[2];
  assert.deepEqual([created.key, created.token_id, created.sentence], ['token', 2, '“ana” created “Team bikes”, with the token “operator”.']);
  const visible = await call(workspace, {});
  assert.deepEqual(visible.items.map(a => [a.channel_id, a.target_id, a.sentence]), [
    [2, 2, '“ana” took “Ben Today” out of #plans.'],
    [2, 47, '“ana” deleted a message in #plans, with the token “moderator”.'],
  ]);
  await harbour.promote();
  const hidden = await call(workspace, {}, member);
  assert.equal(hidden.count, 2);
  assert.doesNotMatch(JSON.stringify(hidden), /plans|Ben Today/);
  for (const item of hidden.items) {
    assert.deepEqual([item.channel_id, item.target_id], [null, null]);
    assert.match(item.sentence, /a private channel/);
  }
  await harbour.leavePrivateChannel();
  assert.deepEqual(await call(workspace, {}, workspaceManager), hidden);
  console.log('PASS: server and workspace action lists, audit attribution, scope, filtering, cursors, retention and channel privacy');
  return { history, hidden };
}

const cleanupState = async server => JSON.parse(await server.cleanupState());
async function cleanupAlarm(server, expected) {
  await server.armNow(); // Deliver the real alarm without waiting a minute (or a year).
  const stop = Date.now() + 5000;
  for (;;) {
    const state = await cleanupState(server);
    const counts = [state.addresses, state.requests, state.reports, state.actions];
    if (counts.every((n, i) => n === expected[i])) return state;
    if (Date.now() >= stop) assert.deepEqual(counts, expected);
    await wait(25);
  }
}

async function cleanup(server, wake) {
  const empty = [0, 0, 0, 0];
  const resumed = await cleanupState(server);
  assert.equal(resumed.addresses, 1);
  assert.equal(resumed.wake, wake);
  // No second address or other request after eviction. Allow both 50 ms charges to refill
  // even if the restart was faster than that.
  await wait(100);
  assert.equal((await cleanupAlarm(server, empty)).wake, null);
  const start = await server.seedCleanup();
  const backlog = await cleanupAlarm(server, [66, 2, 2, 2]);
  assert.equal(backlog.future, 1);
  assert.ok(backlog.wake >= start + 1000 && backlog.wake <= Date.now() + 1000, 'pending address correction');
  const live = await cleanupAlarm(server, [65, 1, 1, 1]);
  assert.deepEqual([live.future, live.leastDebt, live.mostDebt], [0, 10_000, 10_000]);
  assert.ok(live.firstCharge >= start && live.firstCharge <= Date.now());
  assert.equal(live.wake, live.firstCharge + 10_000);
  assert.ok(live.baseline >= start - 1000 && live.baseline <= Date.now() - 1000);
  // Force only the first wake. Its corrected deadlines must drive the remaining passes.
  await server.shortAddressDebt();
  assert.equal((await cleanupAlarm(server, [0, 1, 1, 1])).wake, start + 600_000);
  await server.expireRequests();
  const reports = await cleanupAlarm(server, [0, 0, 1, 1]);
  assert.equal(reports.wake, live.baseline + 3_601_000);
  await server.expireReports();
  const action = await cleanupAlarm(server, [0, 0, 0, 1]);
  assert.equal(action.baseline, null);
  assert.equal(action.wake, start + 365 * 86_400_000 + 1);
  await server.expireActions();
  assert.equal((await cleanupAlarm(server, empty)).wake, null);
  console.log('PASS: idle address expiry across eviction, bounded Server alarms, address and report clock corrections, earliest wake and stop');
}

async function repairAlarm(server) {
  // A new expired row witnesses each real delivery, including a failed probe or a duplicate alarm.
  await server.seedExpiredAddress();
  assert.equal(await server.hasExpiredAddress(), true);
  await server.armNow();
  const stop = Date.now() + 5000;
  while (await server.hasExpiredAddress() && Date.now() < stop) await wait(25);
  assert.equal(await server.hasExpiredAddress(), false);
  const { id, ready, memberships, actions } = await server.info('alarm');
  return { id, ready, memberships, actions };
}

export async function routing(run) {
  let audit, wake;
  await run(async (_, mf) => {
    const { server, call } = await fixture(mf);
    assert.equal(await server.armed(), false);
    const anonymous = () => call('server.info', { unknown: true }, { 'cf-connecting-ip': '192.0.2.7' }, 400);
    await anonymous();
    wake = (await cleanupState(server)).wake;
    assert.ok(wake > Date.now() && wake <= Date.now() + 60_000);
    await anonymous();
    assert.equal((await cleanupState(server)).wake, wake);
  });
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await cleanup(server, wake);
    await server.seed();
    const first = await create('harbour');
    assert.equal(first.id, 1);
    assert.equal((await call('workspace.create', { name: 'Team bikes', address: 'bikes' }, serverManager)).id, 2);
    await team(1).seed();
    await requestLog(mf);
    await addressLimits(server, call);
    await call('client.report', { unknown: true }, admin, 400);
    assert.equal((await call('harbour/channel.show', general)).name, 'general');
    assert.equal((await call('bikes/channel.show', general)).name, 'general');
    await call('harbour/channel.show', general, { 'x-moot-user': '1', 'x-moot-account': '11' }, 401);
    await call('harbour/channel.show', general, session('cal'), 404);
    await call('harbour/channel.show', general, { ...admin, origin: 'https://elsewhere.example' }, 403);
    await call('harbour/channel.show', general, { cookie: admin.cookie }, 403);
    await call('harbour/channel.show', general, { ...admin, ...serverToken }, 401);
    for (const address of ['harbour', 'missing']) {
      for (const [headers, expected] of [[serverToken, 401], [member, 404]]) {
        for (const type of [{}, { 'content-type': 'application/json' }]) {
          for (const byte of [123, 255]) {
            const response = await mf.dispatchFetch(`${site}/${address}/api/v1/channel.show`, {
              method: 'POST', headers: { ...headers, ...type }, body: new Uint8Array([byte]),
            });
            assert.equal(response.status, expected);
            // Consume Miniflare's shared response stream before another await lets Undici reclaim it.
            const { error } = await response.json();
            assert.equal(await server.lastLookup(), address === 'harbour' ? '1:Call' : '0:Call');
            if (expected === 401) assert.equal(error.open_url, `${site}/${address}/settings/tokens`);
            else assert.equal(error.code, 'not_found');
          }
        }
      }
    }
    const invalid = await mf.dispatchFetch(`${site}/harbour/api/v1/channel.show`, {
      method: 'POST', headers: { ...admin, 'content-type': 'application/json' }, body: new Uint8Array([255]),
    });
    assert.equal(invalid.status, 400);
    assert.equal((await call('invite.join', link, {}, 401)).error.open_url, link.url);
    const foreign = { url: link.url.replace('moot.', 'another.') };
    assert.equal((await call('invite.join', foreign, {}, 401)).error.open_url, `${site}/account/tokens`);
    await call('account.show', {}, { ...admin, ...workspaceToken }, 401);
    await call('bikes/channel.show', general, workspaceToken, 401);
    await call('harbour/channel.show', general, workspaceToken);
    await call('workspace.list', {}, serverToken, 403);
    await call('account.show', {}, serverToken);
    await call('workspace.create', { name: 'Never', address: 'never' }, serverToken, 403);
    await call('workspace.list', {}, member, 403);
    await call('workspace.delete', { address: 'harbour' }, admin, 403);
    for (const path of ['/receive', '/server', '/workspaces/1', '/api/internal/receive']) {
      assert.equal((await mf.dispatchFetch(site + path, { method: 'POST', headers: admin })).status, 404);
    }
    assert.equal((await mf.dispatchFetch('https://elsewhere.example/api/v1/account.show', { method: 'POST', headers: admin })).status, 404);
    assert.equal((await call('invite.show', link, {})).me, 'none');
    await call('invite.join', { url: link.url.replace('moot.', 'another.') }, member, 400);
    await server.faultAt('after Join');
    await call('invite.join', link, member, 503);
    await server.faultAt(null);
    // Another account joins before alarm repair. It must not erase the first join's repair marker.
    await call('invite.join', link, admin);
    assert.equal((await server.info('harbour')).memberships, 2);
    assert.equal(await server.runRepair(), true);
    assert.equal((await call('invite.join', link, member)).address, 'harbour');
    assert.equal((await call('invite.show', link, member)).me, 'in');
    assert.equal(JSON.parse(await team(1).state()).used, 1);
    assert.deepEqual((await call('account.show', {}, member)).workspaces.map(w => w.address), ['harbour']);
    assert.deepEqual((await call('account.show', {})).workspaces.map(w => w.address), ['bikes', 'harbour']);
    await call('harbour/channel.show', general, member);
    await call('bikes/channel.show', general, member, 404);
    await call('harbour/channel.show', { channel: 'plans' }, admin);
    await call('harbour/channel.show', { channel: 'plans' }, member, 404);
    await team(2).seed();
    const bikes = { url: link.url.replace('/harbour/', '/bikes/') };
    await server.faultAt('after Join');
    await call('invite.join', bikes, session('cal'), 503);
    await server.faultAt(null);
    const [status, deleted] = await server.remove('bikes');
    assert.equal(status, 200);
    assert.equal(deleted.people_count, 2);
    assert.equal((await server.info('bikes')).memberships, 2);
    assert.ok((await call('account.show', {}, session('cal'))).workspaces[0].deleted_at);
    await call('workspace.restore', { address: 'bikes' }, session('cal'));
    audit = await actions(call, team(1));
    console.log('PASS: trusted routing, UID membership, private channel, token scope, origin, switching and retry after lost invite reply');
    await server.faultAt('after Initialize');
    await create('repair', 503);
    assert.equal(await server.armed(), true);
    assert.equal((await server.info('repair')).ready, 0);

    // Start with a full creator bucket. Failed rights and input checks also cost one each.
    await server.bucket('creator', 11, 0);
    await call('workspace.create', {}, serverToken, 403);
    for (let i = 0; i < 9; i++) await call('workspace.create', {}, admin, 400);
    await create('limited', 429);
    await call('workspace.create', {}, serverToken, 429);
    await call('workspace.create', {}, session('cal'), 400);
    assert.equal(await server.info('limited'), undefined);

    // A real empty ordinary bucket has 15 seconds of debt. Simulate a clock jump across eviction.
    await call('harbour/channel.show', general);
    assert.ok(await server.bucket('session', 1, 15_000));
    await call('account.show', {}, serverToken);
    assert.ok(await server.bucket('token', 1, 15_000));
    await call('harbour/channel.show', general, workspaceToken);
    assert.ok(await team(1).bucket(1, 15_000));
    assert.equal(await server.publicLimits(false), true);
    assert.equal(await server.specialLimits(false), true);
    assert.equal(await team(1).specialLimits(false), true);
  });
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    assert.equal(await server.publicLimits(true), true);
    console.log('PASS: rolling report windows, active account cap and wrong-key refill across eviction and clock correction');
    assert.equal(await server.specialLimits(true), true);
    assert.equal(await team(1).specialLimits(true), true);
    // Same installation after eviction. Neither the workspace address nor role and input errors
    // distinguish private places when a session is exhausted. An invalid key still gets its 401.
    for (const address of ['harbour', 'bikes', 'missing']) {
      await call(`${address}/channel.show`, {}, admin, 429);
      await call(`${address}/channel.show`, {}, { ...admin, ...serverToken }, 401);
      // A refused call rebases the clock. Start the next case empty without racing a 50 ms refill.
      await server.bucket('session', 1, 15_000);
    }
    await call('bikes/channel.show', general, member, 404);
    assert.ok(await server.bucket('session', 2, 15_000));
    await call('bikes/channel.show', general, member, 429);
    await server.bucket('session', 2, 15_000);
    await call('missing/channel.show', general, member, 429);
    // Message and search admission uses the workspace user, not the exhausted session.
    // A failed lookup has no user and falls back to the same ordinary session as native.
    const invalid = { unknown: true };
    await call('harbour/message.send', invalid, admin, 400);
    assert.ok(await team(1).bucket(1, 30_000, 'messages'));
    await call('harbour/message.send', invalid, workspaceToken, 429);
    await call('harbour/message.send', invalid, member, 400);
    await call('harbour/message.search', invalid, workspaceToken, 400);
    assert.ok(await team(1).bucket(1, 10_000, 'searches'));
    await call('harbour/message.search', invalid, admin, 429);
    await call('bikes/message.search', invalid, admin, 400);
    await server.bucket('session', 2, 15_000);
    await call('bikes/message.send', invalid, member, 429);
    await server.bucket('session', 2, 15_000);
    await call('missing/message.search', invalid, member, 429);
    await call('missing/message.send', invalid, workspaceToken, 401);
    console.log('PASS: authenticated user, upload, webhook, maker and destructive limits, rollback and exact refill across eviction');
    await server.bucket('session', 2, 0);
    await call('account.show', {}, admin, 429);
    await call('workspace.list', {}, serverToken, 429);
    await call('harbour/channel.show', {}, workspaceToken, 429);
    await call('bikes/channel.show', general, workspaceToken);
    await call('bikes/channel.show', general, session('cal'));
    await call('workspace.create', {}, admin, 429);
    // Nine prior creations still leave one place after the server clock moves backwards.
    assert.ok(await server.bucket('creator', 11, 540_000));
    await call('workspace.create', {}, admin, 400);
    await call('workspace.create', {}, admin, 429);
    await server.bucket('creator', 11, 0);
    await server.bucket('session', 1, 0);
    await server.bucket('token', 1, 0);
    await team(1).bucket(1, 0);
    await call('harbour/channel.show', general, workspaceToken);
    await call('account.show', {}, serverToken);
    await call('bikes/channel.show', general);
    console.log('PASS: durable session, token and creator limits, admission order, scope, refill and Retry-After');

    assert.deepEqual(await call('server.list_actions', {}, serverManager), audit.history);
    assert.deepEqual(await call('harbour/workspace.list_actions', {}), audit.hidden);
    await server.faultAt('before Probe');
    assert.equal(await server.runRepair(), false);
    await create('repair', 409);
    await call('repair/channel.show', general, admin, 404);
    await server.faultAt(null);
    for (const [address, fault] of [['repair'], ['reserve', 'before Probe'], ['empty', 'before Initialize'], ['publish', 'after Reconcile']]) {
      if (fault) {
        await server.faultAt(fault);
        await create(address, 503);
        await server.faultAt(null);
      }
      const before = await server.info(address);
      assert.deepEqual([before.ready, before.memberships, before.actions], [0, 0, 0]);
      assert.deepEqual(await Promise.all([server.runRepair(), server.runRepair()]), [true, true]);
      const after = await server.info(address);
      assert.deepEqual([after.id, after.ready, after.memberships, after.actions], [before.id, 1, 1, 1]);
      assert.deepEqual(JSON.parse(await team(after.id).state()), { bytes: 32, users: 1, members: 1, events: 5, used: null });
      await create(address, 409); // also the outcome when publication succeeded but its HTTP reply was lost
    }
    await server.faultAt('after Initialize');
    await create('alarm', 503);
    await server.faultAt('before Probe');
    const attempt = Date.now();
    const failed = await repairAlarm(server);
    assert.equal(await server.lastRepairLookup(), `${failed.id}:Probe`);
    assert.deepEqual([failed.ready, failed.memberships, failed.actions], [0, 0, 0]);
    const retry = (await cleanupState(server)).wake;
    assert.ok(retry >= attempt + 60_000 && retry <= Date.now() + 60_000, `retry: ${retry - attempt} ms`);
    // Lose the real probe reply with a second correction batch still due. The short wake
    // must already be durable at handoff, not installed only after handling the failure.
    await server.faultAt('after Probe');
    const start = await server.seedCorrections();
    assert.deepEqual(await repairAlarm(server), failed);
    const [remaining, armed, saved] = await server.corrections();
    assert.equal(remaining, 1);
    assert.ok(armed >= start + 1000 && armed <= Date.now() + 1000, `correction retry: ${armed - start} ms`);
    assert.equal(saved, armed);
    // Let that alarm do the last correction without forcing another delivery. The probe
    // still fails, so the minute fallback must take over again once the backlog is clear.
    const until = Date.now() + 5000;
    while ((await server.corrections())[0] && Date.now() < until) await wait(25);
    const [left, fallback, wake] = await server.corrections();
    assert.equal(left, 0);
    assert.ok(fallback >= armed + 60_000 && fallback <= Date.now() + 60_000);
    assert.equal(wake, fallback);
    await server.faultAt(null);
    const repaired = await repairAlarm(server);
    assert.deepEqual([repaired.id, repaired.ready, repaired.memberships, repaired.actions], [failed.id, 1, 1, 1]);
    assert.deepEqual(await repairAlarm(server), repaired);
    console.log('PASS: persistent reservations, lost replies, concurrent repair, committed expiry on failed alarm and retry without duplicate membership or action');

    const bucket = await mf.getR2Bucket('FILES');
    const before = await server.info('harbour');
    const prefix = `workspaces/1/${before.incarnation}/`;
    const other = [`workspaces/1/other/file`, `workspaces/11/${before.incarnation}/file`, `workspaces/2/${(await server.info('bikes')).incarnation}/file`];
    for (const key of [prefix + 'file', ...other]) await bucket.put(key, 'private');
    assert.equal((await server.remove('harbour'))[0], 200);
    await call('harbour/channel.show', general, admin, 404);
    await call('harbour/channel.show', general, workspaceToken, 401);
    await call('invite.show', link, member, 404);
    assert.ok((await call('account.show', {}, member)).workspaces[0].deleted_at);
    await server.age('harbour', 13, false);
    assert.equal(await server.runRepair(), true);
    // Hold off alarm repair until both refusals have been compared.
    await server.faultAt('before Advance');
    await call('workspace.restore', { address: 'harbour' }, admin, 503);
    assert.ok((await call('account.show', {})).workspaces.some(w => w.address === 'bikes'));
    await call('harbour/channel.show', general, serverToken, 401);
    // Force the alarm's repair path between the response and inspection of its lookup.
    assert.equal(await server.runRepair(), false);
    assert.equal(await server.lastRepairLookup(), '1:Advance');
    assert.equal(await server.lastLookup(), '0:Call');
    const absent = await call('invite.show', { url: link.url.replace('/harbour/', '/absent/') }, {}, 404);
    assert.equal(await server.lastLookup(), '0:Invite');
    const removed = await call('invite.show', link, {}, 404);
    assert.notEqual(removed.error.request, absent.error.request);
    assert.deepEqual(removed, { ...absent, error: { ...absent.error, request: removed.error.request } });
    await server.faultAt(null);
    await call('workspace.restore', { address: 'harbour' });
    await call('harbour/channel.show', general, member);
    await call('harbour/channel.show', general, workspaceToken);
    assert.ok(await bucket.head(prefix + 'file'));
    await team(1).deactivate();
    await call('harbour/channel.show', general, member, 404);
    await server.forget(12);
    await call('account.show', {}, member, 401);
    assert.equal((await server.remove('harbour'))[0], 200);
    await server.age('harbour', 15, true);
    assert.equal(await server.runRepair(), true);
    assert.equal((await server.info('harbour')).purging, 0);
    // Install each fault before a real alarm can advance the purge between fixture calls.
    await team(1).replaceStamp('not-this-object');
    await server.age('harbour', 15, false);
    assert.equal(await server.runRepair(), false);
    assert.ok(await bucket.head(prefix + 'file'));
    await server.faultAt('after Forget');
    await team(1).replaceStamp(before.incarnation);
    await repairAlarm(server);
    assert.equal(await server.lastRepairLookup(), '1:Forget');
    assert.equal(await team(1).state(), null);
    assert.equal(await server.runRepair(), false);
    assert.equal((await server.info('harbour')).purging, 1);
    await call('workspace.restore', { address: 'harbour' }, admin, 503);
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    assert.equal(await server.info('harbour'), undefined);
    assert.equal(await team(1).state(), null);
    assert.equal(await bucket.head(prefix + 'file'), null);
    for (const key of other) assert.ok(await bucket.head(key));
    await call('bikes/channel.show', general);
    assert.ok((await create('harbour')).id > 2);
    console.log('PASS: delete, restore, grace after a clock jump, stale-object refusal, retry after purge, unrelated objects and files untouched');

    await server.bucket('creator', 11, 0);
    // Seven active workspaces. Free one place and fill the four slots while one probe is uncertain.
    assert.equal((await server.remove('bikes'))[0], 200);
    await server.faultAt('before Probe');
    for (const address of ['north', 'south', 'west', 'east']) await create(address, 503);
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    await server.faultAt('before Reconcile');
    await call('workspace.restore', { address: 'bikes' }, admin, 409);
    await server.faultAt(null);
    assert.equal((await call('workspace.list', {})).items.length, 11);
    assert.equal((await server.remove('north'))[0], 200);
    await call('workspace.restore', { address: 'bikes' });
    await call('bikes/channel.show', general);
    console.log('PASS: pending work counts toward capacity; a refused restore does not touch the closed workspace');
    const missing = await server.info('north');
    const orphan = `workspaces/${missing.id}/${missing.incarnation}/file`;
    await bucket.put(orphan, 'private');
    await team(missing.id).erase();
    await server.age('north', 15, false);
    assert.equal(await server.runRepair(), false);
    assert.ok(await bucket.head(orphan));
    assert.equal((await server.info('north')).id, missing.id);
    assert.equal(await team(missing.id).state(), null);
    console.log('PASS: an empty database is not permission to remove any files or release the address');
  });
}

const expiryState = async team => JSON.parse(await team.expiryState());
async function workspaceAlarm(team) {
  const { deliveries } = await expiryState(team);
  await team.armNow();
  const stop = Date.now() + 5000;
  while (Date.now() < stop) {
    const after = await expiryState(team);
    if (after.deliveries > deliveries) return after;
    await wait(10);
  }
  assert.fail('Workspace alarm did not finish');
}

async function beforeAdmission(server, call, harbour, nowhere) {
  await harbour.watchAlarms(true);
  await nowhere.watchAlarms(true);
  const wrong = { authorization: 'Bearer moot_not-a-real-invalid' };
  for (const [op, who, status] of [['channel.show', wrong, 401], ['message.send', member, 404], ['channel.show', member, 404]]) {
    const errors = [];
    for (const address of ['missing', 'harbour']) {
      const { error: { code, message, open_url } } = await call(`${address}/${op}`, {}, who, status);
      if (status === 401) assert.equal(open_url, `${site}/${address}/settings/tokens`);
      errors.push({ code, message });
    }
    assert.deepEqual(errors[0], errors[1]);
  }
  // Server's stale candidate membership yields a successful Mine(None), not an authorized reader.
  await server.staleMembership();
  assert.deepEqual((await call('account.show', {}, member)).workspaces, []);
  assert.equal(await server.lastLookup(), '1:Mine');
  assert.deepEqual([await harbour.writes(), await nowhere.writes()], [0, 0]);
  await call('harbour/channel.show', general, workspaceToken, 503);
  await call('harbour/message.send', {}, admin, 503);
  assert.equal(await harbour.writes(), 2);
  assert.equal(await harbour.debt('token', 1), undefined);
  assert.equal(await harbour.debt('messages', 1), undefined);
}

async function coldRetry(call, harbour, first) {
  await harbour.watchAlarms(true);
  const writes = await harbour.writes();
  await call('harbour/channel.show', general);
  assert.equal(await harbour.writes(), writes + 2);
  assert.equal(await harbour.wake(), null);
  await harbour.watchAlarms(false);
  // The reader passed admission even when the channel lookup itself fails.
  const before = Date.now();
  await call('harbour/channel.show', { channel: 'missing' }, admin, 404);
  const wake = await harbour.wake();
  assert.ok(wake >= before + 1000 && wake <= Date.now() + 1000, 'discover the future maker charge');
  assert.equal(await harbour.writes(), writes + 3);
  assert.equal((await workspaceAlarm(harbour)).wake, first + 600_000);
  assert.equal(await harbour.debt('makes', 101), 1_200_000);
}

async function syntheticDebt(call, harbour) {
  await harbour.watchAlarms(false);
  const before = Date.now();
  await call('harbour/channel.show', general, workspaceToken);
  const wake = await harbour.wake();
  assert.ok(wake >= before + 60_000 && wake <= Date.now() + 60_000);
  for (let i = 0; i < 3; i++) {
    await wait(60); // The token has refilled, but garbage collection can wait.
    await call('harbour/channel.show', general, workspaceToken);
    assert.equal(await harbour.debt('token', 1), 50);
    assert.equal(await harbour.wake(), wake);
  }
  assert.equal(await harbour.writes(), 1);
  await wait(60);
  await workspaceAlarm(harbour);
  assert.equal(await harbour.debt('token', 1), undefined);
  assert.ok(await harbour.bucket(1, 15_000));
  await call('harbour/channel.show', general, workspaceToken, 429);
  assert.equal(await harbour.debt('token', 1), 15_000);
  await harbour.refill();
  assert.equal((await workspaceAlarm(harbour)).wake, null);
}

async function duringPrearm(call, harbour) {
  const day = 86_400_000;
  await harbour.watchAlarms(false, 91 * day);
  await call('harbour/channel.show', general, workspaceToken, 401);
  await call('harbour/message.send', {}, admin, 401);
  assert.equal(await harbour.wake(), null);
  assert.equal((await expiryState(harbour)).buckets, 0, 'expired credentials are not charged');
  await harbour.seedActions();
  // Management ends during the alarm write, but the key still works with write rights.
  for (const [op, fields, status, jump] of [
    ['channel.show', general, 200, 2 * day],
    ['workspace.list_actions', {}, 403, 2 * day],
    ['workspace.list_actions', {}, 403, -2 * day],
  ]) {
    await harbour.clearWake();
    await harbour.refill();
    await harbour.watchAlarms(false, jump);
    await call(`harbour/${op}`, fields, workspaceManager, status);
    assert.equal(await harbour.debt('token', 2), 50, 'charge the authenticated key exactly once');
  }
  await harbour.watchAlarms(false);
  await harbour.refill();
  await harbour.afterYear();
  assert.equal((await workspaceAlarm(harbour)).wake, null);
}

export async function workspaceExpiry(run) {
  let first, other;
  await run(async mf => {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    await create('harbour');
    await create('bikes');
    const harbour = team(1);
    await harbour.seed();
    await call('harbour/channel.show', general);
    assert.equal(await harbour.wake(), null); // Ordinary sessions count on Server only.
    await call('missing/channel.show', general, workspaceToken, 401);
    assert.equal(await team(0).wake(), null);
    await syntheticDebt(call, harbour);
    // An installation from before the Workspace alarm. The first call after eviction is only a read.
    first = await harbour.seedExpiry(false);
    other = await team(2).seedExpiry(false);
    assert.equal(await harbour.wake(), null);
  });
  await run(async mf => {
    const { server, call, team } = await fixture(mf);
    const harbour = team(1);
    await beforeAdmission(server, call, harbour, team(0));
    await coldRetry(call, harbour, first);
    console.log('PASS: no alarm writes for failed lookups, prearm before admission, cold scheduling retry and coalesced token refill');
    await call('harbour/message.send', { unknown: true }, admin, 400);
    const charged = await expiryState(harbour);
    assert.equal(await harbour.debt('messages', 1), 1000, 'one charge even on an input error');
    assert.ok(charged.full < charged.wake && charged.wake <= Date.now() + 60_000);
    await call('harbour/message.send', { unknown: true }, admin, 400);
    assert.equal(await harbour.wake(), charged.wake, 'a later charge cannot postpone a pending wake');
    const action = await harbour.actionDue(30_000);
    await call('harbour/channel.show', general, workspaceToken);
    assert.equal(await harbour.wake(), action, 'coalescing does not delay an action deadline');
    assert.equal((await server.remove('harbour'))[0], 200);
    first = await harbour.seedExpiry(true);
    const backlog = await workspaceAlarm(harbour); // A closed workspace still needs cleanup.
    assert.deepEqual([backlog.closed, backlog.buckets, backlog.actions, backlog.legacy], [1, 3, 2, 1]);
    assert.ok(backlog.wake > Date.now() && backlog.wake <= Date.now() + 1000);
    const live = await workspaceAlarm(harbour);
    assert.deepEqual([live.closed, live.buckets, live.actions, live.legacy], [1, 2, 1, 1]);
    assert.equal(live.wake, first + 600_000);
    await harbour.clearWake();
    await call('workspace.restore', { address: 'harbour' });
    assert.equal(await harbour.wake(), first + 600_000);
    await harbour.refill();
    const actions = await workspaceAlarm(harbour);
    assert.deepEqual([actions.closed, actions.buckets, actions.actions], [0, 0, 1]);
    assert.equal(actions.wake, first + 365 * 86_400_000 + 1);
  });
  await run(async mf => {
    const { call, team } = await fixture(mf);
    const harbour = team(1);
    assert.equal(await harbour.wake(), first + 365 * 86_400_000 + 1);
    await harbour.afterYear();
    const idle = await workspaceAlarm(harbour);
    assert.deepEqual([idle.actions, idle.buckets, idle.wake], [0, 0, null]);
    assert.equal((await workspaceAlarm(harbour)).wake, null);
    await duringPrearm(call, harbour);
    await harbour.expiryFault('deadline');
    const before = Date.now();
    await call('harbour/channel.show', general, workspaceToken);
    const fallback = await expiryState(harbour);
    assert.ok(fallback.wake >= before + 60_000 && fallback.wake <= Date.now() + 60_000);
    assert.equal(fallback.buckets, 1);
    await harbour.seedExpiry(true);
    for (const fault of ['cleanup', 'commit']) {
      await harbour.expiryFault(fault);
      const at = Date.now();
      const retry = await workspaceAlarm(harbour);
      assert.deepEqual([retry.buckets, retry.actions], [67, 66]);
      assert.ok(retry.wake >= at + 60_000 && retry.wake <= Date.now() + 60_000);
    }
    await harbour.expiryFault(null);
    assert.equal((await workspaceAlarm(harbour)).buckets, 3);
    await harbour.erase();
    const gone = await workspaceAlarm(harbour);
    assert.equal(gone.wake, null);
    assert.equal(await harbour.state(), null, 'a late alarm must not initialize a missing workspace');
    const untouched = await expiryState(team(2));
    assert.deepEqual([untouched.oldest, untouched.buckets, untouched.actions], [other, 2, 1]);
  });
  console.log('PASS: indexed Workspace expiry batches, earlier wake, eviction, closure and restore, action anniversary, retry, idle and stale alarms');
}

// Real entry, Server and Workspace. The private capture can cut the stream after a valid prefix.
export async function bodyAdmission(mf) {
  const { call, create, server, team } = await fixture(mf);
  await server.seed();
  await create('harbour');
  const harbour = team(1);
  await harbour.seed();
  const limit = 256 * 1024;
  const big = { huge: 'x'.repeat(limit) };
  const tooLarge = ({ error }) => assert.deepEqual([error.code, error.message, error.field],
    ['too_large', 'That is too much for one request.', null]);
  const plain = { 'content-type': 'text/plain' };
  for (const [path, who, status] of [
    ['account.show', {}, 401], ['account.show', { ...admin, origin: 'https://other.example' }, 403],
    ['workspace.list', member, 403], ['workspace.list', serverToken, 403], ['client.report', serverManager, 403],
    ['missing/channel.show', admin, 404], ['harbour/channel.show', member, 404], ['harbour/channel.show', serverToken, 401],
    ['harbour/workspace.list_actions', workspaceToken, 403], ['bad.operation', {}, 404], ['harbour/account.show', admin, 404],
  ]) await call(path, big, who, status);
  for (const path of ['account.show', 'harbour/channel.show']) {
    tooLarge(await call(path, big, { ...admin, ...plain }, 413));
    for (const field of ['oversized', 'interrupted', 'body']) {
      assert.equal((await call(path, { [field]: true }, admin, 400)).error.field, field);
    }
    const input = path === 'account.show' ? {} : general;
    await call(path, input, { ...admin, oversized: 'true', interrupted: 'true' });
    const url = site + '/' + path.replace(/([^/]+)$/, 'api/v1/$1') + '?oversized=true';
    const headers = { ...admin, 'content-type': 'application/json' };
    const exact = JSON.stringify(input).padEnd(limit);
    const fits = await mf.dispatchFetch(url, { method: 'POST', headers, body: exact });
    assert.equal(fits.status, 200);
    assert.equal(fits.headers.get('content-type'), 'application/json');
    await fits.text();
    const over = await mf.dispatchFetch(url, { method: 'POST', headers, duplex: 'half', body: new Blob([exact, ' ']).stream() });
    assert.equal(over.status, 413);
    tooLarge(await over.json());
  }
  const empty = await mf.dispatchFetch(site + '/api/v1/account.show', { method: 'POST',
    headers: { ...admin, 'content-type': 'application/json' } });
  assert.equal(empty.status, 200);
  await empty.text();
  const page = await mf.dispatchFetch(site + '/not-an-operation', { method: 'POST', headers: { 'x-check-log': 'debug' },
    body: JSON.stringify(big) });
  const outside = await page.json();
  assert.deepEqual([outside.status, outside.body, outside.dispatches, outside.retained], [404, null, 0, false]);
  await server.reportMode('info');
  async function captured(path, input, status, read, who = admin) {
    const headers = { ...who, 'content-type': 'application/json', 'x-check-log': 'debug', ...(read && { 'x-check-read': read }) };
    const response = await mf.dispatchFetch(site + '/' + path.replace(/([^/]+)$/, 'api/v1/$1'),
      { method: 'POST', headers, body: JSON.stringify(input) });
    const result = await response.json();
    const { body: { error }, number, lines, sent } = result;
    assert.equal(result.status, status, JSON.stringify(result));
    assert.deepEqual([result.dispatches, result.retained, result.cancelled, sent], [1, true, read === 'stall', read ? {} : { oversized: true }]);
    assert.equal(error.request, number);
    assert.equal(lines.length, 1);
    assert.deepEqual([lines[0].request, lines[0].event, lines[0].code], [number, 'http.refused', error.code]);
    assert.doesNotMatch(JSON.stringify(result), /not-a-real|__Host|x-check/);
    if (status === 400) assert.deepEqual([error.code, error.message], ['invalid', 'The request broke off.']);
    if (status === 413) tooLarge(result.body);
    if (status === 429) assert.equal(result.retry, String(error.retry_after));
  }
  for (const read of ['broken', 'stall', null]) {
    const body = fields => read ? fields : big;
    await server.bucket('creator', 11, 0);
    await captured('workspace.create', body({ name: 'Never', address: 'never' }), read ? 400 : 413, read);
    assert.equal(await server.debt('creator', 11), 60_000);
    assert.equal(await server.info('never'), undefined);
    await harbour.bucket(1, 0);
    await captured('harbour/channel.show', body(general), read ? 400 : 413, read, { ...workspaceToken, ...plain });
    assert.equal(await harbour.debt('token', 1), 50);
    await harbour.bucket(1, 0, 'messages');
    await captured('harbour/message.send', body({}), 403, read, workspaceToken);
    assert.equal(await harbour.debt('messages', 1), 1000);
    await captured('client.report', body(sample), read ? 400 : 413, read);
    assert.equal(JSON.parse(await server.reportState()).charged, null);
    assert.deepEqual(JSON.parse(await server.takeReports()), []);
    await captured('client.report', body({}), 403, read, serverManager);
    await captured('harbour/channel.show', body(general), 404, read, member);
    await captured('account.show', body({}), 401, read, {});
    await server.bucket('creator', 11, 600_000);
    await captured('workspace.create', body({}), 429, read);
    await harbour.bucket(1, 15_000);
    await captured('harbour/workspace.list_actions', body({}), 429, read, workspaceToken);
  }
  console.log('PASS: bounded JSON, exact limit, interrupted and stalled streams, single admission, unforgeable flags, grant and rate precedence');
}
