import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';

const site = 'https://moot.example';
const session = name => ({ cookie: `__Host-moot_session=not-a-real-session-${name}`, origin: site });
const admin = session('ana');
const member = session('ben');
const serverToken = { authorization: 'Bearer moot_server_not-a-real-token' };
const workspaceToken = { authorization: 'Bearer moot_not-a-real-token' };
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
    assert.equal(response.status, expected, `${path}: ${JSON.stringify(value)}`);
    return value;
  }
  const create = (address, expected = 200) => call('workspace.create', { name: `Team ${address}`, address }, admin, expected);
  return { server, call, create, team };
}

async function pushOperations(call, team) {
  const key = 'harbour/push.key', end = 'harbour/push.unsubscribe';
  const write = { authorization: 'Bearer moot_not-a-real-writer' };
  const phone = { endpoint: 'https://push.example/phone' };
  await team.seedPushes();
  const before = await team.state();
  for (const path of [key, end]) {
    await call(path, {}, {}, 401);
    await call(path, {}, session('cal'), 404);
    await call(path, {}, { ...admin, ...serverToken }, 401);
    await call(path, {}, { ...admin, origin: 'https://elsewhere.example' }, 403);
    await call(path, {}, { ...admin, ...workspaceToken }, 403); // a read token cannot use a step
    await call(path.replace('harbour/', 'bikes/'), {}, write, 401);
  }
  await call(key, phone, admin, 400);
  await call(end, { endpoint: 1 }, member, 400);
  await call(end, { user_id: 1 }, member, 400);
  await call('harbour/push.subscribe', {}, admin, 503);
  await call('harbour/push.keep', { ...phone, p256dh: 'not-a-key', auth: 'not-an-auth-secret' }, admin, 503);
  const publicKey = await call(key, {});
  assert.deepEqual(Object.keys(publicKey), ['key']);
  const point = Buffer.from(publicKey.key, 'base64url');
  assert.deepEqual([point.length, point[0], point.toString('base64url')], [65, 4, publicKey.key]);
  await crypto.subtle.importKey('raw', point, { name: 'ECDSA', namedCurve: 'P-256' }, false, ['verify']);
  assert.deepEqual(await call(key, {}, member), publicKey);
  assert.deepEqual(await call(key, {}, write), publicKey);
  assert.notDeepEqual(await call('bikes/push.key', {}), publicKey);
  assert.deepEqual(await call(end, phone, member), {}); // someone else's browser
  assert.deepEqual(await team.pushes(), [[1, 1, 0], [2, 1, 0], [3, 2, 0], [4, 2, 0]]);
  for (let i = 0; i < 2; i++) {
    assert.deepEqual(await call(end, phone, write), {});
    assert.deepEqual(await call(end, {}, member), {});
    assert.deepEqual(await team.pushes(), [[2, 1, 0], [3, 2, 1], [4, 2, 1]]);
  }
  assert.equal(await team.state(), before); // no events
  console.log('PASS: public push key, token and membership checks, own browser removal and persistent opt-out');
  return publicKey;
}

async function webhookOperations(call, team) {
  const list = 'harbour/webhook.list', remove = 'harbour/webhook.delete';
  const temporary = { authorization: 'Bearer moot_not-a-real-temporary' };
  const manage = { authorization: 'Bearer moot_not-a-real-manage' };
  const incoming = { webhook_id: 1 }, outgoing = { webhook_id: 2 };
  const yes = { ...incoming, sure: true };
  const empty = { items: [], count: 0, limit: 50, truncated: false, next_cursor: null };
  assert.deepEqual(await call(list, {}), empty);
  const now = Date.now() + 86_400_000;
  await team.seedWebhookOperations(now);
  const before = await team.webhookEffects();
  const schedule = async () => {
    const { hints, alarm } = await team.hookState();
    return [hints, alarm];
  };
  const scheduled = await schedule();
  await team.alarmFault('fail');
  for (const address of ['harbour', 'missing']) {
    await call(`${address}/webhook.delete`, yes, { authorization: 'Bearer moot_not-a-real-bad-token' }, 401);
    await call(`${address}/webhook.delete`, yes, session('cal'), 404);
  }
  await call(remove, yes, member, 403);
  await call(remove, yes, workspaceToken, 403);
  await call(remove, incoming, manage, 400);
  await call(remove, { ...yes, sure: 1 }, manage, 400);
  assert.equal(await team.alarmWriteCount(), 0);
  assert.deepEqual(await schedule(), scheduled);
  assert.equal((await call(remove, yes, manage, 503)).error.code, 'unavailable');
  assert.equal(await team.alarmWriteCount(), 1);
  assert.equal(await team.webhookEffects(), before);
  assert.deepEqual(await schedule(), scheduled);
  await preview(temporary, incoming, '“Alerts”, into #plans');
  await team.alarmFault('expire');
  await call(remove, yes, temporary, 403);
  assert.ok(await team.alarmWriteCount());
  // Make the next guard earlier than the pending delivery so it must also await setAlarm.
  await team.setNow(now - 60_000);
  await team.alarmFault('unused');
  await call(remove, yes, { authorization: 'Bearer moot_not-a-real-unused' }, 401);
  assert.ok(await team.alarmWriteCount());
  assert.equal(await team.usedToken('unused'), null, 'do not revive an expired token');
  assert.equal(await team.webhookEffects(), before);
  await team.alarmFault(null);
  await team.setNow(now);
  console.log('PASS: no speculative Workspace alarm on refusal, failed prearm prevents deletion, token and manage expiry during the wait');
  for (const [path, body] of [[list, {}], [remove, yes]]) {
    await call(path, body, {}, 401);
    await call(path, body, session('cal'), 404); // server admin, not a member
    await call(path, body, { ...admin, ...serverToken }, 401);
    await call(path, body, { ...admin, origin: 'https://elsewhere.example' }, 403);
    await call(path, body, member, 403);
    await call(path.replace('harbour/', 'bikes/'), body, manage, 401);
    const denied = await call(path, body, { ...admin, ...workspaceToken }, 403);
    assert.equal(denied.error.open_url, `${site}/harbour/settings/tokens`);
    assert.equal(denied.error.about, null);
  }
  await call('harbour/webhook.create', { kind: 'incoming', name: 'Other', channel: 'general' }, admin, 503);
  await call(list, { sure: true }, admin, 400);
  for (const body of [{}, { webhook_id: '1' }, { ...incoming, sure: 1 }, { ...yes, question: 'wrong' }]) {
    assert.equal((await call(remove, body, manage, 400)).error.code, 'invalid');
  }
  for (const sure of [false, true]) {
    const missing = await call(remove, { webhook_id: 99, sure }, admin, 404);
    assert.equal(missing.error.code, 'not_found');
    for (const webhook_id of [Number.MAX_SAFE_INTEGER, 2 ** 53, -(2 ** 53)]) {
      assert.deepEqual(await call(remove, { webhook_id, sure }, admin, 404), missing);
    }
  }
  const all = await call(list, {}, manage);
  assert.deepEqual(await call(list, {}), all);
  assert.equal(all.count, 2);
  assert.deepEqual(all.items.map(h => [h.id, h.kind, h.channel_id, h.host, h.waiting, h.last_hour]),
    [[1, 'incoming', 2, null, 0, 0], [2, 'outgoing', null, 'hooks.example', 1, 0]]);
  assert.doesNotMatch(JSON.stringify(all), /plans|whsec|:8443\/|not-a-real|hash|secret|post_url/);
  async function preview(who, input, line) {
    const { error } = await call(remove, input, who, 400);
    assert.equal(error.code, 'invalid');
    assert.equal(error.field, 'sure');
    assert.equal(error.message, 'Delete a webhook? Nothing happened yet. Send sure when you mean it.');
    assert.deepEqual(error.about, { action: 'Delete a webhook', workspace: 'Team harbour',
      lines: [line], input: { webhook_id: input.webhook_id } });
  }
  await call(list, {}, temporary, 403);
  await team.changeHook('revoke token');
  await call(remove, yes, { ...admin, ...temporary }, 401);
  await team.changeHook('promote member');
  assert.deepEqual(await call(list, {}, member), all);
  await preview(member, { ...incoming, sure: false }, '“Alerts”, into a private channel');
  await team.changeHook('demote member');
  await call(remove, yes, member, 403);
  assert.equal(await team.webhookEffects(), before);

  // Fail the last write. Neither the bot, its event nor a live delivery may change on rollback.
  const held = team.runHooks(now, 'hold');
  const stop = Date.now() + 5000;
  while (!(await team.hookState()).posted && Date.now() < stop) await wait(20);
  assert.equal((await team.hookState()).posted, 1);
  await preview(admin, outgoing, '“Reader”, to hooks.example');
  await team.changeHook('refuse action');
  for (const hook of [incoming, outgoing]) {
    const failure = await call(remove, { ...hook, sure: true }, admin, 500);
    assert.doesNotMatch(JSON.stringify(failure), /private action failure|whsec|not-a-real/);
  }
  assert.deepEqual(await call(list, {}), all);
  assert.equal(await team.webhookEffects(), before);
  assert.ok(!(await team.hookState()).aborted);
  await team.changeHook('allow write');
  await team.expiryCase('interrupt', 0);
  assert.deepEqual(await call(remove, yes, manage), {});
  assert.equal((await team.hookState()).alarm, now + 30_000);
  assert.equal((await call(list, {})).items[0].waiting, 2);
  assert.ok(!(await team.hookState()).aborted);
  await call(remove, yes, manage, 404);
  await team.expiryCase('interrupt', 0); // deletion must stop the receiver before the first replan read
  assert.deepEqual(await call(remove, { ...outgoing, sure: true }), {});
  const stopped = (await team.hookState()).aborted;
  await team.resumeHook(now + 1, 204);
  await held;
  assert.equal(stopped, true, 'committed deletion aborts the held receiver even if planning fails');
  assert.deepEqual(await call(list, {}), empty);
  const { expiry, alarm } = await team.hookState();
  assert.equal(alarm, expiry);
  const { actions, bot, channels, events } = JSON.parse(await team.webhookEffects());
  assert.deepEqual(actions, [
    { by_id: 1, key: 'token', token_id: 3, asked_by: null, on: 'webhook', target_id: 1, channel_id: 2 },
    { by_id: 1, key: 'session', token_id: null, asked_by: null, on: 'webhook', target_id: 2, channel_id: null },
  ]);
  assert.ok(bot.deactivated_at);
  assert.equal(bot.posts, 1);
  assert.deepEqual(channels, [{ channel_id: 3 }]); // direct messages keep their participants
  assert.equal(events.length, 1);
  const user = JSON.parse(events[0].payload).user;
  assert.deepEqual([events[0].channel_id, events[0].user_id, user.id, user.deactivated_at], [null, null, 3, bot.deactivated_at]);
  // Two receivers at the same destination. Delete only the second with the replan interrupted.
  await team.seedReader(1);
  await team.seedReader(1);
  const [first, second] = (await team.hookState()).hooks.map(h => h.id);
  const both = team.runHooks(now + 2, 'hold all');
  const until = Date.now() + 5000;
  while ((await team.hookState()).posted < 2 && Date.now() < until) await wait(20);
  await team.expiryCase('interrupt', 0);
  await call(remove, { webhook_id: second, sure: true });
  const heldHooks = await team.heldHooks();
  await team.resumeHook(now + 3, 204);
  await both;
  assert.deepEqual(heldHooks, [[first, false], [second, true]]);
  assert.equal((await team.hookState()).hooks[0].arrived_at, now + 3);
  await call(remove, { webhook_id: first, sure: true });
  console.log('PASS: public webhook list and delete, private previews, revocation, rollback, bot event, audit and cancellation');
}

const minute = 60_000;

async function reader(call) {
  const { items } = await call('bikes/webhook.list', {});
  assert.equal(items.length, 1);
  assert.equal(items[0].host, 'hooks.example');
  assert.doesNotMatch(JSON.stringify(items), /whsec|not-a-real|:8443|secret|private|post_url/);
  return items[0];
}

async function startCounts(call, team, now) {
  await team.changeHook('promote member');
  await team.seedReader(2);
  await team.runHooks(now, 503);
  const failed = await reader(call);
  assert.deepEqual([failed.arrived_at, failed.failed_at, failed.reason, failed.last_hour, failed.waiting],
    [null, now, 'status', 0, 6]);
  assert.equal(await team.savedCounts(), undefined);
  await team.runHooks(now + 5000, 299);
  await team.runHooks(now + 5100, 204);
  assert.equal((await reader(call)).last_hour, 2);
  // Lose the reply after a successful commit, then evict the Workspace without scheduling hints.
  assert.equal(await team.runHooks(now + minute, 200, 'after'), false);
  await team.changeHook('forget hints');
  const saved = await team.savedCounts();
  assert.doesNotMatch(saved, /whsec|signature|hooks\.example|not-a-real|Reader|payload|body|workspace|event|bikes/);
  const { hooks } = JSON.parse(saved);
  assert.deepEqual(Object.keys(hooks), ['1']);
  assert.equal(hooks[1].each.length, 60);
  assert.equal(hooks[1].each.reduce((a, b) => a + b), 3);
}

async function finishCounts(call, team, now) {
  await team.setNow(now + 60 * minute - 1);
  const back = await reader(call);
  assert.deepEqual([back.arrived_at, back.failed_at, back.reason, back.last_hour, back.waiting],
    [now + minute, now, 'status', 3, 3]);
  await team.setNow(now + 60 * minute);
  assert.equal((await reader(call)).last_hour, 1);
  // A backwards jump cannot revive expired bins. New successes count in the latest observed minute.
  await team.runHooks(now + 5 * minute, 204);
  assert.equal((await reader(call)).last_hour, 2);
  await team.setNow(now + 61 * minute);
  assert.equal((await reader(call)).last_hour, 1);
  const at = now + 62 * minute;
  const before = await reader(call);
  const held = team.runHooks(at, 'hold');
  const stop = Date.now() + 5000;
  while (!(await team.hookState()).posted && Date.now() < stop) await wait(20);
  await team.changeHook('demote member');
  await team.resumeHook(at + 1, 200);
  await held;
  assert.deepEqual(await reader(call), before); // the creator no longer has authority
  assert.deepEqual(await team.runHooks(at + 101, 204), []);
  assert.deepEqual(await reader(call), { ...before, waiting: 0 });
  await team.setNow(now + 120 * minute);
  assert.equal((await reader(call)).last_hour, 0);
  await call('bikes/webhook.delete', { webhook_id: back.id, sure: true });
  assert.equal(await team.savedCounts(), undefined);
  await team.seedReader(1);
  const replacement = await reader(call);
  assert.notEqual(replacement.id, back.id);
  assert.deepEqual([replacement.arrived_at, replacement.failed_at, replacement.last_hour], [null, null, 0]);
  // A 2xx that rolls back must not count. A failed statistics write must not replay a committed 2xx.
  await team.changeHook('refuse pass-over');
  assert.equal(await team.runHooks(at, 200), false);
  assert.deepEqual(await reader(call), replacement);
  assert.equal(await team.savedCounts(), undefined);
  await team.changeHook('allow write');
  const retry = at + 30_000;
  const [first] = await team.runHooks(retry, 200, 'counts');
  assert.equal((await reader(call)).arrived_at, retry);
  assert.equal(await team.savedCounts(), undefined);
  const [second] = await team.runHooks(retry + 100, 200);
  assert.notEqual(JSON.parse(first.body).seq, JSON.parse(second.body).seq);
  assert.equal((await reader(call)).last_hour, 1);
  await team.staleCounts();
  await team.runHooks(retry + 200, 200);
  assert.deepEqual(Object.keys(JSON.parse(await team.savedCounts()).hooks), [String(replacement.id)]);
  assert.equal((await reader(call)).last_hour, 1);
  await team.changeHook('disable');
  await call('bikes/webhook.delete', { webhook_id: replacement.id, sure: true });
  assert.equal(await team.savedCounts(), undefined);
  await team.seedReader(1);
  assert.equal((await reader(call)).last_hour, 0);
  console.log('PASS: public webhook delivery counts across restore, eviction, expiry, clock reversal, creator loss, replacement and KV failure');
}

export async function routing(run) {
  let pushKey;
  const now = Math.floor(Date.now() / minute) * minute + 86_400_000;
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    const first = await create('harbour');
    assert.equal(first.id, 1);
    assert.equal((await create('bikes')).id, 2);
    await team(1).seed();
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
    const harbour = team(1);
    const before = await harbour.state();
    await harbour.alarmFault('fail');
    const invalidInvite = address => call('invite.join', { url: `${site}/${address}/invite#not-a-real-other` }, member, 404);
    assert.deepEqual(await invalidInvite('harbour'), await invalidInvite('missing'));
    assert.equal((await call('invite.join', link, admin)).address, 'harbour'); // already in
    assert.equal(await harbour.alarmWriteCount(), 0);
    await call('invite.join', link, member, 503);
    assert.equal(await harbour.alarmWriteCount(), 1);
    assert.equal(await harbour.state(), before);
    await harbour.alarmFault('end invite');
    await call('invite.join', link, member, 410);
    assert.equal(await harbour.state(), before);
    await harbour.alarmFault('fail');
    await call('invite.join', link, member, 410);
    assert.equal(await harbour.alarmWriteCount(), 0);
    await harbour.alarmFault(null);
    await harbour.renewInvite();
    console.log('PASS: invite eligibility before prearm, no write on failure, and revalidation after the alarm wait');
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
    await webhookOperations(call, team(1));
    pushKey = await pushOperations(call, team(1));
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
    await call('workspace.restore', { address: 'bikes' });
    await startCounts(call, team(2), now);
    const delivered = await reader(call);
    assert.equal(delivered.last_hour, 3);
    assert.equal((await server.remove('bikes'))[0], 200);
    await call('bikes/webhook.list', {}, admin, 404);
    await call('workspace.restore', { address: 'bikes' });
    assert.deepEqual(await reader(call), delivered);
    console.log('PASS: trusted routing, UID membership, private channel, token scope, origin, switching and retry after lost invite reply');
    await server.faultAt('after Initialize');
    await create('repair', 503);
    assert.equal(await server.armed(), true);
    assert.equal((await server.info('repair')).ready, 0);
  });
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await finishCounts(call, team(2), now);
    assert.deepEqual(await call('harbour/push.key', {}), pushKey);
    assert.deepEqual(await team(1).pushes(), [[2, 1, 0], [3, 2, 1], [4, 2, 1]]);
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
    await server.faultAt(null);
    await server.armNow();
    const stop = Date.now() + 5000;
    while (!(await server.info('alarm')).ready && Date.now() < stop) await wait(25);
    assert.equal((await server.info('alarm')).actions, 1);
    console.log('PASS: persistent reservations, failed probe, lost replies, concurrent repair, exactly one membership and action, actual alarm delivery');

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
    await server.faultAt('before Advance');
    await call('workspace.restore', { address: 'harbour' }, admin, 503);
    await server.faultAt(null);
    assert.ok((await call('account.show', {})).workspaces.some(w => w.address === 'bikes'));
    await call('harbour/channel.show', general, serverToken, 401);
    assert.equal(await server.lastLookup(), '0:Call');
    const absent = await call('invite.show', { url: link.url.replace('/harbour/', '/absent/') }, {}, 404);
    assert.equal(await server.lastLookup(), '0:Invite');
    assert.deepEqual(await call('invite.show', link, {}, 404), absent);
    await call('workspace.restore', { address: 'harbour' });
    await call('harbour/channel.show', general, member);
    await call('harbour/channel.show', general, workspaceToken);
    assert.ok(await bucket.head(prefix + 'file'));
    assert.deepEqual(await call('harbour/push.key', {}, member), pushKey);
    await team(1).deactivate();
    await call('harbour/push.key', {}, member, 404);
    await call('harbour/push.unsubscribe', {}, member, 404);
    await team(1).breakPushKey();
    const broken = await call('harbour/push.key', {}, admin, 500);
    assert.equal(broken.error.code, 'internal');
    assert.doesNotMatch(JSON.stringify(broken), /push_key|not-a-key|AAAA|private/);
    await call('harbour/channel.show', general, member, 404);
    await server.forget(12);
    await call('account.show', {}, member, 401);
    assert.equal((await server.remove('harbour'))[0], 200);
    await server.age('harbour', 15, true);
    assert.equal(await server.runRepair(), true);
    assert.equal((await server.info('harbour')).purging, 0);
    await server.age('harbour', 15, false);
    await team(1).replaceStamp('not-this-object');
    assert.equal(await server.runRepair(), false);
    assert.ok(await bucket.head(prefix + 'file'));
    await team(1).replaceStamp(before.incarnation);
    await server.faultAt('after Forget');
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
    assert.notDeepEqual(await call('harbour/push.key', {}), pushKey);
    console.log('PASS: delete, restore, grace after a clock jump, stale-object refusal, retry after purge, unrelated objects and files untouched');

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
