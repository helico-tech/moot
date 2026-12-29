// Public upgrades and operations on fresh, local objects. Fixture commands never ship with the application.
import assert from 'node:assert/strict';
import { Miniflare } from 'miniflare';
import { hibernateServer, openSocket } from './check-hibernation.mjs';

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
async function caughtUp(reader, seq) {
  await frame(reader, 'presence');
  assert.ok((await frame(reader, 'ping', seq)).version);
}

export async function streams(config, resourcePersistencePath) {
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath, workers: [{ config }] });
  const fixture = async step => {
    const response = await mf.dispatchFetch(site + '/socket-fixture', { method: 'POST', body: step });
    assert.equal(response.status, 200);
    return response.text();
  };
  const post = async (op, body, who, status = 200) => {
    const prefix = op === 'typing.start' ? '/harbour' : '';
    const response = await mf.dispatchFetch(`${site}${prefix}/api/v1/${op}`, { method: 'POST',
      headers: { ...who, 'content-type': 'application/json' }, body: JSON.stringify(body) });
    assert.equal(response.status, status, op);
    return response.json();
  };
  try {
    const first = await fixture('seed');
    await post('workspace.create', { address: 'harbour', name: 'Harbour' }, owner);
    await fixture('team');
    assert.equal((await mf.dispatchFetch(url, { headers: { ...owner, origin: 'https://elsewhere.example', upgrade: 'websocket' } })).status, 403);
    const one = await openSocket(mf, url + '?since=3', owner);
    await frame(one, 'member.joined', 4);
    await frame(one, 'read.updated', 5);
    await caughtUp(one, 5);
    const program = await openSocket(mf, url, token);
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
    const other = await openSocket(mf, url + '?since=7', member);
    await frame(other, 'read.updated', 8);
    await caughtUp(other, 8);
    await hibernateServer(mf, 'CheckServer');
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
    await Promise.all([close(excess, 4429, 'too many streams'), close(reset, 1000, 'reset'), close(bad, 4400, 'bad since'),
      close(absent, 4401, 'deactivated'), close(invalid, 4401, 'signed out'),
      close(one, 1001, 'new cookie'), close(program, 4401, 'signed out'), close(other, 4401, 'signed out')]);
    console.log('PASS: WebSocket admission and cap, batched delivery after lost join, heartbeat, immediate revocation, interrupted replay and private removal across hibernation');
  } finally { await mf.dispose(); }
}
