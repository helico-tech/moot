import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';
import { openSocket } from './check-hibernation.mjs';

const site = 'https://moot.example';
const session = name => ({ cookie: `__Host-moot_session=not-a-real-session-${name}`, origin: site });
const admin = session('ana');
const member = session('ben');
const serverToken = { authorization: 'Bearer moot_server_not-a-real-token' };
const workspaceToken = { authorization: 'Bearer moot_not-a-real-token' };
const general = { channel: 'general' };
const link = { url: `${site}/harbour/invite#not-a-real-invite` };

async function fixture(mf) {
  const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
  const teams = await mf.getDurableObjectNamespace('WORKSPACES');
  const team = id => teams.getByName(String(id));
  async function call(path, body, who = admin, expected = 200) {
    const url = site + '/' + path.replace(/^(.*\/)?([^/]+)$/, (_, prefix, op) => `${prefix ?? ''}api/v1/${op}`);
    const response = await mf.dispatchFetch(url, { method: 'POST', headers: { 'content-type': 'application/json', ...who },
      body: JSON.stringify(body) });
    const value = await response.json();
    assert.equal(response.status, expected, `${path}: ${JSON.stringify(value)}`);
    if (expected === 429) {
      assert.equal(value.error.code, 'rate_limited');
      assert.ok(value.error.retry_after > 0 && value.error.retry_after <= 60);
      assert.equal(response.headers.get('retry-after'), String(value.error.retry_after));
    }
    return value;
  }
  const create = (address, expected = 200) => call('workspace.create', { name: `Team ${address}`, address }, admin, expected);
  return { server, call, create, team };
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
  // The repair fixture runs without the live alarm flush. Compare the three operation events here.
  for (const item of replay.items.slice(0, 3)) assert.deepEqual(await next(), item);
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
    assert.equal(await team(2).expiryAlarm(), null); // existing rows, not yet discovered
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
    assert.equal(await room.expiryAlarm(), null);
    assert.deepEqual(await boot(), before); // the cached database retries discovery
    assert.equal(await room.expiryAlarm(), at);
    const show = status => call('invite.show', { url: link.url.replace('harbour', 'bikes') }, {}, status);
    assert.equal((await show(410)).error.message, 'This invite has expired.');
    assert.equal((await server.remove('bikes'))[0], 200);
    assert.equal(await room.expiryAlarm(), null);
    assert.equal((await room.sweep(at + day)).links, 4); // no cleanup while soft closed
    await call('workspace.restore', { address: 'bikes' });
    assert.equal(await room.expiryAlarm(), at);
    await room.measureExpiry();
    await room.expiryWake(at - 1000);
    const early = await room.sweep(at - 2000);
    assert.equal(early.alarm, at - 1000);
    assert.ok(early.reads < 16, `expiry lookup read ${early.reads} rows`);
    assert.equal((await room.sweep(at - 1000)).alarm, at);
    const later = at + day;
    await room.expiryWake(later);
    await room.failAlarm('after');
    await assert.rejects(room.sweep(at - 1));
    assert.equal(await room.failAlarm(false), 1);
    assert.equal(await room.expiryAlarm(), later, 'interrupted displacement rolls the alarm back');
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
    assert.equal((await room.sweep(later)).alarm, null);
    await room.expiryBacklog(later);
    for (const [index, n] of [66, 2, 0].entries()) {
      const now = later + index * 1000;
      const batch = await room.sweep(now);
      assert.deepEqual([batch.links, batch.people, batch.bots, batch.alarm], [n, n, 3000, n ? now + 1000 : null]);
      assert.ok(batch.reads < 1000, `expiry batch read ${batch.reads} rows`);
    }
    assert.deepEqual(await boot(), before);
    const live = team(1);
    const admitted = await openSocket(mf, `${site}/harbour/api/v1/events`, admin);
    const initial = await live.expiryOf(1);
    assert.equal(await live.expiryAlarm(), initial);
    admitted.socket.close();
    const cancel = (invite_id, who, status) => call('harbour/invite.revoke', { invite_id, sure: true }, who, status);
    await live.interruptExpiry();
    await cancel(2, admin, 503);
    const retry = await live.expiryAlarm();
    assert.ok(retry > Date.now() && retry <= Date.now() + 60_000);
    const first = await live.expiryOf(2);
    assert.ok(first < initial);
    assert.equal((await live.sweep(retry)).alarm, first);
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
    assert.equal(await live.expiryAlarm(), second);
    await live.sweep(second);
    const replacement = await live.memberInvite(1, 'replacement');
    assert.ok(replacement > 3); // cleanup removed both highest ids
    for (const id of [2, 3]) await cancel(id, admin, 404);
    assert.deepEqual((await call('harbour/invite.list', {})).items.map(item => item.id), [replacement]);
    await call('harbour/user.deactivate', { user: 2, sure: true });
    assert.equal(await live.expiryAlarm(), await live.expiryOf(replacement));
    await live.sweep(Date.now() + 32 * day);
    for (const who of [workspaceToken, manager]) await call('harbour/token.revoke', { sure: true }, who);
    assert.equal(await live.expiryAlarm(), null); // only a bot grant remains
    await room.expiryBacklog(Date.now());
    await room.expiryWake(Date.now());
    const until = Date.now() + 10_000;
    while ((await room.expiryState()).links && Date.now() < until) await wait(25);
    const quiet = await room.expiryState();
    assert.deepEqual([quiet.links, quiet.people, quiet.bots, quiet.alarm], [0, 0, 3000, null]);
    // Bound the lookup and deletion reads even with thousands of due rows in both indexes.
    await room.expiryBacklog(later, 3000);
    assert.ok((await room.sweep(later - 1)).reads < 16);
    const large = await room.sweep(later);
    assert.deepEqual([large.links, large.people, large.bots], [2936, 2936, 3000]);
    assert.ok(large.reads < 1000, `large expiry batch read ${large.reads} rows`);
    await Promise.all(rejected.map(async ([reader, reason]) => {
      assert.deepEqual(await reader.next(50_000), { code: 4401, reason });
    }));
    console.log('PASS: membership expiry discovery, admission, indexed thresholds, rollback, restore, bounded alarms and idle bots');
  }, 'expiry');
}

export async function routing(run) {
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
    await server.age('harbour', 15, false);
    await team(1).replaceStamp('not-this-object');
    assert.equal(await server.runRepair(), false);
    assert.ok(await bucket.head(prefix + 'file'));
    await team(1).replaceStamp(stamp);
    await server.faultAt('after Forget');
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
