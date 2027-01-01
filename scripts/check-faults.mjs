// Limits of the platform, on local workerd: a full database, no more writes today, calls that are refused and
// alarms that keep failing. The controls are in check-routing-objects.mjs and never enter the Worker package.
import { isolated } from './check-outbound.mjs';
import { openSocket } from './check-hibernation.mjs';
import { fixture } from './check-routing.mjs';
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { Miniflare } from 'miniflare';

const site = 'https://moot.example';
const ana = { cookie: '__Host-moot_session=not-a-real-session-ana', origin: site };
const bearer = token => ({ authorization: `Bearer ${token}` });
const chat = 'harbour/api/v1/', general = { channel: 1 };
const long = nonce => ({ ...general, nonce, text: 'tide '.repeat(1500) }); // needs a page that a full database does not have

async function harbour(mf) {
  const { server, create, team } = await fixture(mf);
  await server.seed();
  await create('harbour');
  const workspace = team(1);
  await workspace.seed();
  const post = async (path, body = {}, who = ana) => {
    const response = await mf.dispatchFetch(`${site}/${path}`, { method: 'POST', body: JSON.stringify(body),
      headers: { 'content-type': 'application/json', ...who } });
    return { status: response.status, body: await response.json() };
  };
  const ok = async (...args) => {
    const { status, body } = await post(...args);
    assert.equal(status, 200, args[0]);
    return body;
  };
  // A refusal says so, with a number to quote, and never looks like a message that was sent.
  const refused = async (...args) => {
    const { status, body } = await post(...args);
    assert.ok(status === 500 || status === 503, `${args[0]}: ${status}`);
    assert.deepEqual(Object.keys(body), ['error']);
    assert.ok(body.error.request && !/exceeded|full|sqlite/i.test(JSON.stringify(body)));
  };
  const evict = async () => {
    await mf.unsafeEvictDurableObject('check', 'CheckWorkspace', { name: '1' });
    await mf.unsafeEvictDurableObject('check', 'CheckServer', { name: 'server', webSockets: 'hibernate' });
  };
  const open = since => openSocket(mf, `${site}/${chat}events?since=${since}`, ana);
  return { server, workspace, team, create, post, ok, refused, evict, open };
}

// Everything stored after a cursor, without a gap.
async function stored(ok, since) {
  const { items } = await ok(chat + 'event.list', { since });
  assert.deepEqual(items.map(event => event.seq), items.map((_, i) => since + 1 + i));
  return items;
}

// The stored events that a socket gets, up to this one.
async function heard({ next }, to) {
  const seqs = [];
  for (let seq = 0; seq < to;) {
    const { data, code } = await next();
    assert.ok(data, `closed with ${code}`);
    const event = JSON.parse(data);
    if (event.seq == null || event.type === 'ping') continue;
    seqs.push(seq = event.seq);
  }
  return seqs;
}

async function readable({ ok }, before) {
  const boot = await ok(chat + 'client.boot');
  assert.equal(boot.seq, before.seq);
  assert.deepEqual((await ok(chat + 'message.list', general)).items, before.items);
  assert.equal((await ok(chat + 'message.search', { query: 'hello' })).items.length, 1);
  assert.equal((await ok(chat + 'message.list', general, bearer('moot_not-a-real-token'))).items.length, before.items.length);
  const { result } = await ok('harbour/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call',
    params: { name: 'message_list', arguments: general } },
    { ...bearer('moot_not-a-real-token'), accept: 'application/json, text/event-stream' });
  assert.ok(!result.isError && result.content[0].text.includes('hello'));
  await ok('api/v1/workspace.list'); // also what only an admin may look at
  for (const who of [ana, bearer('moot_server_not-a-real-token')]) {
    assert.equal((await ok('api/v1/account.show', {}, who)).account.handle, 'ana');
  }
}

// Nobody is told of a message that is not there, and nobody misses one that is.
async function refusedWrites(mf, what, objects) {
  const team = await harbour(mf), { ok, refused, evict, open } = team;
  const limited = objects.map(name => team[name]);
  await ok(chat + 'message.send', { ...general, text: 'hello', nonce: 'first' });
  const before = { seq: (await ok(chat + 'client.boot')).seq, items: (await ok(chat + 'message.list', general)).items };
  const live = await open(before.seq);
  while (JSON.parse((await live.next()).data).type !== 'ping');

  for (const object of limited) await object.limit(what);
  for (let i = 0; i < 3; i++) await refused(chat + 'message.send', long('again'));
  await readable(team, before);
  await assert.rejects(live.next(300), /timed out/, 'a refused message has no live event');
  // Idle objects are evicted. The limit is still there when they start again.
  await evict();
  await refused(chat + 'message.send', long('again'));
  if (what === 'quota') await refused('api/v1/auth.logout'); // The session below still works, so never say it ended.
  await readable(team, before);
  assert.deepEqual(await stored(ok, before.seq), []);

  for (const object of limited) await object.limit(null);
  const sent = await ok(chat + 'message.send', long('again'));
  assert.deepEqual(await ok(chat + 'message.send', long('again')), sent);
  const { items } = await ok(chat + 'message.list', general);
  assert.deepEqual(items.map(message => message.nonce).sort(), ['again', 'first']);
  const events = await stored(ok, before.seq);
  assert.deepEqual(events.map(event => event.type), ['message.created']);
  assert.deepEqual(await heard(live, events.at(-1).seq), events.map(event => event.seq));
  const late = await open(before.seq);
  assert.deepEqual(await heard(late, events.at(-1).seq), events.map(event => event.seq));
  for (const { socket } of [live, late]) socket.close();
}

// A full directory stops a new workspace after it was reserved. It is not there until the repair has finished
// it, once, and chat goes on meanwhile.
async function fullServer(mf) {
  const { server, ok, refused, evict } = await harbour(mf);
  const addresses = async () => (await ok('api/v1/workspace.list')).items.map(item => item.address).sort();
  assert.equal(await server.runRepair(), true); // The cleanup must not find anything that gives space back.
  await server.limit('full');
  await refused('api/v1/workspace.create', { address: 'boats', name: 'Boats' });
  for (const again of [false, true]) {
    if (again) await evict();
    // A full SQLite can undo more than the one statement. The platform then starts the object again.
    assert.equal(await server.runRepair().catch(() => false), false);
    assert.deepEqual(await addresses(), ['harbour']);
    await ok(chat + 'message.send', { ...general, text: 'still here', nonce: 'here' });
    assert.equal((await ok(chat + 'message.list', general)).items.length, 1);
  }
  await server.limit(null);
  assert.equal(await server.runRepair(), true);
  assert.equal(await server.runRepair(), true);
  assert.deepEqual(await addresses(), ['boats', 'harbour']);
  const { items } = await ok('api/v1/server.list_actions');
  assert.equal(items.filter(item => item.op === 'workspace.create').length, 2);
  assert.equal((await ok('boats/api/v1/client.boot')).workspace.name, 'Boats');
}

// One try for each request, and no tighter loop behind it.
async function refusedCalls(mf) {
  const { server, ok, refused, open } = await harbour(mf);
  const { seq } = await ok(chat + 'client.boot');
  const live = await open(seq);
  while (JSON.parse((await live.next()).data).type !== 'ping');
  await server.refuseCalls('Exceeded allowed duration in Durable Objects free tier.');
  for (const [i, [op, body]] of [['message.send', long('call')], ['message.list', general], ['client.boot', {}]].entries()) {
    await refused(chat + op, body);
    // And one in all for the open socket, which is then closed for its client to open again, later each time.
    assert.ok(await server.refusedCalls() <= i + 2, `${op} tried more than once`);
  }
  await refused('api/v1/account.show'); // Never a list of workspaces with one missing.
  assert.equal((await ok('api/v1/auth.list_sessions')).items.length, 1);
  // A failed repair waits a minute, also when its alarm is delivered at once.
  await server.staleDirectory('harbour');
  const before = await server.refusedCalls();
  assert.equal(await server.runRepair(), false);
  const tried = await server.refusedCalls();
  assert.ok(tried > before);
  assert.ok(await server.repairWake() >= Date.now() + 50_000);
  await wait(1500);
  assert.ok(await server.refusedCalls() <= tried + 1, 'a repair loop');

  await server.refuseCalls(null);
  const sent = await ok(chat + 'message.send', long('call'));
  assert.deepEqual(await ok(chat + 'message.send', long('call')), sent);
  assert.equal(await server.runRepair(), true);
  const events = (await stored(ok, seq)).filter(event => event.type === 'message.created');
  assert.equal(events.length, 1);
  // Closed or not, the same cursor continues without a gap.
  const late = await open(seq);
  assert.deepEqual(await heard(late, events[0].seq), (await stored(ok, seq)).map(event => event.seq));
  for (const { socket } of [live, late]) socket.close();
}

// Reading goes on, but not without a limit: a caller that is over it stays refused, and a new one gets one allowance.
async function countedReads(mf) {
  const { server, workspace, team, create, post, ok, evict } = await harbour(mf);
  await create('bikes');
  // What the bucket gives back meanwhile depends on how long the calls take.
  const passed = async (path, body, times, every) => {
    const began = Date.now(), found = [];
    for (let i = 0; i < times; i++) found.push((await post(path, body)).status);
    assert.ok(found.every(status => status === 200 || status === 429), String(found));
    return [found.filter(status => status === 200).length, Math.ceil((Date.now() - began) / every) + 1];
  };
  const search = address => passed(`${address}/api/v1/message.search`, { query: 'hello' }, 80, 500); // 20 at once
  const [first] = await search('harbour');
  assert.ok(first >= 20 && first < 80);
  for (const object of [workspace, team(2)]) await object.limit('quota');
  const [over, refilled] = await search('harbour');
  assert.ok(over <= refilled + 1, `${over} searches over the limit`);
  const [fresh, more] = await search('bikes');
  assert.ok(fresh >= 20 && fresh <= 20 + more, `${fresh} searches with one allowance`);
  // The same for a session, which Server counts: 300 calls, then one each 50 ms.
  await ok(chat + 'message.list', general);
  assert.ok(await server.bucket('session', 1, 15_000));
  await server.limit('quota');
  for (const again of [false, true]) {
    if (again) await evict(); // The stored debt is still there.
    const [listed, back] = await passed(chat + 'message.list', general, 60, 50);
    assert.ok(listed <= back + 1, `${listed} of 60 calls`);
  }
}

// The quota can end between writing down a departure and taking that away again.
async function departure(mf) {
  const { server, workspace, ok, refused, evict } = await harbour(mf);
  await server.unarmedPushes();
  await server.limitAtDeparture();
  await refused(chat + 'token.revoke', { sure: true }, bearer('moot_not-a-real-token'));
  await workspace.limit('quota');
  for (const again of [false, true]) {
    if (again) await evict();
    assert.ok(await server.marker());
    for (const [path, body] of [[chat + 'client.boot'], [chat + 'message.list', general], ['api/v1/account.show'], ['api/v1/workspace.list']]) {
      await ok(path, body);
    }
    await refused(chat + 'message.send', long('marker'));
  }
  for (const object of [server, workspace]) await object.limit(null);
  await ok(chat + 'message.send', long('marker'));
  assert.equal(await server.marker(), null);
  assert.ok(await server.armed());
}

// The platform delivers a failed alarm again after 2 seconds, then 4, and gives up after six times.
async function failedAlarms(mf, op, body) {
  const { server, workspace, ok } = await harbour(mf);
  await ok(chat + 'message.send', { ...general, text: 'hello' });
  for (const object of [server, workspace]) await object.failAlarms();
  await wait(5000);
  for (const object of [server, workspace]) {
    const tries = await object.alarmTries();
    assert.ok(tries >= 1 && tries <= 3, `${tries} alarms in 5 seconds`);
    await object.limit(null);
    await object.giveUpAlarm();
  }
  // No alarm is left. The next call arms it again, and what was due is done.
  await ok(chat + op, body);
  for (const object of [server, workspace]) assert.ok(await object.alarmTime(), 'nothing will wake this object');
  const due = Date.now() + 5000;
  while (await server.alarmTries() < 1 || await workspace.alarmTries() < 1) {
    assert.ok(Date.now() < due, 'the work that was due is forgotten');
    await wait(50);
  }
}

export async function faults(config, root) {
  const limits = { ...config, compatibilityFlags: ['experimental'], env: { ...config.env, TEST_LIMITS: { type: 'text', value: 'yes' } } };
  const run = async (name, check) => {
    const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
      resourcePersistencePath: join(root, name), workers: [isolated({ config: limits })] });
    try { await check(mf); } finally { await mf.dispose(); }
  };
  await run('full', mf => refusedWrites(mf, 'full', ['workspace']));
  console.log('PASS: a full workspace refuses a message, keeps history readable also after eviction, and takes the same nonce once when there is room');
  await run('full-server', fullServer);
  console.log('PASS: a full directory does not announce a half-made workspace, chat continues, and the repair finishes it once');
  await run('quota', mf => refusedWrites(mf, 'quota', ['workspace', 'server']));
  console.log('PASS: no more writes today: nothing acknowledged, sessions and tokens still read from cold objects, one message and no gap afterwards');
  await run('calls', refusedCalls);
  console.log('PASS: refused calls are tried once, repair waits a minute, and the same cursor continues without a gap');
  await run('counted', countedReads);
  console.log('PASS: with no more writes a caller over the limit stays refused, also after eviction, and another gets one allowance');
  await run('departure', departure);
  console.log('PASS: a departure marker that cannot be removed does not end reading, and the next change settles it');
  await run('alarms', mf => failedAlarms(mf, 'message.send', { ...general, text: 'back' }));
  await run('alarms-read', mf => failedAlarms(mf, 'message.list', general));
  console.log('PASS: failing alarms back off, and the next call, also one that only reads, arms an object that the platform gave up on');
}
