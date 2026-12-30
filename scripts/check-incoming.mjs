// Local incoming posts. Only the entry sees the path; receivers are synthetic.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { openSocket } from './check-hibernation.mjs';
import { fixture } from './check-routing.mjs';
import { alarm, counts as summaries } from './check-report.mjs';
import { seed } from './check-push-queue.mjs';

const site = 'https://moot.example';
const key = 'not-a-real-incoming-secret', second = 'not-a-real-second-secret';
const wrong = 'not-a-real-wrong-secret';
const path = (workspace, token) => `${site}/${workspace}/hooks/${token}`;
const limit = 256 * 1024;
const large = 'x'.repeat(limit + 1);
const spoof = { authorization: 'Bearer moot_not-a-real-token', cookie: '__Host-moot_session=not-a-real-session-ana',
  origin: 'https://elsewhere.example', 'x-request-id': 'not-a-request', 'x-forwarded-for': '198.51.100.1',
  'cf-connecting-ip': '192.0.2.1', 'content-type': 'text/plain' };
const built = { text: '@reader2 <https://ci.example/212|Build 212> &lt;main&gt; passed', nonce: 'build-212',
  channel: '#plans', user_id: 1, thread_id: 1, file_ids: [1], command: 'Forget', looking: [2], webhook_id: 3 };
const plain = { text: '@reader2 ready' };
const inspect = async team => JSON.parse(await team.incomingState());
const buckets = async server => JSON.parse(await server.addresses());
const push = async server => JSON.parse(await server.pushState());

function sender(mf) {
  return async (token, input, status = 200, address = 'boats', headers = spoof) => {
    const body = typeof input === 'string' || Buffer.isBuffer(input) ? input : JSON.stringify(input);
    const response = await mf.dispatchFetch(path(address, token), { method: 'POST', headers, body });
    const text = await response.text();
    assert.equal(response.status, status, text);
    assert.equal(response.headers.get('cache-control'), 'no-store');
    const number = response.headers.get('x-request-id');
    assert.match(number, /^[0-9a-hjkmnp-tv-z]{8}$/);
    if (status === 200) {
      assert.equal(response.headers.get('content-type'), 'text/plain');
      assert.equal(text, 'ok');
      return;
    }
    assert.doesNotMatch(text, /private|not-a-real|_incoming|hooks\/|@reader2|ci\.example/);
    const { error } = JSON.parse(text);
    assert.equal(error.request, number);
    assert.equal(response.headers.get('retry-after'), status === 429 ? '1' : null);
    if (status === 429) assert.equal(error.retry_after, 1);
    if (status === 404) assert.deepEqual([error.code, error.message], ['not_found', 'There is nothing here.']);
    return error;
  };
}

// A complete actionable JSON prefix must not be used without EOF. The test Worker
// supplies the stream inside workerd so an HTTP proxy cannot finish it for us.
async function stream(mf, token, mode, status, address = 'boats') {
  const body = mode === 'oversize' ? large : JSON.stringify(plain);
  const response = await mf.dispatchFetch(path(address, token), {
    method: 'POST', headers: { 'x-check-stream': mode }, body,
  });
  const check = await response.json();
  assert.equal(check.status, status, JSON.stringify(check));
  assert.deepEqual(check.deadlines, [30_000]);
  assert.deepEqual([check.retained, check.dispatches, check.locked, check.cancelled],
    [true, 1, false, mode === 'stall' || mode === 'oversize']);
  assert.equal(check.sent, mode === 'complete' || mode === 'oversize' ? body.length : null);
  if (status === 200) return assert.equal(check.result, 'ok');
  const { error } = JSON.parse(check.result);
  assert.equal(error.request, check.number);
  if (status === 400) assert.deepEqual([error.code, error.message], ['invalid', 'The request broke off.']);
}

const normalized = error => ({ ...error, request: null });

async function gates(server, team, post, now) {
  const { incarnation, generation } = await server.info('checks');
  const before = await inspect(team);
  const group = createHash('sha256').update('192.0.2.10').digest('hex').toUpperCase();
  const debt = async () => (await buckets(server)).find(row => row.digest === group).full_at;
  const start = await debt();
  const absent = normalized(await post(wrong, built, 404, 'missing'));
  const check = (token, status = 404) => post(token, built, status, 'checks');
  await team.replaceStamp('stale');
  assert.deepEqual(normalized(await check(wrong)), absent);
  assert.deepEqual(normalized(await check(key)), absent);
  await team.replaceStamp(incarnation);
  await team.generation(generation + 1);
  assert.deepEqual(normalized(await check(key)), absent);
  await team.generation(generation);
  assert.equal(await debt(), start + 4 * 50);
  await team.failGate(1);
  assert.equal((await check(wrong, 500)).code, 'internal');
  assert.deepEqual(await inspect(team), before);
  // The key was verified and charged. Lose the generation between the two RPCs
  // or while waiting for the Workspace alarm. Neither is another key guess.
  await server.faultAt('stale hook');
  assert.deepEqual(normalized(await check(key)), absent);
  await server.faultAt(null);
  await team.replaceStamp(incarnation);
  await team.alarmFault('stale hook');
  assert.deepEqual(normalized(await check(key)), absent);
  assert.ok(await team.alarmWriteCount());
  await team.alarmFault(null);
  await team.generation(generation);
  assert.deepEqual(await inspect(team), { ...before, charges: [{ kind: 'webhook', owner: 1, full_at: now + 2000, charged_at: now }] });
  await team.failGate(3); // admission, prearm check, then the write
  assert.equal((await check(key, 500)).code, 'internal');
  const failed = await inspect(team);
  assert.equal(failed.hooks[0].reason, 'internal');
  assert.equal(failed.charges[0].full_at, now + 3000);
  assert.deepEqual([failed.messages, failed.events, failed.queued], [[], [], []]);
  assert.equal(await debt(), start + 4 * 50);
  console.log('PASS: stale incoming lookup and both write fences hide lifecycle details, charge once and distinguish real SQL failures');
}

async function liveDelivery(_, mf) {
  const { server, call, create, team } = await fixture(mf);
  const { id } = await create('live');
  const ws = team(id);
  const now = Date.now();
  await seed(ws);
  await ws.seedIncoming(now);
  await server.enablePush(null, true); // Use the live presence reader and its wall clock.
  const reader = { origin: site, cookie: '__Host-moot_session=not-a-real-session-ben' };
  const say = state => call('live/presence.set', { state }, reader);
  const { seq } = await call('live/client.boot', {}, reader);
  const socket = await openSocket(mf, `${site}/live/api/v1/events?since=${seq}`, reader);
  const next = async () => JSON.parse((await socket.next()).data);
  assert.equal((await next()).type, 'presence');
  assert.equal((await next()).seq, seq);
  await say('active');
  assert.equal((await next()).type, 'presence');
  const post = sender(mf);
  await post(key, built, 200, 'live');
  const hook = await next();
  assert.equal(hook.type, 'message.created');
  assert.equal(hook.data.message.user_id, 3);
  await post(key, built, 200, 'live');
  await say('away');
  assert.equal((await next()).type, 'presence');
  const note = { channel: 'general', text: '@reader2 from a member', nonce: 'via-http' };
  const send = (who, status) => call('live/message.send', note, who, status);
  await server.faultAt('revoke before send');
  await send({ authorization: 'Bearer moot_not-a-real-temporary' }, 401);
  await server.faultAt(null);
  await ws.changePush('rollback');
  await send(undefined, 500);
  await ws.changePush('allow');
  assert.deepEqual((await inspect(ws)).queued, []);
  await server.faultAt('after Send');
  await send(undefined, 503);
  await server.faultAt(null);
  const sent = await send();
  const event = await next();
  assert.deepEqual(event.data.message, sent);
  const replay = await call('live/event.list', { since: seq }, reader);
  assert.deepEqual(replay.items, [hook, event]);
  const state = await inspect(ws);
  assert.deepEqual(state.queued.map(row => row.message_id), [sent.id]);
  await server.pushRun(Date.now() + 100, 204);
  assert.equal((await push(server)).sent.length, 1);
  assert.deepEqual((await inspect(ws)).queued, []);
  socket.socket.close();
  console.log('PASS: incoming and message.send live events match replay; presence, revoked writer, rollback, lost reply and one notification');
}

async function deliveryHealth(run) {
  const now = Date.now() + 86_400_000;
  const check = async call => {
    const report = await call('server.check', {});
    assert.doesNotMatch(JSON.stringify(report), /not-a-real|reader2|ci\.example|hooks\.example|fcm\.googleapis\.com\//);
    return report;
  };
  let first;
  await run(async (_, mf) => {
    const { server, call, team, create } = await fixture(mf);
    await server.seed();
    await server.healthMode();
    await server.enablePush(now);
    await create('boats');
    const boats = team(1);
    await seed(boats);
    await boats.seedIncoming(now);
    await boats.runHooks(now, 204);
    const post = sender(mf);
    await post(key, 'x', 400);
    await post(key, built);
    await server.pushRun(now + 100, 204);
    await boats.runHooks(now + 100, 500);
    first = await check(call);
    assert.deepEqual(first.pushes, [{ service: 'fcm.googleapis.com', sent: 1, failed: 0, skipped: [],
      last_sent_at: now + 100, browsers: 1 }]);
    assert.deepEqual(first.webhooks.map(h => [h.workspace_id, h.id, h.sent, h.failed, h.waiting]),
      [[1, 1, 1, 1, 0], [1, 2, 0, 1, 1], [1, 3, 0, 0, 0]]);
    assert.deepEqual(first.wrong.map(item => item.what), ['webhook_fails']);
  }, 'delivery-health');
  await run(async (_, mf) => {
    const { server, call, team, create } = await fixture(mf);
    await server.healthMode();
    await server.enablePush(now + 5100);
    const again = await check(call);
    assert.deepEqual(again.pushes, first.pushes);
    assert.deepEqual(again.webhooks, first.webhooks);
    await team(1).runHooks(now + 5100, 204);
    await sender(mf)(key, plain);
    await server.pushRun(now + 5200, 500);
    const recovered = await check(call);
    assert.deepEqual(recovered.wrong, []);
    assert.deepEqual(recovered.pushes, [{ ...first.pushes[0], failed: 1 }]);
    assert.deepEqual(recovered.webhooks[1], { ...first.webhooks[1], sent: 1 });
    await server.serverVersion('00000000-0000-4000-8000-000000000002');
    const reset = await check(call);
    assert.deepEqual(reset.pushes, [{ ...first.pushes[0], sent: 0, last_sent_at: null }]);
    assert.deepEqual(reset.webhooks.map(h => [h.sent, h.failed, h.waiting]), [[0, 0, 0], [0, 0, 1], [0, 0, 0]]);
    await create('second');
    await seed(team(2));
    assert.equal((await check(call)).pushes[0].browsers, 2);
    await team(2).changePush('same endpoint');
    assert.equal((await check(call)).pushes[0].browsers, 1);
    await seed(team(2), 50, 20, 'web.push.apple.com');
    assert.equal((await call('server.check', {}, undefined, 503)).error.code, 'unavailable');
    console.log('PASS: private server.check counts confirmed pushes and hooks, retry, backlog, recovery, eviction and run change');
  }, 'delivery-health');
}

// Even an existing subscription must not leave work or a delivery alarm without a sender.
async function withoutSender(_, mf) {
  const { server, call, team, create } = await fixture(mf);
  await server.seed();
  const { id } = await create('boats');
  const boats = team(id);
  await seed(boats);
  await boats.seedIncoming(Date.now());
  await boats.changeHook('disable');
  await boats.forgetWake();
  await boats.alarmFault('fail');
  const post = sender(mf);
  await post(key, built, 503);
  assert.equal(await boats.alarmWriteCount(), 1);
  assert.equal((await inspect(boats)).messages.length, 0);
  await boats.alarmFault(null);
  await post(key, built);
  await post(key, built);
  await call('boats/message.send', { channel: 'general', text: '@reader2 from a member' });
  const { events, queued, messages } = await inspect(boats);
  assert.deepEqual([events.length, messages.length, queued], [2, 2, []]);
  assert.equal((await push(server)).due, 0);
  console.log('PASS: incoming and ordinary messages without a push sender still require event recovery, never queue delivery');
}

async function pushOverflow(_, mf) {
  const { server, call, team, create } = await fixture(mf);
  const now = Date.now() + 86_400_000;
  await server.seed();
  await server.enablePush(now);
  await server.healthMode();
  const boats = team((await create('boats')).id);
  await seed(boats, 1, 20);
  await boats.seedIncoming(now);
  for (let i = 0; i < 50; i++) assert.equal(await server.pushMessage('boats', `fill-${i}`), 0);
  const queue = async () => (await inspect(boats)).queued;
  const full = await queue();
  assert.equal(full.length, 1000);
  const warnings = async () => (await call('server.list_problems', {})).items.filter(p => p.event === 'push.dropped');
  const message = (nonce, status) => call('boats/message.send', { ...plain, channel: 'general', nonce }, undefined, status);
  const post = sender(mf);
  // Refuse the event after the queue insert. Neither the old prefix nor a warning may escape rollback.
  await boats.changePush('rollback');
  await message('member', 500);
  await post(key, built, 500);
  await boats.changePush('allow');
  assert.deepEqual(await queue(), full);
  assert.deepEqual(await warnings(), []);
  const sent = await message('member');
  assert.deepEqual(await message('member'), sent);
  assert.deepEqual((await warnings()).map(p => p.count), [1]);
  await post(key, built);
  await post(key, built);
  assert.deepEqual((await warnings()).map(p => [p.count, p.requests]), [[2, []]]);
  const lines = JSON.parse(await server.takeReports()).filter(line => line.event === 'push.dropped');
  assert.deepEqual(lines.map(line => [line.workspace, line.pushes, line.level]), [[1, 20, 'warn']]);
  await server.rejectLogWrite('problem');
  const last = await message('diagnostic-failure');
  await server.rejectLogWrite(null);
  assert.deepEqual(await message('diagnostic-failure'), last);
  const retained = await queue();
  assert.equal(retained.length, 1000);
  assert.deepEqual(retained[0], full[60]);
  assert.deepEqual((await warnings()).map(p => p.count), [2]);
  console.log('PASS: committed queue overflow for a member and incoming post, rollback, nonce replay and failed diagnostic');
}

async function pushReceipts(_, mf) {
  const { server, call, team, create } = await fixture(mf);
  let now = Date.now() + 86_400_000;
  await server.seed();
  await server.healthMode();
  await server.enablePush(now);
  const boats = team((await create('boats')).id);
  await seed(boats);
  const report = async () => (await call('server.check', {})).pushes;
  const send = nonce => call('boats/message.send', { channel: 'general', text: '@reader2 Hi', nonce });
  const run = (status = 204) => server.pushRun(now += 100, status);
  await send('gone');
  await server.faultAt('after gone');
  await run(410);
  await server.faultAt(null);
  await run();
  assert.deepEqual(await boats.subscriptions(), []);
  assert.equal((await push(server)).sent.length, 1);
  assert.deepEqual(await report(), [], 'unconfirmed removal is neither failed nor gone');
  assert.ok(!(await call('server.list_problems', {})).items.some(p => p.event === 'push.failed'));
  console.log('PASS: lost Gone reply cannot count a skip, failure or retry');

  await seed(boats);
  for (let i = 0; i < 4; i++) {
    await send(`silent-${i}`);
    await run('timeout');
  }
  const [quiet] = await report();
  assert.deepEqual([quiet.failed, quiet.skipped], [3, [{ reason: 'resting', count: 1 }]]);
  now += 300_000;
  await send('back');
  await run();
  await run();
  assert.equal((await server.pushHealth()).wake, null, 'success before the deadline cancels the evaluation');
  assert.equal((await report())[0].sent, 1);
  assert.ok(!JSON.parse(await server.takeReports()).some(line => line.event === 'push.works_again'));
  console.log('PASS: resting is a skip, success before ten minutes clears the pending timer without a recovery warning');
}

async function pushSkips(_, mf) {
  const { server, call, team, create } = await fixture(mf);
  let now = Date.now() + 86_400_000;
  await server.seed();
  await server.healthMode();
  await server.enablePush(now);
  const boats = team((await create('boats')).id);
  await seed(boats);
  await boats.seedIncoming(now);
  const send = nonce => call('boats/message.send', { ...plain, channel: 'general', nonce });
  const run = () => server.pushRun(now += 100, 204);
  const skipped = async () => (await call('server.check', {})).pushes.map(p => [p.service, p.skipped]);
  await server.sayPush('boats', 2, now);
  await boats.changePush('rollback');
  await call('boats/message.send', { ...plain, channel: 'general', nonce: 'active' }, undefined, 500);
  await boats.changePush('allow');
  await server.faultAt('lost send receipt');
  await call('boats/message.send', { ...plain, channel: 'general', nonce: 'lost' }, undefined, 503);
  await server.faultAt(null);
  await send('lost');
  await send('active');
  await send('active');
  await sender(mf)(key, built);
  await sender(mf)(key, built);
  assert.deepEqual(await skipped(), [['fcm.googleapis.com', [{ reason: 'looking', count: 2 }]]]);
  await server.sayPush('boats', 2, null);
  await send('later');
  await server.sayPush('boats', 2, now);
  await run();
  await server.sayPush('boats', 2, null);
  await send('deleted');
  await boats.changePush('mute');
  await run();
  await boats.changePush('unmute');
  await send('lost-take');
  await boats.changePush('mute');
  await server.faultAt('after take');
  await run();
  await server.faultAt(null);
  await boats.changePush('unmute');
  await send('session');
  await server.forget(12);
  now += 60_000;
  await run();
  await send('none');
  assert.equal((await push(server)).sent.length, 0);
  assert.deepEqual(await skipped(), [
    ['fcm.googleapis.com', [{ reason: 'deleted', count: 1 }, { reason: 'looking', count: 3 }, { reason: 'signed_out', count: 1 }]],
    ['none', [{ reason: 'no_subscription', count: 1 }]],
  ]);
  console.log('PASS: confirmed skips at enqueue and consumption, including incoming posts, lost replies, rollback and nonce');
}

async function pushOutage(run) {
  const first = Date.now() + 86_400_000, due = first + 600_000;
  const down = async call => (await call('server.check', {})).wrong.some(w => w.what === 'push_fails');
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    await server.healthMode();
    await server.enablePush(first - 100);
    for (const name of ['boats', 'other']) await seed(team((await create(name)).id));
    await server.pushMessage('boats', 'one');
    await server.pushRun(first, 500);
    await server.pushRun(first + 100);
    assert.equal((await server.pushHealth()).wake, due, 'first failure schedules one evaluation');
    assert.ok((await push(server)).alarm < due, 'the earlier directory wake is not displaced');
    await server.pushMessage('boats', 'again');
    assert.equal((await server.pushHealth()).wake, first + 200, 'earlier delivery wins');
    await server.pushRun(first + 200, 500);
    await server.pushRun(due - 1);
    assert.equal((await server.pushHealth()).wake, due);
    assert.equal((await push(server)).alarm, due);
    assert.equal(await down(call), false);
  }, 'push-outage');
  await run(async (_, mf) => {
    const { server, call } = await fixture(mf);
    await server.healthMode();
    await server.enablePush(due);
    await server.pushRun(due);
    assert.equal(await down(call), false, 'two failures for one browser are not all browsers');
    assert.equal((await server.pushHealth()).wake, null, 'no polling after evaluation');
    await server.pushMessage('other', 'now-all');
    await server.pushRun(due + 100, 503);
    await server.pushRun(due + 200);
    assert.equal(await down(call), true, 'all browsers across workspaces');
    assert.equal((await server.pushHealth()).wake, null);
    assert.doesNotMatch((await server.pushHealth()).saved, /https:|\/1\/2\/1/);
    const problems = (await call('server.list_problems', {})).items.filter(p => p.event === 'push.service_down');
    assert.deepEqual(problems.map(p => p.count), [1]);
    await server.pushMessage('boats', 'recover');
    await server.pushRun(due + 300, 204);
    assert.equal(await down(call), false);
    const lines = JSON.parse(await server.takeReports()).filter(line => ['push.service_down', 'push.works_again'].includes(line.event));
    assert.deepEqual(lines.map(l => [l.event, l.service, l.browsers ?? l.failed]), [
      ['push.service_down', 'fcm.googleapis.com', 2], ['push.works_again', 'fcm.googleapis.com', 3],
    ]);
    assert.equal((await push(server)).sent.length, 2);
    console.log('PASS: shared earliest alarm survives eviction; two distinct failures cover all, one success recovers');
  }, 'push-outage');
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    await server.healthMode();
    await server.enablePush(first - 100);
    await seed(team((await create('boats')).id), 1, 4);
    await seed(team((await create('other')).id));
    await server.rejectLogWrite('problem');
    await server.pushMessage('boats', 'batch');
    await server.pushRun(first, 503);
    await server.pushRun(first + 100);
    assert.equal((await server.pushHealth()).wake, due);
    assert.equal(await down(call), false);
    await server.pushRun(due + 500);
    assert.equal(await down(call), true, 'late alarm evaluates the first deadline; three suffice without all');
    const saved = JSON.parse((await server.pushHealth()).saved);
    const recent = saved.services['fcm.googleapis.com'].failures.recent;
    assert.equal(recent.length, 3);
    assert.ok(recent.every(([digest]) => digest.length === 32));
    assert.equal((await server.pushHealth()).wake, null);
    await server.rejectLogWrite(null);
    assert.equal((await call('server.check', {})).pushes[0].failed, 4);
    assert.equal((await push(server)).sent.length, 4);
    await server.serverVersion('00000000-0000-4000-8000-000000000002');
    assert.equal(await down(call), false, 'a new log run starts clean');
    console.log('PASS: three of five, late alarm, diagnostic write failure, no notification retries or idle polling and run reset');
  }, 'push-three');
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    await server.healthMode();
    await server.enablePush(first - 100);
    for (const name of ['boats', 'other']) await seed(team((await create(name)).id));
    await server.pushMessage('boats', 'one');
    await server.pushRun(first, 500);
    await server.pushRun(due);
    await server.pushMessage('other', 'later');
    await server.pushRun(due + 100, 503);
    await server.pushRun(due + 200);
    assert.equal(await down(call), false, 'the first failure has left the sliding ten-minute window');
    await team(1).changePush('off');
    await server.pushMessage('other', 'only');
    await server.pushRun(due + 300, 503);
    await server.pushRun(due + 400);
    assert.equal(await down(call), true, 'only one active browser remains');
    await team(2).changePush('off');
    assert.equal(await down(call), false, 'no open subscriptions to the down service');
    console.log('PASS: sliding failure window and live subscription filter for one or no browsers');
  }, 'push-window');
}

async function pushWarning(_, mf) {
  const { server, call, team, create } = await fixture(mf);
  const first = Date.now() + 86_400_000;
  await server.seed();
  await server.healthMode();
  await server.enablePush(first - 100);
  const other = team((await create('other')).id), boats = team((await create('boats')).id);
  await seed(other, 16, 16, 'web.push.apple.com');
  await seed(boats, 1, 3);
  await server.pushMessage('boats', 'one');
  await server.pushRun(first, 503);
  await other.measurePushReads();
  await boats.measurePushReads();
  const poll = who => call('account.show', {}, who && { origin: site, cookie: `__Host-moot_session=not-a-real-session-${who}` });
  assert.equal((await poll()).server_wrong, false);
  assert.deepEqual([await other.pushDiagnosticRows(), await boats.pushDiagnosticRows()], [0, 0], 'no healthy census');
  await server.pushRun(first + 600_000);
  assert.equal((await poll()).server_wrong, true, 'admin sees the push warning in Mine');
  assert.equal(await server.lastLookup(), '2:Mine');
  assert.deepEqual([await other.pushDiagnosticRows(), await boats.pushDiagnosticRows()], [256, 3]);
  const outside = await poll('cal');
  assert.equal(outside.server_wrong, true);
  assert.deepEqual(outside.workspaces, []);
  assert.doesNotMatch(JSON.stringify(outside), /boats|other|push|googleapis|apple/);
  assert.equal(await server.lastLookup(), '2:DeliveryWarning');
  assert.ok(!Object.hasOwn(await poll('ben'), 'server_wrong'));
  assert.equal(await server.lastLookup(), undefined);
  for (const failure of ['push counts', 'unknown service']) {
    await server.diagnosticFault(failure);
    assert.ok(!Object.hasOwn(await poll(), 'server_wrong'), failure);
  }
  await server.diagnosticFault(null);
  await boats.changePush('off');
  assert.equal((await poll()).server_wrong, false, 'no active browser on the down service');
  await seed(other, 1, 1, 'other.push.apple.com');
  assert.ok(!Object.hasOwn(await poll(), 'server_wrong'), 'truncated scan is not an all-clear');
  assert.ok(!Object.hasOwn(await poll('cal'), 'server_wrong'));
  await boats.changePush('renew');
  await seed(boats, 16, 16, 'web.push.apple.com');
  await boats.measurePushReads();
  assert.equal((await poll()).server_wrong, true, 'known positive after a truncated workspace');
  assert.equal((await poll('cal')).server_wrong, true);
  assert.equal(await boats.pushDiagnosticRows(), 64, 'stop at the first positive, even on a large workspace');
  await boats.changeHook('disable');
  await boats.seedReader(1);
  await boats.webhookWarning(0, null);
  assert.equal((await poll()).server_wrong, true, 'missing hook counts cannot hide a known push warning');
  await boats.webhookWarning(1, null);
  await server.diagnosticFault('push counts');
  assert.equal((await poll('cal')).server_wrong, true, 'missing push counts cannot hide a known hook warning');
  console.log('PASS: bounded admin push warning inside and outside memberships; no healthy scan, details or false all-clear');
}

async function pushLate(_, mf) {
  const { server, call, team, create } = await fixture(mf);
  const first = Date.now() + 86_400_000, due = first + 600_000;
  await server.seed();
  await server.healthMode();
  await server.enablePush(first - 100);
  for (const name of ['boats', 'other']) await seed(team((await create(name)).id));
  await server.pushMessage('boats', 'first');
  await server.pushRun(first, 500);
  await server.pushRun(first + 100);
  await server.pushMessage('other', 'held');
  const held = server.pushRun(due - 100, 'hold');
  const stop = Date.now() + 5000;
  while ((await push(server)).sent.length < 2) {
    assert.ok(Date.now() < stop);
    await new Promise(resolve => setTimeout(resolve, 10));
  }
  await server.setClock(due + 1);
  await server.resumePush(500);
  await held;
  await server.pushRun(due + 100);
  const check = await call('server.check', {});
  assert.equal(check.pushes[0].failed, 2);
  assert.ok(!check.wrong.some(w => w.what === 'push_fails'), 'a held response one millisecond beyond the first window cannot pair with it');
  assert.equal((await server.pushHealth()).wake, null);
  console.log('PASS: a delayed alarm cannot mix failures more than ten minutes apart');
}

async function pushCensus(run) {
  const first = Date.now() + 86_400_000, due = first + 600_000;
  for (const mode of ['single', 'missing', 'boundary', 'overflow']) {
    await run(async (_, mf) => {
      const { server, call, team, create } = await fixture(mf);
      await server.seed();
      await server.healthMode();
      await server.enablePush(first - 100);
      await seed(team((await create('boats')).id));
      const other = team((await create('other')).id);
      await seed(other, 16, 16, mode === 'single' ? 'fcm.googleapis.com' : 'web.push.apple.com');
      if (mode === 'missing' || mode === 'overflow') await seed(other, 1, 1, mode === 'missing' ? 'other.push.apple.com' : 'fcm.googleapis.com');
      await server.pushMessage('boats', 'one');
      await server.pushRun(first, 503);
      await server.pushRun(first + 100);
      await other.measurePushReads();
      await server.pushRun(due);
      const rows = await other.pushDiagnosticRows();
      assert.equal(rows, mode === 'single' ? 32 : mode === 'boundary' ? 256 : 257, mode);
      await server.pushRun(due + 100);
      assert.equal(await other.pushDiagnosticRows(), rows, 'no idle retry of an incomplete census');
      assert.equal((await server.pushHealth()).wake, null);
      const report = await call('server.check', {});
      assert.equal(report.wrong.some(w => w.what === 'push_fails'), mode === 'boundary', mode);
    }, `push-census-${mode}`);
  }
  console.log('PASS: single-service census stops early; missing services and the 256-row boundary never certify a partial census');
}

async function pushBudget(_, mf) {
  const { server, call, team, create } = await fixture(mf);
  const now = Date.now() + 86_400_000;
  await server.seed();
  await server.healthMode();
  await server.enablePush(now);
  const boats = team((await create('boats')).id);
  await seed(boats, 20, 20);
  for (let user = 2; user <= 20; user++) await server.sayPush('boats', user, now);
  await boats.measurePushReads();
  await call('boats/message.send', { channel: 'general', text: '@channel note', nonce: 'busy' });
  assert.equal(await boats.pushDiagnosticRows(), 257, 'one bounded diagnostic scan, not one page per reader');
  assert.equal(JSON.parse(await boats.pushRows()).rows.length, 20, 'all eligible browsers still queued');
  assert.deepEqual((await call('server.check', {})).pushes[0].skipped, [], 'no partial looking count');
  console.log('PASS: bounded message diagnostics leave delivery eligibility intact');
}

async function webhookReports(_, mf) {
  const { server, call, team, create } = await fixture(mf);
  await server.seed();
  await create('boats');
  await server.producerMode('debug');
  const now = Date.now() + 86_400_000;
  const take = async () => {
    const rows = JSON.parse(await server.takeReports()).filter(row => row.event.startsWith('hook.'));
    assert.doesNotMatch(JSON.stringify(rows), /not-a-real|hooks\.example|whsec|signature|private|reader2|ci\.example/);
    return rows;
  };
  const problems = async () => (await call('server.list_problems', {})).items.filter(row => row.event.startsWith('hook.'));
  const boats = team(1), post = sender(mf);
  await seed(boats);
  await boats.seedIncoming(now);
  await boats.changePush('rollback');
  await post(key, built, 500);
  await boats.changePush('allow');
  assert.deepEqual(await take(), [], 'server errors have no hook.refused');
  await post(key, built);
  await boats.runHooks(now, 204);
  assert.deepEqual((await take()).map(l => l.event), ['hook.works_again', 'hook.sent']);
  await boats.primeHookArrivals(1, 199);
  await boats.primeHookArrivals(2, 199);
  await post(key, { text: 'one more' });
  await boats.runHooks(now + 100, 204);
  assert.deepEqual((await take()).map(l => l.event), ['hook.sent']);
  await post(key, { text: 'another' });
  await boats.runHooks(now + 200, 204);
  const busy = (await take()).filter(l => l.event === 'hook.busy');
  assert.deepEqual(busy.map(l => [l.workspace, l.webhook, l.way, l.deliveries, l.minutes]),
    [[1, 1, 'incoming', 201, 10], [1, 2, 'outgoing', 201, 10]]);
  assert.match(busy[0].request, /^[0-9a-hjkmnp-tv-z]{8}$/);
  assert.deepEqual((await problems()).map(p => p.requests), [[], [busy[0].request]]);
  console.log('PASS: incoming server errors, confirmed recovery and busy only after 200 successes in either direction');

  const retry = team(2);
  await retry.seedHooks(2, now);
  let at = now;
  for (const delay of [5, 30, 120, 600, 1800, 1800, 1800]) {
    assert.equal((await retry.runHooks(at, 503)).length, 1);
    at += delay * 1000;
  }
  assert.deepEqual((await take()).map(l => [l.event, l.seq, l.tries, l.again_seconds]), [['hook.failed', 5, 1, 5]]);
  const [failed] = await problems();
  assert.equal(failed.count, 7);
  assert.match(failed.line, /tries=7 again_seconds=1800/);
  await retry.runHooks(at, 204);
  assert.deepEqual((await take()).map(l => [l.event, l.tries, l.waiting]),
    [['hook.sent', undefined, undefined], ['hook.works_again', 7, 1]]);
  await server.legacyLostHold();
  await alarm(server, 60_000);
  const counts = await summaries(server);
  assert.deepEqual(counts.filter(l => l.event === 'hook.failed').map(l => [l.count, l.workspace, l.webhook, l.tries]), [[6, 2, 2, 7]]);
  assert.deepEqual(counts.filter(l => l.event === 'hook.lost').map(l => l.count), [2]);
  assert.equal(JSON.parse(await server.reportState()).keys, 1, 'only failed has a repeat key');
  console.log('PASS: per-event retries beyond the delay cap, grouped failure, exact recovery backlog and one legacy loss drain');

  const stopped = team(3);
  await stopped.seedHooks(3, now);
  await stopped.changeHook('demote');
  await stopped.changeHook('refuse pass-over');
  assert.equal(await stopped.runHooks(now), false);
  assert.deepEqual(await take(), []);
  await stopped.changeHook('allow write');
  await stopped.runHooks(now + 30_000);
  await stopped.changeHook('append');
  await stopped.runHooks(now + 30_100);
  assert.deepEqual((await take()).map(l => [l.event, l.webhook, l.reason]), [['hook.stopped', 2, 'not_admin']]);
  const expired = team(4);
  await expired.seedHooks(4, now - 4 * 86_400_000, 2);
  await expired.runHooks(now, 500);
  const losses = await take();
  assert.deepEqual(losses.map(l => [l.event, l.webhook, l.events]).sort(), [['hook.lost', 2, 1], ['hook.lost', 3, 1]]);
  const broken = team(5);
  await broken.seedHooks(5, now);
  await server.rejectLogWrite('problem');
  await broken.runHooks(now, 502);
  assert.deepEqual(await take(), []);
  await server.rejectLogWrite(null);
  await server.faultAt('individual sink');
  await broken.runHooks(now + 5000, 204);
  assert.deepEqual(await take(), []);
  await server.faultAt(null);
  await broken.runHooks(now + 5100, 204);
  assert.deepEqual((await take()).map(l => [l.event, l.seq]), [['hook.sent', 6]]);
  assert.doesNotMatch(await server.reportFields(), /not-a-real|hooks\.example|whsec|signature|private|reader2|ci\.example/);
  console.log('PASS: maker loss only after commit, distinct skipped losses without retry warnings, no replay after broken observations');

  const delayed = team(6);
  await delayed.seedHooks(6, now);
  await delayed.holdHookReport();
  await delayed.runHooks(now, 503);
  const report = await delayed.heldHookReport();
  assert.doesNotMatch(report, /not-a-real|hooks\.example|whsec|signature|private/);
  await server.hookDirectory(6, 'test', 1);
  await server.recordWebhook(report, false);
  assert.deepEqual(await take(), [], 'old workspace generation');
  await server.hookDirectory(6);
  await server.serverVersion('00000000-0000-4000-8000-000000000006');
  await server.recordWebhook(report, false);
  assert.deepEqual(await take(), [], 'old log run');
  assert.deepEqual(await problems(), []);
  await delayed.runHooks(now + 5000, 503);
  await server.recordWebhook(await delayed.heldHookReport(), false);
  assert.deepEqual((await take()).map(l => [l.event, l.tries, l.again_seconds]), [['hook.failed', 2, 30]]);
  assert.equal((await problems())[0].count, 1);
  console.log('PASS: stale workspace and log generations rejected without hiding the next retry');
}

export async function incoming(run) {
  await run(pushWarning, 'push-warning');
  await run(pushLate, 'push-late');
  await pushCensus(run);
  await run(pushBudget, 'push-budget');
  await run(pushReceipts, 'push-receipts');
  await run(pushSkips, 'push-skips');
  await pushOutage(run);
  await run(pushOverflow, 'push-overflow');
  await run(withoutSender, 'no-sender');
  await run(webhookReports, 'webhook-reports');
  await deliveryHealth(run);
  const now = Date.now() + 86_400_000;
  await run(async (_, mf) => {
    const { server, team, create, call } = await fixture(mf);
    await server.seed();
    await server.enablePush(now);
    await create('boats');
    await create('other');
    const boats = team(1), post = sender(mf);
    await seed(boats);
    await boats.seedIncoming(now);
    assert.deepEqual(await boats.runHooks(now, 204), []);
    for (const [url, method] of [[`${site}/_incoming/boats/hooks/${key}`, 'POST'], [path('boats', key), 'GET'],
      [path('boats', key).replace('moot.example', 'other.example'), 'POST']]) {
      assert.equal((await mf.dispatchFetch(url, { method })).status, 404);
    }
    await boats.alarmFault('fail');
    const initial = await inspect(boats);
    const wrongs = [['boats', wrong], ['missing', key], ['other', key], ['boats', wrong + '2']];
    for (const [workspace, token] of wrongs) for (const body of [plain, 'x', large]) {
      await post(token, body, 404, workspace);
      assert.equal(await server.lastLookup(), `${({ boats: 1, other: 2, missing: 0 })[workspace]}:Incoming`);
    }
    assert.deepEqual(await inspect(boats), initial);
    assert.equal(await boats.alarmWriteCount(), 0);
    assert.equal((await push(server)).due, 0);
    const group = createHash('sha256').update('2001:db8::').digest('hex').toUpperCase();
    assert.deepEqual(await buckets(server), [{ kind: 'webhook', digest: group, full_at: now + 600, charged_at: now }]);
    await server.setPeer('2001:db8::99');
    for (let i = 12; i < 300; i++) await post(wrong + i, 'x', 404, i % 2 ? 'boats' : 'missing', {});
    for (const workspace of ['boats', 'missing']) await post(wrong, large, 429, workspace);
    for (const [workspace, token] of [['boats', '%ff'], ['%ff', key], ['bo%80ats', wrong], ['boats', '%zz%ff']]) {
      await post(token, large, 404, workspace); // invalid UTF-8 fails before the lookup
    }
    for (const [workspace, token] of [['boats', '%zz'], ['boats', '%'], ['boats', '%a'], ['bo%zzats', key], ['%62oats', key]]) {
      await post(token, large, 429, workspace); // literal escape or original workspace spelling
    }
    await boats.replaceStamp('stale');
    await post(key, built, 429);
    await boats.replaceStamp((await server.info('boats')).incarnation);
    await stream(mf, wrong, 'stall', 429);
    await stream(mf, wrong, 'error', 429);
    await server.setPeer('192.0.2.9');
    await post(wrong, plain, 404);
    assert.equal((await buckets(server)).length, 2);
    await server.setPeer('2001:db8::1');
    const addresses = await buckets(server);
    const malformed = ['x', '', '[]', 'null', '{"text":1}', 'text=hi', Buffer.from([0xff])];
    for (const body of malformed) {
      const error = await post(key, body, 400);
      assert.deepEqual([error.message, error.field], ['Send JSON with a text: {"text": "Hello"}.', 'text']);
    }
    assert.equal((await post(key, { text: ' \n\0' }, 400)).message, 'Write something first.');
    for (const nonce of ['', 'é', 'x'.repeat(65)]) assert.equal((await post(key, { text: 'hi', nonce }, 400)).field, 'nonce');
    assert.equal((await post(key, large, 413)).code, 'too_large');
    const invalid = await inspect(boats);
    assert.deepEqual(invalid.hooks[0], { id: 1, tries: 12, reason: 'too_large', arrived_at: null, failed_at: now });
    assert.deepEqual(invalid.charges, [{ kind: 'webhook', owner: 1, full_at: now + 12_000, charged_at: now }]);
    assert.deepEqual(await buckets(server), addresses);
    assert.equal(await boats.alarmWriteCount(), 0);
    assert.equal((await push(server)).due, 0);
    await boats.alarmFault(null);
    console.log('PASS: hash-only incoming lookup, missing and wrong workspace privacy, trusted /64 and invalid-body charging before validation');

    await post(key.replace('not', '%6eot'), JSON.stringify(built).padEnd(limit), 200, 'BOATS');
    const state = await inspect(boats);
    assert.deepEqual(state.messages, [{ id: 2, channel_id: 1, user_id: 3, text: '@reader2 [Build 212](https://ci.example/212) <main> passed', nonce: 'build-212' }]);
    assert.deepEqual(state.mentions, [{ user_id: 2, channel_id: 1, message_id: 2, reason: 'user' }]);
    assert.equal(state.events.length, 1);
    const event = state.events[0];
    assert.deepEqual([event.message_id, event.channel_id], [2, 1]);
    const message = JSON.parse(event.payload).message;
    assert.deepEqual([message.id, message.user_id, message.channel_id, message.text, message.thread_id, message.files], [2, 3, 1, state.messages[0].text, null, []]);
    assert.deepEqual(state.queued, [{ id: 1, message_id: 2, browser: 1 }]);
    assert.deepEqual(state.hooks[0], { ...invalid.hooks[0], arrived_at: now, tries: 0 });
    assert.equal(state.charges[0].full_at, now + 13_000);
    assert.equal((await push(server)).due, now);
    assert.equal((await boats.hookState()).alarm, now + 100);
    await boats.staleCounts(true); // outgoing recovery must retain the live incoming count
    const posts = await boats.runHooks(now + 100, 204);
    assert.equal(posts.length, 1);
    assert.deepEqual(JSON.parse(posts[0].body).data.message, message);
    await server.pushRun(now + 100, 204);
    assert.equal((await push(server)).sent[0].encrypted, true);
    await server.pushRun(now + 200, 204);
    assert.equal((await push(server)).due, 0);
    await boats.setNow(now);
    await server.faultAt('push alarm');
    await boats.alarmFault('fail');
    await post(key, built);
    assert.equal((await post(key, { ...built, text: 'different' }, 409)).field, 'nonce');
    assert.equal(await server.lastLookup(), '1:Incoming');
    assert.equal(await boats.alarmWriteCount(), 0);
    assert.equal((await push(server)).due, 0);
    assert.deepEqual((await inspect(boats)).messages, state.messages);
    const list = await call('boats/webhook.list', {});
    assert.deepEqual(list.items.map(hook => hook.last_hour), [2, 1, 0]);
    await server.faultAt(null);
    await boats.alarmFault(null);
    await post(key, 'x'.repeat(4 * limit), 413);
    await stream(mf, key, 'stall', 400);
    await stream(mf, key, 'error', 400);
    await stream(mf, key, 'oversize', 413);
    assert.equal((await inspect(boats)).charges[0].full_at, now + 19_000);
    assert.deepEqual((await inspect(boats)).messages, state.messages);
    for (let i = 19; i < 30; i++) await post(key, 'x', 400);
    const exhausted = await inspect(boats);
    assert.equal(exhausted.charges[0].full_at, now + 30_000);
    for (const body of [built, plain, 'x', large]) await post(key, body, 429);
    await stream(mf, key, 'error', 429);
    assert.deepEqual(await inspect(boats), exhausted);
    // The push alarm also collects the second address, which refilled after 50 ms.
    assert.deepEqual(await buckets(server), addresses.filter(row => row.full_at > now + 200));
    await boats.staleCounts(true); // the inverse when the second incoming hook first succeeds
    await post(second, built);
    await boats.changeIncoming('archive');
    await post(second, built);
    assert.equal((await post(second, plain, 409)).message, '#plans is archived.');
    await boats.changeIncoming('leave');
    assert.equal((await post(second, built, 403)).message, 'The bot of this webhook is not in its channel any more.');
    assert.equal((await post(second, 'x', 400)).field, 'text');
    assert.deepEqual((await inspect(boats)).messages.map(m => [m.user_id, m.channel_id]), [[3, 1], [4, 2]]);
    assert.deepEqual(await boats.runHooks(now + 100, 204), []);
    console.log('PASS: exact incoming response and 256 KiB boundary, bot messages, mentions, push and outgoing wake, nonce, private archive and independent hook limits');
  });
  await run(async (_, mf) => {
    const { server, team, create, call } = await fixture(mf);
    await server.enablePush(now);
    const boats = team(1), post = sender(mf);
    await post(wrong, large, 429);
    await server.setPeer('192.0.2.10');
    await boats.setNow(now + 999);
    await post(key, built, 429);
    await boats.setNow(now + 1000);
    await post(key, built);
    assert.equal((await inspect(boats)).messages.length, 2);
    const counts = async () => (await call('boats/webhook.list', {})).items.map(h => h.last_hour);
    assert.deepEqual(await counts(), [3, 1, 2]);
    const exhausted = await inspect(boats);
    for (const change of ['deactivate', 'owner out', 'demote']) {
      if (change === 'demote') await boats.changeHook(change);
      else await boats.changeIncoming(change);
      await post(key, built, 404);
      await post(key, large, 404);
      await boats.changeIncoming('restore');
      assert.deepEqual(await inspect(boats), exhausted);
    }
    await boats.changeIncoming('delete');
    await post(second, 'x', 404);
    await server.remove('boats');
    await post(key, 'x', 404);
    assert.equal(await server.lastLookup(), '0:Incoming');
    await call('workspace.restore', { address: 'boats' });
    assert.deepEqual(await counts(), [3, 1]);
    await boats.setNow(now + 3_601_000);
    assert.deepEqual(await counts(), [0, 0]);
    console.log('PASS: incoming refill across eviction, maker and bot deactivation, demotion, deletion, closure, restore and last-hour counts');

    await create('alerts');
    const alerts = team(3);
    await seed(alerts);
    await alerts.seedIncoming(now);
    await alerts.runHooks(now, 204);
    const say = (body, status) => post(key, body, status, 'alerts');
    const status = async () => (await inspect(alerts)).hooks[0];
    const attempts = async () => (await call('alerts/webhook.list', {})).items[0].last_hour;
    await server.faultAt('Server RPC');
    const outer = await say(built, 503);
    await server.faultAt('before Incoming');
    const ordinary = await say(built, 503);
    assert.deepEqual(normalized(outer), normalized(ordinary));
    assert.deepEqual(normalized(outer), { code: 'unavailable', message: 'That didn’t work. Try again.', request: null,
      field: null, retry_after: null, open_url: null, question: null, expires_at: null, prove: null, about: null });
    assert.deepEqual((await inspect(alerts)).charges, []);
    await server.faultAt('push alarm');
    await say(built, 503);
    assert.deepEqual(await status(), { id: 1, tries: 1, reason: 'unavailable', arrived_at: null, failed_at: now });
    await server.faultAt(null);
    await alerts.alarmFault('fail');
    await say(built, 503);
    assert.equal((await status()).tries, 2);
    assert.equal(await alerts.alarmWriteCount(), 1);
    await alerts.alarmFault(null);
    const prior = await buckets(server);
    await server.faultAt('revoke hook');
    await say(built, 404);
    await server.faultAt(null);
    await alerts.changeIncoming('restore');
    await alerts.alarmFault('end hook');
    await say(built, 404);
    await alerts.alarmFault(null);
    await alerts.changeIncoming('restore');
    assert.deepEqual(await buckets(server), prior, 'no second charge after successful lookup');
    await alerts.changePush('rollback');
    await say(built, 500);
    await alerts.changePush('allow');
    const failed = await inspect(alerts);
    assert.deepEqual([failed.events, failed.queued, failed.messages, failed.mentions], [[], [], [], []]);
    assert.equal(failed.charges[0].full_at, now + 5000);
    assert.equal(failed.hooks[0].reason, 'internal');
    assert.equal(failed.hooks[0].tries, 5);
    assert.equal(await attempts(), 0);
    const guard = (await alerts.hookState()).alarm;
    await alerts.changeIncoming('replan');
    await say(built);
    const committed = await inspect(alerts);
    assert.equal(committed.hooks[0].tries, 0);
    assert.deepEqual([committed.events.length, committed.queued.length, committed.messages.length], [1, 1, 1]);
    assert.equal((await alerts.hookState()).alarm, Math.min(guard ?? Infinity, now + 60_000));
    assert.equal(await attempts(), 1);
    assert.equal((await alerts.runHooks(now + 60_000, 204)).length, 1);
    await server.sayPush('alerts', 2, now);
    await server.faultAt('after Post');
    const lost = { text: '@reader2 lost reply', nonce: 'lost' };
    await say(lost, 503);
    await server.faultAt(null);
    await server.sayPush('alerts', 2, null);
    const sent = await inspect(alerts);
    assert.equal(sent.events.length, 2);
    assert.deepEqual(sent.queued, committed.queued, 'suppressed at commit');
    assert.equal(await attempts(), 2);
    await say(lost);
    const retried = await inspect(alerts);
    assert.deepEqual(retried.events, sent.events);
    assert.deepEqual(retried.queued, sent.queued);
    assert.equal(await attempts(), 3);
    console.log('PASS: prearm failures, revalidation across both waits, transaction rollback, committed counts through replanning and lost replies, no resurrected push');

    await alerts.changeIncoming('refuse note');
    await say({ text: 'é'.repeat(9000), nonce: 3 });
    await alerts.changeHook('allow write');
    assert.equal((await inspect(alerts)).messages.at(-1).text, 'é'.repeat(7999) + '…');
    assert.equal(await attempts(), 4);
    await Promise.all([say({ ...plain, nonce: 'race' }), say({ ...plain, nonce: 'race' })]);
    const raced = await inspect(alerts);
    assert.equal(raced.messages.filter(m => m.nonce === 'race').length, 1);
    assert.equal(raced.events.length, 4);
    assert.equal(await attempts(), 6);
    await say({ ...plain, nonce: 1 });
    await say({ ...plain, nonce: 1 });
    assert.equal((await inspect(alerts)).events.length, 6);
    assert.equal(await attempts(), 8);
    console.log('PASS: incoming statistics failure preserves committed success, Unicode cut, concurrent duplicate and non-text nonce behavior');
    await create('checks');
    const checks = team(4);
    await seed(checks);
    await checks.seedIncoming(now);
    await gates(server, checks, post, now);
    await stream(mf, key, 'complete', 200, 'checks');
    const once = await inspect(checks);
    assert.deepEqual([once.charges[0].full_at, once.messages.length, once.events.length, once.queued.length], [now + 4000, 1, 1, 1]);
    console.log('PASS: single retained incoming admission, stalled and rejected streams, nonblocking cancellation and full numbered failures');
  });
  await run(liveDelivery);
}
