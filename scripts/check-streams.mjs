// Public upgrades and operations on fresh, local objects. Fixture commands never ship with the application.
import { isolated } from './check-outbound.mjs';
import { fixture as routing } from './check-routing.mjs';
import assert from 'node:assert/strict';
import { Miniflare } from 'miniflare';
import { hibernateServer, openSocket } from './check-hibernation.mjs';
import { Presence } from './presence.mjs';

const site = 'https://moot.example';
const url = site + '/harbour/api/v1/events';
const session = who => ({ cookie: `__Host-moot_session=not-a-real-session-${who}`, origin: site });
const owner = session('ana'), member = session('ben');
const token = { authorization: 'Bearer moot_not-a-real-token' };
async function frame(reader, type, seq, ms) {
  const item = await reader.next(ms);
  assert.ok(item.data, `expected ${type}, received close ${item.code} ${item.reason}`);
  const value = JSON.parse(item.data);
  assert.equal(value.type, type);
  assert.equal(value.seq, seq);
  return value.data;
}
async function close(reader, code, reason) {
  assert.deepEqual(await reader.next(50_000), { code, reason });
}
// Its connection ends with the close, so nobody waits to hear it.
async function refused(reader, code, reason) {
  assert.deepEqual(await reader.next(), { code, reason });
}
// A page does not wait for the end of its connection to hear that its session or its place is over.
async function ended(reader, reason) {
  await frame(reader, 'reset');
  await close(reader, 4401, reason);
}
async function presence(reader, ids) {
  assert.deepEqual(await frame(reader, 'presence'), { active_user_ids: ids });
}
async function caughtUp(reader, seq, ids = []) {
  await presence(reader, ids);
  assert.ok((await frame(reader, 'ping', seq)).version);
}

// One observer can carry twelve extra words. A visible reconnect must displace an
// invisible word, even if it is older and was added last. Simulate a fresh instance.
function crowded() {
  const key = { id: 1, stamp: 'test', generation: 1 };
  const db = { presence: ids => [ids, ids] };
  const live = new Presence(db);
  const observer = { state: { next: { key, user: 1 } } };
  for (let user = 2; user <= 14; user++) {
    live.say({ key, user, active: true, token: user }, 80_000 + user, user === 2 ? 40_000 : undefined);
  }
  live.say({ key, user: 15, active: true, token: 15 }, 50_000, 99_000);
  live.snapshot([observer], null, 100_000, false);
  const restored = new Presence(db);
  restored.snapshot([observer], null, 108_999, false);
  assert.equal(observer.list.frame, '[15]');
  const saved = JSON.parse(observer.state.spare).map(word => word[0]);
  assert.deepEqual(saved, [15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4]);
  restored.snapshot([observer], null, 109_000, false);
  assert.equal(observer.list.frame, '[]');
}

function looking() {
  const key = { id: 2, stamp: 'sample', generation: 1 };
  const live = new Presence({ here: ids => {
    assert.deepEqual(JSON.parse(ids), [7]);
    return '[7]';
  } });
  live.say({ key, user: 2, active: true, session: 7 }, 1000);
  live.say({ key, user: 3, active: true, token: 9 }, 1000);
  assert.deepEqual(live.looking(key, 999), []);
  assert.deepEqual(live.looking(key, 120_999), [2, 3]);
  assert.deepEqual(live.looking(key, 121_000), []);
  assert.deepEqual(live.looking({ ...key, generation: 2 }, 1001), []);
  assert.deepEqual(live.looking({ ...key, stamp: 'other' }, 1001), []);
  live.say({ key, user: 4, active: true, session: 8 }, 1000);
  assert.deepEqual(live.looking(key, 1001, 2), [2]); // never reads the other session
  assert.deepEqual(live.looking(key, 1001, 3), [3]);
  assert.deepEqual(live.looking(key, 1001, 5), []);
  live.db.here = () => '[]';
  assert.deepEqual(live.looking(key, 1001), [3]);
  live.db.presence = ids => [ids, ids];
  for (const other of [{ id: 1 }, { stamp: 'other' }, { generation: 2 }, { address: 'another' }]) {
    live.snapshot([], { key: { ...key, ...other }, user: 3, revoked: 9 }, 1001, false);
    assert.deepEqual(live.looking(key, 1001), [3]);
  }
  live.snapshot([], { key, user: 3, revoked: 8 }, 1001, false);
  assert.deepEqual(live.looking(key, 1001, 3), [3]);
  live.snapshot([], { key, user: 3, revoked: 9 }, 1001, false);
  assert.deepEqual(live.looking(key, 1001, 3), []);
}

async function membershipChanges(mf, fixture, post) {
  const manager = { authorization: 'Bearer moot_not-a-real-manager-token' };
  const writer = { authorization: 'Bearer moot_not-a-real-presence-token' };
  const bot = { authorization: 'Bearer moot_not-a-real-bot-token' };
  const other = { authorization: 'Bearer moot_not-a-real-other-bot' };
  const state = async () => JSON.parse(await fixture('member state'));
  const boot = (who = owner, status) => post('client.boot', {}, who, status);
  const deactivate = (user, who = owner, status, sure = true) => post('user.deactivate', { user, sure }, who, status);
  const reactivate = (user, who = owner, status) => post('user.reactivate', { user }, who, status);
  const say = who => post('presence.set', { state: 'active' }, who);
  const mine = async () => (await post('account.show', {}, member)).workspaces;
  const invites = async () => (await post('invite.list', {}, owner)).count;
  const repair = async () => assert.equal(await fixture('member repair'), 'true');
  await fixture('seed');
  await post('workspace.create', { address: 'harbour', name: 'Harbour' }, owner);
  await fixture('team');
  await post('invite.join', { url: `${site}/harbour/invite#not-a-real-invite` }, member);
  for (const [who, status] of [[{}, 401], [session('cal'), 404], [member, 403], [token, 403]]) {
    await deactivate(false, who, status);
    await reactivate(false, who, status);
  }
  const tokenId = Number(await fixture('members'));
  for (const op of [deactivate, reactivate]) {
    assert.equal((await op(1, member, 403)).error.message, 'Only an owner can do this.');
    await op(JSON.rawJSON('9223372036854775807'), owner, 404);
    await op('nobody', owner, 404);
    await op(2, writer, 403);
    await op(2, bot, 403);
  }
  assert.equal((await deactivate('ana', owner, 409)).error.message, 'You can’t deactivate yourself.');
  await post('user.deactivate', { user: 2, sure: true, returning: true }, owner, 400);
  await post('user.reactivate', { user: 2, role: 'owner' }, owner, 400);
  assert.equal((await reactivate('ben')).role, 'admin');
  const before = await boot();
  const observer = await openSocket(mf, url, owner);
  await caughtUp(observer, before.seq);
  await say(member); // a spare word on the observer, with no socket of its own
  await fixture('interrupt before departure');
  await deactivate(2, owner, 503);
  assert.equal(await fixture('interrupted'), 'true');
  await hibernateServer(mf, 'CheckServer');
  assert.equal(await fixture('interrupted'), 'false');
  assert.equal(await fixture('looking'), '[2]'); // live probe, no withdrawal
  await fixture('fault:stop departure');
  await deactivate(2, owner, 503);
  assert.equal(await fixture('looking'), '[]'); // neither reply, no durable grant was removed
  await fixture('reset fault');
  await say(member);
  await fixture('rollback member');
  await deactivate(2, owner, 500);
  assert.equal(await fixture('looking'), '[2]');
  assert.equal(await invites(), 2);
  assert.deepEqual((await state()).devices, [1, 2]);
  assert.equal((await state()).epoch, 0);
  await fixture('fault:change member');
  await deactivate('ben', owner, 409);
  await fixture('reset fault');
  await repair();
  assert.equal((await boot(member)).seq, before.seq);
  const initial = JSON.parse(await fixture('member bucket'));
  const { error } = await deactivate('@BEN', manager, 400, false);
  assert.equal(error.field, 'sure');
  assert.deepEqual(error.about.input, { user: 2 });
  assert.equal(error.about.lines[0], '@ben, “Benjamin”');
  assert.match(error.about.lines[1], /Open invite links stop working/);
  assert.match(error.about.lines[2], /If they are a server admin/);
  assert.equal(JSON.parse(await fixture('member debt')).token_destroys, initial.token_destroys);
  const old = await openSocket(mf, url, member);
  await caughtUp(old, before.seq, [2]);
  await presence(observer, [2]);
  const program = await openSocket(mf, url, writer);
  const grant = await openSocket(mf, url, bot);
  const independent = await openSocket(mf, url, other); // same bot, made by the owner
  for (const stream of [program, grant, independent]) await caughtUp(stream, before.seq, [2]);
  await say(writer);
  await hibernateServer(mf, 'CheckServer');
  await fixture('fail member copy');
  const out = await deactivate(2, manager);
  assert.ok(out.deactivated_at);
  assert.equal(out.role, 'admin');
  const debt = JSON.parse(await fixture('member debt'));
  assert.equal(debt.token - initial.token, 100); // one preview, one confirmed operation
  assert.equal(debt.token_destroys - initial.token_destroys, 10_000);
  assert.deepEqual((await frame(observer, 'user.deactivated', before.seq + 1)).user, out);
  await presence(observer, []);
  assert.deepEqual((await frame(independent, 'user.deactivated', before.seq + 1)).user, out);
  await presence(independent, []);
  assert.equal(await fixture('looking'), '[]');
  assert.deepEqual(await mine(), []);
  await boot(member, 404);
  await boot(writer, 401);
  await boot(bot, 401);
  await boot(other);
  assert.equal(await invites(), 0);
  const lost = await state();
  assert.deepEqual([lost.memberships, lost.dirty, lost.epoch, lost.devices], [2, 1, 1, [1]]);
  assert.deepEqual(lost.grants, ['check', 'other', 'manager']);
  assert.deepEqual(lost.audit, [{ by_id: 1, key: 'token', token_id: tokenId, asked_by: null, op: 'user.deactivate',
    on: 'user', target_id: 2, owner_id: 2, role: null }]);
  await fixture('member invite');
  await deactivate(3, manager, 429);
  assert.deepEqual(await deactivate('ben', manager, 200, false), out);
  assert.equal((await state()).memberships, 1); // no-op retried the copy, not the write
  assert.equal(await invites(), 1);
  assert.equal((await state()).epoch, 1);
  await repair();
  await fixture('fault:expire manage');
  const refused = await reactivate(2, manager, 403);
  await fixture('reset fault');
  assert.equal(refused.error.open_url, `${site}/harbour/settings/tokens`);
  const again = await reactivate(2, manager, 403);
  assert.notEqual(refused.error.request, again.error.request);
  assert.deepEqual(refused.error, { ...again.error, request: refused.error.request });
  await fixture('lose member');
  await reactivate(2, owner, 503);
  assert.deepEqual(await mine(), []);
  const back = await reactivate('ben');
  assert.equal(back.role, 'member');
  assert.equal((await mine())[0].role, 'member');
  assert.deepEqual((await boot(member)).me.user, back);
  for (const who of [writer, bot]) await boot(who, 401);
  assert.deepEqual((await frame(observer, 'user.updated', before.seq + 2)).user, back);
  assert.deepEqual((await frame(independent, 'user.updated', before.seq + 2)).user, back);
  const history = await post('event.list', { since: before.seq }, member);
  assert.deepEqual(history.items.map(e => e.data.user), [out, back]);
  const restored = await state();
  assert.equal(restored.audit.length, 2);
  assert.deepEqual(restored.audit[1], { by_id: 1, key: 'session', token_id: null, asked_by: null, op: 'user.reactivate',
    on: 'user', target_id: 2, owner_id: 2, role: 'member' });
  assert.deepEqual(restored.devices, [1]);
  await repair();
  // A bot has no departure marker. Workspace must tell its resumed reader why access ended.
  await hibernateServer(mf, 'CheckServer');
  const allowance = JSON.parse(await fixture('session bucket'));
  const preview = await deactivate('helper', owner, 400, false);
  assert.match(preview.error.about.lines[1], /Its tokens stop working/);
  assert.equal(preview.error.about.lines.length, 2);
  await deactivate(3);
  await deactivate(3, owner, 200, false);
  await deactivate(2, owner, 429);
  assert.equal(JSON.parse(await fixture('session debt')).session_destroys - allowance.session_destroys, 10_000);
  await fixture('reset requests');
  await reactivate(3);
  assert.equal(await invites(), 1);
  await boot(other, 401);
  assert.equal((await state()).memberships, 2);

  // Keep the old socket pending through a lost deactivation and immediate reactivation.
  const stale = await openSocket(mf, url, member);
  await caughtUp(stale, (await boot()).seq);
  await say(member);
  await presence(stale, [2]);
  await fixture('defer members');
  await fixture('lose member');
  await deactivate(2, owner, 503);
  assert.equal(await fixture('looking'), '[]');
  await reactivate(2);
  await say(member);
  const disconnected = async () => {
    assert.deepEqual((await boot()).active_user_ids, []);
    assert.equal(await fixture('looking'), '[2]');
    assert.equal(await fixture('eligible'), '1'); // only the observer can count or store words
  };
  await disconnected(); // the old reader still has not had a delivery turn
  await fixture('resume members');
  for (let wake = 0; wake < 2; wake++) {
    await hibernateServer(mf, 'CheckServer');
    await disconnected(); // the new word survives on the observer, without lighting a dot
  }
  await repair();
  await say(owner);
  await say(member); // the owner carries this disconnected user's spare
  await fixture('interrupt departure');
  await deactivate(2, owner, 503);
  assert.equal(await fixture('interrupted'), 'true');
  await hibernateServer(mf, 'CheckServer');
  assert.equal(await fixture('looking'), '[1]');
  assert.equal(await fixture('interrupted'), 'false');
  await hibernateServer(mf, 'CheckServer');
  assert.equal(await fixture('looking'), '[1]');
  assert.equal((await state()).memberships, 2);
  await repair();
  assert.equal((await state()).memberships, 1);
  await fixture('pending member handle');
  await reactivate(2);
  assert.equal((await state()).dirty, 1);
  await repair();
  assert.equal((await boot(member)).me.user.handle, 'ben-new');
  assert.deepEqual((await boot()).active_user_ids, [1]);
  await say(member);
  const fresh = await openSocket(mf, url, member);
  await caughtUp(fresh, (await boot()).seq, [1, 2]);
  await reactivate(2); // a no-op must not withdraw the new stream or its word
  await hibernateServer(mf, 'CheckServer');
  assert.deepEqual((await boot()).active_user_ids, [1, 2]);
  assert.equal(await fixture('eligible'), '2');
  fresh.socket.close();
  // None of the old sockets can receive a frame from a later membership.
  await Promise.all([ended(old, 'deactivated'), close(program, 4401, 'deactivated'),
    close(grant, 4401, 'signed out'), close(independent, 4401, 'deactivated'), ended(stale, 'deactivated')]);
  observer.socket.close();
  console.log('PASS: membership previews, no-ops, charging, audit, token grants, subscriptions, repair, epochs and interrupted presence withdrawal');
}

// Test pressure independently of the size and speed of the local network buffers.
async function pressure(mf, fixture, post) {
  await fixture('seed');
  await post('workspace.create', { address: 'harbour', name: 'Harbour' }, owner);
  await fixture('team');
  const slow = await openSocket(mf, url, owner);
  await caughtUp(slow, 5);
  const state = async () => JSON.parse(await fixture('pressure'));
  const pause = () => fixture('queued:200000');
  const tick = elapsed => fixture(`tick:${elapsed}`);
  await fixture('readers');
  const original = await pause();
  await post('invite.join', { url: `${site}/harbour/invite#not-a-real-invite` }, member);
  assert.deepEqual(await state(), [5, 3, 100]); // three live publications in a single transaction
  assert.equal(await tick(99), '1');
  assert.equal(await tick(100), '200');
  assert.equal(await fixture('readers'), ''); // no read just to find out we still cannot write
  await hibernateServer(mf, 'CheckServer');
  assert.notEqual(await pause(), original);
  assert.deepEqual(await state(), [5, 3, 200]);
  const quick = await openSocket(mf, url, member);
  await caughtUp(quick, 8);
  await fixture('readers');
  await post('typing.start', { channel: 'general' }, member);
  await post('presence.set', { state: 'active' }, member);
  await presence(quick, [2]);
  const send = text => post('message.send', { channel: 'general', text }, member);
  const message = await send('On time');
  assert.deepEqual((await frame(quick, 'message.created', 9)).message, message);
  assert.equal(await fixture('readers'), '1,1');
  assert.deepEqual(await state(), [5, 6, 200]); // typing, one new presence list and a message
  await fixture('give writer');
  await post('token.revoke', { sure: true }, { authorization: 'Bearer moot_not-a-real-presence-token' });
  assert.equal(await fixture('readers'), '2'); // access check, not permission to move the blocked cursor
  assert.deepEqual(await state(), [5, 7, 200]);
  await fixture('queued:1');
  await tick(300);
  await frame(slow, 'user.created', 6);
  await frame(slow, 'member.joined', 7);
  assert.deepEqual((await frame(slow, 'message.created', 9)).message, message);
  await presence(slow, [2]);
  assert.deepEqual(await state(), [9, 0, 0]);
  await fixture('queued:burst');
  await send('No deferred typing');
  for (const reader of [slow, quick]) await frame(reader, 'message.created', 10);

  // The page is complete. Ana's own typing counts while blocked, but needs no delivery.
  const type = () => post('typing.start', { channel: 'plans' }, owner);
  await fixture('readers');
  await type();
  assert.deepEqual(await state(), [10, 1, 100]);
  await fixture('queued:1');
  await tick(400);
  assert.equal(await fixture('readers'), '');
  assert.deepEqual(await state(), [10, 0, 0]);
  // A new notification can also be the first turn to observe the drain.
  for (const resume of [type, () => fixture('published:1024')]) {
    await fixture('queued:burst');
    await fixture('published:1');
    await type();
    assert.deepEqual(await state(), [10, 1, 100]);
    await fixture('queued:1');
    await resume();
    assert.deepEqual(await state(), [10, 0, 0]);
  }
  const revoked = await openSocket(mf, url, token);
  await caughtUp(revoked, 10, [2]);
  await pause();
  await fixture('published:1024');
  assert.equal(await fixture('eligible'), '3', 'the drained typing notice is no longer outstanding');
  assert.deepEqual(await state(), [10, 1024, 100]);
  await fixture('remove token'); // reauthorization takes precedence over the same lag
  await fixture('published:1');
  assert.equal(await fixture('eligible'), '1');
  const stalled = await openSocket(mf, url, owner);
  await caughtUp(stalled, 10, [2]);
  await pause();
  await fixture('published:1');
  await fixture('readers');
  await fixture('queued:150000');
  assert.equal(await tick(9000), '100'); // measurable progress restarts the no-progress deadline
  assert.equal(await tick(18_999), '1');
  assert.equal(await fixture('eligible'), '2');
  assert.equal(await tick(19_000), '14999'); // only the other reader's heartbeat remains
  assert.equal(await fixture('eligible'), '1');
  assert.equal(await fixture('readers'), '2,1'); // heartbeat recheck, then one final authorization
  await frame(quick, 'ping', 10);
  quick.socket.close();
  await Promise.all([close(slow, 4408, 'too slow'), close(revoked, 4401, 'signed out'),
    close(stalled, 1001, 'restarting')]);
  console.log('PASS: paced queue, authorized resume after hibernation, live lag and separate write interruption');
}

async function replayPressure(mf, fixture, post) {
  await fixture('seed');
  await post('workspace.create', { address: 'harbour', name: 'Harbour' }, owner);
  await fixture('team');
  await post('invite.join', { url: `${site}/harbour/invite#not-a-real-invite` }, member);
  await fixture('long history');
  const reader = await openSocket(mf, url + '?since=8', owner);
  async function page(first, last) {
    for (let seq = first; seq <= last; seq++) await frame(reader, 'old.event', seq);
  }
  await page(9, 508);
  // The queue crosses the threshold during this page. Send all of it or none of it.
  await fixture('queued:burst');
  assert.equal(await fixture('published:700'), '100');
  await page(509, 1008);
  assert.equal(await fixture('pressure'), '[1008,0,100]');
  // Another 700 live notices while history is still in progress must not add to the first 700.
  assert.equal(await fixture('published:700'), '100');
  assert.equal(await fixture('pressure'), '[1008,700,100]');
  await fixture('queued:1');
  await fixture('tick:100');
  await page(1009, 1508);
  await fixture('tick:101');
  await page(1509, 1510);
  await caughtUp(reader, 1510);
  reader.socket.close();
  console.log('PASS: historical replay, whole-page pressure boundary and progress through live publications');
}

// Fifty connections, not fifty users. All three groups see the same public messages,
// but only the owner may see the private one between them.
async function fanout(mf, fixture, post) {
  await fixture('seed');
  await post('workspace.create', { address: 'harbour', name: 'Harbour' }, owner);
  await fixture('team');
  await fixture('member invite');
  const third = session('cal');
  await post('invite.join', { url: `${site}/harbour/invite#not-a-real-invite` }, member);
  await post('invite.join', { url: `${site}/harbour/invite#not-a-real-member-invite-1` }, third);
  const { seq } = await post('client.boot', {}, owner);
  const groups = [[owner, 20], [member, 20], [third, 10]];
  const sockets = [];
  for (const [who, count] of groups) {
    for (let i = 0; i < count; i++) {
      const reader = await openSocket(mf, url, who);
      await caughtUp(reader, seq);
      sockets.push({ reader, who });
    }
  }
  assert.equal(await fixture('inspect'), '50');
  const before = await fixture('instance');
  await hibernateServer(mf, 'CheckServer');
  async function send(channel, text, who) {
    const message = await post('message.send', { channel, text }, who);
    assert.equal(await fixture('readers'), '50', `one Workspace read for ${text}`);
    return message;
  }
  const first = await send('general', 'First', member);
  assert.notEqual(await fixture('instance'), before);
  const privateNote = await send('plans', 'Only for Ana', owner);
  const last = await send('general', 'Last', third);
  // The next non-log frame marks the end, so a duplicate last event would fail too.
  await post('presence.set', { state: 'active' }, owner);
  for (const [who] of groups) {
    const { items } = await post('event.list', { since: seq }, who);
    assert.deepEqual(items.map(item => item.data.message), who === owner ? [first, privateNote, last] : [first, last]);
    for (const { reader } of sockets.filter(socket => socket.who === who)) {
      for (const event of items) assert.deepEqual(JSON.parse((await reader.next()).data), event);
      await presence(reader, [1]);
      reader.socket.close();
    }
  }
  console.log('PASS: 50 live sockets after hibernation, one batched read per commit, ordered public and private events');
}

// One reader uses the whole frame budget. Both the rest of that room (over the
// 64-reader limit with it) and the other workspace are already due when it yields.
async function fairness(mf, fixture, post) {
  await fixture('seed');
  for (const address of ['harbour', 'bikes']) await post('workspace.create', { address, name: address }, owner);
  await fixture('team');
  const join = (who, secret) => post('invite.join', { url: `${site}/harbour/invite#not-a-real-${secret}` }, who);
  await join(member, 'invite');
  await fixture('bot');
  await fixture('long history');
  await fixture('member invite');
  const third = session('cal');
  await join(third, 'member-invite-1');
  const { seq } = await post('client.boot', {}, owner);
  const bot = { authorization: 'Bearer moot_not-a-real-bot-token' };
  const waiting = [];
  for (const [who, count] of [[owner, 19], [member, 20], [third, 20], [bot, 5]]) {
    for (let i = 0; i < count; i++) {
      const reader = await openSocket(mf, url, who);
      await caughtUp(reader, seq);
      waiting.push(reader);
    }
  }
  const quiet = await openSocket(mf, url.replace('harbour', 'bikes'), owner);
  await caughtUp(quiet, 5);
  const replay = await openSocket(mf, url + '?since=8', owner);
  for (let n = 9; n <= 508; n++) await frame(replay, 'old.event', n);
  assert.equal(await fixture('eligible'), '66');
  const { server, call } = await routing(mf);
  async function turn(elapsed, extraAlarm = false) {
    const before = await fixture('instance');
    await hibernateServer(mf, 'CheckServer');
    assert.notEqual(await fixture('instance'), before);
    const next = Number(await fixture(`tick:${elapsed}`));
    if (extraAlarm) await server.accessTurn(Date.now(), 'delivery');
    const batches = (await fixture('readers')).split(',').map(Number);
    assert.ok(batches.every(n => n > 0 && n <= 64), `readers per workspace call: ${batches}`);
    return next;
  }
  assert.ok(await turn(15001) <= 0); // the deferred readers are already due
  for (let n = 509; n <= 1008; n++) await frame(replay, 'old.event', n);

  // An access alarm also flushes streams. Deliver it between ticks, not by chance on the wall clock.
  assert.ok(await turn(15002, true) <= 0);
  // Either workspace can go first. Both must get their heartbeat before the replay takes another page.
  await frame(quiet, 'ping', 5);
  for (const reader of waiting) await frame(reader, 'ping', seq);
  assert.ok(await turn(15003) <= 0);
  for (let n = 1009; n <= 1508; n++) await frame(replay, 'old.event', n);
  assert.ok(await turn(15004) > 0); // everyone is caught up
  const tail = await post('event.list', { since: 1508 }, owner);
  for (const event of tail.items) assert.deepEqual(JSON.parse((await replay.next()).data), event);
  await caughtUp(replay, seq);
  // A marker on each socket exposes a second ping without waiting for silence.
  for (const room of ['bikes', 'harbour']) await call(`${room}/presence.set`, { state: 'active' }, owner);
  await fixture('tick:15005'); // the 65th reader in harbour
  for (const reader of [...waiting, quiet, replay]) {
    await presence(reader, [1]);
    reader.socket.close();
  }
  console.log('PASS: 66 readers across two workspaces progress during multi-page replay across eviction');
}

async function partialRepair(mf, fixture, post) {
  await fixture('seed');
  for (const address of ['harbour', 'bikes', 'boats']) await post('workspace.create', { address, name: address }, owner);
  await fixture('pending restore');
  const mine = async () => (await post('account.show', {}, owner)).workspaces.map(w => w.address);
  const turn = async () => {
    await hibernateServer(mf, 'CheckServer');
    return JSON.parse(await fixture('partial repair'));
  };
  assert.deepEqual(await turn(), [['1', '2', '3'], 2, 1, 1]);
  assert.deepEqual(await mine(), ['bikes', 'harbour']);
  assert.deepEqual(await turn(), [['3', '2'], 3, 1, 0]);
  assert.deepEqual(await mine(), ['bikes', 'boats', 'harbour']);
  assert.deepEqual(JSON.parse(await fixture('retry repair')), [0, 0, null]);
  console.log('PASS: a restore cut short by another workspace gets a full repair turn after eviction');
}

async function delayedRequest(mf, fixture, post) {
  await fixture('seed');
  for (const address of ['harbour', 'bikes']) await post('workspace.create', { address, name: address }, owner);
  const healthy = await openSocket(mf, url.replace('harbour', 'bikes'), owner);
  await caughtUp(healthy, 5);
  await fixture('delay reply:Call');
  const note = { channel: 'general', text: 'Once', nonce: 'once' };
  await post('message.send', note, owner, 503);
  await frame(healthy, 'ping', 5);
  await fixture('release reply');
  const sent = await post('message.send', note, owner);
  const events = await post('event.list', { since: 5 }, owner);
  assert.deepEqual(events.items.map(item => item.data.message), [sent]);

  const observer = await openSocket(mf, url, owner);
  await caughtUp(observer, events.seq);
  const writer = { authorization: 'Bearer moot_not-a-real-presence-token' };
  await fixture('give writer');
  await post('presence.set', { state: 'active' }, writer);
  await presence(observer, [1]);
  await fixture('interrupt before revoke');
  await post('token.revoke', { sure: true }, writer, 503);
  assert.equal(await fixture('interrupted'), 'true');
  await fixture('delay reply:TokenWorks');
  await hibernateServer(mf, 'CheckServer');
  assert.equal(await fixture('interrupted'), 'false');
  await frame(healthy, 'ping', 5);
  await fixture('release reply');
  await presence(observer, []);
  assert.deepEqual((await post('client.boot', {}, writer)).active_user_ids, []);
  for (const reader of [healthy, observer]) reader.socket.close();
  console.log('PASS: lost ordinary and cold departure replies cannot block unrelated heartbeats or restore a stale word');
}

async function delayedRepair(mf, fixture, post) {
  await fixture('seed');
  for (const address of ['harbour', 'bikes', 'boats']) await post('workspace.create', { address, name: address }, owner);
  const healthy = await openSocket(mf, url, owner);
  await caughtUp(healthy, 5);
  for (const id of [2, 3]) {
    await hibernateServer(mf, 'CheckServer');
    assert.deepEqual(JSON.parse(await fixture('delay repair')), [[String(id)], id, 1, 1]);
    await frame(healthy, 'ping', 5);
  }
  assert.deepEqual(JSON.parse(await fixture('retry repair')), [0, 0, null]);
  healthy.socket.close();
  console.log('PASS: delayed Workspace replies preserve the earlier alarm, retry cursor and healthy heartbeats');
}

// Only durable session state and socket attachments survive each forced sleep.
async function sessionChanges(mf, fixture, post) {
  await fixture('seed');
  await post('workspace.create', { address: 'harbour', name: 'Harbour' }, owner);
  await fixture('team');
  const link = await post('account.sign_in_link', {}, owner);
  const observer = await openSocket(mf, url, token);
  await caughtUp(observer, 5);
  const old = await openSocket(mf, url, owner);
  await caughtUp(old, 5);
  await post('presence.set', { state: 'active' }, owner);
  await presence(old, [1]);
  await presence(observer, [1]);
  await hibernateServer(mf, 'CheckServer');
  const renewed = await mf.dispatchFetch(`${site}/api/v1/auth.use_link`, { method: 'POST',
    headers: { ...owner, 'content-type': 'application/json' },
    body: JSON.stringify({ token: new URL(link.url).hash.slice(1) }) });
  assert.equal(renewed.status, 200);
  await renewed.json();
  const fresh = { origin: site, cookie: renewed.headers.get('set-cookie').split(';')[0] };
  await close(old, 1001, 'new cookie');
  await post('client.boot', {}, owner, 401);
  const current = await openSocket(mf, url, fresh);
  await caughtUp(current, 5, [1]); // The presence declaration belongs to this same session id.
  await hibernateServer(mf, 'CheckServer');
  await post('auth.logout', {}, fresh);
  await ended(current, 'signed out');
  await presence(observer, []);
  assert.equal(await fixture('looking'), '[]');
  observer.socket.close();
  console.log('PASS: real link renewal and logout wake sleeping sockets, preserve then withdraw session presence');
}

async function upgradeAdmission(mf, fixture, post) {
  await fixture('seed');
  await post('workspace.create', { address: 'harbour', name: 'Harbour' }, owner);
  await fixture('team');
  const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
  const group = '2001:db8:1:2::';
  const from = (who, suffix = '1') => ({ ...who, 'cf-connecting-ip': group + suffix,
    'x-forwarded-for': '192.0.2.1', 'x-moot-address': '192.0.2.2' });
  const limited = async (who, status) => {
    const response = await mf.dispatchFetch(url, { headers: { ...from(who, 'ffff'), upgrade: 'websocket' } });
    assert.equal(response.status, status);
    const { error } = await response.json();
    assert.equal(error.code, status === 403 ? 'forbidden' : 'rate_limited');
    assert.equal(response.headers.get('retry-after'), status === 429 ? String(error.retry_after) : null);
    if (status === 429) assert.ok(error.retry_after > 0);
  };
  const other = { ...owner, origin: 'https://elsewhere.example' };
  // Read the debt before the heartbeat can collect a refilled bucket.
  const closing = [[await openSocket(mf, url, from({})), 'signed out'],
    [await openSocket(mf, url, from(member)), 'deactivated']];
  assert.deepEqual(JSON.parse(await server.addresses()), []);
  for (const [kind, who] of [['site', other], ['session', session('expired')],
    ['token', { ...owner, authorization: 'Bearer moot_not-a-real-expired' }]]) {
    if (kind === 'site') await limited(who, 403);
    else closing.push([await openSocket(mf, url, from(who)), 'signed out']);
    const bucket = JSON.parse(await server.addresses()).find(row => row.kind === kind);
    assert.equal(bucket?.full_at - bucket?.charged_at, 50, kind);
    assert.equal(await server.addressBucket(kind, group), 1);
    await limited(who, 429);
  }
  for (const who of [owner, { ...other, ...token }]) {
    const reader = await openSocket(mf, url, from(who));
    await caughtUp(reader, 5);
    reader.socket.close();
  }
  await Promise.all(closing.map(([reader, why]) => refused(reader, 4401, why)));
  console.log('PASS: upgrade site and wrong-key admission before acceptance, separate grouped limits and valid sockets');
}

async function oldTab(mf, fixture, post) {
  await fixture('seed');
  await post('workspace.create', { address: 'harbour', name: 'Harbour' }, owner);
  await fixture('team');
  const { seq } = await post('client.boot', {}, owner);
  for (const text of ['one', 'two', 'three']) await post('message.send', { channel: 'general', text }, owner);
  const team = (await mf.getDurableObjectNamespace('WORKSPACES')).getByName('1');
  const later = Date.now() + 31 * 86_400_000;
  await team.setNow(later);
  const resume = since => openSocket(mf, url + '?since=' + since, owner);
  const before = await resume(seq);
  for (let n = 1; n <= 3; n++) await frame(before, 'message.created', seq + n);
  await caughtUp(before, seq + 3);
  before.socket.close();

  assert.deepEqual(await team.runHooks(later), []);
  const after = await resume(seq);
  await frame(after, 'reset');
  await close(after, 1000, 'reset');
  const last = await resume(seq + 2);
  await frame(last, 'message.created', seq + 3);
  await caughtUp(last, seq + 3);
  last.socket.close();
  console.log('PASS: an old tab replays until cleanup, then resets unless only the newest event was missed');
}

async function fullRoom(mf, fixture, post) {
  await fixture('seed');
  await post('workspace.create', { address: 'harbour', name: 'Harbour' }, owner);
  const { call, team } = await routing(mf);
  const writers = Array.from({ length: 20 }, (_, i) => `rider-${i + 1}`);
  for (const user of writers) {
    await team(1).seedBot(user);
    await call('harbour/channel.add_member', { channel: 1, user, sure: true });
  }
  const { seq } = await post('client.boot', {}, owner);
  const headers = writers.map(user => ({ authorization: `Bearer moot_not-a-real-bot-${user}` }));
  const readers = await Promise.all(headers.map(async who => {
    const reader = await openSocket(mf, `${url}?since=${seq}`, who);
    await caughtUp(reader, seq);
    return reader;
  }));
  try {
    // Keep twenty sends in progress without making browser rendering part of admission.
    const sent = (await Promise.all(writers.map(async (user, i) => {
      const messages = [];
      for (let lap = 1; lap <= 5; lap++) {
        const text = `${user}: lap ${lap}`;
        const message = await post('message.send', { channel: 1, text }, headers[i]);
        assert.equal(message.text, text);
        messages.push(message.id);
      }
      return messages;
    }))).flat();
    const { items } = await call('harbour/message.list', { channel: 1, limit: 200 });
    assert.equal(new Set(sent).size, 100);
    assert.deepEqual(items.map(item => item.id), sent.toSorted((a, b) => a - b));
    await call('harbour/channel.update', { channel: 1, topic: 'All laps in' });
    const { items: events } = await post('event.list', { since: seq, limit: 200 }, owner);
    const messages = events.filter(event => event.type === 'message.created');
    assert.deepEqual(messages.map(event => event.data.message.id), items.map(item => item.id));
    const end = events.at(-1);
    assert.equal(end.type, 'channel.updated');
    await Promise.all(readers.map(async reader => {
      for (const event of messages) assert.deepEqual(await frame(reader, event.type, event.seq), event.data);
      assert.deepEqual(await frame(reader, end.type, end.seq), end.data);
    }));
  } finally { for (const { socket } of readers) socket.close(); }
  console.log('PASS: twenty simultaneous writers, 100 accepted messages, ordered exactly once on every stream');
}

export async function streams(config, resourcePersistencePath) {
  await checkStreams(config, `${resourcePersistencePath}-room`, fullRoom);
  await checkStreams(config, `${resourcePersistencePath}-old-tab`, oldTab);
  await checkStreams(config, `${resourcePersistencePath}-admission`, upgradeAdmission);
  await checkStreams(config, `${resourcePersistencePath}-sessions`, sessionChanges);
  crowded();
  looking();
  const env = { ...config.env, TEST_STREAM_TIME: { type: 'text', value: String(Date.now() + 3_600_000) } };
  await checkStreams({ ...config, env }, `${resourcePersistencePath}-fanout`, fanout);
  const manual = { ...env, MANUAL_REPAIR: { type: 'text', value: 'yes' } };
  await checkStreams({ ...config, env: manual }, `${resourcePersistencePath}-fairness`, fairness);
  await checkStreams({ ...config, env }, `${resourcePersistencePath}-replay`, replayPressure);
  await checkStreams({ ...config, env }, `${resourcePersistencePath}-pressure`, pressure);
  await checkStreams(config, `${resourcePersistencePath}-request`, delayedRequest);
  await checkStreams(config, `${resourcePersistencePath}-repair`, delayedRepair);
  await checkStreams(config, `${resourcePersistencePath}-partial`, partialRepair);
  await checkStreams(config, `${resourcePersistencePath}-members`, membershipChanges);
  await checkStreams(config, resourcePersistencePath);
}

async function checkStreams(config, resourcePersistencePath, check) {
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath, workers: [isolated({ config })] });
  const fixture = async step => {
    const response = await mf.dispatchFetch(site + '/socket-fixture', { method: 'POST', body: step });
    assert.equal(response.status, 200, response.ok ? step : await response.text());
    return response.text();
  };
  const post = async (op, body, who, status = 200) => {
    const prefix = ['typing.start', 'presence.set', 'client.boot', 'token.revoke', 'event.list', 'message.send',
      'user.deactivate', 'user.reactivate', 'invite.list'].includes(op) ? '/harbour' : '';
    const response = await mf.dispatchFetch(`${site}${prefix}/api/v1/${op}`, { method: 'POST',
      headers: { ...who, 'content-type': 'application/json' }, body: JSON.stringify(body) });
    assert.equal(response.status, status, op);
    return response.json();
  };
  try {
    if (check) return await check(mf, fixture, post);
    const first = await fixture('seed');
    await post('workspace.create', { address: 'harbour', name: 'Harbour' }, owner);
    await fixture('team');
    const boot = (who, status) => post('client.boot', {}, who, status);
    await boot({}, 401);
    await boot(member, 404);
    const snapshot = await boot(token);
    assert.deepEqual(snapshot.channels.map(c => c.name), ['general', 'plans']);
    assert.deepEqual(snapshot.active_user_ids, []);
    assert.equal(snapshot.workspace.address, 'harbour');
    assert.equal(snapshot.seq, 5);
    assert.equal(snapshot.max_message, 8000);
    assert.equal(snapshot.max_upload, 50_000_000);
    assert.equal((await mf.dispatchFetch(url, { headers: { ...owner, origin: 'https://elsewhere.example', upgrade: 'websocket' } })).status, 403);
    const one = await openSocket(mf, url + '?since=3', owner);
    await frame(one, 'member.joined', 4);
    await frame(one, 'read.updated', 5);
    await caughtUp(one, 5);
    const program = await openSocket(mf, `${url}?since=${snapshot.seq}`, token);
    await caughtUp(program, 5);
    assert.equal(await fixture('inspect'), '2');
    assert.equal(await fixture('buffer'), 'number');
    await hibernateServer(mf, 'CheckServer');
    const link = { url: `${site}/harbour/invite#not-a-real-invite` };
    await fixture('lose join');
    await post('invite.join', link, member, 503);
    assert.notEqual(await fixture('instance'), first);
    assert.equal(await fixture('readers'), '2', 'one RPC for both sockets after a lost commit reply');
    for (const stream of [one, program]) {
      await frame(stream, 'user.created', 6);
      await frame(stream, 'member.joined', 7);
    }
    const say = (who, state, status) => post('presence.set', { state }, who, status);
    const writer = { authorization: 'Bearer moot_not-a-real-presence-token' };
    const revoke = (who, token_id, status) => post('token.revoke', { token_id, sure: true }, who, status);
    await fixture('bot');
    const bot = { authorization: 'Bearer moot_not-a-real-bot-token' };
    assert.equal((await say(bot, 'active', 403)).error.message, 'Only a person can do this.');
    await say(token, 'active', 403);
    await say(member, 'busy', 400);
    // The member has no stream yet. The owner's attachment carries the token's
    // word, which suppresses a push but does not light a dot.
    const interruptRevoke = async (before, looking, active) => {
      await fixture(before ? 'interrupt before revoke' : 'interrupt revoke');
      await revoke(writer, undefined, 503);
      assert.equal(await fixture('interrupted'), 'true');
      for (let wake = 0; wake < 2; wake++) {
        await hibernateServer(mf, 'CheckServer');
        assert.equal(await fixture('looking'), looking); // first read after eviction, before any stream flush
        assert.equal(await fixture('interrupted'), 'false');
        assert.deepEqual((await boot(owner)).active_user_ids, active);
      }
      await boot(writer, before ? 200 : 401);
    };
    await fixture('member writer');
    await say(writer, 'active');
    await say(owner, 'active');
    for (const stream of [one, program]) await presence(stream, [1]);
    await interruptRevoke(true, '[1,2]', [1]); // still a live token: keep the spare
    await interruptRevoke(false, '[1]', [1]); // only this spare was withdrawn
    await say(owner, 'away');
    for (const stream of [one, program]) await presence(stream, []);
    await fixture('member writer');
    await say(writer, 'active');
    assert.equal(await fixture('looking'), '[2]');
    await hibernateServer(mf, 'CheckServer');
    assert.deepEqual(await revoke(writer), {});
    await hibernateServer(mf, 'CheckServer');
    assert.equal(await fixture('looking'), '[]');
    // The person's only socket belongs to a token. The last word can come from
    // their browser instead. Retiring that socket starts grace only for the latter.
    for (const mode of ['warm', 'cold', 'token only']) {
      await fixture('member writer');
      const sole = await openSocket(mf, url, writer);
      await caughtUp(sole, 8);
      await say(writer, 'active');
      for (const stream of [one, program, sole]) await presence(stream, [2]);
      const newer = mode !== 'token only';
      if (newer) await say(member, 'active');
      if (mode !== 'warm') await hibernateServer(mf, 'CheckServer');
      await revoke(writer);
      assert.deepEqual((await boot(owner)).active_user_ids, newer ? [2] : [], mode);
      await hibernateServer(mf, 'CheckServer');
      assert.equal(await fixture('looking'), newer ? '[2]' : '[]');
      if (newer) {
        assert.deepEqual(JSON.parse(await fixture('grace')), [[2], []]);
        assert.equal(await fixture('looking'), '[2]'); // grace ended, but the push check is separate
        await say(member, 'away');
      }
      for (const stream of [one, program]) await presence(stream, []);
    }
    assert.deepEqual(await say(member, 'active'), {});
    await assert.rejects(one.next(30), /timed out/); // no stream for this person yet
    await hibernateServer(mf, 'CheckServer'); // the person has spoken but has no socket yet
    assert.equal(await fixture('looking'), '[2]'); // suppressed before a stream opens, even on wake
    const tab = await openSocket(mf, url + '?since=7', member);
    const { membership } = await frame(tab, 'read.updated', 8);
    await caughtUp(tab, 8, [2]);
    await fixture('close member');
    await hibernateServer(mf, 'CheckServer'); // reconnect within the grace period
    const other = await openSocket(mf, url, member);
    await caughtUp(other, 8, [2]);
    const all = [one, program, other];
    for (const stream of [one, program]) await presence(stream, [2]);
    await say(owner, 'active');
    await say(owner, 'active');
    for (const stream of all) await presence(stream, [1, 2]);
    await hibernateServer(mf, 'CheckServer');
    const current = await boot(member);
    assert.deepEqual(current.channels.map(c => c.name), ['general']);
    assert.equal(membership.channel_id, current.workspace.general_channel_id);
    assert.deepEqual(current.channels[0].me, membership);
    assert.deepEqual(current.users.map(u => u.id), [1, 2, 3]);
    assert.equal(current.me.user.id, 2);
    assert.deepEqual(current.active_user_ids, [1, 2]);
    assert.equal(current.seq, 8);
    await say(member, 'away');
    for (const stream of all) await presence(stream, [1]);
    assert.deepEqual((await boot(bot)).active_user_ids, [1]);
    assert.equal(await fixture('looking'), '[1]');
    // A session that spoke without a socket must take its own claim away on logout.
    await fixture('extra session');
    await say(session('extra'), 'active');
    await post('auth.logout', {}, session('extra'));
    assert.equal(await fixture('looking'), '[]');
    for (const stream of all) await presence(stream, []);
    // But not a later claim by another client of that account.
    await fixture('extra session');
    await say(session('extra'), 'active');
    await say(owner, 'active');
    await post('auth.logout', {}, session('extra'));
    for (const stream of all) await presence(stream, [1]);
    await fixture('age presence');
    for (const stream of all) await presence(stream, []);
    // A socketless token can be the source of the dot on both owner sockets.
    const id = Number(await fixture('give writer'));
    await say(writer, 'active');
    for (const stream of all) await presence(stream, [1]);
    await revoke(member, id, 404);
    await revoke(token, id, 403);
    await post('token.revoke', { token_id: id, revoking: { token: id, user: 1 }, sure: true }, owner, 400);
    await post('token.revoke', { token_id: id }, owner, 400);
    await fixture('stop revoke');
    await revoke(owner, id, 503);
    await fixture('reset fault');
    assert.equal(await fixture('looking'), '[1]');
    assert.deepEqual((await boot(writer)).active_user_ids, [1]);
    await assert.rejects(one.next(40), /timed out/);
    // If neither RPC answers, drop only the confirmed source, not the credential.
    await fixture('stop both');
    await revoke(writer, undefined, 503);
    await fixture('reset fault');
    for (const stream of all) await presence(stream, []);
    assert.equal(await fixture('looking'), '[]');
    await say(writer, 'active');
    for (const stream of all) await presence(stream, [1]);
    await fixture('lose revoke');
    await hibernateServer(mf, 'CheckServer');
    await revoke(owner, id, 503); // commit succeeded, but Workspace dropped the reply
    for (const stream of all) await presence(stream, []);
    await hibernateServer(mf, 'CheckServer');
    assert.equal(await fixture('looking'), '[]');
    assert.deepEqual((await boot(owner)).active_user_ids, []);
    await boot(writer, 401);
    await revoke(owner, id, 404);
    // All the owner’s sockets carry the same word. Recover before looking at either copy.
    await fixture('give writer');
    await say(writer, 'active');
    for (const stream of all) await presence(stream, [1]);
    await interruptRevoke(false, '[]', []);
    for (const stream of all) await presence(stream, []);
    // First call in days: updating last_used_at between preview and commit would
    // change the very line being rechecked. This revoke must still succeed.
    await fixture('give writer');
    await say(writer, 'active');
    for (const stream of all) await presence(stream, [1]);
    await fixture('age writer');
    await hibernateServer(mf, 'CheckServer');
    assert.deepEqual(await revoke(writer), {});
    for (const stream of all) await presence(stream, []);
    assert.equal(await fixture('looking'), '[]');
    assert.deepEqual((await post('event.list', { since: 8 }, member)).items, []);
    const revoked = [];
    for (const how of ['reader check', 'confirmed', 'interrupted']) {
      const id = Number(await fixture('give writer'));
      const writes = await openSocket(mf, url, writer);
      await caughtUp(writes, 8);
      await say(writer, 'active');
      for (const stream of [...all, writes]) await presence(stream, [1]);
      if (how !== 'reader check') await say(owner, 'active');
      await hibernateServer(mf, 'CheckServer');
      if (how !== 'reader check') {
        if (how === 'interrupted') await interruptRevoke(false, '[1]', [1]);
        else {
          assert.deepEqual(await revoke(owner, id), {});
          await hibernateServer(mf, 'CheckServer');
          assert.equal(await fixture('looking'), '[1]');
        }
        revoked.push(writes);
        assert.equal(await fixture('eligible'), '3'); // preserve the later session and its streams
        await assert.rejects(one.next(40), /timed out/);
        await say(owner, 'away');
      } else await fixture('end writer'); // also catch revocation discovered by a reader check
      for (const stream of all) await presence(stream, []);
    }
    console.log('PASS: token withdrawal on wake, interrupted revocations, spare words, lost commit replies, latest claim and push suppression');
    const typing = (channel, who, status) => post('typing.start', { channel }, who, status);
    await typing('plans', member, 404);
    await typing('general', token, 403);
    assert.deepEqual(await typing('plans', owner), {});
    await fixture('defer typing');
    await typing('plans', member);
    assert.equal(await fixture('resume typing'), '2');
    // Neither deferred reader gets the old private typing after removal.
    assert.deepEqual(await typing('general', member), {});
    for (const stream of [one, program]) {
      assert.deepEqual(await frame(stream, 'typing'), { channel_id: 1, user_id: 2 });
    }
    await typing('general', owner);
    assert.deepEqual(await frame(other, 'typing'), { channel_id: 1, user_id: 1 });
    // No typing for another tab of the typist, none to a nonmember, none in the log.
    const reset = await openSocket(mf, url + '?since=9', owner);
    await frame(reset, 'reset');
    const bad = await openSocket(mf, url + '?since=3&since=4', owner);
    const absent = await openSocket(mf, url.replace('harbour', 'missing'), owner);
    const invalid = await openSocket(mf, url, { ...owner, authorization: 'Bearer moot_not-a-real-other' });
    // No targeted read state reached either owner's socket. The real alarm moves their cursor past it.
    await hibernateServer(mf, 'CheckServer');
    await Promise.all([one, program, other].map(reader => frame(reader, 'ping', 8, 25_000)));
    assert.equal(await fixture('rotate'), '0', 'all credentials must be rechecked before the next heartbeat');
    const fresh = { cookie: '__Host-moot_session=not-a-real-rotation', origin: site };
    await fixture('history');
    const replay = await openSocket(mf, url + '?since=8', fresh);
    for (let seq = 9; seq <= 508; seq++) await frame(replay, 'old.event', seq);
    await hibernateServer(mf, 'CheckServer');
    const interrupted = await fixture('interrupt');
    await hibernateServer(mf, 'CheckServer');
    // The fallback alarm must resume after 508 and skip the now-private 509.
    await frame(replay, 'old.event', 510, 12_000);
    await caughtUp(replay, 510);
    assert.notEqual(await fixture('instance'), interrupted);
    for (let i = 1; i < 20; i++) await caughtUp(await openSocket(mf, url, fresh), 510);
    await fixture('readers');
    const excess = await openSocket(mf, url + '?since=8', fresh);
    assert.equal(await fixture('readers'), '1', 'over capacity: identify but never read history');
    await post('workspace.create', { address: 'broken', name: 'Broken' }, fresh);
    assert.equal(await fixture('repair failure'), '2:19', 'only the old generation closes; current readers keep getting pings');
    await Promise.all([...revoked.map(socket => close(socket, 4401, 'signed out')),
      refused(excess, 4429, 'too many streams'), close(reset, 1000, 'reset'), refused(bad, 4400, 'bad since'),
      refused(absent, 4401, 'deactivated'), refused(invalid, 4401, 'signed out'),
      close(one, 1001, 'new cookie'), close(program, 4401, 'signed out'), ended(other, 'signed out')]);
    console.log('PASS: WebSocket admission and cap, lost join, presence and typing, heartbeat, immediate revocation, interrupted replay and private removal across hibernation');
  } finally { await mf.dispose(); }
}
