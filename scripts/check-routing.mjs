import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { setTimeout as wait } from 'node:timers/promises';
import { sample } from './check-report.mjs';
import { openSocket } from './check-hibernation.mjs';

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

function operations(mf) {
  return async function call(path, body, who = admin, expected = 200) {
    const url = site + '/' + path.replace(/^(.*\/)?([^/]+)$/, (_, prefix, op) => `${prefix ?? ''}api/v1/${op}`);
    const response = await mf.dispatchFetch(url, { method: 'POST', headers: { 'content-type': 'application/json', ...who },
      body: JSON.stringify(body) });
    const value = await response.json();
    const number = response.headers.get('x-request-id');
    assert.match(number, /^[0-9abcdefghjkmnpqrstvwxyz]{8}$/);
    if (response.status >= 400) {
      assert.equal(value.error.request, number);
      // Compare denials by content, not the unique number assigned to each attempt.
      Object.defineProperty(value.error, 'request', { enumerable: false });
    }
    // A successful response can contain a live upload or download key.
    assert.equal(response.status, expected, path);
    if (expected === 429) {
      assert.equal(value.error.code, 'rate_limited');
      assert.ok(value.error.retry_after > 0 && value.error.retry_after <= 60);
      assert.equal(response.headers.get('retry-after'), String(value.error.retry_after));
    }
    return value;
  };
}

export async function fixture(mf) {
  // Miniflare awaits custom method properties and Node cannot dispose the resulting
  // function. Use native Fetch on the private fixture and call the method in workerd.
  const control = (await mf.getDurableObjectNamespace('OBJECTS')).getByName('routing');
  async function invoke(id, method, values) {
    // Wrap each argument so an explicit undefined stays undefined, not null.
    const args = values.map(value => ({ value }));
    const reply = await control.fetch('http://127.0.0.1/', { method: 'POST', body: JSON.stringify({ id, method, args }) });
    if (!reply.ok) throw Error(`Fixture ${method} failed (${reply.status})`);
    return (await reply.json()).value;
  }
  const commands = id => new Proxy({}, {
    get: (_, method) => method === 'then' ? undefined : (...args) => invoke(id, method, args),
  });
  const server = commands(null);
  const team = id => commands(String(id));
  const call = operations(mf);
  const create = (address, expected = 200) => call('workspace.create', { name: `Team ${address}`, address }, admin, expected);
  return { server, call, create, team };
}

// Miniflare can leak a remote function on the property read alone. Exercise the real
// controls with only native Fetch available in Node, without depending on GC timing.
export async function fixtureLifetime(mf) {
  const { server, team } = await fixture({
    async getDurableObjectNamespace(binding) {
      const objects = await mf.getDurableObjectNamespace(binding);
      return { getByName: name => ({ fetch: (...args) => objects.getByName(name).fetch(...args) }) };
    },
  });
  const workspace = team(1);
  await assert.rejects(server.fetch(), /Fixture fetch failed \(404\)/); // No inherited dispatch.
  assert.equal(await server.armed(), false);
  assert.equal(await workspace.state(), null);
  await mf.unsafeEvictDurableObject('check', 'CheckWorkspace', { name: '1' });
  assert.equal(await workspace.state(), null);
  console.log('PASS: routing controls use no Node RPC methods and allow forced eviction');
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
  assert.equal((await call('harbour/push.subscribe', {}, admin, 403)).error.code, 'needs_person');
  await call('harbour/push.keep', { ...phone, p256dh: 'not-a-key', auth: 'not-an-auth-secret' }, admin, 400);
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
  await call('harbour/webhook.create', { kind: 'incoming', name: 'Other', channel: 'absent' }, admin, 404);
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
  const totals = async () => JSON.parse(await team.hookTotals());
  assert.deepEqual((await totals()).streaks[back.id], [2, 'Stopped']);
  await call('bikes/webhook.delete', { webhook_id: back.id, sure: true });
  assert.equal((await totals()).streaks[back.id], undefined);
  assert.equal((await totals()).counts[back.id], undefined);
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

async function channelGuards(_, mf) {
  const { server, call, create, team } = await fixture(mf);
  await server.seed();
  await create('harbour');
  const ws = team(1);
  await ws.seed();
  await call('invite.join', link, member);
  await call('harbour/channel.create', { name: 'boats', kind: 'public' });
  const boats = { channel: 'boats' };
  await call('harbour/channel.join', boats, member);
  await ws.forgetWake();
  await ws.alarmFault('fail');
  const preview = await call('harbour/channel.archive', boats, admin, 400);
  assert.equal(preview.error.field, 'sure');
  assert.equal(await ws.alarmWriteCount(), 0);
  const leave = status => call('harbour/channel.remove_member', { ...boats, user: 'ben' }, member, status);
  await leave(503);
  assert.equal(await ws.alarmWriteCount(), 1);
  await ws.alarmFault(null);
  assert.equal((await call('harbour/channel.show', boats)).member_count, 2);
  await leave(200);
  assert.equal((await call('harbour/channel.show', boats)).member_count, 1);
  assert.ok(await ws.transferWake());
  console.log('PASS: no prearm on channel previews, direct session self-removal needs the event guard');
}

export async function deliveryRouting(run) {
  let pushKey;
  const now = Math.floor(Date.now() / minute) * minute + 86_400_000;
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    await create('harbour');
    await create('bikes');
    await team(1).seed();
    await call('invite.join', link, member);
    await webhookOperations(call, team(1));
    pushKey = await pushOperations(call, team(1));
    await team(2).seed();
    await call('invite.join', { url: link.url.replace('/harbour/', '/bikes/') }, session('cal'));
    await startCounts(call, team(2), now);
    const delivered = await reader(call);
    assert.equal(delivered.last_hour, 3);
    assert.equal((await server.remove('bikes'))[0], 200);
    await call('bikes/webhook.list', {}, admin, 404);
    await call('workspace.restore', { address: 'bikes' });
    assert.deepEqual(await reader(call), delivered);
  });
  await run(async (_, mf) => {
    const { server, call, team } = await fixture(mf);
    await finishCounts(call, team(2), now);
    assert.deepEqual(await call('harbour/push.key', {}), pushKey);
    assert.deepEqual(await team(1).pushes(), [[2, 1, 0], [3, 2, 1], [4, 2, 1]]);
    assert.equal((await server.remove('harbour'))[0], 200);
    await call('workspace.restore', { address: 'harbour' });
    assert.deepEqual(await call('harbour/push.key', {}, member), pushKey);
    await team(1).deactivate();
    await call('harbour/push.key', {}, member, 404);
    await call('harbour/push.unsubscribe', {}, member, 404);
    await team(1).breakPushKey();
    const broken = await call('harbour/push.key', {}, admin, 500);
    assert.equal(broken.error.code, 'internal');
    assert.doesNotMatch(JSON.stringify(broken), /push_key|not-a-key|AAAA|private/);
  });
}

async function history(call, bot) {
  const list = (options, who, status) => call('harbour/message.list', { ...general, ...options }, who, status);
  const search = (options, who, status) => call('harbour/message.search', { query: 'harb', ...options }, who, status);
  const show = (message_id, who, status) => call('harbour/message.show', { message_id }, who, status);
  const ids = page => page.items.map(m => m.id);
  assert.deepEqual(ids(await list({})), [1, 4]);
  const replies = await list({ thread_id: 3 }, workspaceToken);
  assert.deepEqual(ids(replies), [3]);
  assert.deepEqual(replies.root, await show(1));
  assert.equal((await show(2, workspaceToken)).text, 'Harbour plans');
  const first = await search({ limit: 2 }, workspaceToken);
  assert.deepEqual(ids(first), [4, 3]);
  assert.equal(first.next_cursor, '3');
  assert.deepEqual(ids(await search({ cursor: first.next_cursor })), [2, 1]);
  assert.deepEqual(ids(await search({ query: '"harbour pilot"', author: 2, from: 92, to: 93 })), [3]);
  for (const who of [member, bot]) {
    assert.deepEqual(await show(2, who, 404), await show(999, who, 404));
    await list({ channel: 'plans' }, who, 404);
    await list({ thread_id: 2 }, who, 404);
    await search({ channel: 'plans' }, who, 404);
    assert.deepEqual(ids(await search({}, who)), [4, 3, 1]);
  }
  await call('harbour/channel.mark_read', general, workspaceToken, 403);
  await call('harbour/channel.set_notify', { ...general, notify: 'all' }, workspaceToken, 403);
  assert.deepEqual((await call('harbour/channel.list', {}, workspaceToken)).items.map(c => c.name), ['general', 'plans']);
  await call('harbour/channel.create', { name: 'no' }, workspaceToken, 403);
  await call('harbour/dm.open', { users: [2] }, workspaceToken, 403);
  await call('harbour/message.send', { ...general, text: 'No' }, workspaceToken, 403);
  await call('harbour/message.edit', { message_id: 1, text: 'Change' }, workspaceToken, 403);
  await call('harbour/message.react', { message_id: 1, emoji: '🎉' }, workspaceToken, 403);
  await list({}, {}, 401);
  await list({ before: 1, after: 2 }, member, 400);
  await search({ cursor: '0' }, member, 400);
  assert.equal((await search({ from: '4294967295-01-01' }, member, 400)).error.field, 'from');
  const low = JSON.rawJSON('-9223372036854775808'), high = JSON.rawJSON('9223372036854775807');
  for (const id of [low, high]) {
    await show(id, member, 404);
    await list({ channel: id }, member, 404);
    await list({ channel: id.rawJSON }, member, 404);
    await list({ thread_id: id }, member, 404);
    await search({ author: id }, member, 404);
  }
  assert.deepEqual(ids(await list({ before: high })), [1, 4]);
  assert.deepEqual(ids(await list({ after: low })), [1, 4]);
  assert.equal((await list({ after: high })).has_older, true);
  assert.equal((await list({ before: low })).has_newer, true);
  assert.deepEqual(ids(await list({ around: high })), [1, 4]);
  assert.deepEqual(ids(await search({ cursor: high.rawJSON, from: low, to: high })), [4, 3, 2, 1]);
}

async function reading(mf, call) {
  const chat = (op, body, who = member, status) => call(`harbour/channel.${op}`, body, who, status);
  const first = await chat('list', { limit: 1 });
  assert.deepEqual(first.items.map(c => c.name), ['general']);
  assert.equal(first.next_cursor, '1');
  assert.deepEqual((await chat('list', { cursor: first.next_cursor })).items.map(c => c.name), ['plans']);
  assert.equal((await chat('list', {}, admin)).count, 1);
  const members = await chat('list_members', { ...general, limit: 1 });
  assert.equal(members.items[0].user_id, 1);
  const rest = await chat('list_members', { ...general, cursor: members.next_cursor });
  assert.deepEqual(rest.items.map(m => m.user_id), [2]);
  for (const [op, body] of [['list', {}], ['list_members', general]]) {
    assert.equal((await chat(op, { ...body, cursor: '9223372036854775807' })).count, 0);
    await chat(op, { ...body, cursor: '-1' }, member, 400);
  }
  for (const op of ['list_members', 'mark_read', 'set_notify']) {
    await chat(op, { channel: 'plans', ...(op === 'set_notify' ? { notify: 'none' } : {}) }, admin, 404);
  }
  // The missing message and the one in a private channel are indistinguishable to the outsider.
  const wrong = { ...general, message_id: 2 };
  await chat('mark_read', wrong, member, 400);
  assert.deepEqual(await chat('mark_read', wrong, admin, 404),
    await chat('mark_read', { ...general, message_id: JSON.rawJSON('9223372036854775807') }, admin, 404));
  const { seq } = await call('harbour/client.boot', {}, member);
  const reader = await openSocket(mf, `${site}/harbour/api/v1/events?since=${seq}`, member);
  const next = async () => JSON.parse((await reader.next()).data);
  assert.equal((await next()).type, 'presence');
  assert.equal((await next()).seq, seq);
  const moved = await chat('mark_read', general);
  assert.equal(moved.last_read_id, 4);
  assert.deepEqual(await chat('mark_read', { ...general, message_id: 1 }), moved);
  const quiet = { ...general, notify: 'none' };
  const changed = await chat('set_notify', quiet);
  assert.equal(changed.notify, 'none');
  assert.deepEqual(await chat('set_notify', quiet), changed);
  const updates = await call('harbour/event.list', { since: seq }, member);
  assert.deepEqual(updates.items.map(e => e.type), ['read.updated', 'notify.updated']);
  assert.deepEqual(updates.items.map(e => e.data.membership), [moved, changed]);
  for (const item of updates.items) assert.deepEqual(await next(), item);
  reader.socket.close();
  const outsider = await call('harbour/event.list', { since: seq }, admin);
  assert.deepEqual([outsider.count, outsider.seq], [0, updates.seq]);
  await mf.unsafeEvictDurableObject('check', 'CheckWorkspace', { name: '1' });
  const boot = await call('harbour/client.boot', {}, member);
  assert.equal(boot.seq, updates.seq);
  assert.deepEqual(boot.channels[0].me, changed);
  console.log('PASS: channel and member pages, private read and notification events, replay and fresh boot agree');
}

async function users(call) {
  const list = (body, who, status) => call('harbour/user.list', body, who, status);
  const show = (user, who, status) => call('harbour/user.show', { user }, who, status);
  const first = await list({ limit: 2 }, workspaceToken);
  assert.deepEqual(first.items.map(u => u.handle), ['ana', 'ben']);
  assert.equal(first.next_cursor, '2');
  assert.deepEqual(await show('@BEN', workspaceToken), first.items[1]);
  assert.deepEqual(await show('2', member), first.items[1]);
  const last = await list({ cursor: first.next_cursor }, member);
  assert.deepEqual(last.items, [await show(3, member)]);
  assert.equal(last.items[0].kind, 'bot');
  assert.equal(last.next_cursor, null);
  assert.equal((await list({ cursor: '9223372036854775807' })).count, 0);
  for (const cursor of ['-1', '0', '9223372036854775808']) {
    assert.equal((await list({ cursor }, member, 400)).error.field, 'cursor');
  }
  for (const id of ['-9223372036854775808', '9223372036854775807']) {
    await show(JSON.rawJSON(id), member, 404);
    await show(id, member, 404);
  }
  await list({}, {}, 401);
  await show(1, serverToken, 401);
  assert.equal((await call('bikes/user.show', { user: 2 })).handle, 'cal-new');
  await call('bikes/user.list', {}, member, 404);
  console.log('PASS: user pages include bots, exact cursors, handle and id lookups stay in the workspace');
}

async function channelUpdates(mf, call, team) {
  const token = await team.seedChannels();
  const manager = { authorization: 'Bearer moot_not-a-real-manager-token' };
  const writer = { authorization: 'Bearer moot_not-a-real-presence-token' };
  const chat = (op, body, who = member, status) => call(`harbour/channel.${op}`, body, who, status);
  const boats = { channel: 'boats' };
  const { seq } = await call('harbour/client.boot', {}, member);
  for (const op of ['update', 'join', 'unarchive']) {
    const hidden = await chat(op, { channel: 'plans' }, admin, 404);
    for (const id of ['-9223372036854775808', '9223372036854775807']) {
      assert.deepEqual(await chat(op, { channel: JSON.rawJSON(id) }, admin, 404), hidden);
    }
  }
  await chat('update', { channel: 4, name: 'notes' }, member, 400); // DM
  await chat('update', { ...boats, topic: 'Closed' }, admin, 409);
  await chat('join', boats, member, 409);
  await chat('join', boats, admin, 409); // already in, but archived
  await chat('unarchive', boats, member, 403);
  await chat('unarchive', boats, writer, 403);
  assert.ok((await chat('show', boats)).archived_at);
  for (const name of ['plans', 'boats']) {
    assert.equal((await chat('update', { ...general, name }, admin, 409)).error.field, 'name');
  }
  assert.equal((await chat('update', { ...general, name: '123' }, member, 400)).error.field, 'name');
  assert.equal((await chat('update', { ...general, topic: 'é'.repeat(301) }, member, 400)).error.field, 'topic');
  const reader = await openSocket(mf, `${site}/harbour/api/v1/events?since=${seq}`, admin);
  const next = async () => JSON.parse((await reader.next()).data);
  assert.equal((await next()).type, 'presence');
  assert.equal((await next()).seq, seq);
  await team.failNextAction();
  await chat('unarchive', boats, manager, 500);
  assert.ok((await chat('show', boats)).archived_at);
  assert.deepEqual(await team.channelActions(), []);
  assert.equal((await call('harbour/client.boot', {})).seq, seq);
  const opened = await chat('unarchive', boats, manager);
  assert.equal(opened.archived_at, null);
  assert.deepEqual(await chat('unarchive', boats, admin), opened);
  await chat('update', { ...boats, topic: 'Not joined' }, member, 403);
  const joined = await chat('join', boats);
  assert.equal(joined.me.last_read_id, 5);
  assert.equal(joined.me.unread_count, 0);
  assert.deepEqual(await chat('join', boats), joined);
  const privateRoom = await chat('update', { channel: 'plans', topic: 'Only us' });
  const change = { channel: 3, name: ' #New  Boats ', topic: ' Harbour\n trips ' };
  const updated = await chat('update', change, writer);
  assert.deepEqual([updated.name, updated.topic], ['new-boats', 'Harbour trips']);
  assert.deepEqual(await chat('update', change, writer), updated);
  const replay = who => call('harbour/event.list', { since: seq }, who);
  const mine = await replay(member);
  assert.deepEqual(mine.items.map(e => e.type),
    ['channel.unarchived', 'member.joined', 'read.updated', 'channel.updated', 'channel.updated']);
  assert.deepEqual(mine.items[2].data.membership, joined.me);
  assert.equal(mine.items[3].data.channel.topic, privateRoom.topic);
  const shared = await replay(admin);
  assert.deepEqual(shared.items, [mine.items[0], mine.items[1], mine.items[4]]);
  const { channel, user_id, by_user_id } = shared.items[1].data;
  assert.deepEqual([channel.member_count, user_id, by_user_id], [2, 2, 2]);
  for (const item of shared.items) {
    assert.equal(item.data.channel.me, undefined);
    assert.deepEqual(await next(), item);
  }
  reader.socket.close();
  assert.deepEqual(await team.channelActions(), [{ time: mine.items[0].at, by_id: 1, key: 'token', token_id: token,
    asked_by: null, op: 'channel.unarchive', on: 'channel', target_id: 3, channel_id: 3 }]);
  const boot = await call('harbour/client.boot', {}, member);
  assert.deepEqual(boot.channels.find(c => c.id === 3), { ...updated, me: joined.me });
  await call('bikes/channel.show', { channel: updated.name }, admin, 404);
  console.log('PASS: private updates, archive checks, action rollback and attribution, join read position, retries and live events');
}

async function sending(mf, call, server) {
  const writer = { authorization: 'Bearer moot_not-a-real-presence-token' };
  const create = (name, who, status) => call('harbour/channel.create', { name, kind: 'private' }, who, status);
  const open = (users, who, status) => call('harbour/dm.open', { users }, who, status);
  const send = (body, who, status) => call('harbour/message.send', body, who, status);
  const seq = async () => (await call('harbour/event.list', {})).seq;
  const events = async (since, who) => (await call('harbour/event.list', { since }, who)).items;
  const high = JSON.rawJSON('9223372036854775807');
  await open([], admin, 400);
  await open([high], admin, 404);
  await open(Array(9).fill(1), admin, 400);
  await create('123', writer, 400);
  const start = await seq();
  const room = await create(' #Private Sea ', writer);
  assert.deepEqual([room.name, room.kind, room.member_count], ['private-sea', 'private', 1]);
  assert.equal(room.me.channel_id, room.id);
  await create(room.name, admin, 409);
  const secret = { channel: room.id, text: 'Our new route', nonce: 'one' };
  await send(secret, {}, 401);
  await send(secret, member, 404);
  const saved = await send(secret, writer);
  assert.deepEqual((await events(start)).map(e => e.type), ['channel.created', 'member.joined', 'read.updated', 'message.created']);
  assert.deepEqual(await events(start, member), []);
  assert.equal((await call('harbour/message.search', { query: 'route' }, member)).count, 0);
  assert.deepEqual(await send(secret), saved);
  await send({ ...secret, text: 'Another route' }, writer, 409);
  const before = await seq();
  const note = { channel: '@ben', text: 'See @ben', nonce: 'second', file_ids: [2, 1] };
  await send({ ...note, nonce: 'one' }, writer, 409);
  await send({ ...note, thread_id: saved.id }, admin, 404);
  for (const id of [3, high]) {
    assert.equal((await send({ ...note, file_ids: [1, id] }, writer, 404)).error.field, 'file_ids');
  }
  assert.equal(await seq(), before);
  const reader = await openSocket(mf, `${site}/harbour/api/v1/events?since=${before}`, member);
  const next = async () => JSON.parse((await reader.next()).data);
  assert.equal((await next()).type, 'presence');
  assert.equal((await next()).seq, before);
  await server.faultAt('after Call');
  await send(note, writer, 503);
  await server.faultAt(null);
  const received = await events(before, member);
  assert.deepEqual(received.map(e => e.type), ['channel.created', 'read.updated', 'message.created']);
  for (const event of received) assert.deepEqual(await next(), event);
  reader.socket.close();
  const [first, retry] = await Promise.all([send(note, writer), send(note)]);
  assert.deepEqual(retry, first);
  assert.deepEqual(first.files.map(f => f.id), [2, 1]);
  assert.deepEqual(first.for_user_ids, [2]);
  assert.deepEqual(received[2].data.message, first);
  assert.deepEqual(await events(before, member), received);
  assert.equal((await open(['ana', 2, 'ben'], member)).id, first.channel_id);
  assert.equal((await open(['@ben'], writer)).id, first.channel_id);
  const reply = { channel: first.channel_id, text: 'Yes', thread_id: first.id, nonce: 'reply' };
  const second = await send(reply, member);
  assert.equal(second.thread_id, first.id);
  assert.deepEqual(await send({ ...reply, thread_id: second.id }, member), second);
  await send({ ...note, nonce: 'again' }, writer, 404); // files already attached
  const end = await seq();
  const current = await call('harbour/message.show', { message_id: first.id });
  assert.equal(current.reply_count, 1);
  await mf.unsafeEvictDurableObject('check', 'CheckWorkspace', { name: '1' });
  assert.deepEqual(await send(note), current);
  assert.equal(await seq(), end);
  // One private channel and one DM. Leave one place, as in the native maker test.
  for (let i = 0; i < 27; i++) await create(`trip-${i}`, writer);
  await send({ channel: '@helper', text: 'First', file_ids: [high] }, admin, 404);
  const last = await send({ channel: '@helper', text: 'First' }, writer);
  await create('full', admin, 429);
  await open([1], writer, 429);
  const again = { channel: '@ana', text: 'First' };
  const full = await seq();
  await send({ ...again, nonce: 'one' }, writer, 409);
  await send({ ...again, thread_id: first.id }, admin, 404);
  await send({ ...again, file_ids: [3] }, writer, 404);
  await send(again, admin, 429);
  assert.equal(await seq(), full);
  assert.equal((await open(['helper'])).id, last.channel_id);
  assert.deepEqual(await send(note, writer), current);
  await create('another-user', member);
  console.log('PASS: shared creation allowance, private channels, first DM rollback, attachments, one live send and thread retries across eviction');
}

async function invitations(call, server, team) {
  const cal = session('cal'); // server admin, ordinary member in bikes
  const manager = { authorization: 'Bearer moot_not-a-real-invite-manager-token' };
  const writer = { authorization: 'Bearer moot_not-a-real-presence-token' };
  const list = (who, status) => call('bikes/invite.list', {}, who, status);
  const revoke = (invite_id, who, status, sure) => call('bikes/invite.revoke', { invite_id, sure }, who, status);
  const url = id => ({ url: `${site}/bikes/invite#not-a-real-invite-${id}` });
  const { token, created_at, expires_at } = await team.seedInvites();
  const boot = await call('bikes/client.boot', {}, cal);
  const page = (...ids) => ({ count: ids.length, limit: 100, truncated: false, next_cursor: null,
    items: ids.map(id => ({ id, created_at, expires_at, created_by: id === 2 ? 1 : 2, max_uses: 3, uses: 1 })) });
  assert.deepEqual(await list(), page(7, 6, 3, 2));
  assert.deepEqual(await list(manager), page(7, 6, 3, 2));
  assert.deepEqual(await list(cal), page(7, 6, 3));
  for (const who of [workspaceToken, writer]) {
    assert.deepEqual(await list(who), page(2));
    await revoke(2, who, 403, true);
  }
  await list(serverToken, 401);
  await list(member, 404);
  await call('harbour/invite.list', {}, manager, 401);
  await call('bikes/invite.list', { created_by: 1 }, cal, 400);
  await call('bikes/invite.create', { sure: true }, admin, 400);
  await call('bikes/invite.revoke', { invite_id: 3, checked: { sure: true } }, cal, 400);
  await revoke('3', cal, 400, true);
  await revoke(3, cal, 400, 'true');
  const hidden = await revoke(2, cal, 404);
  assert.equal(hidden.error.message, 'That invite doesn’t exist.');
  for (const id of [1, 2, 99, JSON.rawJSON('-9223372036854775808'), JSON.rawJSON('9223372036854775807')]) {
    assert.deepEqual(await revoke(id, cal, 404, true), hidden);
  }
  const { error } = await revoke(3, cal, 400);
  assert.equal(error.field, 'sure');
  assert.deepEqual(error.about.input, { invite_id: 3 });
  assert.equal(error.about.workspace, 'Team bikes');
  assert.match(error.about.lines[0], /^made by @cal, 1 of 3 used, works until \d+ [a-z]+( \d+)?$/i);
  assert.doesNotMatch(JSON.stringify(error), /not-a-real|invite#|hash/i);
  await server.faultAt('after Commit');
  await revoke(3, cal, 503, true);
  await server.faultAt(null);
  assert.deepEqual(await revoke(3, cal), {});
  assert.deepEqual(await list(cal), page(7, 6));
  assert.equal((await call('invite.show', url(3), {}, 410)).error.message, 'This invite was cancelled.');
  const gone = await call('invite.join', url(3), member, 410);
  assert.doesNotMatch(JSON.stringify(gone), /not-a-real|invite#|hash/i);
  assert.equal((await call('invite.join', url(3), cal)).address, 'bikes');
  await list(member, 404);

  await server.faultAt('use before commit');
  const changed = await revoke(2, admin, 409, true);
  assert.equal(changed.error.message, 'This changed since you looked. Look again.');
  await server.faultAt(null);
  assert.equal((await list(workspaceToken)).items[0].uses, 2);
  const before = await server.allowances(true);
  await revoke(6, admin, 400);
  for (const id of [1, 3, 4, 5]) assert.deepEqual(await revoke(id), {});
  assert.equal((await call('invite.show', url(4), {}, 410)).error.message, 'This invite has expired.');
  const asked = await server.allowances(false);
  assert.equal(asked.session_destroys, before.session_destroys);
  assert.deepEqual(await revoke(6, admin, 200, true), {});
  const after = await server.allowances(false);
  assert.equal(after.session - asked.session, 50);
  assert.equal(after.session_destroys - asked.session_destroys, 10_000);
  await revoke(7, admin, 429, true);
  assert.deepEqual(await revoke(6, admin, 200, true), {});
  await revoke(7, manager, 400);
  assert.equal(await team.managerDeadline(), null);
  await team.failNextAction();
  await revoke(7, manager, 500, true);
  assert.deepEqual(await list(cal), page(7));
  const deadline = await team.managerDeadline();
  assert.ok(deadline);
  assert.deepEqual(await revoke(7, manager, 200, true), {});
  assert.deepEqual(await revoke(7, manager, 200, true), {});
  assert.equal(await team.managerDeadline(), deadline + 10_000);
  assert.deepEqual(await list(cal), page());
  assert.deepEqual((await team.channelActions()).map(({ time, ...action }) => action), [
    { by_id: 2, key: 'session', token_id: null, asked_by: null, op: 'invite.revoke', on: 'invite', target_id: 3, channel_id: null },
    { by_id: 1, key: 'session', token_id: null, asked_by: null, op: 'invite.revoke', on: 'invite', target_id: 6, channel_id: null },
    { by_id: 1, key: 'token', token_id: token, asked_by: null, op: 'invite.revoke', on: 'invite', target_id: 7, channel_id: null },
  ]);
  assert.deepEqual(await call('bikes/client.boot', {}, cal), boot);
  assert.deepEqual((await call('bikes/event.list', { since: boot.seq }, cal)).items, []);
  console.log('PASS: invite visibility, fixed previews, atomic cancellation, lost replies, per-key charges and no leaked links');
}

async function revokeTokens(call, server, team) {
  const ids = await team.seedRevocations();
  const cal = session('cal');
  const manager = { authorization: 'Bearer moot_not-a-real-invite-manager-token' };
  const bot = { authorization: 'Bearer moot_not-a-real-bot-token' };
  const spare = { authorization: 'Bearer moot_not-a-real-spare-token' };
  const writer = { authorization: 'Bearer moot_not-a-real-presence-token' };
  const revoke = (who, token_id, status, sure = true) => call('bikes/token.revoke', { token_id, sure }, who, status);
  const ask = async (who, id) => {
    const { error } = await revoke(who, id, 400, false);
    assert.equal(error.field, 'sure');
    assert.equal(error.about.workspace, 'Team bikes');
    assert.doesNotMatch(JSON.stringify(error), /not-a-real|hash/i);
    return error.about;
  };
  const boot = await call('bikes/client.boot', {});
  await revoke(serverToken, 1, 401);
  await revoke({}, 1, 401);
  await revoke(member, 1, 404);
  assert.equal((await revoke(admin, undefined, 400)).error.field, 'token_id');
  await revoke(admin, '1', 400);
  await revoke(admin, ids.writer, 400, 'true');
  const hidden = await revoke(admin, ids.cal, 404);
  assert.equal(hidden.error.message, 'That token doesn’t exist.');
  for (const id of [999, JSON.rawJSON('-9223372036854775808'), JSON.rawJSON('9223372036854775807')]) {
    assert.deepEqual(await revoke(admin, id, 404), hidden);
  }
  for (const id of [ids.manager, ids.bot, 999]) assert.deepEqual(await revoke(cal, id, 404), hidden);
  for (const who of [workspaceToken, writer, bot]) await revoke(who, ids.helper, 403);
  // The token of the owner may take away a bot's, never another person's. The
  // private commit must not spend a second ordinary or destructive allowance.
  const before = await team.tokenAllowances(ids.manager, true);
  assert.deepEqual(await revoke(manager, ids.cal, 404), hidden);
  const askBot = await ask(manager, ids.bot);
  assert.deepEqual(askBot.lines, ['“bot”, of @helper, never used']);
  assert.deepEqual(askBot.input, { token_id: ids.bot });
  const asked = await team.tokenAllowances(ids.manager, false);
  assert.equal(asked.token_destroys, before.token_destroys);
  assert.deepEqual(await revoke(manager, ids.bot), {});
  const after = await team.tokenAllowances(ids.manager, false);
  assert.equal(after.token - asked.token, 50);
  assert.equal(after.token_destroys - asked.token_destroys, 10_000);
  await revoke(manager, ids.helper, 429);
  await revoke(bot, undefined, 401);
  assert.deepEqual(await revoke(manager, ids.bot, 404), hidden);
  await team.tokenAllowances(ids.manager, true);
  await server.faultAt('expire manage');
  const expired = await revoke(manager, ids.helper, 403);
  await server.faultAt(null);
  assert.equal(await server.lastLookup(), '2:Commit'); // refusal, not an uncertain reply
  assert.equal(expired.error.open_url, `${site}/bikes/settings/tokens`);
  assert.deepEqual(expired, await revoke(manager, ids.helper, 403));
  await revoke(manager, ids.writer, 403);
  // A changed timestamp matters even when the displayed age stays the same.
  await team.useHelperToken(60_000);
  const first = await ask(admin, ids.helper);
  assert.deepEqual(first.lines, ['“helper”, of @helper, last used in the last hour']);
  await server.allowances(true);
  await server.faultAt('use token');
  const changed = await revoke(admin, ids.helper, 409);
  await server.faultAt(null);
  assert.equal(changed.error.message, 'This changed since you looked. Look again.');
  assert.deepEqual(await ask(admin, ids.helper), first);
  const allowance = await server.allowances(true);
  await ask(admin, ids.helper);
  await team.failNextAction();
  await revoke(admin, ids.helper, 500);
  assert.equal((await server.allowances(false)).session_destroys, allowance.session_destroys + 10_000);
  await ask(admin, ids.helper);
  await revoke(admin, ids.helper, 429);
  await server.expireRequests();
  assert.deepEqual(await revoke(admin, ids.helper), {});
  // A token that expires after preview must neither revoke itself nor be revived by a late touch.
  const idle = { authorization: 'Bearer moot_not-a-real-cal-token' };
  await server.faultAt('expire token');
  await revoke(idle, undefined, 401);
  await server.faultAt(null);
  await call('bikes/client.boot', {}, idle, 401);
  assert.deepEqual((await ask(cal, ids.cal)).lines, ['“cal”, of @cal, last used 90 days ago']);
  assert.deepEqual(await revoke(cal, ids.cal), {});
  const own = await ask(spare);
  assert.deepEqual(own.input, { token_id: ids.spare });
  assert.deepEqual(own.lines, ['“spare”, of @helper, never used', 'This is the one that you are using.']);
  assert.equal((await ask(spare)).lines[0], '“spare”, of @helper, last used in the last hour');
  assert.deepEqual(await revoke(spare), {});
  assert.deepEqual(await revoke(workspaceToken, ids.check), {});
  assert.deepEqual(await revoke(writer), {});
  await team.tokenAllowances(ids.manager, true);
  assert.deepEqual(await revoke(manager), {}); // even after manage ended
  for (const who of [spare, workspaceToken, writer, manager]) await call('bikes/client.boot', {}, who, 401);
  // Own tokens are private. Only the two committed admin actions on a bot appear.
  assert.deepEqual(await team.tokenActions(), [
    { by_id: 1, key: 'token', token_id: ids.manager, asked_by: null, on: 'token', target_id: ids.bot, owner_id: 3 },
    { by_id: 1, key: 'session', token_id: null, asked_by: null, on: 'token', target_id: ids.helper, owner_id: 3 },
  ]);
  assert.deepEqual(await call('bikes/client.boot', {}), boot);
  assert.deepEqual((await call('bikes/event.list', { since: boot.seq })).items, []);
  console.log('PASS: token self-revoke, hidden targets, changed rights, single charges, rollback and private audit');
}

const directoryToken = name => ({ authorization: `Bearer moot_not-a-real-directory-${name}` });

async function directoryOps(mf, call, server, team) {
  const ids = await team.seedDirectory();
  const cal = session('cal'), reader = directoryToken('reader'), manager = directoryToken('manager');
  const helper = directoryToken('helper');
  const list = (who, user, status) => call('bikes/token.list', { user }, who, status);
  const rename = (name, who, status) => call('bikes/workspace.update', { name }, who, status);
  const bot = (handle, who, status) => call('bikes/user.create_bot', { name: '  Stock   bot ', handle }, who, status);
  const copy = async () => (await call('workspace.list', {})).items.find(w => w.id === 2).name;
  const mine = async () => (await call('account.show', {}, cal)).workspaces[0].name;
  const boot = () => call('bikes/client.boot', {}, cal);
  for (const [who, status] of [[{}, 401], [serverToken, 401], [member, 404]]) {
    await list(who, false, status);
    await rename(false, who, status);
    await bot(false, who, status);
  }
  for (const who of [cal, reader, helper]) {
    await rename(false, who, 403);
    await bot(false, who, 403);
  }
  await list(reader, false, 400);
  const first = await list(reader, '@ANA');
  assert.deepEqual(first.items.map(t => [t.id, t.current, t.last_used_at, t.last_hour]),
    [[ids.reader, true, null, 4], [ids.manager, false, null, 0]]);
  assert.deepEqual({ ...first, items: [] }, { count: 2, limit: 50, truncated: false, next_cursor: null, items: [] });
  assert.doesNotMatch(JSON.stringify(first), /not-a-real|hash|secret/i);
  assert.ok((await list(admin)).items[0].last_used_at);
  assert.deepEqual((await list(cal)).items.map(t => [t.id, t.current]), [[ids.cal, false]]);
  await list(cal, 1, 403);
  await list(cal, 3, 403);
  await list(reader, 3, 403); // a read token does not have its owner's admin rights
  await list(admin, 2, 403);
  await list(admin, JSON.rawJSON('9223372036854775807'), 404);
  await list(directoryToken('idle'), undefined, 401);
  assert.deepEqual((await list(manager, '@HELPER')).items.map(t => [t.id, t.current, t.last_hour]),
    [[ids.helper, false, 2]]);
  assert.equal((await list(helper)).items[0].current, true);
  const saved = await team.calls(3);
  assert.doesNotMatch(saved, /not-a-real|helper|secret|hash|Bearer/);
  assert.equal(JSON.parse(saved).tokens[ids.helper].each.length, 60);
  await team.calls(3, 'old');
  assert.equal((await list(admin, 3)).items[0].last_hour, 0);
  await list(helper);
  await team.calls(3, 'full');
  assert.equal((await list(helper)).items[0].last_hour, 1);
  assert.deepEqual(Object.keys(JSON.parse(await team.calls(3)).tokens), [String(ids.helper)]);
  await team.calls(3, 'wrong owner');
  assert.equal((await list(admin, 3)).items[0].last_hour, 0);
  await team.primeAllowance('token', ids.helper, 30_000);
  await list(helper, undefined, 429);
  assert.equal((await list(admin, 3)).items[0].last_hour, 0);
  await team.primeAllowance('token', ids.helper, 0);
  await list(helper);
  await team.calls(3, 'fail removal');
  await call('bikes/token.revoke', { sure: true }, helper);
  assert.ok(JSON.parse(await team.calls(3)).tokens[ids.helper]);
  assert.equal((await list(admin, 3)).count, 0);
  assert.equal(await team.calls(3), undefined);
  await list(directoryToken('cal'));
  await team.expireToken();
  assert.ok(JSON.parse(await team.calls(2)).tokens[ids.cal]);
  assert.equal((await list(cal)).count, 0);
  assert.equal(await team.calls(2), undefined);

  const before = await boot();
  const socket = await openSocket(mf, `${site}/bikes/api/v1/events?since=${before.seq}`, reader);
  const next = async () => JSON.parse((await socket.next()).data);
  assert.equal((await next()).type, 'presence');
  assert.equal((await next()).seq, before.seq);
  assert.equal((await rename('  ', admin, 400)).error.field, 'name');
  await call('bikes/workspace.update', { name: 'Mine', pending: {} }, admin, 400);
  await call('bikes/user.create_bot', { handle: 'stock', name: 'Stock', of_an_account: false }, admin, 400);
  await server.socketFixture('extra session');
  await server.faultAt('expire after preview');
  await bot('stock', session('extra'), 401);
  await server.faultAt(null);
  await server.socketFixture('end extra');
  await team.failNextAction();
  await rename('Rolled back', admin, 500);
  assert.deepEqual((await boot()).workspace, before.workspace);
  assert.equal(await server.runRepair(), true);
  await server.disarm();
  const allowance = await team.tokenAllowances(ids.manager, true);
  const renamed = await rename('  Harbour \t Bikes\u200b ', manager);
  assert.deepEqual(renamed, { ...before.workspace, name: 'Harbour Bikes' });
  assert.equal((await team.tokenAllowances(ids.manager, false)).token - allowance.token, 50);
  assert.equal(await copy(), renamed.name);
  assert.equal(await mine(), renamed.name);
  assert.equal((await server.info('bikes')).dirty, 0);
  assert.deepEqual(await rename(renamed.name), renamed);
  assert.equal((await boot()).seq, before.seq + 1);
  await server.pendingHandle();
  const maker = await team.primeAllowance('makes', 1, 29 * 60_000);
  assert.equal((await bot('channel', admin, 400)).error.field, 'handle');
  for (const handle of ['ana', 'cal', ' CAL-NEW ', '@Ben', 'retained', 'helper']) {
    const { error } = await bot(handle, manager, 409);
    assert.deepEqual([error.message, error.field], ['That handle is taken.', 'handle']);
  }
  await team.failNextAction();
  await bot('stock', admin, 500);
  assert.equal((await team.tokenAllowances(1, false)).makes, maker);
  const made = await bot(' @STOCK ', manager);
  assert.deepEqual([made.handle, made.name, made.role, made.kind], ['stock', 'Stock bot', 'member', 'bot']);
  assert.equal((await team.tokenAllowances(1, false)).makes, maker + 60_000);
  await bot('stock', admin, 409);
  await bot('ben', admin, 409);
  await bot('another', admin, 429);
  assert.equal((await list(admin, made.id)).count, 0);
  const changed = await rename('Workshop');
  assert.equal(await copy(), changed.name);
  assert.equal((await server.info('bikes')).dirty, 1); // the pending account handle still needs repair
  assert.equal((await boot()).users[1].handle, 'cal');
  assert.equal(await server.runRepair(), true);
  const repaired = await boot();
  assert.equal(repaired.users[1].handle, 'cal-new');
  assert.deepEqual(repaired.users.at(-1), made);
  assert.deepEqual(repaired.workspace, changed);
  const replay = await call('bikes/event.list', { since: before.seq }, cal);
  assert.deepEqual(replay.items.map(e => e.type), ['workspace.updated', 'user.created', 'workspace.updated', 'user.updated']);
  assert.deepEqual(replay.items.slice(0, 3).map(e => e.data), [{ workspace: renamed }, { user: made }, { workspace: changed }]);
  for (const item of replay.items) assert.deepEqual(await next(), item);
  socket.socket.close();
  assert.equal((await list(admin)).items[0].last_hour, 6); // five calls and one open, not socket rechecks
  const actions = (await team.channelActions()).filter(a => ['workspace.update', 'user.create_bot'].includes(a.op));
  assert.deepEqual(actions.map(a => [a.op, a.by_id, a.key, a.token_id, a.on, a.target_id]), [
    ['workspace.update', 1, 'token', ids.manager, 'workspace', 2],
    ['user.create_bot', 1, 'token', ids.manager, 'user', made.id],
    ['workspace.update', 1, 'session', null, 'workspace', 2],
  ]);
  await server.faultAt('expire manage');
  const expired = await rename('Too late', manager, 403);
  await server.faultAt(null);
  assert.equal(expired.error.open_url, `${site}/bikes/settings/tokens`);
  assert.deepEqual(expired, await rename('Too late', manager, 403));
  assert.equal((await list(admin)).items[1].may, 'write');
  assert.equal(await server.runRepair(), true);
  const last = await team.primeAllowance('makes', 1, 29 * 60_000);
  const ordinary = await server.allowances(true);
  await server.faultAt('after Directory');
  await bot('runner', admin, 503);
  await server.faultAt(null);
  assert.equal((await server.allowances(false)).session - ordinary.session, 50);
  await bot('runner', admin, 409);
  assert.equal((await team.tokenAllowances(1, false)).makes, last + 60_000);
  const runner = (await boot()).users.at(-1);
  assert.equal(runner.handle, 'runner');
  const action = (await team.channelActions()).at(-1);
  assert.deepEqual([action.op, action.key, action.target_id], ['user.create_bot', 'session', runner.id]);
  assert.equal((await server.info('bikes')).memberships, 2);
  await server.failNameCopy();
  assert.equal((await rename('Confirmed')).name, 'Confirmed');
  assert.equal(await mine(), 'Confirmed');
  assert.equal(await copy(), changed.name);
  assert.equal((await server.info('bikes')).dirty, 1);
  assert.equal(await server.runRepair(), true);
  assert.equal(await copy(), 'Confirmed');
  await team.calls(1, 'fail removal');
  assert.deepEqual(await call('bikes/token.revoke', { sure: true }, manager), {});
  assert.ok(JSON.parse(await team.calls(1)).tokens[ids.manager]); // the statistics write failed, not the revoke
  assert.equal((await list(admin)).count, 1);
  assert.equal(JSON.parse(await team.calls(1)).tokens[ids.manager], undefined);
  await server.faultAt('after Directory');
  await rename('Final', admin, 503);
  await server.faultAt(null);
  assert.equal((await server.info('bikes')).dirty, 1);
  assert.equal(await copy(), 'Confirmed');
  assert.equal(await mine(), 'Final');
  assert.equal((await boot()).workspace.name, 'Final');
  console.log('PASS: token visibility, socket counts, bot handle reservations and maker order, rename audit, live replay and copy recovery');
}

async function confirming(mf, call, server, team) {
  const manager = { authorization: 'Bearer moot_not-a-real-manager-token' };
  const writer = { authorization: 'Bearer moot_not-a-real-presence-token' };
  const chat = (op, body, who, status) => call(`harbour/channel.${op}`, body, who, status);
  const ask = async (op, input, who) => {
    const { error } = await chat(op, input, who, 400);
    assert.equal(error.field, 'sure');
    assert.equal(error.message, `${error.about.action}? Nothing happened yet. Send sure when you mean it.`);
    assert.equal(error.about.workspace, 'Team harbour');
    return error.about;
  };
  const sea = { channel: 'private-sea' }, boats = { channel: 'new-boats' };
  const id = (await chat('show', sea)).id;
  for (const op of ['leave', 'archive', 'add_member', 'remove_member']) {
    const input = op.endsWith('_member') ? { user: 'ben' } : {};
    const hidden = await chat(op, { ...sea, ...input }, member, 404);
    assert.deepEqual(await chat(op, { channel: 999, ...input }, member, 404), hidden);
    await chat(op, { channel: 4, ...input }, member, 400); // DM
  }
  await chat('archive', general, admin, 409);
  await chat('leave', general, member, 409);
  await chat('remove_member', { ...general, user: 'ben' }, admin, 409);
  await chat('archive', boats, member, 403);
  await chat('remove_member', { ...boats, user: 'ana' }, member, 403);
  await chat('archive', { ...boats, checked: { sure: true } }, admin, 400);
  await chat('archive', { ...boats, sure: 'true' }, admin, 400);
  const add = { ...sea, user: '@Ben' };
  await chat('add_member', { ...add, sure: true }, writer, 403);
  const preview = await ask('add_member', add, manager);
  assert.deepEqual(preview.input, { channel: id, user: 2 });
  assert.deepEqual(preview.lines, ['@ben, into #private-sea. They can then read the one message in it.']);
  const yes = { ...preview.input, sure: true };
  assert.equal(await team.managerDeadline(), null);
  const joined = await chat('add_member', yes, manager);
  const deadline = await team.managerDeadline();
  assert.ok(deadline);
  assert.deepEqual(await chat('add_member', add, manager), joined);
  assert.equal(await team.managerDeadline(), deadline);
  const self = await ask('remove_member', add, member);
  assert.deepEqual(self.lines, (await ask('leave', sea, member)).lines);
  assert.deepEqual(self.lines, ['#private-sea. You can come back only when someone adds you.']);
  const remove = await ask('remove_member', add);
  assert.deepEqual(remove.lines, ['@ben, out of #private-sea']);
  assert.deepEqual(remove.input, preview.input);
  const { seq } = await call('harbour/client.boot', {}, member);
  const reader = await openSocket(mf, `${site}/harbour/api/v1/events?since=${seq}`, member);
  const next = async () => JSON.parse((await reader.next()).data);
  assert.equal((await next()).type, 'presence');
  assert.equal((await next()).seq, seq);
  await team.failNextAction();
  await chat('remove_member', yes, manager, 500);
  assert.equal(await team.managerDeadline(), deadline + 10_000);
  assert.equal((await chat('show', sea, member)).member_count, 2);
  // One ordinary charge for the two private RPCs. The same session spends its last
  // destructive place in harbour and cannot edit even in bikes.
  const before = await server.allowances(true);
  await chat('remove_member', yes);
  const after = await server.allowances(false);
  assert.equal(after.session - before.session, 50);
  assert.equal(after.session_destroys - before.session_destroys, 10_000);
  const edit = { message_id: 1, text: 'Harbour pilot' };
  await call('bikes/message.edit', edit, admin, 429);
  await chat('remove_member', add); // already out
  await chat('show', sea, member, 404);
  await chat('update', { ...sea, topic: 'Not for former readers' });
  await chat('update', { ...general, topic: 'Visible' });
  const events = (await call('harbour/event.list', { since: seq }, member)).items;
  assert.deepEqual(events.map(e => e.type), ['member.left', 'channel.updated']);
  assert.deepEqual([events[0].data.user_id, events[0].data.by_user_id], [2, 1]);
  for (const event of events) assert.deepEqual(await next(), event);
  reader.socket.close();
  await chat('add_member', yes); // browser exception, even with no allowance left
  await chat('leave', { ...sea, sure: true }, member);
  await chat('leave', sea, member, 404);
  await chat('leave', boats, member);
  await chat('add_member', { ...boats, user: 'ben' }, writer); // public, no question
  const archive = await ask('archive', boats);
  assert.deepEqual(archive.input, { channel: 3 });
  assert.deepEqual(archive.lines, ['#new-boats, 2 people']);
  const close = { ...archive.input, sure: true };
  await chat('archive', close, admin, 429);
  await call('harbour/message.edit', { message_id: 1 }, writer, 400); // schema refusal is free
  await call('harbour/message.edit', { ...edit, message_id: 3 }, writer, 403); // handler refusal counts
  for (let i = 0; i < 29; i++) await call('harbour/message.edit', edit, writer);
  await call('harbour/message.edit', edit, writer, 429);
  await ask('archive', boats, writer);
  await chat('archive', close, writer, 429);
  assert.equal((await chat('show', boats)).archived_at, null);
  // The token of the same person has a separate allowance. No question or charge on retry.
  const archived = await chat('archive', close, manager);
  assert.ok(archived.archived_at);
  assert.deepEqual(await chat('archive', boats, writer), archived);
  await chat('add_member', { ...boats, user: 'helper' }, manager, 409);
  const actions = (await team.channelActions()).slice(1);
  assert.deepEqual(actions.map(a => [a.op, a.key, a.by_id, a.target_id, a.channel_id]), [
    ['channel.remove_member', 'session', 1, 2, id], ['channel.archive', 'token', 1, 3, 3],
  ]);
  await server.expireRequests();
  await chat('unarchive', boats);
  const bot = { ...boats, user: 'helper' };
  await chat('add_member', bot);
  await team.boatsHook();
  assert.deepEqual((await ask('remove_member', bot)).lines,
    ['@helper, out of #new-boats', 'Its webhook stops until somebody adds the bot again.']);
  await server.socketFixture('extra session');
  await server.faultAt('revoke after preview');
  await chat('archive', close, session('extra'), 401);
  await server.socketFixture('idle session');
  await server.faultAt('expire after preview');
  await chat('archive', close, session('extra'), 401);
  await server.faultAt(null);
  // The rejected commit must not touch the retained row and bring the old cookie back to life.
  await chat('show', boats, session('extra'), 401);
  await server.faultAt('replace before commit');
  await chat('archive', close, admin, 404);
  await team.replaceStamp((await server.info('harbour')).incarnation);
  await server.faultAt('rename before commit');
  await chat('archive', { ...boats, sure: true }, admin, 409);
  await server.faultAt(null);
  assert.equal((await chat('show', { channel: 3 })).archived_at, null);
  await server.faultAt('after Commit');
  await chat('archive', close, admin, 503);
  await server.faultAt(null);
  assert.ok((await chat('archive', archive.input)).archived_at);
  assert.equal((await team.channelActions()).filter(a => a.op === 'channel.archive').length, 2);
  const plans = { channel: 'plans' };
  assert.deepEqual((await ask('leave', plans, member)).lines,
    ['#plans. Nobody else is in it. Once you leave, nobody can read it any more.']);
  await server.faultAt('deactivate before commit');
  await chat('leave', { ...plans, sure: true }, member, 404);
  await server.faultAt(null);
  console.log('PASS: channel confirmation, fixed ids, rollback, private removal, lost replies and per-key destructive limits');
}

async function edits(mf, call) {
  const room = `${site}/harbour/api/v1/events?since=12`;
  const readers = await Promise.all([admin, member].map(who => openSocket(mf, room, who)));
  const next = async stream => JSON.parse((await stream.next()).data);
  for (const stream of readers) {
    assert.equal((await next(stream)).type, 'presence');
    assert.equal((await next(stream)).seq, 12);
  }
  const edit = (message_id, text, who, status) => call('harbour/message.edit', { message_id, text }, who, status);
  const react = (message_id, who, status, emoji = '🎉') => call('harbour/message.react', { message_id, emoji }, who, status);
  const remove = () => call('harbour/message.unreact', { message_id: 1, emoji: '🎉' }, member);
  await edit(2, 'private', admin, 404); // author who can no longer read it
  await edit(3, 'not mine', admin, 403);
  await edit(1, '', admin, 400);
  await react(1, member, 400, 'not an emoji');
  await react(2, admin, 404);
  await react(JSON.rawJSON('9223372036854775807'), member, 404);
  // This fixture still holds a Server RPC stub; the separate stream suite hibernates Server.
  const evict = () => mf.unsafeEvictDurableObject('check', 'CheckWorkspace', { name: '1' });
  await evict();
  const text = 'Revised reply for @ana';
  const edited = await edit(3, text, member);
  assert.ok(edited.edited_at && edited.thread_id === 1);
  assert.deepEqual(await edit(3, text, member), edited);
  const added = await react(1, member);
  assert.deepEqual(added.reactions, [{ emoji: '🎉', user_ids: [2] }]);
  assert.deepEqual(await react(1, member), added);
  assert.deepEqual((await react(1, admin)).reactions[0].user_ids, [2, 1]);
  const left = await remove();
  assert.deepEqual(left.reactions[0].user_ids, [1]);
  assert.deepEqual(await remove(), left);
  await react(2, member);
  for (const [i, stream] of readers.entries()) {
    const replay = await call('harbour/event.list', { since: 12 }, i ? member : admin);
    const expected = ['message.updated', 'reaction.added', 'reaction.added', 'reaction.removed'];
    if (i) expected.push('reaction.added'); // private
    assert.deepEqual(replay.items.map(e => e.type), expected);
    assert.deepEqual(replay.items[0].data.message, edited);
    for (const item of replay.items) assert.deepEqual(await next(stream), item);
    await assert.rejects(stream.next(30), /timed out/);
    stream.socket.close();
  }
  const latest = await edit(3, 'Corrected reply', member);
  await evict();
  const { items } = await call('harbour/event.list', { since: 12 }, member);
  const revisions = items.filter(e => e.type === 'message.updated');
  assert.deepEqual(revisions.map(e => e.data.message), [latest, latest]);
  assert.equal((await call('harbour/message.search', { query: 'revised' })).count, 0);
  assert.deepEqual((await call('harbour/message.search', { query: 'corrected' })).items, [latest]);
  assert.deepEqual(await call('harbour/message.show', { message_id: 1 }), left);
  console.log('PASS: edits and reactions survive eviction, retries emit nothing, live and replay agree on private visibility');
}

async function replay(mf, call, server) {
  const list = (body, who, status) => call('harbour/event.list', body, who, status);
  const page = (seq, items = [], limit = 100, truncated = false, reset = false) =>
    ({ items, count: items.length, limit, truncated, seq, reset });
  const bot = { authorization: 'Bearer moot_not-a-real-bot-token' };
  const signedOut = await list({ since: 0 }, {}, 401);
  await list({ since: 0 }, { ...admin, ...serverToken }, 401);
  await list({ since: 0 }, { ...admin, origin: 'https://elsewhere.example' }, 403);
  // A server admin in another workspace is still an outsider here. Then end that active session.
  const cal = session('cal');
  await list({ limit: 0 }, cal, 404);
  const bikes = await call('bikes/event.list', { since: 0, limit: 1 }, cal);
  assert.equal(bikes.items[0].data.workspace.address, 'bikes');
  await server.forget(13);
  await call('bikes/event.list', { since: 0 }, cal, 401);
  for (const [field, value] of [['limit', 0], ['since', 1.5], ['since', '1'],
    ['since', JSON.rawJSON('9223372036854775808')], ['user_id', 1]]) {
    assert.equal((await list({ [field]: value }, workspaceToken, 400)).error.field, field);
  }

  // The actual creation and join events: both see channel membership, only their own read state.
  const events = async who => (await list({ since: 0 }, who)).items.map(e => [e.seq, e.type]);
  const common = [[1, 'workspace.updated'], [2, 'user.created'], [3, 'channel.created'], [4, 'member.joined']];
  const join = [[6, 'user.created'], [7, 'member.joined']];
  assert.deepEqual(await events(workspaceToken), [...common, [5, 'read.updated'], ...join]);
  assert.deepEqual(await events(member), [...common, ...join, [8, 'read.updated']]);
  const start = await list({});
  assert.deepEqual(start, page(8));
  assert.equal(await server.lastLookup(), '1:Call');
  await server.seedReplay();
  await history(call, bot);
  const raw = await mf.dispatchFetch(`${site}/harbour/api/v1/event.list`, {
    method: 'POST', headers: { ...member, 'content-type': 'application/json' }, body: '{"since":8}',
  });
  assert.equal(raw.status, 200);
  assert.match(await raw.text(), /"id":9007199254740993\b/);
  // JSON.parse in the client cannot preserve the last bit. The check above reads the wire text.
  const old = { seq: 10, at: 92, type: 'huddle.started', data: { huddle: { old: null, id: 2 ** 53 } } };
  const first = { seq: 9, at: 91, type: 'message.created', data: { message: { text: 'Private plan' } } };
  const last = { seq: 11, at: 93, type: 'message.created', data: { message: { text: 'Another private plan' } } };
  const input = { since: start.seq, limit: 1 };
  const one = await list(input, admin);
  assert.deepEqual(one, page(9, [first], 1, true));
  // Neither an admin outside the private channel nor their bot sees either message, even in the count.
  for (const who of [member, bot]) {
    assert.deepEqual(await list(input, who), page(11, [old], 1));
    assert.deepEqual(await list({ since: old.seq }, who), page(11));
  }
  const evict = () => mf.unsafeEvictDurableObject('check', 'CheckWorkspace', { name: '1' });
  await evict();
  assert.deepEqual(await list({ since: one.seq, limit: 2 }, workspaceToken), page(11, [old, last], 2));
  assert.deepEqual(await list({ since: 11 }, admin), page(11));
  assert.deepEqual(await list({ since: 8, limit: 9999 }, admin), page(11, [first, old, last], 500));

  await server.changeReplayAccess();
  await evict();
  await call('harbour/message.show', { message_id: 2 }, workspaceToken, 404);
  assert.equal((await call('harbour/message.search', { query: 'plans' }, admin)).count, 0);
  assert.equal((await call('harbour/message.search', { query: 'plans' }, member)).count, 1);
  console.log('PASS: public message history and search, private threads, exact bounds and access changes after eviction');
  const left = { seq: 12, at: 94, type: 'member.left', data: { channel: { id: 2 }, user_id: 1, by_user_id: 1 } };
  for (const who of [admin, workspaceToken]) {
    assert.deepEqual(await list({ since: 8 }, who), page(12, [old, left]));
  }
  assert.deepEqual(await list(input, bot, 401), signedOut); // Its maker is no longer an admin.
  await server.trimEvents();
  assert.deepEqual(await list({ since: 8 }, member), page(12, [first, old, last, left]));
  for (const since of [7, -1, 13, JSON.rawJSON('-9223372036854775808'), JSON.rawJSON('9223372036854775807')]) {
    assert.deepEqual(await list({ since }, member), page(12, [], 100, false, true));
  }
  await users(call);
  for (const op of ['update', 'join', 'unarchive', 'leave', 'archive', 'add_member', 'remove_member']) {
    await call(`harbour/channel.${op}`, general, workspaceToken, 403);
  }
  await server.revokeToken();
  await evict();
  assert.deepEqual(await list(input, { ...admin, ...workspaceToken }, 401), signedOut);
  console.log('PASS: public event.list, audience changes, private history, cursor boundaries, eviction and revoked tokens');
}

async function membershipExpiry(run) {
  const day = 86_400_000, at = Date.now() + day;
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    await create('harbour');
    await create('bikes');
    await team(1).seed();
    await call('invite.join', link, member);
    await team(1).seedMembers();
    assert.equal(await team(2).expirySeed(at), 3);
    await team(2).forgetWake(); // like an upgrade with no alarm yet
    assert.equal(await team(2).wake(), null);
  }, 'expiry');
  await run(async (_, mf) => {
    const { server, call, team } = await fixture(mf);
    const room = team(2);
    const revoke = { invite_id: 1, sure: true };
    const rejected = [];
    await room.failAlarm(true);
    for (const [who, status] of [[{ authorization: 'Bearer moot_not-a-real-bad-token' }, 401], [member, 404]]) {
      const denied = await call('bikes/invite.revoke', revoke, who, status);
      const absent = await call('missing/invite.revoke', revoke, who, status);
      assert.equal(denied.error.code, absent.error.code);
      assert.equal(denied.error.message, absent.error.message);
      for (const address of ['bikes', 'missing']) {
        const reader = await openSocket(mf, `${site}/${address}/api/v1/events`, who);
        rejected.push([reader, status === 401 ? 'signed out' : 'deactivated']);
      }
    }
    assert.equal(await room.failAlarm(false), 0);
    await room.failAlarm(true);
    const boot = () => call('bikes/client.boot', {});
    const before = await boot();
    assert.equal(await room.failAlarm(false), 2); // failed cold plan and fallback, not admission
    assert.equal(await room.transferWake(), null);
    assert.deepEqual(await boot(), before); // the cached database retries discovery
    assert.equal(await room.transferWake(), at);
    const show = status => call('invite.show', { url: link.url.replace('harbour', 'bikes') }, {}, status);
    assert.equal((await show(410)).error.message, 'This invite has expired.');
    assert.equal((await server.remove('bikes'))[0], 200);
    assert.equal(await room.transferWake(), null);
    assert.equal((await room.sweep(at + day)).links, 4); // no cleanup while soft closed
    await call('workspace.restore', { address: 'bikes' });
    assert.equal(await room.transferWake(), at);
    await room.changeHook('disable'); // No synthetic sender in the membership lookup budget.
    await room.measureExpiry();
    await room.wakeAt(at - 1000);
    const early = await room.sweep(at - 2000);
    assert.equal(early.alarm, at - 1000);
    // Includes indexed action and allowance deadlines, event retention and webhook heads.
    assert.ok(early.reads <= 19, `expiry lookup read ${early.reads} rows`);
    assert.equal((await room.sweep(at - 1000)).alarm, at);
    const later = at + day;
    await room.wakeAt(later);
    await room.failAlarm('after');
    await assert.rejects(room.sweep(at - 1));
    assert.equal(await room.failAlarm(false), 1);
    assert.equal(await room.wake(), later, 'interrupted displacement rolls the alarm back');
    assert.equal((await room.sweep(at - 1)).alarm, at);
    await room.failExpiry(true);
    await call('bikes/client.boot', {}, workspaceToken, 401); // still present, already unusable
    await assert.rejects(room.sweep(at));
    const failed = await room.expiryState();
    assert.deepEqual([failed.links, failed.people, failed.damaged, failed.alarm], [4, 3, 1, at + 60_000]);
    await room.failExpiry(false);
    const due = await room.sweep(at);
    assert.deepEqual([due.links, due.people, due.bots, due.damaged, due.alarm], [2, 1, 3000, 0, at + 1]);
    assert.ok(due.reads < 100, `small expiry batch read ${due.reads} rows`);
    await show(404);
    const last = await room.sweep(at + 1);
    assert.deepEqual([last.links, last.people, last.bots, last.alarm], [0, 0, 3000, later]);
    assert.equal((await room.sweep(later)).alarm, await room.eventWake());
    await room.expiryBacklog(later);
    for (const [index, n] of [66, 2, 0].entries()) {
      const now = later + index * 1000;
      const batch = await room.sweep(now);
      assert.deepEqual([batch.links, batch.people, batch.bots, batch.alarm], [n, n, 3000, n ? now + 1000 : await room.eventWake()]);
      assert.ok(batch.reads < 1000, `expiry batch read ${batch.reads} rows`);
    }
    assert.deepEqual(await boot(), before);
    const live = team(1);
    const admitted = await openSocket(mf, `${site}/harbour/api/v1/events`, admin);
    const initial = await live.expiryOf(1);
    assert.equal(await live.transferWake(), Math.min(initial, await live.eventWake()));
    admitted.socket.close();
    const cancel = (invite_id, who, status) => call('harbour/invite.revoke', { invite_id, sure: true }, who, status);
    await live.alarmFault('fail');
    await call('harbour/message.send', { ...general, text: 'Not a writer' }, workspaceToken, 403);
    assert.equal(await live.alarmWriteCount(), 0);
    await live.alarmFault(null);
    await live.interruptPlan('Commit');
    await cancel(2, admin, 503);
    const retry = await live.transferWake();
    assert.ok(retry > Date.now() && retry <= Date.now() + 60_000);
    const first = await live.expiryOf(2);
    assert.ok(first < initial);
    assert.equal((await live.sweep(retry)).alarm, Math.min(first, await live.eventWake() ?? Infinity));
    await live.sweep(first);
    const manager = { authorization: 'Bearer moot_not-a-real-manager-token' };
    await live.failAlarm(true);
    await cancel(3, manager, 503);
    assert.equal(await live.failAlarm(false), 1);
    assert.equal((await call('harbour/invite.list', {})).count, 1);
    await server.faultAt('change invite expiry');
    await cancel(3, manager, 409);
    await server.faultAt(null);
    await cancel(3, manager);
    const second = await live.expiryOf(3);
    assert.equal(await live.transferWake(), Math.min(second, await live.eventWake() ?? Infinity));
    await live.sweep(second);
    const replacement = await live.memberInvite(1, 'replacement');
    assert.ok(replacement > 3); // cleanup removed both highest ids
    for (const id of [2, 3]) await cancel(id, admin, 404);
    assert.deepEqual((await call('harbour/invite.list', {})).items.map(item => item.id), [replacement]);
    await call('harbour/user.deactivate', { user: 2, sure: true });
    assert.equal(await live.transferWake(), Math.min(await live.expiryOf(replacement), await live.eventWake() ?? Infinity));
    await live.sweep(Date.now() + 32 * day);
    for (const who of [workspaceToken, manager]) await call('harbour/token.revoke', { sure: true }, who);
    assert.equal(await live.transferWake(), null); // only a bot grant remains
    await room.expiryBacklog(Date.now());
    await room.wakeAt(Date.now());
    const until = Date.now() + 10_000;
    while ((await room.expiryState()).links && Date.now() < until) await wait(25);
    const quiet = await room.expiryState();
    assert.deepEqual([quiet.links, quiet.people, quiet.bots, quiet.alarm], [0, 0, 3000, await room.eventWake()]);
    // Bound the lookup and deletion reads even with thousands of due rows in both indexes.
    await room.expiryBacklog(later, 3000);
    assert.ok((await room.sweep(later - 1)).reads <= 19);
    const large = await room.sweep(later);
    assert.deepEqual([large.links, large.people, large.bots], [2936, 2936, 3000]);
    assert.ok(large.reads < 1000, `large expiry batch read ${large.reads} rows`);
    await Promise.all(rejected.map(async ([reader, reason]) => {
      assert.deepEqual(await reader.next(50_000), { code: 4401, reason });
    }));
    console.log('PASS: membership expiry discovery, admission, indexed thresholds, rollback, restore, bounded alarms and idle bots');
  }, 'expiry');
}

async function until(check, reason) {
  const stop = Date.now() + 5000;
  while (!await check() && Date.now() < stop) await wait(10);
  assert.ok(await check(), reason);
}

// Fail rather than wait for a storage deadline if either object still holds its turn.
export async function held(server, fault, start, during) {
  await server.faultAt(fault);
  const pending = start();
  const stop = Date.now() + 5000;
  while (!(await server.isHeld()) && Date.now() < stop) await wait(10);
  assert.ok(await server.isHeld(), fault);
  try {
    await during();
    assert.ok(Date.now() < stop, 'storage blocked another call');
  } finally { await server.release(); }
  return pending;
}

const files = `${site}/harbour/api/v1/files`;
async function post(mf, url, body, headers = {}, expected = 200) {
  const response = await mf.dispatchFetch(url, { method: 'POST', headers, body, duplex: 'half' });
  assert.equal(response.status, expected);
  assert.equal(response.headers.get('cache-control'), 'no-store');
  assert.equal(response.headers.get('set-cookie'), null);
  const value = await response.json();
  if (value.error?.request) {
    assert.equal(value.error.request, response.headers.get('x-request-id'));
    delete value.error.request;
  }
  if (expected === 429) assert.equal(response.headers.get('retry-after'), String(value.error.retry_after));
  if (expected === 410) assert.equal(value.error.message, 'This address has ended. Ask for a new one.');
  return value;
}

async function streamedFiles(mf, server, team, call, writer, png, keys, counts) {
  const bucket = await mf.getR2Bucket('FILES');
  const issue = (who = admin) => call('harbour/file.upload', { name: '../take.png', type: 'text/plain', width: 7, height: 9 }, who);
  const direct = files + '?name=old&name=folder%2Fmine&width=65536&height=1';
  const send = (url, body, headers, status) => post(mf, url, body, headers, status);
  const form = { 'content-type': 'Multipart/Form-Data; boundary=x' };
  for (const [headers, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
    [{ cookie: admin.cookie }, 403], [{ ...admin, origin: 'https://other.example' }, 403]]) {
    await send(files, null, { ...headers, ...form }, status);
  }
  assert.equal((await send(files, png, admin, 400)).error.field, 'name');
  const before = await keys();
  const now = Date.now();
  const address = await issue(writer);
  assert.equal(address.file, null);
  assert.ok(address.expires_at >= now + 600000 && address.expires_at <= Date.now() + 600000);
  const url = address.upload_url;
  assert.ok(url.startsWith(files + '?key=') && /^[\w-]{43}$/.test(url.slice(files.length + 5)));
  for (const method of ['GET', 'HEAD', 'PUT']) assert.equal((await mf.dispatchFetch(url, { method })).status, 404);
  for (const other of [files + '?key=', files + '?key=invalid', url.replace('harbour', 'missing'), url.replace('harbour', 'bikes')]) {
    await send(other, png, admin, 410);
  }
  assert.match((await send(url, png, form, 400)).error.message, /not as a form/);
  assert.equal((await send(url, null, {}, 400)).error.message, 'This file is empty.');
  assert.deepEqual(await keys(), before);
  await team.resetWriterUsage();
  const foreign = { ...member, ...serverToken, origin: 'https://other.example', 'sec-fetch-site': 'cross-site', 'content-type': 'text/html' };
  const file = await held(server, 'hold put', () => send(url + '&name=no&width=1&height=1', png, foreign), async () => {
    await send(url, png, admin, 410);
    await call('harbour/channel.show', general);
  });
  assert.deepEqual(file, { id: file.id, name: 'take.png', user_id: 1, type: 'image/png', width: 7, height: 9,
    url: `/harbour/files/${file.id}/take.png`, created_at: file.created_at, size: png.length, message_id: null });
  assert.equal(await team.writerUsage(), null);
  await send(url, png, {}, 410);
  const download = await call('harbour/file.download', { file_id: file.id });
  await send(files + new URL(download.download_url).search, png, admin, 410);
  const other = await issue();
  assert.equal((await mf.dispatchFetch(site + file.url + new URL(other.upload_url).search, { headers: admin })).status, 410);
  const copy = await send(direct, png, writer);
  assert.ok(await team.writerUsage());
  assert.deepEqual([copy.name, copy.width, copy.height, copy.type], ['mine', null, null, 'image/png']);
  assert.deepEqual(await keys(), before); // the inline object was verified, shared and not deleted
  const plain = await send(other.upload_url, 'page', { 'content-type': 'image/png' });
  assert.deepEqual([plain.type, plain.width, plain.height], ['text/plain', null, null]);
  const related = await send(direct, 'page', { ...admin, 'content-type': 'multipart/related; boundary=y' });
  assert.equal(related.type, 'multipart/related');
  const expires = await issue();
  try {
    await server.at(expires.expires_at - 1);
    await send(expires.upload_url, null, {}, 400);
    await server.at(expires.expires_at);
    await send(expires.upload_url, 'x', {}, 410);
  } finally { await server.at(null); }
  console.log('PASS: raw POST and one-use addresses, authentication before body errors, retries, expiry, metadata and shared references');

  const part = 5 * 1024 * 1024;
  const large = Buffer.alloc(part + 17, 104);
  large.write('over the boundary', part - 3);
  const initial = await keys();
  const big = await send(direct, new Blob([large]).stream(), admin);
  assert.equal(big.size, large.length);
  const range = await mf.dispatchFetch(site + big.url, { headers: { ...admin, range: `bytes=${part - 3}-${part + 13}` } });
  assert.equal(range.status, 206);
  assert.equal(await range.text(), 'over the boundary');
  const [object] = (await keys()).filter(name => !initial.includes(name));
  assert.ok(object);
  await send(direct, large, writer);
  await bucket.put(object, Buffer.alloc(large.length)); // a multipart-sized object without a stored checksum
  const rows = await counts();
  const retry = (await issue()).upload_url;
  await send(retry, large, {}, 503);
  assert.deepEqual(await counts(), rows);
  assert.equal((await keys()).length, initial.length + 1);
  await bucket.delete(object);
  await send(retry, large);
  assert.equal((await keys()).length, initial.length + 1);
  const repaired = await mf.dispatchFetch(site + big.url, { headers: { ...admin, range: `bytes=${part - 3}-${part + 13}` } });
  assert.equal(await repaired.text(), 'over the boundary');
  console.log('PASS: chunked multipart RPC, ranges across parts, verified deduplication, corrupt object refusal and repair');

  const quota = (await issue(member)).upload_url;
  const prior = await counts();
  await held(server, 'hold get', () => send(quota, png, {}, 413), () => team.fillAllowance());
  await server.faultAt('put');
  assert.match((await send(quota, png, {}, 413)).error.message, /1 GB/);
  assert.match((await send(quota, png, form, 400)).error.message, /not as a form/);
  await server.faultAt(null);
  await team.removeAllowanceFixture();
  assert.deepEqual(await counts(), prior);
  await send(quota, png);
  const changed = (await issue()).upload_url;
  const repairedName = (await keys()).find(key => !initial.includes(key));
  await held(server, 'hold get', () => send(changed, large, {}, 503), () => team.changeObject(big.id, 'a'.repeat(64)));
  await team.changeObject(big.id, repairedName.split('/').at(-1));
  await send(changed, large);
  console.log('PASS: raw quota checked before storage and at commit, stale shared mapping refused, same key retries');

  for (const [who, bytes] of [[admin, 'fresh after local failure'], [writer, png]]) {
    const retry = (await issue(who)).upload_url;
    const stored = await keys(), previous = await counts();
    await server.faultAt('final admission');
    const refused = await send(retry, bytes, {}, 500);
    await server.faultAt(null);
    assert.equal(refused.error.code, 'internal');
    assert.deepEqual(await counts(), previous);
    assert.deepEqual(await keys(), stored);
    await send(retry, bytes);
    await send(retry, bytes, {}, 410);
    assert.equal((await counts()).files, previous.files + 1);
  }
  console.log('PASS: failed Server read before publication discards only fresh bytes and releases the upload key');

  const stable = await keys();
  const start = await counts();
  await held(server, 'hold put', () => send(direct, 'direct', member, 404), async () => {
    await team.deactivate();
    await team.reactivate();
  });
  await held(server, 'hold get', () => send(direct, png, writer, 403), () => team.restrictWriter());
  await team.revokeWriter();
  await team.seedWriter();
  const replaced = (await issue(member)).upload_url;
  await held(server, 'hold put', () => send(replaced, 'old', {}, 410), async () => {
    await team.deactivate();
    await team.reactivate();
  });
  await send(replaced, 'old', {}, 410);
  const revoked = (await issue(writer)).upload_url;
  await held(server, 'hold get', () => send(revoked, png, {}, 410), () => team.revokeWriter());
  await send(revoked, png, admin, 410);
  await team.seedWriter();
  await server.temporarySession();
  const sessionUrl = (await issue(session('temporary'))).upload_url;
  await held(server, 'hold put', () => send(sessionUrl, 'old', {}, 410), () => server.renewTemporary());
  await server.closeTemporary();
  const restored = (await issue()).upload_url;
  await held(server, 'hold get', () => send(restored, png, {}, 410), async () => {
    assert.equal((await server.remove('harbour'))[0], 200);
    await call('workspace.restore', { address: 'harbour' });
  });
  assert.deepEqual(await keys(), stable);
  assert.deepEqual(await counts(), start);
  const failed = (await issue()).upload_url;
  for (const fault of ['put', 'before inspection']) {
    await server.faultAt(fault);
    await send(failed, 'once', {}, 503);
    await server.faultAt(null);
    assert.deepEqual(await keys(), stable);
    assert.deepEqual(await counts(), start);
  }
  await server.faultAt('after publication');
  await send(failed, 'once', {}, 503);
  await server.faultAt(null);
  await send(failed, 'twice', {}, 410);
  assert.equal((await keys()).length, stable.length + 1);
  assert.deepEqual(await counts(), { files: start.files + 1, objects: start.objects + 1 });
  console.log('PASS: raw upload rechecks login, epoch and generation; failed inspection retries, uncertain publication consumes the key');
}

export async function sharedBuffers(mf, authenticator) {
  const { call, create, team, server } = await fixture(mf);
  await server.seed();
  await create('harbour');
  await create('bikes');
  await team(1).seed();
  await team(1).seedWriter();
  await team(2).seed();
  await call('invite.join', link, member);
  await call('invite.join', { url: link.url.replace('harbour', 'bikes') }, session('cal'));
  const login = await call('account.sign_in_link', {});
  const busy = await mf.dispatchFetch(site + '/', { method: 'POST', headers: { 'silent-posts': 'yes' },
    body: new URL(login.url).hash.slice(1) });
  assert.deepEqual(await busy.json(), [[200, 200, 200], true, 503, 213]);
  const inline = await mf.dispatchFetch(site + '/', { method: 'POST', headers: { 'phone-body': 'yes' },
    body: JSON.stringify({ name: 'slow', content: Buffer.alloc(180_000).toString('base64') }) });
  assert.deepEqual(await inline.json(), [200, 180_000]);

  const mb = 1024 * 1024, size = 6 * mb;
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const cal = session('cal');
  const { file } = await call('bikes/file.upload', { name: 'note', content: 'aGk=' }, cal);
  const read = async () => assert.equal((await call('bikes/file.download', { file_id: file.id, inline: true }, cal)).content, 'hi');
  const pending = server.paced('harbour', writer, 5, size);
  const other = server.paced('bikes', admin, 5, size);
  await until(async () => await server.isHeld() >= 4, 'four active uploads');
  await server.stallGets(1);
  const reading = read();
  await until(async () => await server.isHeld() >= 5, 'download started');
  const sent = await post(mf, site + '/bikes/api/v1/files?name=plan', Buffer.alloc(size, 17), cal);
  assert.equal(sent.size, size);
  assert.equal(await server.isHeld(), 5, 'one account shares four parts across both workspaces and credentials');
  const more = server.paced('harbour', member, 5, size);
  await until(async () => await server.isHeld() === 9, 'two accounts fill the upload share');
  assert.ok(await server.fits(8 * mb));
  assert.equal(await server.fits(10 * mb), false);
  await read();
  await server.release();
  await reading;
  // Release the next wave only once it owns a part.
  await until(async () => await server.isHeld() === 5, 'queued uploads now reading');
  await server.release();
  await until(async () => await server.isHeld() === 2, 'last wave');
  await server.release();
  for (const statuses of await Promise.all([pending, other, more])) assert.deepEqual(statuses, Array(5).fill(200));
  assert.ok(await server.fits(50 * mb));
  console.log('PASS: silent POSTs leave the page, info and sign-in free; accounts share upload parts across workspaces without starving downloads');

  const phone = async (who, tick, pause = false) => {
    await server.at(Date.now());
    try { return await server.paced('harbour', who, 1, 50_000_000, tick, pause); }
    finally { await server.at(null); }
  };
  assert.deepEqual(await phone(writer, 29_000), [400]);
  assert.equal(await server.pacedReads(), 2);
  assert.deepEqual(await phone(writer, 10_000), [200]);
  assert.equal(await server.pacedReads(), 157);
  await server.temporarySession();
  for (const [who, revoke, status] of [
    [session('temporary'), () => server.renewTemporary(), 401],
    [writer, () => team(1).revokeWriter(), 401],
    [member, () => team(1).deactivate(), 404],
  ]) {
    assert.deepEqual(await held(server, null, () => phone(who, 10_000, true), revoke), [status]);
    assert.equal(await server.pacedReads(), 3);
    assert.ok(await server.fits(50 * mb));
  }
  console.log('PASS: a trickle stops, a 256 kbit/s phone finishes, revoked sessions, tokens and memberships release the part within three reads');
  const proof = authenticator(site)(await call('passkey.start', {}, cal));
  const half = await mf.dispatchFetch(site + '/', { method: 'POST', headers: { 'half-posts': 'yes' },
    body: JSON.stringify({ ...proof, name: 'First passkey' }) });
  assert.deepEqual(await half.json(), [[200, 200, 200], 8, 12]);
  console.log('PASS: one /64 stalls 132 KiB bodies while a different /64 sends 8 KiB, registers a passkey and uses MCP');
}

async function bufferOwners(_, mf) {
  const { server, call, create, team } = await fixture(mf);
  await server.seed();
  await create('harbour');
  const long = 'folder/' + 'a'.repeat(5000) + '.txt';
  const named = await post(mf, files + '?name=' + encodeURIComponent(long), 'file', admin);
  assert.equal(named.name, 'a'.repeat(196) + '.txt');
  const { file } = await call('harbour/file.upload', { name: 'note', content: 'aGk=' });
  await server.stallBodies(20);
  const pictures = Array.from({ length: 20 }, async () => {
    const reply = await mf.dispatchFetch(site + file.url, { headers: admin });
    assert.equal(await reply.text(), 'hi');
  });
  let queue;
  try {
    await until(async () => await server.isHeld() === 20, 'twenty pictures');
    queue = await server.downloadQueue(JSON.stringify({ site, max_upload: 50_000_000, workspace: 'harbour', op: 'file.download',
      cookie: admin.cookie, bytes: { id: String(file.id), head: false } }));
  } finally { await server.release(); }
  await Promise.all(pictures);
  const ws = team(1), now = Date.now() + 60_000, starts = [];
  await ws.faultAt('offline');
  for (const delta of [0, 29_999, 30_000]) {
    await server.at(now + delta);
    await call('harbour/channel.show', general, admin, 503);
    starts.push(await ws.failedStarts());
  }
  await server.at(null);
  const pressure = await mf.dispatchFetch(site + '/', { headers: { 'buffer-owners': 'yes' } });
  assert.deepEqual({ ...await pressure.json(), queue, starts }, {
    forwarded: true, count: 178, compact: true, statuses: [200, 200], oversized: Array(6).fill([400, 'invalid']),
    calls: [200, 200, 503, 200, 200, 200, 200, 200, 200, 503, 503, 200],
    queue: [80, 178], starts: [1, 1, 2],
  });
  console.log('PASS: bounded file metadata, 80 waiters, JSON charged through RPC by /64 and /48, 30 s cooldown after a failed start');
}

async function uploadCapacity(mf, server, call, writer, large) {
  const budget = 50 * 1024 * 1024;
  const small = { name: 'small', content: 'aGk=' };
  const send = (body, who, status) => call('harbour/file.upload', body, who, status);
  for (const fail of [true, false]) {
    const address = (await send({ name: 'one' }, writer)).upload_url;
    await server.stallGets(10);
    const pending = [];
    const disconnected = new AbortController();
    if (fail) {
      // A caller can go away while storage still owns the transfer and its buffers.
      pending.push(assert.rejects(mf.dispatchFetch(site + '/harbour/api/v1/file.upload', { method: 'POST',
        headers: { ...admin, 'content-type': 'application/json' }, body: JSON.stringify(large), signal: disconnected.signal,
      }), { name: 'AbortError' }));
    }
    try {
      // Ten unfinished bodies exceed the 2 MiB address share. Finish reading
      // five at a time, keeping all ten in R2 together for the slot check.
      const stop = Date.now() + 5000;
      for (const count of [5, 10]) {
        while (pending.length < count) pending.push(send(large, pending.length % 2 ? writer : admin, fail ? 503 : 200));
        while (await server.isHeld() !== count && Date.now() < stop) await wait(10);
        assert.equal(await server.isHeld(), count);
      }
      if (fail) disconnected.abort();
      for (const who of [admin, writer]) {
        const { error } = await send(small, who, 429);
        assert.deepEqual([error.code, error.retry_after, error.message], ['rate_limited', 10,
          'You have 10 files on their way already. Wait until one is there and try again.']);
      }
      // Even before the missing name or empty body. Slot pressure has a different wait from refill.
      assert.equal((await post(mf, files, null, writer, 429)).error.retry_after, 10);
      assert.equal((await post(mf, address, 'hi', {}, 429)).error.retry_after, 10);
      // The serialized and parsed plans plus Server's original messages exceed 14 MB alone.
      assert.equal(await server.fits(budget - 14_000_000), false);
      await send(small, member);
      await call('bikes/file.upload', small, admin);
    } finally {
      await server.release(fail);
      await Promise.all(pending);
    }
    await post(mf, address, 'hi');
    await send(large, writer);
    assert.equal(await server.fits(budget), true);
  }
  const url = (await send({ name: 'pressure' }, admin)).upload_url;
  // With just 1 MiB free the encoded plan cannot fit. A stream waits without its part.
  let pending;
  await held(server, null, () => server.holdBuffers(budget - 1024 * 1024), async () => {
    const { error } = await send(large, writer, 503);
    assert.equal(error.code, 'unavailable');
    pending = post(mf, url, new Blob(['hi']).stream());
    await until(async () => !await server.fits(1024 * 1024), 'stream holds only its metadata');
    assert.ok(await server.fits(1024 * 1000));
    await send(small, writer);
  });
  await pending;
  await send(large, writer);
  assert.equal(await server.fits(budget), true);
  console.log('PASS: shared ten-upload limit, other users and workspaces, client cancellation, failure, encoded buffer pressure and retry');
}

async function downloads(mf, server, team, call, file, avatar, png, object) {
  const bucket = await mf.getR2Bucket('FILES');
  const path = site + file.url;
  const issue = (file_id, inline, who, status) => call('harbour/file.download', { file_id, inline }, who, status);
  async function get(url, headers = {}, status = 200, method = 'GET') {
    const response = await mf.dispatchFetch(url, { method, headers });
    assert.equal(response.status, status, `${method} download status`);
    if (method === 'HEAD') assert.equal((await response.arrayBuffer()).byteLength, 0);
    return response;
  }
  const ended = async url => {
    const { error } = await (await get(url, admin, 410)).json();
    assert.deepEqual([error.code, error.message], ['gone', 'This address has ended. Ask for a new one.']);
  };
  const bytes = async response => Buffer.from(await response.arrayBuffer());
  const direct = { cookie: admin.cookie };
  await issue(file.id, false, {}, 401);
  await issue(file.id, true, member, 404);
  await issue(file.id, 'true', admin, 400);
  await issue(file.id, true, { ...admin, origin: 'https://other.example' }, 403);
  await get(path, { ...admin, ...serverToken }, 401);
  await get(path, {}, 401, 'HEAD');
  await get(path, member, 404);
  await get(path.replace('/harbour/', '/bikes/'), { authorization: 'Bearer moot_not-a-real-writer' }, 401);
  for (const id of ['oops', '9007199254740992', '-9223372036854775808', '9223372036854775807', '18446744073709551616']) {
    await get(path.replace(`/files/${file.id}/`, `/files/${id}/`), direct, 404);
  }
  for (const id of [Number.MAX_SAFE_INTEGER, 2 ** 53, Number.MIN_SAFE_INTEGER, -(2 ** 53)]) await issue(id, false, admin, 404);
  const before = Date.now();
  const info = await issue(file.id, true, workspaceToken);
  assert.ok(info.expires_at >= before + 600_000 && info.expires_at <= Date.now() + 600_000);
  const { download_url: url, ...shown } = info;
  assert.ok(url.startsWith(path + '?key=') && /^[\w-]{43}$/.test(url.slice(path.length + 5)));
  assert.deepEqual(shown, { file, expires_at: info.expires_at,
    content: png.toString('base64'), content_is_base64: true });
  const normal = await issue(file.id, false);
  assert.equal(normal.content, null);
  assert.equal(normal.content_is_base64, false);
  const tag = `"${createHash('sha256').update(png).digest('hex')}"`;
  for (const [address, who] of [[path, direct], [path, workspaceToken], [url, {}], [normal.download_url, {}],
    [url.replace('Frame%201.png', 'another'), { ...member, ...serverToken, origin: 'https://other.example' }]]) {
    const response = await get(address, who);
    assert.deepEqual(await bytes(response), png);
    for (const [name, value] of Object.entries({
      'content-type': 'image/png', 'content-length': String(png.length), etag: tag, 'accept-ranges': 'bytes',
      'cache-control': 'private, no-cache', 'x-content-type-options': 'nosniff', 'cross-origin-resource-policy': 'same-origin',
      'referrer-policy': 'same-origin',
      'content-disposition': `inline; filename="Frame 1.png"; filename*=UTF-8''Frame%201.png`,
      'content-security-policy': "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox",
    })) assert.equal(response.headers.get(name), value, name);
  }
  for (const address of [path + '?key=', path + '?key=bad', url.replace('/harbour/', '/bikes/'),
    url.replace('/harbour/', '/unknown/'), url.replace(`/files/${file.id}/`, `/files/${avatar.id}/`),
    url.replace(`/files/${file.id}/`, '/files/x/')]) await ended(address);
  for (const method of ['GET', 'HEAD']) {
    const range = await get(url, { range: 'bytes=1-3', 'if-range': tag }, 206, method);
    assert.equal(range.headers.get('content-range'), `bytes 1-3/${png.length}`);
    assert.equal(range.headers.get('content-length'), '3');
    if (method === 'GET') assert.deepEqual(await bytes(range), png.subarray(1, 4));
    const cached = await get(url, { 'if-none-match': `"no", W/${tag}`, range: 'bytes=999-' }, 304, method);
    assert.equal(cached.headers.get('etag'), tag);
    const bad = await get(path, { ...direct, range: 'bytes=18446744073709551616-' }, 416, method);
    assert.equal(bad.headers.get('content-range'), `bytes */${png.length}`);
    if (method === 'GET') assert.equal((await bad.json()).error.message, 'This file has no such part.');
  }
  for (const [range, slice] of [['bytes=-3', png.subarray(-3)], ['bytes=3-', png.subarray(3)],
    ['bytes=3-18446744073709551615', png.subarray(3)]]) {
    assert.deepEqual(await bytes(await get(url, { range }, 206)), slice);
  }
  for (const headers of [{ range: 'bytes=1-2,3-4' }, { range: 'bytes=1-2', 'if-range': `W/${tag}` }, { range: 'lines=3-' }]) {
    assert.deepEqual(await bytes(await get(url, headers)), png);
  }
  // Use the time on the issued address, including the last valid millisecond.
  const expires = await issue(file.id, false);
  try {
    await server.at(expires.expires_at - 1);
    assert.deepEqual(await bytes(await get(expires.download_url)), png);
    await server.at(expires.expires_at);
    await ended(expires.download_url);
  } finally { await server.at(null); }
  await team.resetTokenUsage();
  assert.deepEqual(await bytes(await get(url)), png);
  assert.equal(await team.tokenUsage(), null);
  assert.deepEqual(await bytes(await get(path, workspaceToken)), png);
  assert.ok(await team.tokenUsage());
  const temporary = session('temporary');
  await server.temporarySession();
  const temporaryUrl = (await issue(file.id, false, temporary)).download_url;
  await server.renewTemporary();
  await ended(temporaryUrl);
  const renewed = (await issue(file.id, false, session('renewed'))).download_url;
  await server.closeTemporary();
  await ended(renewed);
  // Revoked access must also hide validation responses. An avatar is readable by every active member.
  const shared = await issue(avatar.id, false, member);
  assert.deepEqual(await bytes(await get(shared.download_url)), png);
  // Use real R2 metadata but stall the body after the headers. Waiting only until
  // the binding returns would let the twenty-first download start immediately.
  await server.stallBodies(20);
  const pending = Array.from({ length: 20 }, async (_, i) => {
    const response = i % 2 ? await get(url) : await get(path, i % 4 ? workspaceToken : direct);
    assert.deepEqual(await bytes(response), png);
  });
  const stop = Date.now() + 5000;
  while (await server.isHeld() !== 20 && Date.now() < stop) await wait(10);
  try {
    assert.equal(await server.isHeld(), 20);
    assert.deepEqual(await bytes(await get(shared.download_url)), png);
    await get(url, { 'if-none-match': '*' }, 304);
    const start = Date.now();
    const limited = await get(path, workspaceToken, 429);
    assert.ok(Date.now() - start >= 29_000);
    assert.equal(limited.headers.get('retry-after'), '10');
    assert.match((await limited.json()).error.message, /20 files/);
    const waiting = get(url);
    await wait(50);
    await server.release();
    assert.deepEqual(await bytes(await waiting), png);
  } finally { await server.release(); }
  await Promise.all(pending);
  console.log('PASS: twenty simultaneous downloads, shared wait and timeout, independent user, reuse after stream completion');
  await team.deactivate();
  await ended(shared.download_url);
  await team.reactivate();
  await ended(shared.download_url);
  // No use of the second address while its owner is out: the transition itself ends it.
  const untouched = await issue(avatar.id, false, member);
  await team.deactivate();
  await team.reactivate();
  await ended(untouched.download_url);
  const current = await issue(avatar.id, false, member);
  assert.deepEqual(await bytes(await get(current.download_url)), png);
  await held(server, 'hold get', () => get(current.download_url, {}, 410), async () => {
    await team.deactivate();
    await team.reactivate();
  });
  assert.deepEqual(await bytes(await get(url)), png); // a different user's grant is unaffected
  console.log('PASS: reactivation never revives a grant, even unused or in flight');
  await team.privateMember(false);
  await get(url, { 'if-none-match': tag }, 404);
  await get(path, { ...direct, range: 'bytes=999-' }, 404);
  await team.privateMember(true);
  await server.faultAt('get');
  await get(path, member, 404);
  await get(url, {}, 503);
  await issue(file.id, true, admin, 503);
  await server.faultAt(null);
  // Unlike attaching an upload, replacing its object invalidates the read in flight.
  await held(server, 'hold get', () => get(path, direct, 503), () => team.changeObject(file.id, 'a'.repeat(64)));
  await team.changeObject(file.id, '../other');
  await get(url, {}, 404);
  await issue(file.id, true, admin, 404);
  await team.changeObject(file.id, object.split('/').at(-1));
  for (const size of ['0', '9007199254740993']) {
    await team.changeSize(file.id, size);
    await get(url, {}, 503);
    await get(path, member, 404);
  }
  await team.changeSize(file.id, png.length);
  await bucket.put(object, Buffer.alloc(png.length));
  await get(url, {}, 503);
  await issue(file.id, true, admin, 503);
  await bucket.put(object, 'short');
  await get(url, {}, 503);
  await issue(file.id, false, admin, 503);
  await bucket.delete(object);
  await get(url, {}, 404);
  await get(url, {}, 404, 'HEAD');
  for (const inline of [false, true]) await issue(file.id, inline, admin, 404);
  await bucket.put(object, png, { sha256: createHash('sha256').update(png).digest() });
  await held(server, 'hold get', () => get(url, {}, 404), async () => {
    await call('harbour/channel.show', general);
    await team.privateMember(false);
  });
  await team.privateMember(true);
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const tokenUrl = (await issue(file.id, false, writer)).download_url;
  await held(server, 'hold get', () => issue(file.id, true, writer, 401), () => team.revokeWriter());
  await ended(tokenUrl);
  await team.seedWriter();
  assert.deepEqual(await bytes(await get(url)), png);
  console.log('PASS: keyed and direct GET/HEAD, private channel and avatar checks, ranges, headers, revocation and missing R2 bytes');
}

async function inlineFiles(mf, server, call, team) {
  const bucket = await mf.getR2Bucket('FILES');
  const prefix = `workspaces/1/${(await server.info('harbour')).incarnation}/`;
  const counts = async () => JSON.parse(await team.fileCounts());
  const keys = async () => (await bucket.list({ prefix })).objects.map(o => o.key);
  const upload = (body, who, status) => call('harbour/file.upload', body, who, status);
  const show = (file_id, who, status) => call('harbour/file.show', { file_id }, who, status);
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const png = Buffer.from('\x89PNG\r\n\x1a\nand so on', 'latin1');
  const input = { name: '../folder\\Frame 1.png', content: png.toString('base64'), type: 'text/plain', width: 5, height: 6 };
  await team.seedWriter();
  for (const [who, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
    [{ ...admin, origin: 'https://other.example' }, 403], [{ 'x-moot-user': '1' }, 401]]) await upload(input, who, status);
  await call('bikes/file.upload', input, writer, 401);
  await upload({ ...input, object_key: 'mine' }, admin, 400);
  await upload({ ...input, staged: { name: 'mine' } }, admin, 400);
  await upload({ ...input, user_id: 2 }, admin, 400);
  await upload({ ...input, width: 65536 }, admin, 400);
  assert.equal((await upload({ name: 'url' })).file, null);
  for (const [content, message] of [['!', 'This is not base64.'], [' \n', 'This file is empty.']]) {
    const { error } = await upload({ name: 'a', content }, admin, 400);
    assert.deepEqual([error.message, error.field], [message, 'content']);
  }
  const over = await upload({ name: 'a', content: Buffer.alloc(180001).toString('base64') }, admin, 413);
  assert.deepEqual([over.error.code, over.error.field], ['too_large', 'content']);
  await upload({ name: 'a', content: 'a'.repeat(256 * 1024) }, admin, 413);
  assert.deepEqual(await counts(), { files: 0, objects: 0 });
  assert.deepEqual(await keys(), []);

  const first = await upload(input, { ...writer, 'x-moot-user': '2', 'x-moot-workspace': '2' });
  const id = first.file.id;
  assert.deepEqual(first, { upload_url: null, expires_at: null, file: { id, user_id: 1, message_id: null, name: 'Frame 1.png',
    type: 'image/png', size: png.length, width: 5, height: 6, url: `/harbour/files/${id}/Frame%201.png`, created_at: first.file.created_at } });
  const [original] = await keys();
  assert.match(original.slice(prefix.length), /^[a-f0-9]{64}$/);
  assert.deepEqual(Buffer.from(await (await bucket.get(original)).arrayBuffer()), png);
  assert.equal((await mf.dispatchFetch(site + first.file.url)).status, 401);
  await team.inspectShows(true);
  assert.deepEqual(await show(id, workspaceToken), first.file);
  assert.equal(await team.inspectedBytes(), png.toString('hex'));
  const denied = await show(id, member, 404);
  assert.equal(await team.inspectedBytes(), null);
  assert.deepEqual(denied, await show(999, member, 404));
  for (const id of [Number.MAX_SAFE_INTEGER, 2 ** 53, Number.MIN_SAFE_INTEGER, -(2 ** 53)]) {
    assert.deepEqual(await show(id, admin, 404), denied);
  }
  await show(id, {}, 401);
  await call('bikes/file.show', { file_id: id }, admin, 404);
  assert.equal((await call('harbour/file.delete', { file_id: id }, admin, 400)).error.field, 'sure');

  const copies = await Promise.all([upload(input), upload(input)]);
  assert.notEqual(copies[0].file.id, copies[1].file.id);
  assert.deepEqual(await keys(), [original]);
  await team.shareFixtures(id, copies[0].file.id);
  await show(id, member, 404); // private channel
  assert.equal(await team.inspectedBytes(), null);
  await show(copies[0].file.id, member); // avatar
  assert.equal(await team.inspectedBytes(), png.toString('hex'));

  await team.inspectShows(false);
  await downloads(mf, server, team, call, await show(id), copies[0].file, png, original);
  for (const fault of ['get', 'missing reply']) {
    await server.faultAt(fault);
    const failed = await upload(input, admin, 503);
    assert.ok(!JSON.stringify(failed).includes('private'));
  }
  await server.faultAt(null);
  // Even identical bytes without the single-put checksum cannot be downloaded or shared.
  for (const broken of [Buffer.alloc(1), Buffer.alloc(png.length), png]) {
    await bucket.put(original, broken);
    await upload(input, admin, 503);
    assert.deepEqual(await keys(), [original]);
    assert.deepEqual(await counts(), { files: 3, objects: 1 });
  }
  await bucket.delete(original);
  await server.faultAt('put');
  await upload(input, admin, 503);
  assert.deepEqual(await counts(), { files: 3, objects: 1 });
  await server.faultAt(null);
  await upload(input);
  const [replacement] = await keys();
  assert.notEqual(replacement, original);
  // The download timeout can outlast the Workspace instance that held this probe.
  await team.inspectShows(true);
  await show(id);
  assert.equal(await team.inspectedBytes(), png.toString('hex'));
  await team.inspectShows(false);

  const small = { name: '..', type: 'image/png', content: 'aGk', width: 1, height: 2 };
  await server.faultAt('lost put');
  await upload(small, admin, 503);
  await server.faultAt(null);
  assert.deepEqual(await counts(), { files: 4, objects: 1 });
  assert.equal((await keys()).length, 2); // ambiguous writes are left for a sweep
  await server.faultAt('after publication');
  await upload(small, admin, 503);
  await server.faultAt(null);
  assert.deepEqual(await counts(), { files: 5, objects: 2 });
  const uncertain = await keys();
  assert.equal(uncertain.length, 3); // the committed object survived its lost reply
  await server.faultAt('get');
  await upload(small, admin, 503);
  await server.faultAt(null);
  assert.deepEqual(await keys(), uncertain);
  const retry = (await upload(small)).file;
  assert.deepEqual([retry.name, retry.type, retry.width, retry.height], ['file', 'application/octet-stream', null, null]);
  assert.deepEqual(await keys(), uncertain);
  const lines = Buffer.alloc(180000, 97).toString('base64').match(/.{1,76}/g).join('\r\n');
  const download = (file_id, status) => call('harbour/file.download', { file_id, inline: true }, admin, status);
  const plain = await download(retry.id);
  assert.deepEqual([plain.content, plain.content_is_base64], ['hi', false]);
  const unsafe = (await upload({ name: '"茶.svg', type: 'image/svg+xml', content: 'YQBi' })).file;
  const binary = await download(unsafe.id);
  assert.deepEqual([binary.content, binary.content_is_base64], ['YQBi', true]);
  const svg = await mf.dispatchFetch(binary.download_url);
  assert.equal(svg.headers.get('content-type'), 'application/octet-stream');
  assert.equal(svg.headers.get('content-disposition'), `attachment; filename="__.svg"; filename*=UTF-8''%22%E8%8C%B6.svg`);
  assert.equal(await svg.text(), 'a\0b');
  for (const extra of ['', 'a']) {
    const text = '🎉'.repeat(20_000) + extra;
    const item = (await upload({ name: 'emoji', content: Buffer.from(text).toString('base64') })).file;
    const result = await download(item.id, extra ? 400 : 200);
    if (extra) assert.equal(result.error.field, 'inline');
    else assert.equal(result.content, text);
  }
  const large = (await upload({ name: 'large', content: lines })).file;
  assert.equal(large.size, 180000);
  assert.equal((await download(large.id, 400)).error.field, 'inline');
  const picture = Buffer.concat([png, Buffer.alloc(180000 - png.length)]);
  const frame = (await upload({ name: 'large.png', content: picture.toString('base64') })).file;
  await held(server, null, () => server.holdBuffers(49 * 1024 * 1024), async () => {
    await download(frame.id, 503);
    assert.equal((await download(retry.id)).content, 'hi');
  });
  assert.equal((await download(frame.id)).content, picture.toString('base64'));
  assert.equal(await server.fits(50 * 1024 * 1024), true);
  console.log('PASS: inline text, binary, unsafe media type, UTF-16 limits, bounded inline buffers and retry');
  // Independent pressure cases share the same files, not a burst of attempts.
  await team.expireUploads();
  await uploadCapacity(mf, server, call, writer, { name: 'large', content: lines });
  await team.expireUploads();
  await streamedFiles(mf, server, team, call, writer, png, keys, counts);
  const fresh = { name: 'new', content: 'bmV3' };
  const initial = await keys(), start = await counts();
  await held(server, 'hold put', () => upload(fresh, writer, 401), async () => {
    await call('bikes/channel.show', general);
    await call('harbour/channel.show', general);
    assert.deepEqual(await counts(), start);
    await team.revokeWriter();
  });
  await team.seedWriter();
  await held(server, 'hold get', () => upload(input, writer, 403), async () => {
    await call('bikes/channel.show', general);
    await team.restrictWriter();
  });
  await held(server, 'hold put', () => upload(fresh, member, 404), () => team.deactivate());
  await team.reactivate();
  await held(server, 'hold put', () => upload(fresh, member, 404), async () => {
    await team.deactivate();
    await team.reactivate();
  });
  assert.deepEqual(await counts(), start);
  assert.deepEqual(await keys(), initial);
  const old = (await download(retry.id)).download_url;
  await held(server, 'hold put', () => upload(fresh, admin, 404), async () => {
    assert.equal((await server.remove('harbour'))[0], 200);
    await call('workspace.restore', { address: 'harbour' }); // same user and stamp, newer generation
  });
  assert.equal((await mf.dispatchFetch(old)).status, 410);
  assert.deepEqual(await counts(), start);
  assert.deepEqual(await keys(), initial); // remove only the refused fresh names, never the shared one

  await held(server, 'hold put', () => upload(fresh, admin, 503), async () => {
    await upload(fresh); // another first publication wins while the first put is waiting
    assert.equal((await keys()).length, initial.length + 2);
  });
  const winner = await keys();
  assert.equal(winner.length, initial.length + 1);
  await upload(fresh); // a clean retry verifies and shares the winner
  assert.deepEqual(await keys(), winner);
  assert.deepEqual(await counts(), { files: start.files + 2, objects: start.objects + 1 });
  await held(server, 'hold put', () => upload({ name: 'one', content: 'eA==' }, member, 413), () => team.fillAllowance());
  assert.deepEqual(await keys(), winner);
  const rows = await counts();
  assert.deepEqual(rows, { files: start.files + 3, objects: start.objects + 1 }); // just the synthetic quota row
  for (const content of ['aGk=', 'eA==']) assert.match((await upload({ name: 'a', content }, member, 413)).error.message, /1 GB/);
  assert.deepEqual(await keys(), winner);
  assert.deepEqual(await counts(), rows);
  const bikes = async () => (await bucket.list({ prefix: 'workspaces/2/' })).objects.map(o => o.key);
  const previous = await bikes();
  await held(server, 'hold put', () => call('bikes/file.upload', fresh, session('cal'), 401), () => server.forget(13));
  assert.deepEqual(await bikes(), previous);
  console.log('PASS: held R2 allows other calls, rechecks revoked sessions, token rights, generation, quota and concurrent publication');
  console.log('PASS: HTTP inline uploads, authorized R2 read-back, private files and avatars, limits, verified sharing, repair and lost replies');
  return retry;
}

// Only HTTP requests in this runtime. Holding a test stub to Server across the wait
// would hide workerd putting the idle object to sleep and dropping its address book.
async function idleFileAddresses(_, mf) {
  const call = operations(mf);
  const issue = () => call('harbour/file.upload', { name: 'idle.txt' });
  const state = async () => (await mf.dispatchFetch('http://127.0.0.1/', { headers: { 'file-memory': 'yes' } })).json();
  const first = await issue();
  await post(mf, first.upload_url, null, {}, 400);
  assert.equal((await state()).until, first.expires_at);
  await wait(16_000);
  const file = await post(mf, first.upload_url, 'idle');
  const released = await state();
  assert.equal(released.until, 0);
  await call('harbour/channel.show', general);
  await wait(16_000);
  assert.notEqual((await state()).born, released.born, 'Server should sleep after the last upload');

  const download = await call('harbour/file.download', { file_id: file.id });
  await wait(10);
  const second = await issue();
  assert.ok(second.expires_at > download.expires_at);
  assert.equal((await state()).until, second.expires_at);
  await post(mf, second.upload_url, 'two');
  await call('harbour/channel.show', general);
  assert.equal((await state()).until, download.expires_at);
  await wait(16_000);
  const bytes = await mf.dispatchFetch(download.download_url);
  assert.equal(bytes.status, 200);
  assert.equal(await bytes.text(), 'idle');
  assert.equal((await state()).until, download.expires_at);
  console.log('PASS: idle upload retry and download survive sleep intervals, last use releases Server and never extends a grant');
}

export async function filePages(run, policy) {
  const html = '<!doctype html><title>moot fixture</title><div id="root"></div>';
  const opened = [{ accept: 'text/html,application/xhtml+xml,*/*;q=0.8' }, { accept: '*/*', 'sec-fetch-mode': 'navigate' }];
  const denied = site + '/harbour/files/1/private.txt?detail=not-a-real-secret';
  const headers = { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'public, max-age=3600',
    'content-security-policy': "default-src *", 'set-cookie': 'private=not-real', etag: 'private', 'x-asset': 'private' };
  let calls = 0, clean = true, asset = () => new Response(html, { headers });
  const fetch = request => {
    calls++;
    clean &&= request.method === 'GET' && request.url === site + '/index.html' && !request.body &&
      [...request.headers.keys()].every(name => name === 'host');
    return asset();
  };
  const original = async (response, status, method) => {
    assert.equal(response.status, status);
    assert.equal(response.headers.get('content-type'), 'application/json');
    assert.equal(response.headers.get('cache-control'), 'no-store');
    if (method === 'HEAD') assert.equal(await response.text(), '');
    else return (await response.json()).error;
  };
  await run(async (_, mf) => {
    const { call, create, team, server } = await fixture(mf);
    await server.seed();
    await create('harbour');
    await team(1).seed();
    await call('invite.join', link, member);
    const { file } = await call('harbour/file.upload', { name: 'private.txt', content: 'aGk=' });
    await team(1).attachFiles(1, [file.id], '', null, 2);
    const { download_url: keyed } = await call('harbour/file.download', { file_id: file.id });
    const get = (url, headers, method) => mf.dispatchFetch(url, { method, headers, redirect: 'manual' });
    const post = path => mf.dispatchFetch(site + path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' });
    const info = await post('/api/v1/server%2Einfo');
    assert.equal(info.status, 200);
    const { version } = await info.json();
    const unknown = await original(await post('/harbour/api/v1/message%2Esned'), 404, 'POST');
    assert.deepEqual([unknown.code, unknown.message],
      ['no_operation', `This moot (${version}) has no message.sned. It may be older than your program.`]);
    for (const id of ['nothing', 'openapi.json', '%3Cb%3E.x', 'message%252Esned', 'message%2Esned%ff', `a.${'b'.repeat(70)}`]) {
      const error = await original(await get(`${site}/harbour/api/v1/${id}`, opened[0], 'POST'), 404, 'POST');
      assert.deepEqual([error.code, error.message], ['not_found', 'There is nothing here.']);
    }
    const page = async (url, who, status, method) => {
      const before = calls;
      const response = await get(url, { range: 'bytes=1-2', 'if-none-match': '*', ...who,
        referer: 'https://other.example/private', 'x-moot-user': 'private' }, method);
      assert.equal(response.status, status);
      assert.equal(await response.text(), method === 'HEAD' ? '' : html);
      assert.equal(calls, before + 1);
      assert.ok(clean, 'the asset request included a caller-controlled value');
      assert.deepEqual(Object.fromEntries([...response.headers].filter(([name]) => name !== 'content-length')), {
        'cache-control': 'no-store', 'content-security-policy': policy, 'content-type': 'text/html; charset=utf-8',
        'referrer-policy': 'same-origin', 'x-content-type-options': 'nosniff',
      });
    };
    for (const method of ['GET', 'HEAD']) {
      for (const open of opened) {
        for (const [who, status] of [[{}, 401], [session('cal'), 404], [member, 404], [{ ...admin, ...serverToken }, 401]]) {
          for (const url of [denied, site + '/harbour/files/999/none', site + '/nowhere/files/1/none',
            site + '/harbour/files/9223372036854775807/none', site + '/harbour/files/18446744073709551616/none']) {
            await page(url, { ...open, ...who }, status, method);
          }
        }
      }
    }
    console.log('PASS: GET and HEAD file pages for signed-out, nonmember, hidden, missing and oversized ids use only the trusted root and native policy');

    for (const method of ['GET', 'HEAD']) {
      // Native matches the literal path before decoding parameters. These are ordinary missing workspaces.
      for (const first of ['%61pi', '%66iles', '%61ssets', 'API', 'settings']) {
        await page(`${site}/${first}/files/%31/a%2Fb`, opened[0], 401, method);
      }
      const before = calls;
      await server.faultAt('before Call');
      for (const first of ['api', 'files']) {
        for (const [suffix, who] of [['1/a', opened[0]], ['%31/a%2Fb', { ...admin, ...opened[1] }],
          ['1/a', member], ['1/a?key=not-a-real-key', opened[0]]]) {
          const response = await get(`${site}/${first}/files/${suffix}`, who, method);
          const error = await original(response, 404, method);
          assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
          assert.equal(response.headers.get('referrer-policy'), 'same-origin');
          if (method === 'GET') assert.deepEqual([error.code, error.message, error.open_url],
            ['not_found', 'There is nothing here.', null]);
        }
      }
      await server.faultAt(null);
      // /assets/ instead gets the native missing-asset response only in place of a page.
      const path = site + '/assets/files/1/a';
      for (const who of [opened[0], { ...admin, ...opened[1] }]) {
        const response = await get(path, who, method);
        assert.equal(response.status, 404);
        assert.equal(response.headers.get('content-type'), null);
        assert.equal(response.headers.get('cache-control'), 'no-cache');
        assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
        assert.equal(response.headers.get('referrer-policy'), 'same-origin');
        assert.equal(await response.text(), '');
      }
      await original(await get(path, {}, method), 401, method);
      await original(await get(path, admin, method), 404, method);
      await original(await get(path + '?key=not-a-real-key', opened[0], method), 410, method);
      assert.equal(calls, before, 'a reserved prefix must not request the shell');
    }
    console.log('PASS: literal api and files precede file admission; assets suppresses only pages, never JSON or ended addresses');

    const before = calls;
    for (const method of ['GET', 'HEAD']) {
      for (const within of [{}, { accept: '*/*' }, { accept: 'image/avif,image/webp,*/*;q=0.8', 'sec-fetch-mode': 'no-cors' }]) {
        await original(await get(denied, within, method), 401, method);
        await original(await get(denied, { ...member, ...within }, method), 404, method);
      }
      await original(await get(denied + '&key=not-a-real-key', { ...admin, ...opened[0] }, method), 410, method);
      for (const [url, who] of [[denied, admin], [keyed, {}]]) {
        const direct = await get(url, { ...who, ...opened[0] }, method);
        assert.equal(direct.status, 200);
        assert.ok(direct.headers.get('content-security-policy').endsWith('; sandbox'));
        assert.equal(await direct.text(), method === 'HEAD' ? '' : 'hi');
        for (const [ranges, status] of [[{ range: 'bytes=1-' }, 206], [{ 'if-none-match': '*' }, 304], [{ range: 'bytes=99-' }, 416]]) {
          const bytes = await get(url, { ...who, ...opened[1], ...ranges }, method);
          assert.equal(bytes.status, status);
          assert.ok(!bytes.headers.get('content-type')?.includes('html'));
          await bytes.arrayBuffer();
        }
      }
      const api = await get(site + '/harbour/api/v1/file.download', opened[0], method);
      assert.equal(api.status, 404);
      assert.match(api.headers.get('content-type'), /application\/json/);
      if (method === 'GET') assert.equal((await api.json()).error.code, 'no_operation');
      else assert.equal(await api.text(), '');
      await original(await get(site + '/files/1/a', opened[0], method), 404, method);
      for (const url of [site + '/harbour/%66iles/1/a', site + '/harbour/files/1', site + '/harbour/files/1/a/b',
        site + '/worker.mjs', site + '/moot_cloudflare_bg.wasm',
        site + '/assets/worker.mjs', site + '/assets/missing.js', 'https://other.example/harbour/files/1/a']) {
        const response = await get(url, opened[0], method);
        assert.equal(response.status, 404);
        assert.equal(await response.text(), '');
      }
    }
    await call('harbour/file.download', { file_id: file.id }, { ...member, ...opened[0] }, 404);
    assert.equal((await get(denied, opened[0], 'POST')).status, 404);
    await server.faultAt('get');
    await original(await get(denied, { ...admin, ...opened[0] }, 'GET'), 503, 'GET');
    await server.faultAt(null);
    assert.equal(calls, before);
    const bucket = await mf.getR2Bucket('FILES');
    await bucket.delete((await bucket.list()).objects[0].key);
    await page(keyed, { ...opened[0], 'if-none-match': '"miss"' }, 404, 'GET'); // A real key must not reach the binding either.
    console.log('PASS: no shell for API, pictures, programs, successful files, ranges, failed storage, ended keys, other origins or Worker sources; no key forwarded on missing bytes');

    const plain = await original(await get(denied, member, 'GET'), 404, 'GET');
    for (const broken of [() => new Response('private', { status: 404, headers }),
      () => new Response('private', { headers: { 'content-type': 'text/htmlx' } }),
      () => new Response('private', { headers: { ...headers, 'content-range': 'bytes 0-6/100' } }),
      () => new Response('private', { status: 302, headers: { ...headers, location: site + '/elsewhere' } }),
      () => new Response('', { headers }), () => new Response(Uint8Array.of(255), { headers }),
      () => new Response('x'.repeat(256 * 1024 + 1), { headers })]) {
      asset = broken;
      const before = calls;
      assert.deepEqual(await original(await get(denied, { ...member, ...opened[0] }, 'GET'), 404, 'GET'), plain);
      await original(await get(denied, opened[1], 'HEAD'), 401, 'HEAD');
      assert.equal(calls, before + 2, 'never follow an asset redirect');
    }
  }, fetch);
  await run(async (_, mf) => {
    await original(await mf.dispatchFetch(denied, { headers: opened[0] }), 401, 'GET');
    console.log('PASS: missing, redirected, invalid, oversized and failed assets preserve the original file refusal');
    const start = performance.now();
    const result = await mf.dispatchFetch('http://127.0.0.1/', {
      headers: { 'slow-assets': 'yes' }, signal: AbortSignal.timeout(40_000),
    });
    assert.deepEqual(await result.json(), [Array(4).fill([401, 'unauthorized']), ['late', 'rejected', 'slow']]);
    assert.ok(performance.now() - start >= 29_000);
    console.log('PASS: one shell deadline covers fetch and body, cancels even late bodies and releases buffers without waiting for cancellation');
  });
}

async function fileTransfers(run) {
  let saved, expired, expiredUpload;
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    for (const address of ['harbour', 'bikes']) {
      const { id } = await create(address);
      await team(id).seed();
      await call('invite.join', { url: link.url.replace('harbour', address) }, address === 'harbour' ? member : session('cal'));
    }
    saved = await inlineFiles(mf, server, call, team(1));
    expiredUpload = (await call('harbour/file.upload', { name: 'restart' })).upload_url;
    expired = (await call('harbour/file.download', { file_id: saved.id })).download_url;
  });
  await run(async (_, mf) => {
    const { server, call, team } = await fixture(mf);
    assert.equal((await mf.dispatchFetch(expired, { headers: admin })).status, 410);
    await post(mf, expiredUpload, 'x', admin, 410);
    const restored = await mf.dispatchFetch(site + saved.url, { headers: admin });
    assert.equal(await restored.text(), 'hi');
    console.log('PASS: a new Server instance forgets file keys, not R2 bytes');
    await team(1).inspectShows(true);
    assert.deepEqual(await call('harbour/file.show', { file_id: saved.id }), saved);
    assert.equal(await team(1).inspectedBytes(), Buffer.from('hi').toString('hex'));
    await team(1).inspectShows(false);
    const started = performance.now();
    const result = await mf.dispatchFetch('http://127.0.0.1/', {
      headers: { 'slow-json': 'yes' }, signal: AbortSignal.timeout(40_000),
    });
    assert.deepEqual(await result.json(), [503, 401, 403, 400, 'The request broke off.', 3]);
    const elapsedBody = performance.now() - started;
    assert.ok(elapsedBody >= 3900 && elapsedBody < 10_000);
    console.log('PASS: incomplete inline JSON releases buffers and reports timeout only after admission');

    // The counted 50 MB stream can itself take more than ten seconds. Time the idle read alone.
    const raw = await mf.dispatchFetch('http://127.0.0.1/', {
      headers: { 'slow-raw': 'yes' }, signal: AbortSignal.timeout(90_000),
    });
    const tooBig = [413, 'plan.pdf is too big. The limit is 50 MB.'];
    const { elapsed, replies } = await raw.json();
    assert.deepEqual(replies, [tooBig, tooBig,
      [400, 'The request broke off.'], [400, 'The request broke off.'], [200, 3]]);
    assert.ok(elapsed >= 29_000 && elapsed < 40_000);
    assert.equal(await server.fits(50 * 1024 * 1024), true);
    await until(async () => await server.repairWake() > Date.now(), 'manual repair deadline left overdue');
    console.log('PASS: oversized Content-Length and chunked body, short body and raw idle deadline release buffers and allow same-key retry');
  });
}

async function liveUploads(_, mf) {
  const { server, call, create, team } = await fixture(mf);
  await server.seed();
  await create('harbour');
  const ws = team(1);
  await ws.seed();
  await call('invite.join', link, member);
  await server.disarm();
  await server.faultAt('repair arm');
  const name = { name: 'New harbour' };
  for (const [who, status] of [[{}, 401], [member, 403], [workspaceToken, 403]]) {
    await call('harbour/workspace.update', name, who, status);
  }
  await call('workspace.create', { ...name, address: 'other' }, member, 403);
  await call('workspace.delete', { address: 'harbour' }, member, 403);
  await call('harbour/user.deactivate', { user: 2 }, admin, 400);
  assert.equal(await server.armAttempts(), 0);
  await call('harbour/workspace.update', name, admin, 503);
  await call('harbour/user.deactivate', { user: 2, sure: true }, admin, 503);
  assert.equal(await server.armAttempts(), 2);
  assert.equal(await server.repairWake(), null);
  assert.equal((await server.info('harbour')).dirty, 0);
  await server.socketFixture('extra session');
  await server.faultAt('expire on arm');
  await call('harbour/workspace.update', name, session('extra'), 401);
  await server.faultAt(null);
  assert.equal((await server.info('harbour')).dirty, 0);
  const boot = await call('harbour/client.boot', {}, member);
  assert.equal(boot.workspace.name, 'Team harbour');
  console.log('PASS: denied and unconfirmed changes never arm repair, failed arm and expiry during arm prevent mutation');

  let since = boot.seq;
  const reader = await openSocket(mf, `${site}/harbour/api/v1/events?since=${since}`, member);
  const next = async () => JSON.parse((await reader.next()).data);
  assert.equal((await next()).type, 'presence');
  assert.equal((await next()).seq, since);
  const delivered = async type => {
    const replay = await call('harbour/event.list', { since }, member);
    assert.deepEqual(replay.items.map(e => e.type), [type]);
    const event = await next();
    assert.deepEqual(event, replay.items[0]);
    since = replay.seq;
    return event.data;
  };
  const upload = async bytes => (await call('harbour/file.upload', {
    name: 'picture.gif', content: Buffer.from('GIF89a' + bytes).toString('base64'),
  })).file;
  const first = await upload('one'), second = await upload('two');
  const note = { ...general, text: 'Watch', nonce: 'one', file_ids: [first.id, second.id] };
  assert.ok(await ws.transferWake() < await ws.retentionWake());
  await server.faultAt('after Call');
  await call('harbour/message.send', note, admin, 503);
  await server.faultAt(null);
  const sent = (await delivered('message.created')).message;
  assert.deepEqual(sent.files.map(file => file.id), note.file_ids);
  assert.deepEqual(await call('harbour/message.send', note), sent);
  assert.equal(await ws.transferWake(), await ws.retentionWake());
  await call('harbour/file.show', { file_id: second.id }, member);
  const remove = { file_id: first.id, sure: true };
  await server.faultAt('after Commit');
  await call('harbour/file.delete', remove, admin, 503);
  await server.faultAt(null);
  await call('harbour/file.delete', remove, admin, 404);
  assert.deepEqual((await delivered('message.updated')).message.files.map(file => file.id), [second.id]);
  await call('harbour/message.delete', { message_id: sent.id, sure: true });
  assert.deepEqual((await delivered('message.deleted')).message.files, []);
  await call('harbour/file.show', { file_id: second.id }, member, 404);
  const portrait = await upload('portrait');
  const change = { avatar_id: portrait.id, name: 'Ana B', notify: 'none' };
  await server.faultAt('after Directory');
  await call('harbour/user.update', change, admin, 503);
  await server.faultAt(null);
  const current = await call('harbour/user.update', change);
  assert.deepEqual((await delivered('user.updated')).user, current.user);
  assert.equal(current.user.avatar_url, portrait.url);
  assert.equal((await call('harbour/file.show', { file_id: portrait.id }, member)).id, portrait.id);
  await call('harbour/user.update', { remove_avatar: true });
  assert.equal((await delivered('user.updated')).user.avatar_url, null);
  reader.socket.close();
  console.log('PASS: real uploads, lost send, file and message deletion, profile retry and private notification agree live and on replay');

  // The sender's page can start reading a picture before message.send attaches it.
  const preview = await upload('preview');
  const picture = await held(server, 'hold get', () => mf.dispatchFetch(site + preview.url, { headers: admin }),
    () => call('harbour/message.send', { ...general, file_ids: [preview.id] }));
  assert.equal(picture.status, 200);
  assert.equal(await picture.text(), 'GIF89apreview');
  console.log('PASS: sending a picture during its R2 read still gives the sender the original bytes');

  const bot = await call('harbour/user.create_bot', { handle: 'stock', name: 'Bot' });
  const rename = { user: 'stock', handle: 'stores' };
  const changed = await call('harbour/user.update', rename);
  assert.deepEqual(await call('harbour/user.update', rename), changed);
  assert.equal(await ws.receipts(), 1);
  await call('harbour/user.deactivate', { user: bot.id, sure: true });
  assert.equal(await ws.receipts(), 0);
  await call('harbour/user.reactivate', { user: bot.id });
  await call('harbour/user.update', rename, admin, 404);
  console.log('PASS: a bot rename receipt cannot cross deactivation and reactivation');
}

async function competingCleanup(_, mf) {
  const { server, call, create, team } = await fixture(mf);
  await server.seed();
  await create('harbour');
  const ws = team(1);
  const due = Date.now() + 86_400_000;
  await ws.fillBatch(due - 86_400_000);
  await ws.expiryBacklog(due, 65);
  const earlier = due - 10_000;
  await ws.wakeAt(earlier);
  await ws.sweep(earlier - 1000);
  assert.equal(await ws.transferWake(), earlier);
  assert.equal((await ws.sweep(earlier)).alarm, due);
  await ws.faultAt('delete');
  const batch = await ws.sweep(due);
  assert.deepEqual([batch.links, batch.people, batch.alarm], [1, 1, due + 100]);
  assert.equal(JSON.parse(await ws.cleanup()).pending, 50);
  await ws.faultAt(null);
  const uploads = await ws.sweep(batch.alarm);
  assert.deepEqual([uploads.links, uploads.people, uploads.alarm], [1, 1, due + 1000]);
  assert.equal(JSON.parse(await ws.cleanup()).loose, 0);
  const last = await ws.sweep(uploads.alarm);
  assert.deepEqual([last.links, last.people, last.alarm], [0, 0, due + 60_000]);
  assert.equal((await ws.sweep(last.alarm)).alarm, await ws.eventWake());
  assert.equal(JSON.parse(await ws.cleanup()).pending, 0);
  console.log('PASS: simultaneous membership and upload expiry preserve earlier wakes, bounded continuations and R2 retries');

  assert.equal((await server.remove('harbour'))[0], 200);
  await server.age('harbour', 15, false);
  const late = await held(server, 'hold list', () => server.runRepair(), async () => {
    assert.equal(await ws.sealed(), true);
    await wait(2100); // The trigger and Forget share the same two-second handoff deadline.
  });
  assert.equal(late, false);
  assert.equal((await server.info('harbour')).files_gone, 1);
  assert.equal(await ws.sealed(), true);
  assert.equal(await server.armed(), true);
  await server.faultAt('before list');
  assert.equal(await server.runRepair(), true);
  assert.equal(await server.info('harbour'), undefined);
  assert.equal(await ws.state(), null);
  console.log('PASS: a late R2 drain records removal but leaves Forget to a fresh repair turn without listing twice');
}

async function rawCalls(_, mf) {
  const { server, call, create, team } = await fixture(mf);
  await server.seed();
  await create('harbour');
  const ws = team(1);
  await ws.seedWriter();
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const count = async () => (await call('harbour/token.list', {})).items[0].last_hour;
  assert.equal(await count(), 0);
  const address = (await call('harbour/file.upload', { name: 'note' }, writer)).upload_url;
  assert.equal(await count(), 1);
  await post(mf, address, 'keyed');
  assert.equal(await count(), 2);
  await post(mf, files + '?name=note', 'direct', writer);
  assert.equal(await count(), 3);
  await ws.primeAllowance('uploads', 1, 60_000);
  await post(mf, files + '?name=note', 'limited', writer, 429);
  assert.equal(await count(), 3);
  console.log('PASS: token calls count issuance and admitted keyed and direct raw uploads, not rechecks or uploader refusal');

  await ws.expireUploads();
  const late = (await call('harbour/file.upload', { name: 'late' }, writer)).upload_url;
  const now = Date.now();
  await server.at(now);
  await held(server, 'hold put', () => post(mf, late, 'once', {}, 503), async () => {
    await server.at(now + 5000); // storage does not spend the next gated handoff budget
    await server.faultAt('slow publication');
  });
  await server.at(null);
  await server.faultAt(null);
  await post(mf, late, 'twice', {}, 410);
  assert.equal(JSON.parse(await ws.cleanup()).files, 3);
  assert.equal(await count(), 5);
  console.log('PASS: raw inspection gets a fresh turn after R2, timed out publication consumes the claim once');
}

async function handoffFence(_, mf) {
  const { server, call, create, team } = await fixture(mf);
  await server.seed();
  await create('harbour');
  const ws = team(1);
  await ws.seed();
  const mine = async () => (await call('account.show', {}, member)).workspaces.map(w => w.address);
  for (const fault of ['skew', 'repair', 'expired', 'receipt']) {
    const committed = fault === 'receipt', skew = fault === 'skew' || fault === 'repair';
    const start = Date.now();
    if (skew) await server.at(start);
    await server.faultAt(committed ? 'delay receipt' : 'delay join');
    await call('invite.join', link, member, 503);
    assert.equal(await server.isHeld(), 1);
    assert.equal((await server.info('harbour')).dirty, 1);
    // A different request can publish a full projection before the old RPC finishes.
    if (skew) {
      await server.at(start + 2010);
      await ws.freezeAdmission(start + 1990); // Workspace still accepts the original deadline.
    }
    if (fault === 'repair') assert.equal(await server.runRepair(), true);
    else await call('invite.join', link, admin);
    const projected = await server.info('harbour');
    assert.equal(projected.dirty, 0);
    assert.equal(projected.memberships, committed ? 2 : 1);
    const before = await ws.state();
    const delivered = await server.releaseJoin();
    await ws.freezeAdmission(null);
    await server.at(null);
    assert.equal(await ws.state(), before, fault);
    assert.equal(delivered, committed);
    const after = await server.info('harbour');
    assert.deepEqual([after.dirty, after.memberships], [0, projected.memberships]);
    assert.deepEqual(await mine(), committed ? ['harbour'] : []);
    await call('harbour/channel.show', general, member, committed ? 200 : 404);
  }
  await call('invite.join', link, member);
  assert.equal(JSON.parse(await ws.state()).used, 1);
  console.log('PASS: skewed clocks cannot undo a clean join or repair projection; a lost receipt keeps the committed join');
}

async function projectionOrder(run) {
  const start = Date.now();
  const open = async mf => {
    const { server, call, create, team } = await fixture(mf);
    const ws = team(1);
    await server.at(start);
    await ws.freezeAdmission(start);
    return { server, call, create, ws, team };
  };
  let mark;
  await run(async (_, mf) => {
    const { server, create, ws } = await open(mf);
    await server.seed();
    await server.faultAt('defer Initialize');
    await create('harbour', 503);
    assert.equal(await server.order(), 2);
    assert.equal(await ws.order(), 0);
    assert.equal(await ws.state(), null);
  });
  await run(async (_, mf) => {
    const { server, call, ws } = await open(mf);
    // Restart lost the empty object's one-use reservation. Repair must probe again.
    assert.equal(await server.releaseDeferred(), false);
    assert.equal(await ws.state(), null);
    assert.equal(await ws.order(), 0);
    await server.faultAt('older probe');
    assert.equal(await server.runRepair(), true);
    assert.equal(await ws.order(), 5); // fresh Probe, Initialize and Reconcile
    await ws.seed();
    await server.faultAt('defer Join');
    await call('invite.join', link, member, 503);
    assert.equal(await server.runRepair(), true);
    assert.equal((await server.info('harbour')).dirty, 0);
    mark = await server.order();
    assert.equal(mark, 8); // Join followed by Advance and Reconcile
    assert.equal(await ws.order(), mark);
  });
  await run(async (_, mf) => {
    const { server, call, create, ws, team } = await open(mf);
    assert.equal(await server.order(), mark);
    assert.equal(await ws.order(), mark);
    assert.equal(await server.releaseDeferred(), false);
    assert.equal(JSON.parse(await ws.state()).used, 0);
    assert.deepEqual((await call('account.show', {}, member)).workspaces, []);
    await call('invite.show', link, member);
    await call('harbour/channel.show', general);
    await call('harbour/presence.set', { state: 'active' });
    const reader = await openSocket(mf, `${site}/harbour/api/v1/events`, admin);
    assert.equal(JSON.parse((await reader.next()).data).type, 'presence');
    reader.socket.close();
    assert.equal(await server.order(), mark);
    assert.equal(await ws.order(), mark);
    console.log('PASS: durable handoff order across restart, no fence writes on ordinary reads, presence or streams');

    await server.order(mark - 1); // a rolled-back counter cannot reuse a settled number
    await call('invite.join', link, member, 503);
    assert.equal(JSON.parse(await ws.state()).used, 0);
    await call('invite.join', link, member);
    const bot = await ws.seedBot('helper');
    await ws.faultAt('rollback profile');
    await call('harbour/user.update', { user: bot, name: 'Never' }, admin, 500);
    await ws.faultAt(null);
    assert.equal(await ws.order(), mark + 2); // independent of the SQL rollback
    for (const [command, op, input, who] of [
      ['Directory', 'user.deactivate', { user: 2, sure: true }, admin],
      ['Commit', 'token.revoke', { sure: true }, workspaceToken],
    ]) {
      const before = await server.order();
      await server.faultAt(`defer ${command}`);
      await call(`harbour/${op}`, input, who, 503);
      assert.equal(await ws.order(), before + 2); // SameMember or TokenWorks settled the departure
      assert.equal(await server.releaseDeferred(), false);
    }
    await call('harbour/channel.show', general, member);
    await call('harbour/channel.show', general, workspaceToken);
    console.log('PASS: reused orders and delayed departures fail closed after rollback and revalidation');

    await server.faultAt('defer Initialize');
    await create('bikes', 503);
    const bikes = team(2);
    await bikes.freezeAdmission(start);
    assert.equal(await server.runRepair(), true);
    assert.equal((await server.remove('bikes'))[0], 200);
    await server.age('bikes', 15, false);
    assert.equal(await server.runRepair(), true);
    assert.equal(await server.info('bikes'), undefined);
    assert.equal(await server.releaseDeferred(), false);
    assert.equal(await bikes.state(), null);
    assert.equal(await bikes.order(), 0);
    await server.order(Number.MAX_SAFE_INTEGER);
    const before = await ws.order();
    await call('invite.join', link, admin, 503);
    assert.equal(await ws.order(), before);
    await call('harbour/channel.show', general);
    assert.equal(await server.order(), Number.MAX_SAFE_INTEGER);
    console.log('PASS: a stale Initialize cannot recreate purged data, no tombstone, exhausted counters never wrap');
  });
}

async function slowGuard(_, mf) {
  const { server, call, create, team } = await fixture(mf);
  await server.seed();
  await create('harbour');
  const ws = team(1);
  await ws.seed();
  const revoke = { invite_id: 1, sure: true };
  for (const fault of ['slow alarm', 'late prearm']) {
    const now = Date.now(), prior = await ws.transferWake();
    await server.at(now);
    await ws.freezeAdmission(now);
    await ws.faultAt(fault);
    await call('harbour/invite.revoke', revoke, admin, 503);
    assert.equal(await ws.alarmAttempts(), 1);
    if (fault === 'slow alarm') assert.equal(await ws.transferWake(), prior); // rollback inside the alarm transaction
    else assert.equal(await ws.transferWake(), now + 60_000); // alarm committed, but no revocation
    await ws.faultAt(null);
    await ws.freezeAdmission(null);
    await server.at(null);
    await call('invite.show', link, member);
  }
  await call('harbour/invite.revoke', revoke);
  await call('invite.show', link, member, 410);
  console.log('PASS: expiry while arming the Workspace alarm prevents the confirmed mutation');
}

async function startup(run) {
  await run(async (_, mf) => {
    const { server, create, team } = await fixture(mf);
    await server.seed();
    await team(1).faultAt('first guard');
    await create('harbour');
    assert.equal((await server.info('harbour')).ready, 1);
    assert.equal(await team(1).order(), 3); // Probe, Initialize, Reconcile. No second command.
  });
  await run(async (_, mf) => {
    const { call, team } = await fixture(mf);
    await team(1).faultAt('slow reopen');
    await call('harbour/channel.show', general);
    await team(1).faultAt('stuck reopen');
    await call('harbour/channel.show', general); // A warm call needs no start.
  });
  await run(async (_, mf) => {
    const { call, team } = await fixture(mf);
    await team(1).faultAt('stuck reopen');
    const began = Date.now();
    await call('harbour/channel.show', general, admin, 503);
    const elapsed = Date.now() - began;
    assert.ok(elapsed >= 4900 && elapsed < 7000, String(elapsed));
    await team(1).faultAt(null);
    await call('harbour/channel.show', general);
  });
  console.log('PASS: first alarm and reopen have their own bounded startup time; warm calls use the ordinary handoff');
}

async function upgradedAlarm(_, mf) {
  const { server, create } = await fixture(mf);
  await server.seed();
  const now = Date.now();
  await server.at(now);
  await server.faultAt('slow create');
  const lost = await create('harbour', 503); // Probe took 1200 ms, then Initialize took 900 ms.
  assert.equal(lost.error.message, 'That didn’t work. Try again.');
  assert.equal(await server.lastLookup(), '1:Initialize');
  assert.equal((await server.info('harbour')).ready, 0);
  await server.faultAt(null);
  await server.at(null);
  assert.deepEqual(await server.legacyAlarm(), [true, true, true]);
  assert.equal((await server.info('harbour')).ready, 1);
  assert.equal((await create('harbour', 409)).error.field, 'address');
  console.log('PASS: cumulative handoff deadline, unmarked repair survives earlier heartbeat and access expiry, heartbeat alone creates no repair');
}

const handles = async (team, id) => JSON.parse(await team.handles(id));

async function accounts(server, call, team) {
  const token = grant => ({ authorization: `Bearer moot_server_not-a-real-token-${grant}` });
  // The token works at admission, then expires while account.show waits for a workspace.
  await server.faultAt('expire server token');
  await call('account.show', {}, token('idle'));
  await server.faultAt(null);
  await call('account.show', {}, token('idle'), 401);
  for (const op of ['account.list', 'account.update']) {
    await call(op, {}, {}, 401);
    await call(op, {}, { ...admin, ...workspaceToken }, 401);
    await call(op, {}, { ...admin, ...serverToken }, 403);
    await call(`harbour/${op}`, {}, admin, 404);
  }
  for (const who of [member, token('member'), token('write'), token('expired')]) {
    await call('account.list', { cursor: 'bad' }, who, 403);
  }
  const first = await call('account.list', { limit: 2 }, token('manage'));
  assert.deepEqual([first.count, first.truncated, first.next_cursor], [2, true, '12']);
  assert.deepEqual(first.items.map(a => [a.handle, a.workspace_addresses]),
    [['ana', ['bikes', 'harbour']], ['ben', ['harbour']]]);
  const ben = (await call('account.show', {}, member)).account;
  assert.deepEqual(first.items[1], { ...ben, last_used_at: ben.created_at, workspace_addresses: ['harbour'] });
  const last = await call('account.list', { cursor: first.next_cursor });
  assert.deepEqual([last.count, last.limit, last.truncated, last.next_cursor, last.items[0].handle], [1, 200, false, null, 'cal']);
  assert.equal((await call('account.list', { limit: 5000 })).limit, 1000);
  assert.equal((await call('account.list', { cursor: '9223372036854775807' })).count, 0);
  for (const cursor of ['0', '-1', 'x', '9223372036854775808']) {
    assert.equal((await call('account.list', { cursor }, admin, 400)).error.field, 'cursor');
  }
  await call('account.list', { limit: 0 }, admin, 400);
  const rename = (handle, who, status) => call('account.update', { handle }, who, status);
  for (const handle of ['@all', '123', 'x'.repeat(33)]) {
    assert.equal((await rename(handle, member, 400)).error.field, 'handle');
  }
  await call('account.update', { account: 'ben', handle: 'other' }, admin, 400);
  await team(2).bot('robot');
  for (const handle of ['@Ben', '@Robot']) {
    const { error } = await rename(handle, token('write'), 409);
    assert.deepEqual([error.field, error.message], ['handle', 'That handle is taken.']);
  }
  // The account has no user in bikes, so the bot there keeps its handle and does not block this change.
  assert.equal((await rename('robot', { ...admin, ...token('member') })).id, 12);
  assert.deepEqual((await call('account.list', {})).items.map(a => a.handle), ['ana', 'robot', 'cal']);
  assert.deepEqual(await handles(team(2), 3), ['robot', []]);
  await rename('ben', member);
  await server.faultAt('after HandleOfBot');
  await rename('never', admin, 503);
  assert.equal((await call('account.show', {})).account.handle, 'ana');
  assert.equal((await server.info('harbour')).dirty, 0);
  await server.disarm();
  await server.faultAt('before Reconcile');
  assert.equal((await rename(' @Ana-L ', token('write'))).handle, 'ana-l');
  assert.equal(await server.armed(), true);
  for (const address of ['harbour', 'bikes']) assert.equal((await server.info(address)).dirty, 1);
  assert.deepEqual(await handles(team(1), 1), ['ana', []]);
  await server.faultAt(null);
  // An existing member retrying a join must not clear the pending handle repair without copying it.
  await call('invite.join', link, member);
  assert.equal((await server.info('harbour')).dirty, 0);
  assert.deepEqual(await handles(team(1), 1), ['ana-l', ['ana-l']]);
  assert.equal(await server.runRepair(), true);
  await rename('ana', member, 409);
  await server.faultAt('after Reconcile');
  await rename('ana-m', token('expired')); // A former manage grant can still write.
  await server.faultAt(null);
  for (const address of ['harbour', 'bikes']) assert.equal((await server.info(address)).dirty, 1);
  assert.equal(await server.runRepair(), true);
  await rename('ana-m');
  for (const id of [1, 2]) assert.deepEqual(await handles(team(id), 1), ['ana-m', ['ana-l', 'ana-m']]);
  for (const handle of ['a'.repeat(32), 'ana-4', 'ana-5']) await rename(handle);
  assert.match((await rename('ana-6', admin, 409)).error.message, /5 times this month/);
  await rename('ana-l');
  await rename('ana-6', admin, 409);
  console.log('PASS: account pages, roles, token grants, handle conflicts and retention, armed repair before and after a lost copy');
}

export async function renew(mf, who, link) {
  const response = await mf.dispatchFetch(`${site}/api/v1/auth.use_link`, { method: 'POST',
    headers: { ...who, 'content-type': 'application/json' },
    body: JSON.stringify({ token: new URL(link.url).hash.slice(1) }) });
  assert.equal(response.status, 200);
  await response.json();
  return { origin: site, cookie: response.headers.get('set-cookie').split(';')[0] };
}

async function fileCookies(_, mf) {
  const { server, call, create } = await fixture(mf);
  await server.seed();
  await create('harbour');
  let browser = await renew(mf, admin, await call('account.sign_in_link', {}));
  await server.producerMode('info'); // Exercise cookie renewal with the numbered transfer receipt.
  const age = () => server.providerSession(browser.cookie, true);
  const send = async (path, body, refresh, status = 200) => {
    const raw = path.startsWith('https:');
    const url = raw ? path : `${site}/harbour/api/v1/${path}`;
    const response = await mf.dispatchFetch(url, { method: 'POST', headers: { ...browser,
      'content-type': raw ? 'text/plain' : 'application/json' }, body: raw ? body : JSON.stringify(body) });
    assert.equal(response.status, status);
    const set = response.headers.get('set-cookie');
    if (refresh) assert.ok(set === `${browser.cookie}; Path=/; HttpOnly; SameSite=Lax; Max-Age=7776000; Secure`, 'Missing file refresh');
    else assert.ok(!set, 'Unexpected file cookie');
    return response.json();
  };
  await age();
  const address = await send('file.upload', { name: 'first.txt' }, true);
  await send('file.upload', { name: 'second.txt' }, false);
  await age();
  const file = await send(address.upload_url, 'keyed', false);
  const read = await mf.dispatchFetch(site + file.url, { headers: browser });
  assert.equal(read.headers.has('set-cookie'), false);
  assert.equal(await read.text(), 'keyed');
  await send('file.download', { file_id: file.id, inline: true }, true);
  await age();
  await send('file.download', { file_id: file.id }, true);
  const picture = Buffer.alloc(1_000_000);
  picture.write('\x89PNG\r\n\x1a\n', 'latin1');
  const frame = await send(`${files}?name=frame.png`, picture, false);
  const text = await send(`${files}?name=long.txt`, 'a'.repeat(40_001), false);
  await age();
  // Inline validation can still fail after the final Workspace check. Keep the refresh due.
  await send('file.download', { file_id: text.id, inline: true }, false, 400);
  await server.watchRefreshBudget(12 * picture.length);
  const answer = await send('file.download', { file_id: frame.id, inline: true }, true);
  assert.equal(await server.refreshInBudget(), true, 'Cookie refresh outlived the inline reservation');
  assert.equal(answer.content, picture.toString('base64'));
  assert.equal(await server.fits(50 * 1024 * 1024), true);
  console.log('PASS: maximum inline picture refreshes its cookie before releasing the transfer budget');
  // Another full-size picture would exceed the account share, but a small read still fits.
  await server.stallGets(1);
  const pictureRead = () => send('file.download', { file_id: frame.id, inline: true }, false);
  await held(server, null, pictureRead, async () => {
    await send('file.download', { file_id: frame.id, inline: true }, false, 503);
    await send('file.download', { file_id: file.id, inline: true }, false);
  });
  assert.equal((await pictureRead()).content, answer.content);
  await age();
  await send('file.upload', { name: 'inline.txt', content: 'aGk=' }, true);
  const direct = `${files}?name=direct.txt`;
  await age();
  await send(direct, 'raw', true);
  await send(direct, 'raw', false);
  await age();
  await held(server, 'hold put', () => send(direct, 'pending', false),
    () => send('file.upload', { name: 'first-refresh.txt' }, true));
  for (const [fault, path, body] of [['hold put', 'file.upload', { name: 'held.txt', content: 'eA==' }],
    ['hold get', 'file.download', { file_id: file.id, inline: true }], ['hold put', direct, 'held']]) {
    const link = await call('account.sign_in_link', {}, browser);
    await age();
    await held(server, fault, () => send(path, body, false, 401), async () => { browser = await renew(mf, browser, link); });
  }
  await age();
  await held(server, 'hold discard', () => send(direct, 'raw', false), () => call('auth.logout', {}, browser));
  console.log('PASS: hourly file cookies on issuance and completion, no refresh for keys, direct reads or credentials lost during R2');
}

async function credentialChanges(_, mf) {
  const { server, call, create, team } = await fixture(mf);
  await server.seed();
  await create('harbour');
  await team(1).seed();
  await call('invite.join', link, member);
  const make = async who => {
    const made = await call('harbour/token.create', { name: 'Approver', may: 'manage' }, who);
    return { authorization: `Bearer ${made.secret}` };
  };
  const ask = async who => {
    const { error } = await call('harbour/invite.create', {}, who, 403);
    assert.equal(error.code, 'needs_person');
    return { page: { secret: new URL(error.open_url).hash.slice(1) }, question: error.question, end: error.expires_at };
  };
  const before = await server.allowances(true);
  const manager = await make(admin);
  assert.equal((await server.allowances(false)).session - before.session, 50); // No charge for proof or confirmation.
  const done = await ask(manager);
  await call('allow.answer', { ...done.page, allow: false });
  const kept = await server.memoryUntil();
  await wait(5);
  const open = await ask(manager);
  assert.ok(open.end > kept);
  const approver = async () => (await call('harbour/token.list', {})).items.find(t => t.name === 'Approver');
  const { id, last_hour } = await approver();
  assert.equal(last_hour, 2);
  const poll = status => call('harbour/invite.create', { question: done.question }, manager, status);
  const debt = await team(1).primeAllowance('token', id, 5000);
  assert.equal((await poll(403)).error.code, 'forbidden');
  assert.equal((await team(1).tokenAllowances(id, false)).token - debt, 50);
  assert.equal((await approver()).last_hour, 3);
  await team(1).primeAllowance('token', id, 30_000);
  await poll(429);
  assert.equal((await approver()).last_hour, 3);
  await team(1).primeAllowance('token', id, 0);
  await team(1).changeGrant(id, 'expire');
  assert.equal((await poll(403)).error.code, 'forbidden');
  assert.equal((await approver()).last_hour, 4);
  await server.faultAt('before Commit');
  await call('harbour/token.revoke', { sure: true }, manager, 503);
  assert.equal(await server.memoryUntil(), open.end);
  await server.faultAt('after Commit');
  await call('harbour/token.revoke', { sure: true }, manager, 503);
  await server.faultAt(null);
  assert.equal(await server.memoryUntil(), kept);
  await call('allow.show', open.page, admin, 410);
  assert.equal((await poll(403)).error.code, 'forbidden');
  console.log('PASS: a completed poll counts once for a live token, obeys the ordinary limit and survives revocation');

  const other = await make(member);
  const leaving = await ask(other);
  await call('harbour/user.deactivate', { user: 2, sure: true });
  assert.equal(await server.memoryUntil(), kept);
  await call('harbour/user.reactivate', { user: 2 });
  await call('allow.show', leaving.page, member, 410);
  // Even an unchanged grant and role cannot approve for an earlier membership.
  const returning = await ask(await make(member));
  await team(1).deactivate();
  await team(1).reactivate();
  await call('allow.show', returning.page, member, 410);
  assert.equal(await server.memoryUntil(), kept);
  console.log('PASS: confirmed departure retires only pending approvals; collection survives, returning members cannot reuse a question');

  const grant = who => call('harbour/file.upload', { name: 'note.txt' }, who);
  const signed = await call('account.sign_in_link', {});
  await wait(5);
  const upload = await grant(admin);
  assert.equal(await server.memoryUntil(), upload.expires_at);
  let fresh;
  await held(server, 'hold put', () => post(mf, upload.upload_url, 'old', {}, 410), async () => {
    fresh = await renew(mf, admin, signed);
  });
  await post(mf, upload.upload_url, 'old', fresh, 410);
  const next = await grant(fresh);
  const file = await post(mf, next.upload_url, 'new');
  assert.equal(await server.memoryUntil(), upload.expires_at); // Released the later claim, not the earlier one.
  const download = await call('harbour/file.download', { file_id: file.id }, fresh);
  const get = async () => (await mf.dispatchFetch(download.download_url)).status;
  await held(server, 'hold get', async () => assert.equal(await get(), 410), () => call('auth.logout', {}, fresh));
  assert.equal(await get(), 410);
  assert.equal(await server.memoryUntil(), download.expires_at);
  console.log('PASS: one lease for answers and file grants, real renewal during R2 PUT and logout during GET end old URLs');
}

export async function routing(run) {
  await run(channelGuards, 'channel-guards');
  await run(fileCookies, 'file-cookies');
  await run(credentialChanges, 'credential-changes');
  // Keep the handle and active-member fixtures independent of the channel and bot histories.
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    await create('harbour');
    await create('bikes');
    await team(1).seed();
    await call('invite.join', link, member);
    await team(2).seed();
    await call('invite.join', { url: link.url.replace('/harbour/', '/bikes/') }, session('cal'));
  }, 'accounts');
  await run(async (_, mf) => {
    const { server, call, team } = await fixture(mf);
    await accounts(server, call, team);
    await call('workspace.delete', { address: 'harbour' });
    assert.deepEqual((await call('account.list', {})).items[1].workspace_addresses, []);
    await call('account.update', { handle: 'ben-closed' }, member);
    assert.equal((await handles(team(1), 2))[0], 'ben');
    await call('harbour/channel.show', general, admin, 404);
    await call('harbour/channel.show', general, workspaceToken, 401);
    await call('invite.show', link, member, 404);
    assert.ok((await call('account.show', {}, member)).workspaces[0].deleted_at);
    await server.age('harbour', 13, false);
    assert.equal(await server.runRepair(), true);
    await server.faultAt('before Advance');
    await call('workspace.restore', { address: 'harbour' }, admin, 503);
    await server.faultAt(null);
    await call('account.update', { handle: 'ben-opening' }, member);
    assert.deepEqual((await call('account.list', {})).items[1].workspace_addresses, []);
    assert.equal((await server.info('harbour')).dirty, 1);
    assert.ok((await call('account.show', {})).workspaces.some(w => w.address === 'bikes'));
    await call('harbour/channel.show', general, serverToken, 401);
    assert.equal(await server.lastLookup(), '0:Call');
    const absent = await call('invite.show', { url: link.url.replace('/harbour/', '/absent/') }, {}, 404);
    assert.equal(await server.lastLookup(), '0:Invite');
    assert.deepEqual(await call('invite.show', link, {}, 404), absent);
    await call('workspace.restore', { address: 'harbour' });
    await call('harbour/channel.show', general, member);
    await call('harbour/channel.show', general, workspaceToken);
    assert.equal((await handles(team(1), 2))[0], 'ben-opening');
    await team(1).deactivate();
    await team(1).bot('keeper');
    await team(1).deactivate(3);
    await call('account.update', { handle: 'ben-out' }, member);
    assert.equal((await handles(team(1), 2))[0], 'ben-out');
    assert.deepEqual((await call('account.list', {})).items[1].workspace_addresses, []);
    await call('account.update', { handle: 'keeper' }, member, 409);
  }, 'accounts');
  await run(bufferOwners, 'buffer-owners');
  await run(rawCalls, 'raw-calls');
  await startup(check => run(check, 'startup'));
  await run(upgradedAlarm, 'upgraded-alarm');
  await run(async (_, mf) => {
    const { server } = await fixture(mf);
    const cleanup = await server.repairBeforeCleanup();
    await until(async () => await server.repairWake() > cleanup, 'manual repair did not rearm');
    assert.deepEqual([await server.cleanupWake(), await server.alarmTime()], [cleanup, cleanup]);
    console.log('PASS: manual repair keeps the earlier cleanup deadline and physical alarm');
  }, 'manual-repair');
  await run(handoffFence, 'handoff-fence');
  await projectionOrder(check => run(check, 'projection-order'));
  await run(slowGuard, 'slow-guard');
  await run(liveUploads, 'live-uploads');
  await run(competingCleanup, 'competing-cleanup');
  await fileTransfers(check => run(check, 'transfers'));
  // An inherited repair alarm can wake Server in the middle of the sleep check.
  await run(async (_, mf) => {
    const { server, create } = await fixture(mf);
    await server.seed();
    await create('harbour');
  }, 'idle-files');
  await run(idleFileAddresses, 'idle-files');
  await membershipExpiry(run);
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
    await call('bikes/event.list', { since: 0 }, workspaceToken, 401);
    await call('harbour/channel.show', general, workspaceToken);
    await call('workspace.list', {}, serverToken, 403);
    await call('account.show', {}, serverToken);
    await call('workspace.create', { name: 'Never', address: 'never' }, serverToken, 403);
    await call('workspace.list', {}, member, 403);
    await call('workspace.delete', { address: 'harbour', question: 'not-a-real-question' }, admin, 410);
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
    await invitations(call, server, team(2));
    await revokeTokens(call, server, team(2));
    await directoryOps(mf, call, server, team(2));
    console.log('PASS: trusted routing, UID membership, private channel, token scope, origin, switching and retry after lost invite reply');
    await server.faultAt('after Initialize');
    await create('repair', 503);
    assert.equal(await server.armed(), true);
    assert.equal((await server.info('repair')).ready, 0);
  });
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    const counts = async () => (await call('bikes/token.list', {})).items[0].last_hour;
    assert.equal(await counts(), 6);
    await mf.unsafeEvictDurableObject('check', 'CheckWorkspace', { name: '2' });
    assert.equal(await counts(), 6);
    await server.expireRequests(); // A fresh creation allowance for the interrupted repairs.
    await server.faultAt('before Probe');
    assert.equal(await server.runRepair(), false);
    assert.equal((await server.info('bikes')).dirty, 0);
    assert.equal((await call('workspace.list', {})).items.find(w => w.id === 2).name, 'Final');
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
  });
  let stamp, prefix, other;
  await run(async (_, mf) => {
    const { server, call, team } = await fixture(mf);
    await server.expireRequests();
    const bucket = await mf.getR2Bucket('FILES');
    stamp = (await server.info('harbour')).incarnation;
    prefix = `workspaces/1/${stamp}/`;
    other = [`workspaces/1/other/file`, `workspaces/11/${stamp}/file`, `workspaces/2/${(await server.info('bikes')).incarnation}/file`];
    for (const key of [prefix + 'file', ...other]) await bucket.put(key, 'private');
    assert.equal((await server.remove('harbour'))[0], 200);
    await call('harbour/channel.show', general, admin, 404);
    await call('harbour/channel.show', general, workspaceToken, 401);
    await call('harbour/event.list', { since: 0 }, admin, 404);
    await call('harbour/event.list', { since: 0 }, workspaceToken, 401);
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
    await replay(mf, call, server);
    await edits(mf, call);
    await reading(mf, call);
    await channelUpdates(mf, call, team(1));
    await team(1).seedAttachments();
    // A due allowance wake can also discover the unsent files before the next request.
    await team(1).sweep(Date.now());
  });
  // Drop Miniflare's direct fixture stubs before forcing a Workspace eviction during a send retry.
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    const bucket = await mf.getR2Bucket('FILES');
    await sending(mf, call, server);
    await confirming(mf, call, server, team(1));
    await call('harbour/user.list', {}, member, 404);
    const former = await call('harbour/user.show', { user: 'ben' });
    assert.ok(former.deactivated_at);
    assert.deepEqual((await call('harbour/user.list', {})).items[1], former);
    await call('harbour/channel.show', general, member, 404);
    await call('harbour/event.list', { since: 8 }, member, 404);
    await server.forget(12);
    await call('account.show', {}, member, 401);
    assert.equal((await server.remove('harbour'))[0], 200);
    await server.age('harbour', 15, true);
    assert.equal(await server.runRepair(), true);
    assert.equal((await server.info('harbour')).purging, 0);
    // Install each refusal before making the next purge step possible.
    await team(1).replaceStamp('not-this-object');
    await server.age('harbour', 15, false);
    assert.equal(await server.runRepair(), false);
    assert.ok(await bucket.head(prefix + 'file'));
    await server.faultAt('after Forget');
    await team(1).replaceStamp(stamp);
    await server.armNow();
    // The alarm dispatches the drain in waitUntil. Wait for both durable writes, not just the seal.
    await until(async () => (await server.info('harbour'))?.files_gone && await team(1).state() === null,
      'lost Forget did not leave the purging directory entry and an empty workspace');
    assert.equal(await server.lastRepair(), '1:Forget');
    assert.equal(await server.runRepair(), false);
    assert.equal((await server.info('harbour')).purging, 1);
    await call('workspace.restore', { address: 'harbour' }, admin, 503);
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    assert.equal(await server.info('harbour'), undefined);
    await team(1).lateExpiry(); // an alarm that raced Forget cannot recreate an empty workspace
    assert.equal(await team(1).state(), null);
    assert.equal(await bucket.head(prefix + 'file'), null);
    for (const key of other) assert.ok(await bucket.head(key));
    await call('bikes/channel.show', general);
    assert.ok((await create('harbour')).id > 2);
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
    assert.equal((await call('bikes/token.list', {})).items[0].last_hour, 0); // different generation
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

export async function uploadLimits(run) {
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const other = { authorization: 'Bearer moot_not-a-real-other' };
  const name = { name: 'note' }, inline = { ...name, content: 'aGk=' }, invalid = { ...name, content: '!' };
  const direct = files + '?name=note';
  const limit = 256 * 1024;
  const oversized = { ...name, content: 'a'.repeat(limit + 1 - JSON.stringify({ ...name, content: '' }).length) };
  const tooLarge = ({ error }) => assert.deepEqual([error.code, error.message, error.field],
    ['too_large', 'That is too much for one request.', null]);
  const limited = ({ error }) => assert.deepEqual([error.code, error.retry_after, error.message],
    ['rate_limited', 1, 'Too many tries. Wait 1 second and try again.']);
  const now = Date.now() + 60_000;
  const freeze = async (server, ws, elapsed) => {
    await server.at(now + elapsed);
    await ws.freezeAdmission(now + elapsed);
  };
  await run(async (_, mf) => {
    const { call, create, team, server } = await fixture(mf);
    await server.seed();
    await create('harbour');
    await create('bikes');
    const ws = team(1);
    await ws.seed();
    await ws.seedWriter();
    await ws.seedWriter('other');
    await call('invite.join', link, member);
    await freeze(server, ws, 0);
    const upload = (body, who, status) => call('harbour/file.upload', body, who, status);
    // Exactly 256 KiB still fits. Above it, admission precedes the input error, even with bad content type.
    const url = site + '/harbour/api/v1/file.upload';
    await post(mf, url, JSON.stringify(name).padEnd(limit), { ...admin, 'content-type': 'application/json' });
    tooLarge(await post(mf, url, new Blob([JSON.stringify(oversized)]).stream(), writer, 413));
    for (const [who, status] of [[{}, 401], [serverToken, 401], [session('cal'), 404], [workspaceToken, 403],
      [{ ...admin, origin: 'https://other.example' }, 403]]) await upload(oversized, who, status);
    assert.equal((await upload({ ...name, oversized: true }, admin, 400)).error.field, 'oversized');
    await upload(name, { ...writer, oversized: 'true' });
    // A session and two writers share a user. Publishing a shared object costs nothing more.
    const key = (await upload(name, admin)).upload_url;
    await upload(inline, admin);
    await upload(inline, writer);
    await upload({}, writer, 400);
    await upload(invalid, workspaceToken, 403);
    await post(mf, key, 'keyed');
    await post(mf, direct, 'direct', writer);
    await post(mf, direct, 'direct', admin);
    await post(mf, files, null, workspaceToken, 403); // raw counts before token rights
    await post(mf, key, 'already used', admin, 410);
    // Six attempts: two inline and four raw. No cost for issuance, bad fields or forbidden JSON.
    for (let i = 6; i < 60; i++) {
      assert.equal((await upload(invalid, other, 400)).error.field, 'content');
    }
    tooLarge(await upload(oversized, writer, 413)); // no uploader charge, even at the limit
    await upload(invalid, workspaceToken, 403); // JSON rights before the extra bucket
    limited(await upload(invalid, other, 429)); // before decoding
    limited(await post(mf, files, null, writer, 429)); // before header checks
    limited(await post(mf, direct, 'another', workspaceToken, 429));
    const retry = (await upload(name, other)).upload_url; // issuance still works
    limited(await post(mf, retry, 'wait', {}, 429));
    await upload(inline, member);
    await call('bikes/file.upload', inline, member, 404);
    await post(mf, direct.replace('harbour', 'bikes'), 'another workspace', admin);
    await freeze(server, ws, 999);
    limited(await post(mf, retry, 'still waiting', {}, 429));
    await freeze(server, ws, 1000);
    await post(mf, retry, 'retry');
    limited(await post(mf, direct, 'second', writer, 429));
    console.log('PASS: one upload per attempt across sessions and tokens, inline before decode, raw before rights, one-second refill and key retry');
  });
  await run(async (_, mf) => {
    const { call, team, server } = await fixture(mf);
    // The uploader debt survives a restart. Refill both buckets for an exact second burst.
    await freeze(server, team(1), 1000);
    limited(await post(mf, direct, 'after restart', admin, 429));
    await freeze(server, team(1), 61_000);
    const upload = (body, who, status) => call('harbour/file.upload', body, who, status);
    for (const who of [admin, writer]) {
      const key = (await upload(name, who)).upload_url;
      await upload(inline, who);
      await post(mf, direct, 'raw', who);
      // Ordinary counts JSON once, including overflow, but not raw or any storage recheck.
      tooLarge(await upload(oversized, who, 413));
      for (let i = 3; i < 300; i++) await upload({}, who, 400);
      limited(await upload(oversized, who, 429));
      limited(await upload(name, who, 429));
      await post(mf, key, 'keyed');
      await post(mf, direct, 'raw', who);
    }
    limited(await call('missing/file.upload', name, admin, 429));
    await upload(oversized, workspaceToken, 403);
    for (let i = 1; i < 300; i++) await upload({}, workspaceToken, 403);
    limited(await upload(oversized, workspaceToken, 429)); // ordinary before token rights
    console.log('PASS: oversized JSON counts once against session or token, never the uploader; sign-in, ordinary and rights precede 413');

    // Ben is in harbour, not bikes. A direct raw lookup with no user falls back to this session.
    const ws = team(1);
    const key = (await upload(name, member)).upload_url;
    const absent = [direct.replace('harbour', 'bikes'), direct.replace('harbour', 'missing')];
    for (const url of absent) await post(mf, url, 'absent', member, 404);
    for (let i = 3; i < 300; i++) await upload({}, member, 400);
    limited(await upload(name, member, 429));
    for (const url of absent) limited(await post(mf, url, 'absent', member, 429));
    await post(mf, direct, 'still a member', member);
    // Neither an initial gate refusal nor membership loss during publication is a lookup miss at Start.
    await server.changeGeneration('harbour', 1);
    try { await post(mf, direct, 'gate', member, 404); }
    finally { await server.changeGeneration('harbour', -1); }
    await held(server, 'hold put', () => post(mf, direct, 'recheck', member, 404), () => ws.deactivate());
    await post(mf, key, 'ended', {}, 410);
    await ws.reactivate();
    console.log('PASS: raw nonmember and missing address count once against the session, not a gate refusal, ended key or recheck');
    await upload(name, other);
    await freeze(server, team(1), 61_049);
    limited(await upload(invalid, writer, 429));
    await freeze(server, team(1), 61_050);
    await upload(inline, writer);
    await upload(inline, admin);
    limited(await upload(name, writer, 429));
    console.log('PASS: restart preserves uploader debt; 300 JSON calls per session or token, no raw or publication recharge, 50 ms refill');
  });
}

export async function uploadCleanup(run) {
  const day = 86_400_000, hour = 3_600_000;
  const empty = { files: 0, loose: 0, live: 0, staged: 0, pending: 0 };
  const input = text => ({ name: 'note', content: Buffer.from(text).toString('base64') });
  let first, orphan, prefix;
  await run(async (_, mf) => {
    const { call, create, team, server } = await fixture(mf);
    await server.seed();
    await create('harbour');
    const ws = team(1);
    const state = async () => JSON.parse(await ws.cleanup());
    const bucket = await mf.getR2Bucket('FILES');
    prefix = `workspaces/1/${(await server.info('harbour')).incarnation}/`;
    const keys = async () => (await bucket.list({ prefix })).objects.map(o => o.key);
    assert.equal(await ws.transferWake(), await ws.eventWake());
    await ws.interruptPlan();
    await call('harbour/file.upload', input('no stage reply'), admin, 503);
    const guard = await ws.transferWake();
    assert.ok(guard && guard <= Date.now() + 60_000);
    assert.deepEqual(await keys(), []);
    assert.deepEqual(await state(), { ...empty, staged: 1 });
    await ws.sweep(guard);
    const earlier = Date.now() + 10 * 60_000;
    await ws.wakeAt(earlier);
    await server.faultAt('after Stage');
    await call('harbour/file.upload', input('no write'), admin, 503);
    assert.equal(await ws.transferWake(), earlier);
    assert.deepEqual(await keys(), []);
    assert.deepEqual(await state(), { ...empty, staged: 2 });
    await ws.sweep(earlier);
    assert.ok(await ws.transferWake() > earlier);
    await server.faultAt('lost put');
    await post(mf, files + '?name=lost', 'orphan', admin, 503);
    [orphan] = await keys();
    assert.ok(orphan);
    await server.faultAt('after publication');
    await call('harbour/file.upload', input('kept'), admin, 503);
    await server.faultAt(null);
    await wait(5);
    first = (await call('harbour/file.upload', input('kept'))).file;
    assert.deepEqual(await state(), { files: 2, loose: 2, live: 1, staged: 3, pending: 0 });
    assert.ok(await ws.transferWake() <= Date.now() + hour);
  });
  await run(async (_, mf) => {
    const { call, team, server } = await fixture(mf);
    const ws = team(1);
    const state = async () => JSON.parse(await ws.cleanup());
    const bucket = await mf.getR2Bucket('FILES');
    const keys = async () => (await bucket.list({ prefix })).objects.map(o => o.key);
    const upload = async (text, status) => (await call('harbour/file.upload', input(text), admin, status)).file;
    const now = Date.now();
    const later = now + 3 * day;
    await ws.wakeAt(later);
    await ws.sweep(now + hour);
    assert.equal(await bucket.head(orphan), null);
    assert.deepEqual(await state(), { files: 2, loose: 2, live: 1, staged: 0, pending: 3 });
    assert.equal(await (await mf.dispatchFetch(site + first.url, { headers: admin })).text(), 'kept');
    await bucket.put(orphan, 'late completion');
    await ws.sweep(first.created_at + day - 1);
    assert.deepEqual(await state(), { files: 1, loose: 1, live: 1, staged: 0, pending: 3 });
    assert.equal(await ws.transferWake(), first.created_at + day);
    const old = (await keys()).find(key => key !== orphan);
    await held(ws, 'hold delete', () => ws.sweep(first.created_at + day), async () => {
      assert.deepEqual(await state(), { ...empty, pending: 4 });
      await upload('kept'); // same digest, new object while the old removal is waiting
      assert.equal((await keys()).length, 3);
    });
    assert.equal(await bucket.head(old), null);
    await ws.sweep(now + day + hour);
    assert.deepEqual(await keys(), []);
    assert.deepEqual(await state(), empty);
    assert.equal(await ws.transferWake(), later);
    await ws.sweep(later);
    assert.equal(await ws.transferWake(), await ws.eventWake());
    console.log('PASS: staging before R2, restart, lost publication and storage replies, two-pass removal, earliest alarm and concurrent reupload');

    // A malformed legacy mapping must neither block the batch nor authorize an R2 delete.
    const valid = 'a'.repeat(64);
    for (const name of ['old', valid]) {
      await bucket.put(prefix + name, 'retired');
      await ws.retired(name);
    }
    await ws.sweep(later);
    assert.deepEqual(await keys(), [prefix + 'old']);
    assert.deepEqual(await state(), empty);
    assert.equal(await ws.transferWake(), await ws.eventWake());
    await bucket.delete(prefix + 'old');
    console.log('PASS: a malformed retirement leaves R2 untouched for that name without blocking valid cleanup or idle sleep');

    const bytes = Buffer.alloc(5 * 1024 * 1024 + 1, 97);
    await ws.seedWriter();
    const writer = { authorization: 'Bearer moot_not-a-real-writer' };
    for (const restore of [true, false]) {
      for (const [headers, status, code] of [[{}, 410, 'gone'], [admin, 404, 'not_found'], [writer, 401, 'unauthorized']]) {
        const keyed = status === 410;
        const url = keyed ? (await call('harbour/file.upload', { name: 'parts' })).upload_url : files + '?name=parts';
        if (keyed) {
          await server.faultAt('before Stage');
          await post(mf, url, 'retryable', {}, 503);
          await server.faultAt(null);
          assert.ok((await server.fileMemory()).until);
        }
        const refused = await held(server, 'hold part', () => post(mf, url, bytes, headers, status), async () => {
          assert.equal((await server.remove('harbour'))[0], 200);
          if (restore) await call('workspace.restore', { address: 'harbour' });
        });
        assert.equal(refused.error.code, code);
        if (status === 401) assert.equal(refused.error.open_url, site + '/harbour/settings/tokens');
        if (!restore) await call('workspace.restore', { address: 'harbour' });
        if (keyed) {
          assert.equal((await server.fileMemory()).until, 0);
          await post(mf, url, 'old', {}, 410);
        }
        assert.deepEqual(await state(), empty);
        assert.deepEqual(await keys(), []);
        assert.equal(await ws.transferWake(), await ws.retentionWake());
      }
    }
    // A concurrent session revocation still takes precedence over a direct 404.
    await server.temporarySession();
    const expired = await held(server, 'hold part', () => post(mf, files + '?name=old', bytes, session('temporary'), 401), async () => {
      await server.renewTemporary();
      assert.equal((await server.remove('harbour'))[0], 200);
    });
    assert.equal(expired.error.open_url, site + '/harbour/settings/tokens');
    await server.closeTemporary();
    await call('workspace.restore', { address: 'harbour' });
    // Inline repair reaches Stage after a confirmed miss, not during the initial admission.
    await upload('repair');
    await bucket.delete(await keys());
    for (const [headers, status] of [[admin, 404], [writer, 401]]) {
      await held(server, 'hold get', () => call('harbour/file.upload', input('repair'), headers, status), async () => {
        assert.equal((await server.remove('harbour'))[0], 200);
        await call('workspace.restore', { address: 'harbour' });
      });
      assert.deepEqual(await state(), { ...empty, files: 1, loose: 1, live: 1 });
      assert.deepEqual(await keys(), []);
    }
    await ws.revokeWriter(); // leave no membership expiry in the upload-only alarm cases below
    await ws.sweep(Date.now() + day);
    assert.deepEqual(await state(), empty);
    console.log('PASS: close or restore during multipart input or inline repair ends keys and preserves session and bearer refusals');
    const body = await call('harbour/file.upload', { name: 'parts' });
    await held(server, 'hold part', () => post(mf, body.upload_url, bytes, {}, 503), async () => {
      await ws.sweep(body.expires_at + day); // still taking parts: no publication deadline yet
      assert.deepEqual(await state(), empty);
      assert.equal(await ws.transferWake(), await ws.eventWake());
      await server.faultAt('lost complete');
    });
    await server.faultAt(null);
    assert.equal((await keys()).length, 1);
    assert.deepEqual(await state(), { ...empty, staged: 1 });
    await ws.sweep(Date.now() + 2 * hour);
    assert.deepEqual(await keys(), []);
    await ws.sweep(Date.now() + 2 * day);
    assert.deepEqual(await state(), empty);
    console.log('PASS: no publication deadline while taking parts, lost multipart completion retired by the workspace');

    const grant = await call('harbour/file.upload', { name: 'delayed' });
    await held(server, 'hold put', () => post(mf, grant.upload_url, 'delayed', {}, 503), async () => {
      assert.deepEqual(await state(), { ...empty, staged: 1 });
      const at = await ws.transferWake();
      await ws.sweep(grant.expires_at + 1);
      assert.equal((await keys()).length, 1);
      assert.equal(await ws.transferWake(), at);
      await ws.sweep(at);
      assert.deepEqual(await keys(), []);
    });
    assert.deepEqual(await state(), { ...empty, pending: 1 });
    await post(mf, grant.upload_url, 'delayed'); // confirmed fence refusal, not an ambiguous commit
    await held(server, 'hold put', () => upload('slow inline', 503), async () => {
      await ws.sweep(Date.now() + 2 * hour);
    });
    assert.deepEqual(await state(), { files: 1, loose: 1, live: 1, staged: 0, pending: 2 });
    assert.equal((await server.remove('harbour'))[0], 200);
    assert.equal(await ws.transferWake(), null);
    await ws.sweep(now + 2 * day);
    assert.equal((await keys()).length, 1);
    await call('workspace.restore', { address: 'harbour' });
    assert.ok(await ws.transferWake());
    await ws.sweep(now + 2 * day);
    assert.deepEqual(await keys(), []);
    assert.deepEqual(await state(), empty);
    console.log('PASS: generation fences stop delayed inline and raw publication after a clock jump, close pauses expiry, restore rearms');

    await upload('old generation');
    await held(ws, 'hold delete', () => ws.sweep(Date.now() + day), async () => {
      assert.equal((await server.remove('harbour'))[0], 200);
      await call('workspace.restore', { address: 'harbour' });
      await upload('old generation');
    });
    assert.deepEqual(await state(), { files: 1, live: 1, loose: 1, pending: 1, staged: 0 });
    assert.equal((await keys()).length, 1);
    await ws.sweep(Date.now() + 2 * day);
    assert.deepEqual(await state(), empty);

    const start = Date.now();
    await ws.fillBatch(start);
    await upload('quota', 413);
    await ws.faultAt('delete');
    await ws.sweep(start + day);
    assert.deepEqual(await state(), { ...empty, files: 1, loose: 1, live: 1, pending: 50 });
    const backlog = await ws.transferWake();
    assert.equal(backlog, start + day + 100);
    await ws.at(backlog + 1);
    const replacement = await upload('quota');
    assert.ok(await ws.transferWake() <= backlog);
    await ws.at(null);
    await ws.faultAt('lost delete');
    await ws.sweep(start + day + 1000);
    assert.deepEqual(await state(), { ...empty, pending: 52 });
    assert.equal(await ws.transferWake(), start + day + 60_000);
    await ws.faultAt(null);
    await ws.sweep(start + day + 61_000);
    assert.deepEqual(await state(), { ...empty, pending: 2 });
    await ws.sweep(start + day + 62_000);
    assert.deepEqual(await state(), empty);
    assert.equal(await ws.transferWake(), await ws.eventWake());
    await call('harbour/file.show', { file_id: replacement.id }, admin, 404);
    await upload('actual alarm');
    await ws.dueNow();
    const stop = Date.now() + 5000;
    while ((await state()).live && Date.now() < stop) await wait(10);
    while ((await ws.transferWake()) !== await ws.eventWake() && Date.now() < stop) await wait(10);
    assert.deepEqual(await state(), empty);
    assert.deepEqual(await keys(), []);
    assert.equal(await ws.transferWake(), await ws.eventWake());
    console.log('PASS: bounded loose expiry frees quota, a lost delete retries without postponing a backlog, real alarm goes idle');
  });
}

export async function workspacePurge(run) {
  await run(async (_, mf) => {
    const { call, create, team, server } = await fixture(mf);
    const bucket = await mf.getR2Bucket('FILES');
    const close = async address => {
      const { id } = await create(address);
      assert.equal((await server.remove(address))[0], 200);
      return { ws: team(id), prefix: `workspaces/${id}/${(await server.info(address)).incarnation}/` };
    };
    await server.seed();
    await create('open');
    const first = await close('first');
    await bucket.put(first.prefix + 'old', 'private');
    await server.faultAt('hold list');
    await server.age('first', 15, false);
    await server.armNow();
    await until(() => server.isHeld(), 'real alarm did not start a listing');
    const earlier = Date.now() + 30_000;
    try {
      // Direct RPCs to both owners and an unrelated operation must still run.
      assert.equal(await first.ws.sealed(), true);
      assert.equal(await server.lateOpen('first'), false);
      assert.equal((await server.info('first')).files_gone, 0);
      assert.ok(await server.repairWake() > earlier);
      await call('open/channel.show', general);
      await call('workspace.restore', { address: 'first' }, admin, 503);
      await create('first', 409);
      await server.faultAt('after Initialize');
      await create('pending', 503);
      await server.faultAt(null);
      await server.armNow();
      await until(async () => (await server.info('pending')).ready, 'a stalled list blocked the next alarm');
      assert.equal(await server.isHeld(), 1);
      assert.ok(await bucket.head(first.prefix + 'old'));
      await server.armAt(earlier);
    } finally { await server.release(); }
    await until(async () => (await server.info('first'))?.files_gone !== 0, 'purge did not drain');
    assert.equal(await server.alarmTime(), earlier);
    if (await server.info('first')) assert.equal(await server.runRepair(), true);
    assert.equal(await server.info('first'), undefined);
    assert.equal(await first.ws.state(), null);
    assert.equal(await bucket.head(first.prefix + 'old'), null);
    assert.equal(await server.alarmTime(), earlier);
    console.log('PASS: real purge alarm releases both gates, another alarm repairs a workspace and an earlier wake survives');

    const second = await close('second');
    const third = await close('third');
    await bucket.put(second.prefix + 'held', 'private');
    await bucket.put(third.prefix + 'old', 'private');
    const stale = await held(server, 'hold delete', async () => {
      await server.age('second', 15, false);
      await server.age('third', 15, false);
      return server.runRepair();
    }, async () => {
      assert.equal(await second.ws.sealed(), true);
      await call('open/channel.show', general);
      await until(async () => !await server.info('third'), 'a held delete blocked another prefix');
      await server.changeGeneration('second', 1);
    });
    assert.equal(stale, false);
    assert.equal((await server.info('second')).files_gone, 0);
    assert.equal(await second.ws.sealed(), true);
    await server.changeGeneration('second', -1);
    assert.equal(await server.runRepair(), true);
    assert.equal(await second.ws.state(), null);
    console.log('PASS: independent sealed prefixes drain concurrently and a stale completion cannot authorize Forget');

    const pages = await close('pages');
    const foreign = pages.prefix.replace(/\/$/, '-other/old');
    await bucket.put(foreign, 'other');
    for (let i = 0; i < 500; i += 20) {
      await Promise.all(Array.from({ length: 20 }, (_, j) => bucket.put(pages.prefix + (i + j), 'private')));
    }
    await bucket.put(pages.prefix + 'last', 'private');
    const left = async () => (await bucket.list({ prefix: pages.prefix })).objects.length;
    for (const fault of ['before VerifyPurge', 'after VerifyPurge', 'before list', 'after list', 'before delete']) {
      await server.faultAt(fault);
      if (fault === 'before VerifyPurge') await server.age('pages', 15, false);
      assert.equal(await server.runRepair(), false, fault);
      assert.equal(await left(), 501);
      assert.equal((await server.info('pages')).files_gone, 0);
      assert.equal(await server.armed(), true);
    }
    await server.faultAt(null);
    // An early delivery must leave the controlled repair armed without consuming the first page.
    const retry = await server.repairWake();
    const next = await server.alarmTime();
    assert.ok(next > Date.now() && next <= retry);
    await server.armAt(Date.now());
    await until(async () => await server.alarmTime() === next && await server.repairWake() === retry, 'manual repair fixture lost the scheduled retry');
    assert.equal(await left(), 501);
    assert.equal(await server.runRepair(), false);
    assert.equal(await left(), 1);
    assert.equal(await pages.ws.sealed(), true);
    assert.equal((await server.info('pages')).files_gone, 0);
    await server.faultAt('after delete');
    assert.equal(await server.runRepair(), false);
    assert.equal(await left(), 0);
    assert.equal((await server.info('pages')).files_gone, 0);
    assert.ok(await bucket.head(foreign));
    await server.faultAt('before Forget');
    assert.equal(await server.runRepair(), false);
    assert.equal((await server.info('pages')).files_gone, 1);
    assert.equal(await pages.ws.sealed(), true);
    await server.faultAt('after Forget');
    assert.equal(await server.runRepair(), false);
    assert.equal(await pages.ws.state(), null);
    assert.equal((await server.info('pages')).files_gone, 1);
    await call('workspace.restore', { address: 'pages' }, admin, 503);
    console.log('PASS: bounded 500-object purge pages, exact scope and retries before and after seal, list, delete and Forget');
  });
  await run(async (_, mf) => {
    const { create, server, team } = await fixture(mf);
    assert.equal((await server.info('pages')).files_gone, 1);
    await server.faultAt('before list'); // no new authorization or listing after a lost Forget
    assert.equal(await server.runRepair(), true);
    assert.equal(await server.info('pages'), undefined);
    await server.faultAt(null);
    const { id } = await create('pages');
    const prefix = `workspaces/${id}/${(await server.info('pages')).incarnation}/`;
    const bucket = await mf.getR2Bucket('FILES');
    await bucket.put(prefix + 'old', 'old');
    assert.equal((await server.remove('pages'))[0], 200);
    await server.faultAt('before Probe');
    await create('unavailable', 503);
    await server.age('pages', 15, false);
    assert.equal(await server.runRepair(), false);
    assert.equal((await server.info('unavailable')).ready, 0);
    assert.equal(await server.info('pages'), undefined);
    assert.equal(await team(id).state(), null);
    assert.equal(await bucket.head(prefix + 'old'), null);
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    console.log('PASS: restart resumes a lost Forget without re-listing and an unrelated repair failure cannot strand a sealed prefix');
  });
}

export async function fileDelete(run) {
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  // Keep the real automatic sweep later than manual failure/restart assertions.
  const now = Date.now() + 3_600_000;
  const open = async mf => {
    const { call, create, team, server } = await fixture(mf);
    const ws = team(1);
    const freeze = async at => { await server.at(at); await ws.freezeAdmission(at); };
    await freeze(now);
    const upload = async (text, who = admin, name = 'note.txt') => (await call('harbour/file.upload', {
      name, content: Buffer.from(text).toString('base64'),
    }, who)).file;
    const remove = (file_id, who = admin, status = 200, flags = {}) =>
      call('harbour/file.delete', { file_id, sure: true, ...flags }, who, status);
    const history = async () => JSON.parse(await ws.deletionHistory('file'));
    const state = async () => JSON.parse(await ws.cleanup());
    return { call, create, team, ws, server, freeze, upload, remove, history, state };
  };
  let oldName, guard, last, cold;
  await run(async (_, mf) => {
    const { call, create, team, ws, server, upload, remove, history, state } = await open(mf);
    await server.seed();
    await create('harbour');
    await create('bikes');
    cold = (await call('bikes/file.upload', { name: 'cold', content: 'eA==' })).file;
    const bikes = team(2);
    await bikes.seedWriter();
    await bikes.forgetWake(); // like an upgrade with an unsent file but no alarm
    await ws.seed();
    await ws.seedWriter();
    await call('invite.join', link, member);
    const bucket = await mf.getR2Bucket('FILES');
    const loose = await upload('hi', member, 'a”\n\u202e".txt');
    const gone = await remove(999, admin, 404);
    assert.equal(gone.error.message, 'That file is gone.');
    assert.equal(gone.error.about, null);
    assert.deepEqual(await remove(loose.id, admin, 404), gone); // even an owner cannot see a loose upload
    for (const [who, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
      [{ cookie: member.cookie }, 403]]) assert.equal((await remove(loose.id, who, status)).error.about, null);
    for (const id of [-1, 0, Number.MAX_SAFE_INTEGER, 2 ** 53, -(2 ** 53)]) {
      assert.deepEqual(await remove(id, member, 404), gone);
    }
    for (const id of ['9007199254740993', '9223372036854775807', '-9223372036854775808']) {
      assert.deepEqual(await post(mf, site + '/harbour/api/v1/file.delete', `{"file_id":${id},"sure":true}`,
        { ...member, 'content-type': 'application/json' }, 404), gone);
    }
    for (const [input, field] of [[{}, 'file_id'], [{ file_id: '1' }, 'file_id'], [{ file_id: 1, sure: 1 }, 'sure'],
      [{ file_id: 1, checked: {} }, 'checked'], [{ file_id: 1, only_unsent: 1 }, 'only_unsent']]) {
      const { error } = await call('harbour/file.delete', input, member, 400);
      assert.deepEqual([error.field, error.about], [field, null]);
    }
    const overflow = { file_id: loose.id, extra: 'x'.repeat(256 * 1024) };
    await call('harbour/file.delete', overflow, workspaceToken, 403);
    await call('harbour/file.delete', overflow, member, 413);
    const { error } = await call('harbour/file.delete', { file_id: loose.id }, member, 400);
    assert.equal(error.field, 'sure');
    assert.equal(error.message, 'Delete a file for everyone? Nothing happened yet. Send sure when you mean it.');
    assert.deepEqual(error.about, { action: 'Delete a file for everyone', workspace: 'Team harbour',
      input: { file_id: loose.id, only_unsent: false }, lines: ["“a' '.txt”, 2 bytes, from @ben, not sent yet"] });
    const original = await history();
    const copy = await upload('hi');
    assert.deepEqual(await remove(loose.id, member, 200, { only_unsent: true }), {});
    assert.deepEqual(await history(), original);
    assert.deepEqual(await remove(loose.id, member, 404), gone);
    assert.equal((await state()).pending, 0);
    [oldName] = (await bucket.list({ prefix: 'workspaces/1/' })).objects.map(o => o.key);
    const first = await upload('alone', member);
    const other = await upload('hi', member);
    last = await upload('hi', member);
    const root = await ws.attachFiles(2, [first.id, other.id], 'Keep the words');
    const reply = await ws.attachFiles(2, [last.id], '', root);
    const own = await ws.attachFiles(1, [copy.id]);
    await ws.archiveGeneral(true);
    await ws.sweep(now);
    assert.equal(await ws.transferWake(), await ws.retentionWake());
    assert.equal((await remove(copy.id, member, 403)).error.about, null);
    const restricted = await remove(first.id, writer, 403); // owner token without manage
    assert.equal(restricted.error.open_url, site + '/harbour/settings/tokens');
    assert.equal(restricted.error.about, null);
    for (const sure of [false, true]) {
      const conflict = await remove(first.id, member, 409, { only_unsent: true, sure });
      assert.equal(conflict.error.about, null);
    }
    const preview = await remove(first.id, admin, 400, { sure: false });
    assert.deepEqual(preview.error.about.lines, ['“note.txt”, 5 bytes, from @ben in #general']);
    console.log('PASS: shared file.delete preview, exact ids, invisible loose uploads, rights, only_unsent and safe quoted lines');

    const before = await history(), beforeState = await state();
    await ws.faultAt('rollback action');
    await remove(first.id, admin, 500);
    await ws.faultAt(null);
    assert.deepEqual(await history(), before);
    assert.deepEqual(await state(), beforeState);
    assert.equal(await ws.transferWake(), await ws.retentionWake());
    await server.faultAt('after Commit');
    await remove(first.id, admin, 503);
    await server.faultAt(null);
    assert.deepEqual(await remove(first.id, admin, 404), gone);
    assert.equal((await state()).pending, 1);
    await ws.sweep(now + 1000);
    assert.deepEqual((await bucket.list({ prefix: 'workspaces/1/' })).objects.map(o => o.key), [oldName]);
    const updated = await history();
    assert.deepEqual(updated.actions, [{ by_id: 1, key: 'session', token_id: null, target_id: first.id, owner_id: 2, channel_id: 1 }]);
    const roots = updated.frames.filter(e => e.data.message.id === root);
    assert.deepEqual(roots.map(e => e.type), ['message.created', 'message.updated']);
    assert.deepEqual(roots[0].data.message, roots[1].data.message);
    assert.deepEqual(roots[1].data.message.files.map(f => f.id), [other.id]);
    assert.equal(roots[1].data.message.edited_at, null);
    await remove(other.id, member);
    await remove(copy.id, writer);
    assert.equal((await state()).pending, 0);
    assert.equal((await history()).actions.length, 1); // only other people's files are noted
    const address = (await call('harbour/file.download', { file_id: last.id })).download_url;
    assert.equal(await (await mf.dispatchFetch(address)).text(), 'hi');
    const token = await ws.manageWriter();
    await ws.interruptPlan('Commit'); // lose the token deletion reply before replanning the alarm
    await remove(last.id, writer, 503);
    guard = await ws.transferWake();
    assert.equal(guard, now + 60_000);
    assert.equal((await mf.dispatchFetch(address)).status, 404);
    assert.deepEqual(await state(), { files: 0, loose: 0, live: 0, staged: 0, pending: 1 });
    assert.ok(await bucket.head(oldName));
    const { frames, actions } = await history();
    assert.equal(actions.length, 2);
    assert.deepEqual(actions[1], { by_id: 1, key: 'token', token_id: token, target_id: last.id, owner_id: 2, channel_id: 1 });
    assert.ok(frames.every(e => !e.data.message.files.length));
    for (const e of frames) {
      const m = e.data.message;
      if (m.id === root) assert.deepEqual([m.text, m.deleted_at], ['Keep the words', null]);
      if ([own, reply].includes(m.id)) assert.equal(m.deleted_at, now);
    }
    const deleted = frames.at(-1);
    assert.deepEqual([deleted.type, deleted.data.message.id, deleted.data.thread.id, deleted.data.thread.reply_count],
      ['message.deleted', reply, root, 0]);
    await ws.archiveGeneral(false);
    console.log('PASS: archived attachment deletion, rollback after action insert, lost reply, replay rewrites and last-file thread tombstone');
  });
  await run(async (_, mf) => {
    const { call, team, server } = await fixture(mf);
    const bikes = team(2);
    await server.at(now);
    await bikes.freezeAdmission(now);
    await bikes.faultAt('alarm');
    const input = { file_id: cold.id, sure: true };
    for (const address of ['bikes', 'missing']) {
      await call(`${address}/file.delete`, input, workspaceToken, 401); // not issued here
      await call(`${address}/file.delete`, input, member, 404);
    }
    assert.equal(await bikes.alarmAttempts(), 0);
    await call('bikes/file.show', { file_id: cold.id });
    assert.ok(await bikes.alarmAttempts() > 0);
    assert.equal(await bikes.transferWake(), null);
    await bikes.faultAt(null);
    await call('bikes/file.show', { file_id: cold.id });
    assert.equal(await bikes.transferWake(), cold.created_at + 86_400_000);
    await bikes.faultAt('alarm');
    await call('bikes/file.delete', input, workspaceToken, 401);
    await call('bikes/file.delete', input, member, 404);
    await call('bikes/file.delete', { file_id: cold.id }, writer, 400);
    assert.equal(await bikes.alarmAttempts(), 0);
    await call('bikes/file.delete', input, writer, 503); // prearm failed: no commit
    await call('bikes/file.show', { file_id: cold.id });
    await bikes.faultAt('replan');
    await call('bikes/file.delete', input, writer);
    assert.equal(await bikes.alarmAttempts(), 2);
    assert.equal(await bikes.transferWake(), now + 60_000);
    await bikes.faultAt(null);
    await bikes.sweep(now + 60_000);
    await call('bikes/file.delete', input, writer, 404);
    assert.equal(await bikes.transferWake(), await bikes.retentionWake());
    console.log('PASS: rejected identities never arm file cleanup, cold scheduling retries, a failed prearm stops deletion and a failed replan preserves the reply');
  });
  await run(async (_, mf) => {
    const { call, ws, server, upload, remove, state } = await open(mf);
    const bucket = await mf.getR2Bucket('FILES');
    assert.equal(await ws.transferWake(), guard);
    assert.equal((await state()).pending, 1);
    await ws.faultAt('lost delete');
    await ws.sweep(guard);
    assert.equal((await state()).pending, 1);
    assert.equal(await ws.transferWake(), guard + 60_000);
    await held(ws, 'hold delete', () => ws.sweep(guard + 60_000), async () => {
      const replacement = await upload('hi'); // same digest, new object while deletion is held
      assert.equal(await (await mf.dispatchFetch(site + replacement.url, { headers: admin })).text(), 'hi');
      await call('bikes/channel.show', general);
    });
    assert.equal(await bucket.head(oldName), null);
    assert.equal((await state()).pending, 0);
    assert.equal((await bucket.list({ prefix: 'workspaces/1/' })).objects.length, 1);
    await remove(last.id, writer, 404);
    console.log('PASS: interrupted token cleanup prearm survives restart; lost R2 reply retries outside both turns without removing the new name');

    const secret = await upload('private');
    await ws.attachFiles(1, [secret.id], '', null, 2);
    assert.equal((await remove(secret.id, admin, 400, { sure: false })).error.about.lines[0],
      '“note.txt”, 7 bytes, from @ana in #plans');
    await ws.faultAt('downgrade'); // restrict the token between the destructive charge and the write
    assert.equal((await remove(secret.id, writer, 403)).error.open_url, site + '/harbour/settings/tokens');
    await ws.manageWriter();
    await ws.faultAt('lose access');
    await remove(secret.id, admin, 404);
    await ws.faultAt(null);
    assert.deepEqual(await remove(secret.id, admin, 404), await remove(9999, admin, 404));
    await ws.privateMember(true);
    const picture = await upload('avatar');
    await ws.faultAt('avatar');
    await remove(picture.id, admin, 400);
    await ws.faultAt(null);
    const invalid = await remove(picture.id, admin, 400, { sure: false });
    assert.deepEqual([invalid.error.message, invalid.error.about], ['This is somebody’s picture. Change it in their profile.', null]);
    for (const only_unsent of [true, false]) {
      const sent = await upload('sent');
      await ws.faultAt('attach');
      const conflict = await remove(sent.id, admin, 409, { only_unsent });
      await ws.faultAt(null);
      assert.equal(conflict.error.message, only_unsent ? 'This file is on a message now, so it stays.' : 'This changed since you looked. Look again.');
      assert.ok((await call('harbour/file.show', { file_id: sent.id })).message_id);
    }
    const returned = await upload('back', member);
    await ws.faultAt('return');
    await remove(returned.id, member, 409);
    await ws.faultAt(null);
    await server.temporarySession();
    await server.faultAt('renew session');
    await remove(secret.id, session('temporary'), 401);
    await server.faultAt('change route');
    await remove(secret.id, admin, 404);
    await server.changeGeneration('harbour', -1);
    await server.faultAt(null);
    await call('harbour/file.show', { file_id: secret.id });
    await ws.interruptPlan('Commit');
    await remove(secret.id, admin, 503);
    assert.equal(await ws.transferWake(), now + 60_000);
    assert.equal((await state()).pending, 1);
    await ws.sweep(now + 60_000);
    assert.equal((await state()).pending, 0);
    console.log('PASS: file.delete commit rechecks original session, generation, membership epoch, channel, avatar and newly attached files; session cleanup is prearmed');
  });
  await run(async (_, mf) => {
    const { call, freeze, upload, remove } = await open(mf);
    const other = (await call('bikes/file.upload', { name: 'other', content: 'eA==' })).file;
    const ready = [];
    for (const who of [admin, writer]) {
      await freeze(now + (ready.length + 1) * 600_000);
      const ids = [];
      for (let i = 0; i < 31; i++) ids.push((await upload('copy', who)).id);
      ready.push([who, ids]);
    }
    const start = now + 1_800_000;
    await freeze(start);
    for (const [who, ids] of ready) {
      await remove(ids[0], who, 400, { sure: false });
      await remove(9999, who, 404);
      for (const id of ids.slice(0, 30)) await remove(id, who);
      const limited = await remove(ids[30], who, 429);
      assert.equal(limited.error.retry_after, 10);
      assert.equal((await remove(ids[30], who, 400, { sure: false })).error.field, 'sure');
      // 34 ordinary attempts above. Commit never spends a second one.
      for (let i = 34; i < 300; i++) await remove(9999, who, 404);
      assert.equal((await remove(ids[30], who, 429)).error.retry_after, 1);
    }
    await freeze(start + 9999);
    assert.equal((await call('bikes/file.delete', { file_id: other.id, sure: true }, admin, 429)).error.retry_after, 1);
    await freeze(start + 10_000);
    for (const [who, ids] of ready) await remove(ids[30], who);
    console.log('PASS: 300 ordinary file.delete calls, 30 confirmed changes per credential, session shared across workspaces, exact refill and no double charge');
  });
}

export async function messageDelete(run) {
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const now = Date.now() + 3_600_000; // Manual sweeps run ahead of real alarms.
  const open = async mf => {
    const { call, create, team, server } = await fixture(mf);
    const ws = team(1);
    const freeze = async at => { await server.at(at); await ws.freezeAdmission(at); };
    await freeze(now);
    const upload = async (text, who = member, status = 200) => (await call('harbour/file.upload', {
      name: 'private.txt', content: Buffer.from(text).toString('base64'),
    }, who, status)).file;
    const remove = (message_id, who = admin, status = 200, sure = true) =>
      call('harbour/message.delete', { message_id, sure }, who, status);
    const preview = async (id, who) => (await remove(id, who, 400, false)).error.about.lines;
    const history = async () => JSON.parse(await ws.deletionHistory('message'));
    const state = async () => JSON.parse(await ws.cleanup());
    return { call, create, ws, server, freeze, upload, remove, preview, history, state };
  };
  const december = Date.UTC(2024, 11, 31, 23, 59, 59, 999);
  let root, older, newer, keep, guard;
  await run(async (_, mf) => {
    const { call, create, ws, server, upload, remove, preview, history, state } = await open(mf);
    await server.seed();
    await create('harbour');
    await ws.seed();
    await ws.seedWriter();
    await call('invite.join', link, member);
    const gone = await remove(999, admin, 404);
    assert.deepEqual([gone.error.message, gone.error.about], ['That message is gone.', null]);
    for (const id of ['-1', '0', '9007199254740991', '9007199254740993', '9223372036854775807', '-9223372036854775808']) {
      assert.deepEqual(await post(mf, site + '/harbour/api/v1/message.delete', `{"message_id":${id},"sure":true}`,
        { ...member, 'content-type': 'application/json' }, 404), gone);
    }
    for (const [input, field] of [[{}, 'message_id'], [{ message_id: '1' }, 'message_id'], [{ message_id: 1, sure: 1 }, 'sure'],
      [{ message_id: 1, checked: {} }, 'checked']]) {
      const { error } = await call('harbour/message.delete', input, member, 400);
      assert.deepEqual([error.field, error.about], [field, null]);
    }
    await ws.faultAt('alarm');
    for (const [who, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
      [{ cookie: member.cookie }, 403]]) assert.equal((await remove(999, who, status)).error.about, null);
    const overflow = { message_id: 1, extra: 'x'.repeat(256 * 1024) };
    await call('harbour/message.delete', overflow, workspaceToken, 403);
    await call('harbour/message.delete', overflow, writer, 413);
    assert.equal(await ws.alarmAttempts(), 0);
    await ws.faultAt(null);

    await ws.freezeAdmission(december);
    await ws.at(now);
    const note = await ws.attachFiles(2, [], 'Line”\n\u202e"two', null, await ws.notesToSelf());
    assert.deepEqual(await remove(note, admin, 404, false), gone);
    const { error } = await call('harbour/message.delete', { message_id: note }, member, 400);
    assert.equal(error.field, 'sure');
    assert.equal(error.message, 'Delete a message for everyone? Nothing happened yet. Send sure when you mean it.');
    assert.deepEqual(error.about, { action: 'Delete a message for everyone', workspace: 'Team harbour',
      input: { message_id: note }, lines: ["@ben in a direct message, 31 December: “Line' 'two”"] });
    await ws.faultAt('new year');
    assert.deepEqual(await remove(note, member), {});
    await ws.faultAt(null);
    assert.equal(JSON.parse(await ws.messageState(note, 'Line')).deleted_at, december + 1);
    await ws.freezeAdmission(now);
    const byBen = await ws.attachFiles(2, [], 'ordinary member');
    assert.equal((await remove(byBen, writer, 403)).error.open_url, site + '/harbour/settings/tokens');
    const secret = await ws.attachFiles(1, [], 'private', null, 2);
    assert.deepEqual(await remove(secret, member, 404), gone);
    await ws.faultAt('lose access');
    await remove(secret, admin, 404);
    await ws.faultAt(null);
    assert.deepEqual(await remove(secret, admin, 404, false), gone);
    await ws.privateMember(true);
    await ws.faultAt('downgrade');
    assert.equal((await remove(secret, writer, 403)).error.open_url, site + '/harbour/settings/tokens');
    await ws.faultAt(null);
    await ws.manageWriter();
    const edited = await ws.attachFiles(2, [], 'x'.repeat(100));
    const quoted = await preview(edited, member);
    await ws.faultAt('edit');
    assert.equal((await remove(edited, member, 409)).error.message, 'This changed since you looked. Look again.');
    await ws.faultAt(null);
    assert.deepEqual(await preview(edited, member), quoted); // the edit fell beyond the abbreviated quote
    await ws.faultAt('return');
    await remove(edited, member, 409);
    await ws.faultAt(null);
    await server.temporarySession();
    await server.faultAt('renew session');
    await remove(edited, session('temporary'), 401);
    await server.faultAt('change route');
    await remove(edited, admin, 404);
    await server.changeGeneration('harbour', -1);
    await server.faultAt(null);
    assert.deepEqual(await preview(edited, member), quoted);
    console.log('PASS: message.delete exact ids, hidden DM and private messages, year boundary, edits beyond the quote and commit-time identity and access');

    const files = [];
    for (const text of ['shared', 'gone', 'gone', 'shared']) files.push(await upload(text));
    keep = await upload('shared', admin);
    const text = 'Irreplaceable @ana';
    await ws.freezeAdmission(december);
    root = await ws.attachFiles(2, files.map(file => file.id), text);
    await ws.reactTo(root);
    await ws.freezeAdmission(december + 1);
    older = await ws.attachFiles(1, [keep.id], '', root);
    await ws.freezeAdmission(december + 2);
    newer = await ws.attachFiles(2, [], 'last reply', root);
    await ws.freezeAdmission(now);
    await ws.archiveGeneral(true);
    await call('harbour/file.delete', { file_id: files[3].id, sure: true }, member);
    const day = new Date(now).getUTCFullYear() === 2024 ? '31 December' : '31 December 2024';
    assert.deepEqual(await preview(root), [`@ben in #general, ${day}: “${text}”`, 'and 3 files']);
    assert.match((await preview(older))[0], /: 1 file$/);
    assert.equal((await remove(older, member, 403)).error.message, 'Only an admin can do this, or the person who wrote it.');
    assert.equal(await ws.transferWake(), await ws.retentionWake());
    const details = async () => JSON.parse(await ws.messageState(root, 'Irreplaceable'));
    const before = await details(), original = await history(), stored = await state();
    assert.deepEqual(before, { text, deleted_at: null, reply_count: 2, last_reply_at: december + 2, mentions: 1, reactions: 1, matches: 1 });
    assert.deepEqual(stored, { files: 4, loose: 0, live: 2, staged: 0, pending: 0 });
    assert.equal(original.actions.length, 0);
    await ws.faultAt('rollback action');
    await remove(root, admin, 500);
    await ws.faultAt(null);
    assert.deepEqual(await details(), before);
    assert.deepEqual(await state(), stored);
    assert.deepEqual(await history(), original);
    assert.equal(await ws.transferWake(), await ws.retentionWake());
    await ws.faultAt('alarm');
    await remove(root, admin, 503);
    await ws.faultAt(null);
    assert.deepEqual(await details(), before);
    await ws.fillAllowance(); // an unrelated unsent file still counts after the sent ones are deleted
    await upload('not yet', member, 413);
    await ws.interruptPlan('Commit');
    await remove(root, admin, 503);
    guard = await ws.transferWake();
    assert.equal(guard, now + 60_000);
    assert.deepEqual(await remove(root, admin, 404), gone); // even with replies
    await upload('still full', member, 413);
    await ws.removeAllowanceFixture();
    assert.deepEqual(await details(), { ...before, text: '', deleted_at: now, mentions: 0, reactions: 0, matches: 0 });
    assert.deepEqual(await state(), { files: 1, loose: 0, live: 1, staged: 0, pending: 1 });
    const { frames, actions } = await history();
    assert.deepEqual(actions, [{ by_id: 1, key: 'session', token_id: null, target_id: root, owner_id: 2, channel_id: 1 }]);
    const roots = frames.filter(e => e.data.message.id === root);
    assert.deepEqual(roots.map(e => e.type), ['message.created', 'message.updated', 'message.deleted']);
    const left = roots.at(-1).data.message;
    for (const event of roots) assert.deepEqual(event.data.message, left);
    assert.deepEqual([left.text, left.deleted_at, left.reply_count, left.files, left.reactions, left.named_user_ids, left.for_user_ids],
      ['', now, 2, [], [], [], []]);
    assert.equal((await mf.dispatchFetch(site + files[0].url, { headers: admin })).status, 404);
    console.log('PASS: archived message deletion rolls back files, mentions, reactions, search, events and audit together; lost reply leaves one retirement and preserves loose quota');
  });
  await run(async (_, mf) => {
    const { ws, server, call, remove, upload, history, state } = await open(mf);
    const bucket = await mf.getR2Bucket('FILES');
    assert.equal(await ws.transferWake(), guard);
    assert.equal((await bucket.list()).objects.length, 2);
    await ws.faultAt('lost delete');
    await ws.sweep(guard);
    assert.equal((await state()).pending, 1);
    const read = async file => (await mf.dispatchFetch(site + file.url, { headers: member })).text();
    assert.equal(await read(keep), 'shared');
    let fresh;
    await held(ws, 'hold delete', () => ws.sweep(guard + 60_000), async () => {
      fresh = await upload('gone');
      await call('harbour/channel.show', general);
    });
    assert.equal(await read(fresh), 'gone');
    assert.equal((await state()).pending, 0);
    assert.equal((await bucket.list()).objects.length, 2);
    const token = await ws.manageWriter();
    await server.faultAt('after Commit');
    await remove(newer, writer, 503);
    await server.faultAt(null);
    await remove(newer, writer, 404);
    const after = await history();
    assert.deepEqual(after.actions[1], { by_id: 1, key: 'token', token_id: token, target_id: newer, owner_id: 2, channel_id: 1 });
    assert.deepEqual(after.frames.at(-1).data.thread, { id: root, reply_count: 1, last_reply_at: december + 1, reply_user_ids: [1] });
    assert.deepEqual(await remove(older, writer), {});
    const end = await history();
    assert.equal(end.actions.length, 2);
    assert.deepEqual(end.frames.at(-1).data.thread, { id: root, reply_count: 0, last_reply_at: null, reply_user_ids: [] });
    assert.equal((await state()).pending, 1);
    await ws.sweep(now + 1000);
    assert.equal((await state()).pending, 0);
    assert.equal((await bucket.list()).objects.length, 1);
    console.log('PASS: restart and lost R2 reply preserve shared files, same-digest reupload, token audit and thread counts until the last reply');
  });
  await run(async (_, mf) => {
    const { call, ws, freeze, upload, remove } = await open(mf);
    await call('harbour/channel.show', general);
    await ws.archiveGeneral(false);
    for (const [index, who] of [admin, writer].entries()) {
      const start = now + (index + 1) * 600_000;
      const file = await upload('one', who);
      await freeze(start);
      const target = await ws.attachFiles(1, [], 'still here');
      await remove(target, who, 400, false);
      await remove(9999, who, 404);
      for (let n = 0; n < 30; n++) await remove(await ws.attachFiles(1, [], 'another'), who);
      assert.equal((await remove(target, who, 429)).error.retry_after, 10);
      assert.equal((await call('harbour/file.delete', { file_id: file.id, sure: true }, who, 429)).error.retry_after, 10);
      // 34 ordinary attempts above. Neither a preview nor a missing target took a destructive slot.
      for (let n = 34; n < 300; n++) await remove(9999, who, 404);
      assert.equal((await remove(target, who, 429)).error.retry_after, 1);
      await freeze(start + 9999);
      assert.equal((await remove(target, who, 429)).error.retry_after, 1);
      await freeze(start + 10_000);
      await remove(target, who);
    }
    console.log('PASS: message.delete counts once per session or token and shares the destructive allowance with file.delete');
  });
}

export async function profileRetry(run) {
  const now = Date.now() + 3_600_000;
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const robot = { authorization: 'Bearer moot_not-a-real-bot-cal' };
  const input = { user: '@cal', handle: 'builds' };
  const open = async mf => {
    const { call, create, team, server } = await fixture(mf);
    const ws = team(1);
    await server.at(now);
    await ws.freezeAdmission(now);
    const update = (fields, who = admin, status = 200) => call('harbour/user.update', fields, who, status);
    return { call, create, server, ws, update };
  };
  let bot, next, history, cleanup;
  await run(async (_, mf) => {
    const { call, create, server, ws, update } = await open(mf);
    await server.seed();
    await create('harbour');
    await ws.seed();
    await ws.seedWriter();
    bot = await ws.seedBot('cal');
    await server.faultAt('after Directory');
    await update(input, admin, 503);
    await server.faultAt(null);
    const after = await update({ user: bot });
    assert.equal(after.user.handle, 'builds');
    const first = await ws.profileHistory(bot);
    assert.deepEqual(await update(input), after);
    const missing = await update({ user: 'nobody' }, admin, 404);
    for (const who of [writer, robot]) assert.deepEqual(await update(input, who, 404), missing);
    for (const change of [{ user: 'cal' }, { ...input, status: '' }, { ...input, notify: 'mentions' },
      { ...input, remove_avatar: true }, { ...input, handle: 'other' }, { ...input, user: '@@cal' }]) {
      assert.deepEqual(await update(change, admin, 404), missing);
    }
    for (const field of ['replay', 'proof', 'notify']) {
      assert.equal((await update({ ...input, [field]: 'no' }, admin, 400)).error.field, field);
    }
    await ws.manageWriter();
    assert.deepEqual(await update({ user: ' CAL ', handle: '@Builds' }, writer), after);
    await ws.faultAt('lose admin');
    assert.deepEqual(await update(input, admin, 404), missing);
    await ws.owner(true);
    await ws.faultAt('downgrade');
    await update(input, writer, 403);
    await ws.faultAt(null);
    await ws.manageWriter();
    assert.equal(await ws.profileHistory(bot), first);
    console.log('PASS: lost bot rename reply, normalized retry by the same caller, no alias for other requests, private fields, role and token rechecks');

    const upload = async bytes => (await call('harbour/file.upload', {
      name: 'portrait.gif', content: Buffer.from('GIF89a' + bytes).toString('base64'),
    })).file.id;
    await update({ user: bot, avatar_id: await upload('before') });
    assert.deepEqual(await update(input, admin, 404), missing);
    next = { user: ' @BUILDS ', handle: 'forge', name: ' Build  bot ', status: 'On\nduty',
      notify: 'none', avatar_id: await upload('after') };
    const before = await ws.cleanup();
    await ws.faultAt('rollback profile');
    await update(next, writer, 500);
    await ws.faultAt(null);
    assert.equal((await update({ user: bot })).user.handle, 'builds');
    assert.equal(await ws.cleanup(), before);
    assert.equal(await ws.receipts(), 0);
    await server.faultAt('after Directory');
    await update(next, writer, 503);
    await server.faultAt(null);
    assert.equal(await ws.receipts(), 1);
    history = await ws.profileHistory(bot);
    cleanup = await ws.cleanup();
    assert.equal(JSON.parse(cleanup).pending, 1);
  });
  await run(async (_, mf) => {
    const { ws, update } = await open(mf);
    const after = await update({ user: bot });
    assert.deepEqual([after.user.handle, after.user.status, after.notify], ['forge', 'On duty', 'none']);
    await ws.faultAt('alarm');
    assert.deepEqual(await update({ ...next, name: 'Build bot', status: 'On duty', user: 'builds' }), after);
    assert.equal(await ws.alarmAttempts(), 0);
    await ws.faultAt(null);
    for (const field of ['name', 'status', 'notify', 'avatar_id']) {
      const changed = { ...next };
      delete changed[field];
      await update(changed, writer, 404);
    }
    await update({ ...next, remove_avatar: true }, writer, 400);
    assert.deepEqual(await update(next, writer), after);
    assert.equal(await ws.profileHistory(bot), history);
    assert.equal(await ws.cleanup(), cleanup);
    assert.equal(await ws.receipts(), 1);
    console.log('PASS: rename receipt commits with profile and avatar, survives restart, rejects partial retries and never repeats audit, events or retirement');

    // Stand in for a different write in the gap between Workspace turns.
    await ws.faultAt('change notify');
    await update(next, writer, 404);
    await ws.faultAt(null);
    assert.equal((await update({ user: bot })).notify, 'all');
    const own = { user: 'forge', handle: 'builder', remove_avatar: true };
    const changed = await update(own, robot);
    assert.deepEqual(await update(own, robot), changed);
    await update(own, admin, 404);
    await update(next, writer, 404);
    assert.equal(await ws.receipts(), 1);
    const other = await ws.seedBot('other');
    await ws.faultAt('reuse old handle');
    await update(own, robot, 403);
    await ws.faultAt(null);
    assert.equal((await update({ user: 'forge' })).user.id, other);
    assert.equal((await update({ user: other })).user.status, '');
    assert.deepEqual(await update({ user: bot }), changed);
    console.log('PASS: stored result including private notification and current owner are checked again across the directory handoff');
  });
}

export async function profileUpdate(run) {
  const now = Date.now() + 3_600_000; // Manual failure and recovery checks run ahead of real alarms.
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const robot = { authorization: 'Bearer moot_not-a-real-bot-cal' };
  const png = Buffer.from('\x89PNG\r\n\x1a\nprofile', 'latin1');
  const open = async mf => {
    const { call, create, team, server } = await fixture(mf);
    const ws = team(1);
    const freeze = async at => { await server.at(at); await ws.freezeAdmission(at); };
    await freeze(now);
    const update = (fields = {}, who = admin, status = 200) => call('harbour/user.update', fields, who, status);
    const name = async (who = admin) => (await call('account.show', {}, who)).account.name;
    const history = async (user = 1) => JSON.parse(await ws.profileHistory(user));
    const state = async () => JSON.parse(await ws.cleanup());
    const upload = async (who, bytes = png, status = 200) => (await call('harbour/file.upload', {
      name: 'portrait.png', content: bytes.toString('base64'),
    }, who, status)).file;
    return { call, create, ws, server, freeze, update, name, history, state, upload };
  };
  let bot, other, guard;
  await run(async (_, mf) => {
    const { call, create, ws, server, update, name, history } = await open(mf);
    await server.seed();
    await create('harbour');
    await create('bikes');
    await ws.seed();
    await ws.seedWriter();
    await call('invite.join', link, member);
    bot = await ws.seedBot('cal'); // a bot may keep a handle later taken by an account elsewhere
    other = await ws.seedBot('other');
    await server.keepHandle('retained', now + 1);
    await server.keepHandle('released', now);
    await ws.faultAt('alarm');
    for (const [who, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
      [{ cookie: admin.cookie }, 403]]) await update({ avatar_id: 1 }, who, status);
    assert.equal(await ws.alarmAttempts(), 0);
    await ws.faultAt(null);
    const overflow = { status: 'x'.repeat(256 * 1024) };
    await update(overflow, workspaceToken, 403);
    await update(overflow, member, 413);
    for (const [fields, field] of [[{ name: ' \u202e' }, 'name'], [{ name: 'é'.repeat(81) }, 'name'],
      [{ handle: 'bad handle' }, 'handle'], [{ handle: 'ben' }, 'handle'], [{ status: 'é'.repeat(81) }, 'status'],
      [{ notify: 'some' }, 'notify'], [{ role: 'owner' }, 'role'], [{ avatar_id: '1' }, 'avatar_id'],
      [{ remove_avatar: true, avatar_id: 1 }, 'remove_avatar'], [{ of_an_account: false }, 'of_an_account'],
      [{ pending: {} }, 'pending']]) assert.equal((await update(fields, member, 400)).error.field, field);
    assert.equal((await update({ user: 'nobody' }, member, 404)).error.message, 'That person doesn’t exist.');
    for (const id of ['9007199254740993', '-9223372036854775808', '9223372036854775807']) {
      for (const field of ['user', 'avatar_id']) {
        const { error } = await post(mf, site + '/harbour/api/v1/user.update', `{"${field}":${id}}`,
          { ...member, 'content-type': 'application/json' }, 404);
        assert.equal(error.message, field === 'user' ? 'That person doesn’t exist.' : 'That file is gone.');
      }
    }
    await update({ user: ' 9007199254740993 ' }, member, 404);
    for (const who of [admin, writer, robot]) {
      assert.equal((await update({ user: '@ben', avatar_id: 1 }, who, 403)).error.message, 'Only they can change this.');
    }
    for (const who of [member, robot]) {
      assert.equal((await update({ user: other, notify: 'all' }, who, 403)).error.message, 'Only an admin can do this.');
    }
    assert.equal((await update({ user: bot, name: 'No' }, writer, 403)).error.open_url, site + '/harbour/settings/tokens');
    assert.deepEqual(await history(), { frames: [], actions: [] });
    const me = await update({ name: '  Ben   Jones ', status: 'At\nwork', notify: 'all', user: '2' }, member);
    assert.deepEqual(me, { user: { id: 2, kind: 'human', handle: 'ben', name: 'Ben Jones', role: 'member',
      status: 'At work', avatar_url: null, created_at: me.user.created_at, deactivated_at: null }, notify: 'all' });
    assert.equal(await name(member), 'Ben Jones');
    assert.equal(await name(), 'ana');
    const mine = await history(2);
    assert.deepEqual(mine.frames.map(e => e.type), ['user.updated', 'notify.updated']);
    assert.deepEqual(mine.frames.map(e => e.data), [{ user: me.user }, { notify: 'all', membership: null }]);
    assert.deepEqual(await history(), { frames: [mine.frames[0]], actions: [] });
    assert.deepEqual(await update({ user: '@Ben', status: 'At   work', notify: 'all', name: 'Ben Jones' }, member), me);
    assert.deepEqual(await history(2), mine);
    assert.equal((await update({ notify: 'none' }, member)).notify, 'none');
    assert.deepEqual((await history()).frames, [mine.frames[0]]);
    assert.equal((await update({ status: '' }, member)).user.status, '');
    const self = await update({ name: ' Ana  Maria ', status: 'Ready' }, writer);
    assert.equal(await name(), self.user.name);
    assert.equal((await call('bikes/user.update', {})).user.name, 'ana');
    await create('next');
    assert.equal((await call('next/user.update', {})).user.name, 'Ana Maria');
    console.log('PASS: user.update validation, exact ids, self, bot and token rights, scoped notifications and a normalized name for future workspaces');

    const kept = await update({ user: 'cal', handle: '@CAL', name: 'Build service', notify: 'none' });
    assert.equal(kept.user.id, bot);
    assert.deepEqual((await history()).actions, [{ by_id: 1, key: 'session', token_id: null, target_id: bot, owner_id: bot }]);
    assert.equal((await history(bot)).frames.at(-1).type, 'notify.updated');
    assert.equal((await history()).frames.at(-1).type, 'user.updated');
    assert.equal(await name(), 'Ana Maria');
    const own = await update({ handle: ' @RELEASED ', status: 'busy' }, robot);
    assert.equal(own.user.handle, 'released');
    const before = await history(bot);
    for (const handle of ['@CAL', 'retained', 'other', 'ben']) {
      const { error } = await update({ user: bot, handle, name: 'No', notify: 'all' }, admin, 409);
      assert.deepEqual([error.message, error.field], ['That handle is taken.', 'handle']);
    }
    await server.faultAt('handle check');
    await update({ handle: 'builds' }, robot, 500);
    await server.faultAt(null);
    assert.deepEqual(await update({}, robot), own);
    assert.deepEqual(await history(bot), before);
    await ws.faultAt('swap handle');
    await update({ user: '@released', status: 'No' }, admin, 409);
    await ws.faultAt(null);
    assert.equal((await update({ user: 'released' })).user.id, other);
    assert.equal((await update({ user: other })).user.status, '');
    assert.equal((await update({}, robot)).user.status, 'busy');
    await ws.faultAt('bot returns');
    await update({ user: bot, status: 'No' }, admin, 409);
    await ws.faultAt('lose admin');
    await update({ user: bot, status: 'No' }, admin, 403);
    await ws.owner(true);
    await update({ status: 'No' }, robot, 401); // the bot's token maker loses the right during the handoff
    await ws.owner(true);
    await ws.faultAt('return');
    await update({ status: 'No' }, member, 503);
    await ws.faultAt('change uid');
    await update({ name: 'No' }, writer, 409);
    await ws.account(11);
    assert.equal(await name(session('cal')), 'cal');
    await ws.faultAt('downgrade');
    await update({ status: 'No' }, writer, 403);
    await ws.faultAt(null);
    const token = await ws.manageWriter();
    await server.temporarySession();
    await server.faultAt('renew session');
    await update({ name: 'No' }, session('temporary'), 401);
    await server.faultAt('change route');
    await update({ name: 'No' }, admin, 404);
    await server.changeGeneration('harbour', -1);
    await update({ name: 'No' }, writer, 401);
    await server.changeGeneration('harbour', -1);
    await server.faultAt(null);
    assert.deepEqual(await history(bot), before);
    assert.equal((await update({ user: bot, handle: 'builds', name: 'Helper' }, writer)).user.handle, 'builds');
    const action = { by_id: 1, key: 'token', token_id: token, target_id: bot, owner_id: bot };
    assert.deepEqual((await history()).actions.at(-1), action);
    assert.equal(await name(), 'Ana Maria');
    console.log('PASS: current and retained account handles, bot self changes, exact target after handle reassignment, membership epochs, session, generation and role rechecks');
  });
  await run(async (_, mf) => {
    const { call, ws, server, update, name, history } = await open(mf);
    await ws.faultAt('alarm');
    const invalid = { authorization: 'Bearer moot_not-a-real-invalid' };
    for (const address of ['harbour', 'missing']) {
      await call(`${address}/user.update`, { avatar_id: 1 }, invalid, 401);
      await call(`${address}/user.update`, { avatar_id: 1 }, session('cal'), 404);
    }
    await update({ user: bot, remove_avatar: true }, member, 403);
    assert.equal(await ws.alarmAttempts(), 0);
    await ws.faultAt(null);
    const before = await history();
    await server.faultAt('before Directory');
    await update({ name: 'Never committed' }, admin, 503);
    await server.faultAt(null);
    assert.deepEqual(await history(), before);
    assert.equal(await name(), 'Ana Maria');
    await server.faultAt('after Directory');
    await update({ name: 'Committed' }, writer, 503);
    await server.faultAt(null);
    assert.equal((await update()).user.name, 'Committed');
    assert.equal(await name(), 'Ana Maria');
    const committed = await history();
    assert.equal(committed.frames.length, before.frames.length + 1);
    await update({ name: 'Committed' }, writer);
    assert.equal(await name(), 'Committed');
    assert.deepEqual(await history(), committed);
    await server.faultAt('name copy');
    assert.equal((await update({ name: 'Local only' })).user.name, 'Local only');
    await server.faultAt(null);
    assert.equal(await name(), 'Committed');
    const local = await history();
    await update({ name: 'Local only' });
    assert.equal(await name(), 'Local only');
    assert.deepEqual(await history(), local);
    let next;
    await held(ws, 'hold profile', () => update({ name: 'First' }), async () => {
      next = call('bikes/user.update', { name: 'Second' });
      assert.equal(await Promise.race([next.then(() => 'early'), wait(50, 'waiting')]), 'waiting');
    });
    assert.equal((await next).user.name, 'Second');
    assert.equal((await update()).user.name, 'First');
    assert.equal(await name(), 'Second');
    console.log('PASS: rejected profile requests never arm cleanup; refused, lost and failed copies preserve the workspace result, idempotent retry and name order');
  });
  await run(async (_, mf) => {
    const { call, ws, update, name, history, state, upload } = await open(mf);
    const selected = await upload(member);
    await ws.fillAllowance(1_000_000_000 - selected.size);
    await upload(member, png, 413);
    const input = { name: 'New Ben', avatar_id: selected.id, notify: 'all' };
    const before = await history(2);
    await ws.faultAt('alarm');
    await update(input, member, 503);
    await ws.faultAt(null);
    assert.deepEqual(await history(2), before);
    assert.equal(await name(member), 'Ben Jones');
    assert.equal((await state()).loose, 2);
    const chosen = await update(input, member);
    assert.equal(chosen.user.avatar_url, selected.url);
    const told = await history(2);
    assert.deepEqual(told.frames.slice(-2).map(e => e.type), ['user.updated', 'notify.updated']);
    assert.equal((await state()).loose, 1);
    const loose = await upload(member);
    await upload(member, png, 413);
    await ws.removeAllowanceFixture();
    const seen = await mf.dispatchFetch(site + selected.url, { headers: admin });
    assert.deepEqual(Buffer.from(await seen.arrayBuffer()), png);
    await ws.faultAt('alarm');
    assert.deepEqual(await update(input, member), chosen);
    assert.equal(await ws.alarmAttempts(), 0);
    await ws.faultAt(null);
    assert.deepEqual(await history(2), told);
    const missing = await update({ avatar_id: 9999 }, admin, 404);
    assert.deepEqual([missing.error.field, missing.error.message], ['avatar_id', 'That file is gone.']);
    for (const avatar_id of [loose.id, selected.id]) assert.deepEqual(await update({ user: bot, avatar_id }, admin, 404), missing);
    const sent = await upload(admin);
    await ws.faultAt('attach');
    assert.deepEqual(await update({ avatar_id: sent.id, name: 'Never' }, admin, 404), missing);
    await ws.faultAt(null);
    assert.deepEqual(await update({ avatar_id: sent.id }, admin, 404), missing);
    await call('harbour/file.delete', { file_id: sent.id, sure: true });
    assert.equal((await update()).user.name, 'First');
    assert.equal(await name(), 'Second');
    const text = await upload(member, Buffer.from('not a picture'));
    const { error } = await update({ avatar_id: text.id, name: 'No', notify: 'none' }, member, 400);
    assert.deepEqual([error.message, error.field], ['Use a PNG, JPEG, GIF or WebP picture.', 'avatar_id']);
    const large = Buffer.alloc(2_000_001);
    png.copy(large);
    const send = bytes => post(mf, files + '?name=full.png', bytes, member);
    const big = await send(large);
    assert.equal((await update({ avatar_id: big.id }, member, 400)).error.message, 'That picture is too big. The limit is 2 MB.');
    assert.deepEqual(await update({}, member), chosen);
    assert.equal(await name(member), 'New Ben');
    assert.deepEqual(await history(2), told);
    await ws.sweep(now + 86_400_000);
    assert.deepEqual(await state(), { files: 1, loose: 0, live: 1, staged: 0, pending: 0 });
    assert.equal(await ws.transferWake(), await ws.retentionWake());
    assert.deepEqual(await update({ avatar_id: loose.id }, member, 404), missing);
    assert.deepEqual(await update({}, member), chosen);
    const shared = await upload(admin);
    const profile = await update({ user: bot, avatar_id: shared.id });
    assert.equal(profile.user.avatar_url, shared.url);
    const atLimit = await send(large.subarray(0, 2_000_000));
    assert.equal((await update({ avatar_id: atLimit.id }, member)).user.avatar_url, atLimit.url);
    assert.equal((await state()).pending, 0); // the bot still has the first picture's bytes
    assert.equal((await mf.dispatchFetch(site + selected.url, { headers: member })).status, 404);
    const picture = await mf.dispatchFetch(site + shared.url, { headers: member });
    assert.deepEqual(Buffer.from(await picture.arrayBuffer()), png);
    console.log('PASS: only a caller’s loose picture becomes an avatar, 2 MB boundary, rollback, quota release, expiry, visibility and shared references');

    const replacement = await upload(admin, Buffer.from('GIF89areplacement'));
    const change = { user: bot, avatar_id: replacement.id, status: 'Changed', notify: 'all' };
    const current = await state(), events = await history(bot);
    await ws.faultAt('rollback profile');
    await update(change, writer, 500);
    await ws.faultAt(null);
    assert.deepEqual(await update({}, robot), profile);
    assert.deepEqual(await state(), current);
    assert.deepEqual(await history(bot), events);
    await ws.interruptPlan('Directory');
    await update(change, writer, 503);
    guard = await ws.transferWake();
    assert.equal(guard, now + 60_000);
    assert.deepEqual(await state(), { files: 2, loose: 0, live: 2, staged: 0, pending: 1 });
    const changed = await history(bot);
    assert.equal(changed.actions.length, events.actions.length + 1);
    assert.deepEqual(changed.frames.slice(-2).map(e => e.type), ['user.updated', 'notify.updated']);
    assert.equal((await update(change, writer)).user.avatar_url, replacement.url);
    assert.deepEqual(await history(bot), changed);
    assert.equal((await mf.dispatchFetch(site + shared.url, { headers: member })).status, 404);
    console.log('PASS: profile, picture, events, audit and last-reference retirement roll back together; interrupted commit acknowledgement leaves a durable wake');
  });
  await run(async (_, mf) => {
    const { ws, update, state, history, upload, freeze } = await open(mf);
    const bucket = await mf.getR2Bucket('FILES');
    assert.equal(await ws.transferWake(), guard);
    await ws.faultAt('lost delete');
    await ws.sweep(guard);
    assert.equal((await state()).pending, 1);
    let fresh;
    await held(ws, 'hold delete', () => ws.sweep(guard + 60_000), async () => {
      fresh = await upload(admin);
      await update({ avatar_id: fresh.id });
    });
    assert.equal((await state()).pending, 0);
    const seen = await mf.dispatchFetch(site + fresh.url, { headers: member });
    assert.deepEqual(Buffer.from(await seen.arrayBuffer()), png);
    await ws.faultAt('replan');
    assert.equal((await update({ remove_avatar: true }, robot)).user.avatar_url, null);
    assert.equal(await ws.alarmAttempts(), 2);
    assert.equal(await ws.transferWake(), now + 60_000);
    await ws.faultAt(null);
    const after = await history(bot);
    await update({ remove_avatar: true }, robot);
    assert.deepEqual(await history(bot), after);
    await ws.sweep(now + 60_000);
    for (const bytes of [Buffer.from('RIFF0000WEBP'), Buffer.from([255, 216, 255])]) {
      const image = await upload(admin, bytes);
      assert.equal((await update({ avatar_id: image.id })).user.avatar_url, image.url);
    }
    await update({ remove_avatar: true });
    await update({ remove_avatar: true }, member);
    await ws.sweep(now + 60_000);
    assert.deepEqual(await state(), { files: 0, loose: 0, live: 0, staged: 0, pending: 0 });
    assert.equal(await ws.transferWake(), await ws.retentionWake());
    assert.equal((await bucket.list()).objects.length, 0);
    console.log('PASS: interrupted avatar cleanup survives restart and lost R2 replies; unlocked retry, late replan failure, all four formats and idempotent removal');

    const start = now + 600_000;
    await freeze(start);
    for (const who of [admin, writer]) {
      await update({ status: 'x'.repeat(256 * 1024) }, who, 413);
      await update({ user: 'ben' }, who, 403);
      for (let i = 2; i < 300; i++) await update({ status: String(i) }, who);
      assert.equal((await update({}, who, 429)).error.retry_after, 1);
    }
    await freeze(start + 50);
    for (const who of [admin, writer]) {
      assert.equal((await update({}, who)).user.status, '299');
      await update({}, who, 429);
    }
    console.log('PASS: 300 profile attempts per session or token, including oversized and unauthorized targets, exactly one ordinary charge and no destructive charge');
  });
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
    [404, 'debug', 'http.refused', 'Refused.', '/{workspace}/api/v1/{op}', 'api', 'not_found'],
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
  assert.deepEqual([created.key, created.token_id, created.sentence], ['token', 7, '“ana” created “Team bikes”, with the token “operator”.']);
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
  // Both charges are already due. No second address or other request after eviction.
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

// Let imminent bucket cleanups run before a forced repair can replace a queued alarm.
function waitForCleanup(server) {
  return until(async () => (await server.wakeAt() ?? Infinity) > Date.now() + 100,
    'real cleanup did not finish before manual repair');
}

async function repairAlarm(server) {
  // A new expired row witnesses each real delivery, including a failed probe or a duplicate alarm.
  // In one turn: an alarm that was already due could remove the row between two calls.
  await server.armExpiredAddress();
  const stop = Date.now() + 5000;
  while (await server.hasExpiredAddress() && Date.now() < stop) await wait(25);
  assert.equal(await server.hasExpiredAddress(), false);
  const { id, ready, memberships, actions } = await server.info('alarm');
  return { id, ready, memberships, actions };
}

// Match both ends of a handoff, including the lookup for a missing workspace.
// Workspace cleanup uses a separate clock from request admission.
async function limitsAt(server, team, at) {
  await server.at(at);
  for (const id of [0, 1, 2]) await team(id).freezeAdmission(at);
  await team(1).at(at);
}

export async function admission(run) {
  let audit, wake;
  await run(async (_, mf) => {
    const { server, call } = await fixture(mf);
    assert.equal(await server.armed(), false);
    const at = Date.now() - 2 * 50; // Both anonymous calls refill before the first cleanup.
    await server.at(at);
    const anonymous = () => call('server.info', { unknown: true }, { 'cf-connecting-ip': '192.0.2.7' }, 400);
    await anonymous();
    wake = (await cleanupState(server)).wake;
    assert.equal(wake, at + 60_000);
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
    await limitsAt(server, team, Date.now());
    await addressLimits(server, call);
    await limitsAt(server, team, null);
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
    await call('workspace.delete', { address: 'harbour' }, serverManager, 403); // Needs a person's approval.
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
    await limitsAt(server, team, Date.now());
    await server.bucket('creator', 11, 0);
    await call('workspace.create', {}, serverToken, 403);
    for (let i = 0; i < 9; i++) await call('workspace.create', {}, admin, 400);
    await create('limited', 429);
    await call('workspace.create', {}, serverToken, 429);
    await call('workspace.create', {}, session('cal'), 400);
    assert.equal(await server.info('limited'), undefined);

    // A real empty ordinary bucket has 15 seconds of debt. Simulate a clock jump across eviction.
    await server.syntheticClock(true);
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
    await server.syntheticClock(true);
    const at = Date.now();
    await limitsAt(server, team, at);
    assert.equal(await server.publicLimits(true), true);
    console.log('PASS: rolling report windows, active account cap and wrong-key refill across eviction and clock correction');
    assert.equal(await server.specialLimits(true), true);
    assert.equal(await team(1).specialLimits(true), true);
    // Let a real cleanup observe the backwards jump. The token must still owe all 300 calls.
    await team(1).armNow();
    await until(async () => (await team(1).tokenAllowances(1)).token === at + 15_000, 'token debt after cleanup');
    // Same installation after eviction. Neither the workspace address nor role and input errors
    // distinguish private places when a session is exhausted. An invalid key still gets its 401.
    for (const address of ['harbour', 'bikes', 'missing']) {
      await call(`${address}/channel.show`, {}, admin, 429);
      await call(`${address}/channel.show`, {}, { ...admin, ...serverToken }, 401);
    }
    await call('bikes/channel.show', general, member, 404);
    assert.ok(await server.bucket('session', 2, 15_000));
    await call('bikes/channel.show', general, member, 429);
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
    await call('bikes/message.send', invalid, member, 429);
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
    await limitsAt(server, team, null);
    await server.syntheticClock(false);
    await call('harbour/channel.show', general, workspaceToken);
    await call('account.show', {}, serverToken);
    await call('bikes/channel.show', general);
    console.log('PASS: durable session, token and creator limits, admission order, scope, refill and Retry-After');

    assert.deepEqual(await call('server.list_actions', {}, serverManager), audit.history);
    assert.deepEqual(await call('harbour/workspace.list_actions', {}), audit.hidden);
    await waitForCleanup(server);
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
      await waitForCleanup(server);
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
    assert.equal(await server.lastRepair(), `${failed.id}:Probe`);
    assert.deepEqual([failed.ready, failed.memberships, failed.actions], [0, 0, 0]);
    const retry = await server.repairWake();
    assert.ok((await cleanupState(server)).wake <= retry);
    assert.ok(retry >= attempt + 60_000 && retry <= Date.now() + 60_000, `retry: ${retry - attempt} ms`);
    // Lose the real probe reply with a second correction batch still due. The short wake
    // must already be durable at handoff, not installed only after handling the failure.
    await server.faultAt('after Probe');
    const start = await server.seedCorrections();
    assert.deepEqual(await repairAlarm(server), failed);
    const [remaining, beforeReply, saved, otherWake] = await server.corrections();
    const { cleanup: armed, other: prearmed, alarm } = beforeReply;
    assert.equal(remaining, 1);
    assert.equal(alarm, Math.min(armed, prearmed ?? Infinity));
    assert.ok(armed >= start + 1000 && armed <= Date.now() + 1000, `correction retry: ${armed - start} ms`);
    assert.equal(saved, Math.min(armed, otherWake ?? Infinity));
    // Let the correction alarm run by itself. It must not repeat a failed directory
    // handoff early or delay the original minute retry.
    const stop = Date.now() + 5000;
    while ((await server.corrections())[0] && Date.now() < stop) await wait(25);
    const [left, probe, wake, afterWake] = await server.corrections();
    assert.equal(left, 0);
    assert.deepEqual(probe, beforeReply);
    const kept = await server.repairWake();
    assert.ok(kept >= start + 60_000 && kept <= armed + 60_000);
    assert.equal(wake, Math.min(kept, afterWake ?? Infinity));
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
    assert.equal(await server.lastRepair(), '1:Advance');
    assert.equal(await server.lastLookup(), '0:Call');
    const absent = await call('invite.show', { url: link.url.replace('/harbour/', '/absent/') }, {}, 404);
    assert.equal(await server.lastLookup(), '0:Invite');
    const removed = await call('invite.show', link, {}, 404);
    assert.notEqual(removed.error.request, absent.error.request);
    assert.deepEqual(removed, absent);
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
    assert.equal(await server.lastRepair(), '1:Forget');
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

const expiryState = async team => JSON.parse(await team.cleanupState());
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
  for (const [op, who, status] of [['channel.show', wrong, 401], ['message.send', member, 404], ['channel.show', member, 404],
    ['push.unsubscribe', wrong, 401], ['push.unsubscribe', member, 404]]) {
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
  await call('harbour/channel.mark_read', {}, workspaceToken, 503);
  await call('harbour/message.send', {}, admin, 503);
  await call('harbour/push.unsubscribe', {}, admin, 503);
  assert.equal(await harbour.writes(), 3);
  assert.equal(await harbour.debt('token', 1), undefined);
  assert.equal(await harbour.debt('messages', 1), undefined);
}

async function coldRetry(call, harbour, first) {
  await harbour.watchAlarms(true);
  const writes = await harbour.writes();
  await call('harbour/channel.show', general);
  assert.equal(await harbour.writes(), writes + 2);
  assert.equal(await harbour.expiryWake(), null);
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

// A call that only looks is answered without its alarm, and counted. The next one plans the cleanup.
async function unarmedRead(call, harbour) {
  const later = await harbour.wake(); // Other work, far away, or nothing.
  assert.ok(later === null || later > Date.now() + 86_400_000);
  await harbour.watchAlarms(true);
  await call('harbour/channel.show', general, workspaceToken);
  assert.equal(await harbour.debt('token', 1), 50);
  assert.equal(await harbour.wake(), later);
  await harbour.watchAlarms(false);
  await call('harbour/channel.show', general); // A session has no alarm of its own here.
  const wake = await harbour.wake();
  assert.ok(wake > Date.now() && wake <= Date.now() + 60_000, 'nothing cleans up after the read');
  await harbour.refill();
  await workspaceAlarm(harbour);
  assert.equal(await harbour.debt('token', 1), undefined);
}

async function duringPrearm(call, harbour) {
  const day = 86_400_000;
  await harbour.watchAlarms(false, 91 * day);
  await call('harbour/channel.show', general, workspaceToken, 401);
  await call('harbour/message.send', {}, admin, 401);
  assert.equal(await harbour.expiryWake(), null);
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
    const bikes = team(2);
    const room = await call('bikes/channel.create', { name: 'boats', kind: 'public' });
    await bikes.refill();
    const idle = await workspaceAlarm(bikes);
    assert.deepEqual([idle.actions, idle.buckets, idle.wake], [0, 0, null]);
    // Removing yourself from a public channel writes an action without a Commit handoff.
    const leave = status => call('bikes/channel.remove_member', { channel: room.id, user: 1 }, admin, status);
    await bikes.watchAlarms(true);
    await leave(503);
    assert.equal((await expiryState(bikes)).actions, 0);
    await bikes.watchAlarms(false);
    await leave(200);
    const removed = await expiryState(bikes);
    assert.equal(removed.actions, 1);
    assert.ok(removed.wake > Date.now(), 'inline session action must arm its expiry');
    assert.equal((await workspaceAlarm(bikes)).wake, removed.oldest + 365 * 86_400_000 + 1);
    await bikes.afterYear();
    assert.equal((await workspaceAlarm(bikes)).wake, null);
    console.log('PASS: a public channel self-removal arms action expiry on a warm idle Workspace');
    const harbour = team(1);
    await harbour.seed();
    await call('harbour/channel.show', general);
    assert.equal(await harbour.expiryWake(), null); // Ordinary sessions count on Server only.
    await call('missing/channel.show', general, workspaceToken, 401);
    assert.equal(await team(0).wake(), null);
    await syntheticDebt(call, harbour);
    await unarmedRead(call, harbour);
    // An installation from before the Workspace alarm. The first call after eviction is only a read.
    first = await harbour.seedExpiry(false);
    other = await team(2).seedExpiry(false);
    assert.equal(await harbour.expiryWake(), null);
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
    assert.equal(await harbour.expiryWake(), first + 365 * 86_400_000 + 1);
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
    let prior = Infinity;
    for (const fault of ['cleanup', 'commit']) {
      await harbour.expiryFault(fault);
      const at = Date.now();
      const retry = await workspaceAlarm(harbour);
      assert.deepEqual([retry.buckets, retry.actions], [67, 66]);
      assert.ok(retry.wake >= Math.min(prior, at + 60_000) && retry.wake <= Math.min(prior, Date.now() + 60_000));
      prior = retry.wake;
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
