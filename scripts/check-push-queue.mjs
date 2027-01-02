// A real Server and Workspace, with test-only message writes and a receiver that never connects.
import assert from 'node:assert/strict';
import { createECDH } from 'node:crypto';
import { setTimeout as wait } from 'node:timers/promises';
import { Miniflare } from 'miniflare';
import { fixture } from './check-routing.mjs';

const google = 'fcm.googleapis.com';
const apple = 'web.push.apple.com';
const browser = createECDH('prime256v1');
browser.setPrivateKey(Buffer.alloc(32, 7));
const p256dh = browser.getPublicKey().toString('base64url'), auth = Buffer.alloc(16, 9).toString('base64url');
export const seed = (team, users = 1, count = 1, host = google) => team.browsers({ users, count, host, p256dh, auth });

const state = async server => JSON.parse(await server.pushState());
// A real alarm is consumed before its handler can rearm it. Only inspect the
// physical alarm at rest, not while waiting for the handler to make progress.
const progress = async server => JSON.parse(await server.pushState(false));
const queue = async team => JSON.parse(await team.pushRows());

async function until(server, test, read = state) {
  const stop = Date.now() + 5000;
  while (Date.now() < stop) {
    const current = await read(server);
    if (test(current)) return current;
    await wait(10);
  }
  assert.fail('Push coordinator did not make progress');
}

export async function pushQueue(run) {
  let now = Date.now() + 86_400_000;
  await run(async (_, mf) => {
    const { server, team, create } = await fixture(mf);
    await server.seed();
    await create('boats');
    const boats = team(1);
    await seed(boats);
    await server.enablePush(now);
    const empty = { rows: [], messages: 0, events: 0, browsers: 1 };
    await boats.changePush('rollback');
    assert.equal(await server.pushMessage('boats', 'first'), false);
    assert.deepEqual(await queue(boats), empty);
    await boats.changePush('allow');
    // Active at commit, away before dispatch: there is no notification to resurrect.
    await server.sayPush('boats', 2, now - 119_999);
    assert.equal(await server.pushMessage('boats', 'active'), 0);
    await server.sayPush('boats', 2, null);
    assert.deepEqual(await queue(boats), { ...empty, messages: 1, events: 1 });
    await boats.seedReader(1, JSON.parse(await boats.state()).events);
    assert.deepEqual(await boats.runHooks(now, 204), []);
    const { expiry, alarm } = await boats.hookState();
    assert.equal(alarm, expiry);
    await server.sayPush('boats', 2, now - 120_000);
    await server.faultAt('after Push');
    assert.equal(await server.pushMessage('boats', 'first'), false);
    const queued = await queue(boats);
    assert.deepEqual(queued, { ...empty, messages: 2, events: 2, rows: [{ id: 1, message_id: 2, browser: 1 }] });
    await server.faultAt(null);
    assert.equal(await server.pushMessage('boats', 'first'), null);
    assert.deepEqual(await queue(boats), queued);
    assert.ok((await state(server)).alarm);
    assert.equal((await boats.hookState()).alarm, now + 100);
    const posts = await boats.runHooks(now + 100, 204);
    assert.equal(posts.length, 1);
    const event = JSON.parse(posts[0].body);
    assert.equal(event.type, 'message.created');
    assert.equal(event.data.message.id, queued.rows[0].message_id);
    assert.equal((await boats.hookState()).alarm, expiry);
    console.log('PASS: one committed message wakes both the idle outgoing webhook and push queue, even after a lost reply');
  });
  await run(async (_, mf) => {
    const { server, team, create, call } = await fixture(mf);
    await server.enablePush(now);
    const boats = team(1);
    const step = async status => { now += 100; await server.pushRun(now, status); };
    await server.faultAt('before Push');
    await step(204);
    assert.equal((await state(server)).due, now + 60_000, 'interrupted page retains a recovery deadline');
    assert.equal((await state(server)).alarm, now + 60_000);
    now += 59_900;
    await server.faultAt('before take');
    for (let count = 1; count <= 3; count++) {
      await step(204);
      assert.equal((await queue(boats)).rows.length, 1, 'not consumed yet');
      const deadline = now + 60_000;
      assert.equal((await state(server)).alarm, deadline);
      // Neither a new mark nor a capacity release in the final ten seconds bypasses recovery.
      assert.equal(await server.pushMessage('boats', 'first'), null);
      for (const before of [59_900, 5000, 100]) {
        now = deadline - before;
        await server.pushRun(now, 204);
        const waiting = await state(server);
        assert.equal(waiting.takes, count);
        assert.equal(waiting.due, deadline);
        assert.equal(waiting.alarm, deadline);
      }
    }
    await server.faultAt(null);
    await step(302);
    assert.equal((await state(server)).takes, 4);
    assert.deepEqual((await state(server)).targets, [2, 2, 2, 2, 2], 'each Take and the final check target only this user');
    console.log('PASS: repeated Take failures retain minute-long recovery through releases and new marks');
    assert.deepEqual((await state(server)).sent, [{ path: '/1/2/1', redirect: 'manual', ttl: '43200', encrypted: true }]);
    await step(204);
    assert.equal((await state(server)).alarm, await server.accessWake());
    assert.equal((await queue(boats)).rows.length, 0);
    await server.pushMessage('boats', 'lost');
    await server.faultAt('after take');
    await step(204);
    await server.faultAt(null);
    now += 59_900;
    await step(204);
    assert.equal((await state(server)).sent.length, 1);
    assert.equal((await queue(boats)).rows.length, 0);
    console.log('PASS: push rollback, nonce, looking at commit, lost message reply, eviction, no replay after consumption and idle');

    for (const change of ['mute', 'delete', 'replace', 'looking']) {
      await server.pushMessage('boats', change);
      assert.equal((await queue(boats)).rows.length, 1);
      if (change === 'looking') await server.sayPush('boats', 2, now);
      else await boats.changePush(change);
      await step(204);
      assert.equal((await state(server)).sent.length, 1, change);
      assert.equal((await queue(boats)).rows.length, 0);
      await boats.changePush('unmute');
      await server.sayPush('boats', 2, null);
    }
    await server.pushMessage('boats', 'withdraw');
    await call('boats/push.unsubscribe', {}, { cookie: '__Host-moot_session=not-a-real-session-ben', origin: 'https://moot.example' });
    assert.equal((await queue(boats)).rows.length, 0);
    await boats.changePush('renew');
    await server.pushMessage('boats', 'slow');
    const held = step('hold');
    await until(server, s => s.sent.length === 2);
    await boats.changePush('replace');
    await server.resumePush(410);
    await held;
    assert.equal((await queue(boats)).browsers, 1, 'a stale 410 cannot remove a new subscription');
    for (const status of ['throw', 500, 404, 410]) {
      await server.pushMessage('boats', `status-${status}`);
      await step(status);
      const gone = status === 404 || status === 410;
      assert.equal((await queue(boats)).browsers, gone ? 0 : 1);
      if (gone) await seed(boats);
    }
    for (const change of ['broken', 'other session', 'untrusted']) {
      if (change !== 'untrusted') await boats.changePush(change);
      await server.pushMessage('boats', change);
      await step(204);
      assert.equal((await queue(boats)).browsers, 0);
      await seed(boats, 1, 1, change === 'other session' ? 'fcm.googleapis.com.example' : google);
    }
    assert.equal((await state(server)).sent.length, 6);
    console.log('PASS: latest presence, channel level, deleted message, same-id replacement, stale 410, destination, credentials and session owner');

    await server.pushMessage('boats', 'closing');
    const closing = step('hold');
    await until(server, s => s.sent.length === 7);
    await server.pushMessage('boats', 'cancel');
    assert.equal((await server.remove('boats'))[0], 200);
    await closing;
    assert.equal((await state(server)).aborted, true);
    await call('workspace.restore', { address: 'boats' });
    assert.equal((await queue(boats)).rows.length, 0);
    await step(204);
    assert.equal((await state(server)).sent.length, 7);
    console.log('PASS: a pending receiver holds no input gate and closing cancels attempts and queued intents across restore');

    const big = await create('large');
    await seed(team(big.id), 51, 20);
    assert.equal(await server.pushMessage('large', 'many'), 20);
    assert.equal(await server.pushMessage('large', 'more'), 1020);
    const { rows } = await queue(team(big.id));
    assert.equal(rows.length, 1000);
    assert.ok(rows.every(r => r.message_id === 2));
    assert.equal(rows[0].browser, 21);
    assert.equal((await server.remove('large'))[0], 200);
    await step(204);
    console.log('PASS: at most 1000 waiting browsers per workspace, keeping the newest tail');

    const rooms = ['red', 'green', 'blue', 'orange', 'grey', 'yellow'];
    const hosts = [google, google, google, apple, apple, 'updates.push.services.mozilla.com'];
    for (const [i, address] of rooms.entries()) {
      const { id } = await create(address);
      await seed(team(id), 2, 5, hosts[i]);
      await server.pushMessage(address, 'fill');
    }
    const heldBatches = [];
    for (const [i, expected] of [8, 16, 16, 24, 32, 32].entries()) {
      if (i === 2 || i === 5) await step('hold');
      else heldBatches.push(step('hold'));
      const { sent, running } = await until(server, s => s.sent.length >= 7 + expected);
      assert.equal(running, expected);
      const paths = sent.slice(7).map(p => p.path);
      assert.equal(new Set(paths).size, expected);
      for (const path of paths) {
        const [, room, user] = path.split('/');
        assert.ok(paths.filter(p => p.startsWith(`/${room}/`)).length <= 8);
        assert.ok(paths.filter(p => p.startsWith(`/${room}/${user}/`)).length <= 4);
      }
    }
    // 32 live attempts, 16 per service. Repeating an alarm cannot double-book a slot.
    await step('hold');
    assert.equal((await state(server)).sent.length, 39);
    await server.resumePush(200);
    await Promise.all(heldBatches);
    for (let i = 0; i < 30 && (await state(server)).due; i++) await step(200);
    const finished = await state(server);
    assert.equal(finished.due, 0);
    assert.equal(finished.running, 0);
    assert.equal(finished.sent.length, 67);
    assert.equal(new Set(finished.sent.slice(7).map(p => p.path)).size, 60);
    console.log('PASS: shared 32/16/8/4 caps across Workspace batches, repeated alarms, release and fair progress');

    let sequence = 0;
    async function send(answer) {
      await server.pushMessage('boats', `quiet-${++sequence}`);
      await step(answer);
    }
    for (const answer of ['timeout', 'timeout', 500, 'timeout', 'timeout', 'timeout']) await send(answer);
    const quiet = now;
    assert.equal((await state(server)).sent.length, 73, 'any answer resets the timeout count');
    now = quiet + 299_899;
    await send(204);
    assert.equal((await state(server)).sent.length, 73);
    assert.equal((await queue(boats)).rows.length, 0);
    now = quiet + 299_900;
    await send(204);
    assert.equal((await state(server)).sent.length, 74);
    console.log('PASS: three timeouts rest the address for exactly five minutes, any answer resets it');

    const pageId = (await create('pages')).id, pages = team(pageId);
    await seed(pages, 2, 16, apple);
    await seed(pages, 140, 0); // many more readers than subscribed browsers
    await server.pushMessage('boats', 'unrelated');
    const slow = step('hold');
    await until(server, s => s.sent.length === 75);
    await step(204); // confirm the slow workspace has no waiting intents
    for (const count of [1, 2]) {
      for (let i = 0; i < count; i++) await server.pushMessage('pages', `page-${count}-${i}`);
      const start = (await state(server)).sent.length;
      let waiting = (await queue(pages)).rows;
      assert.equal(waiting.length, count * 32);
      await pages.measurePushReads();
      for (let round = 1; round <= 4 * count; round++) {
        await step(204);
        const { running, sent } = await state(server);
        assert.equal(running, 1, 'unrelated receiver still held');
        assert.equal(sent.length - start, round * 8, 'no tail stall with 32 or 64 offers');
        const first = waiting.filter(row => row.browser <= 16).slice(0, 4);
        const second = waiting.filter(row => row.browser > 16).slice(0, 4);
        waiting = waiting.filter(row => !first.includes(row) && !second.includes(row));
        assert.deepEqual((await queue(pages)).rows, waiting, 'each person gets the oldest eligible browsers first');
      }
      const [rows, text] = await pages.pushReadSizes();
      assert.equal(rows, 32, 'the largest result is a page, not the 140-person audience');
      assert.ok(text < 256, 'no aggregate list of mentioned users crosses into Wasm at dispatch');
      await step(204);
    }
    await server.resumePush(204);
    await slow;
    console.log('PASS: 32 and 64 offers drain oldest eligible first without waiting on an unrelated slow send');
    console.log('PASS: final browser checks read one recipient and no aggregate audience lists');

    // A service can be full entirely because of other workspaces. Free four places
    // without draining the other twelve, so the eviction fallback cannot reset the scan.
    const atService = [];
    for (const address of ['orange', 'grey']) {
      await server.pushMessage(address, 'occupy');
      const start = (await state(server)).sent.length;
      atService.push(step('hold'));
      await until(server, s => s.running === atService.length * 8 && s.sent.length === start + 8);
      await step(204); // the remaining two browsers of this workspace are blocked
    }
    await server.pushMessage('pages', 'old');
    await server.pushMessage('pages', 'new');
    const all = (await queue(pages)).rows;
    assert.equal(all.length, 64);
    await step(204); // all 32 offers on the first page need that service
    assert.equal((await queue(pages)).rows.length, 64);
    await server.resumePush(204, 4);
    await until(server, s => s.running === 12);
    await step(204); // orange also gained a place
    await step(204);
    assert.deepEqual((await queue(pages)).rows, all.slice(4), 'a shared service release reopens the oldest page');
    await server.resumePush(204);
    await Promise.all(atService);
    for (let i = 0; i < 20 && (await state(server)).due; i++) await step(204);
    assert.equal((await state(server)).due, 0);
    console.log('PASS: shared service capacity released in a different workspace reopens the oldest waiting offers');

    // A genuinely saturated prefix must still give the next person a turn.
    await server.sayPush('pages', 3, now);
    for (let i = 0; i < 3; i++) await server.pushMessage('pages', `prefix-${i}`);
    await server.sayPush('pages', 3, null);
    await server.pushMessage('pages', 'both');
    const beforeHeld = (await state(server)).sent.length;
    const saturated = step('hold');
    await until(server, s => s.sent.length === beforeHeld + 4);
    await step(204); // all 32 offers still belong to the first person
    await server.pushMessage('orange', 'fast'); // same service but below its limit
    for (const completed of [8, 2]) {
      const start = (await state(server)).sent.length;
      await step(204); // unrelated workspace completes between visits to pages
      assert.equal((await state(server)).sent.length, start + completed);
      await step(204); // another 28 blocked, then four for the second person
      const other = (await state(server)).sent.slice(start + completed);
      assert.equal(other.length, 4, 'neither fast workspace nor second person resets the blocked prefix');
      assert.ok(other.every(post => post.path.startsWith(`/${pageId}/3/`)));
    }
    await step(204); // confirm orange has no waiting intents
    const beforeSecond = (await state(server)).sent.length;
    const secondPerson = step('hold');
    await until(server, s => s.running === 8 && s.sent.length === beforeSecond + 4);
    await step(204); // both people are now blocked, on different pages
    await server.resumePush(204, 4, 4); // only the second person gains capacity
    await secondPerson;
    await step(204);
    assert.ok((await queue(pages)).rows.every(row => row.browser <= 16), 'resume at the earliest page this person blocked');
    await server.resumePush(204, 1);
    await until(server, s => s.running === 3);
    await step(204);
    assert.equal((await queue(pages)).rows[0].browser, 6, 'one relevant release admits the oldest waiting browser');
    await server.resumePush(204);
    await saturated;
    assert.equal((await server.remove('pages'))[0], 200);
    console.log('PASS: a saturated person cannot starve the next across fast completions here or in another workspace');

    const beforeSignout = (await state(server)).sent.length;
    await server.pushMessage('boats', 'signout');
    await server.forget(12);
    await step(204);
    assert.equal((await queue(boats)).browsers, 0);
    assert.equal((await state(server)).sent.length, beforeSignout);
    await step(204);
    assert.equal((await state(server)).due, 0);
    console.log('PASS: session revoked while waiting cancels the queued push and ends its subscription');

    await server.sayPush('yellow', 2, now);
    for (let i = 0; i < 8; i++) await server.pushMessage('yellow', `interrupted-${i}`);
    now += 100;
    await server.reservePush(now);
    await step(204); // all 32 offers are blocked by reservations about to disappear
    assert.equal((await state(server)).running, 4);
  });
  await run(async (_, mf) => {
    const { server, team } = await fixture(mf);
    const yellow = team((await server.info('yellow')).id);
    const waiting = (await queue(yellow)).rows;
    assert.equal(waiting.length, 40);
    await server.enablePush(now);
    await server.pushRun(now += 100, 204);
    assert.deepEqual((await queue(yellow)).rows, waiting.slice(4), 'eviction releases every skipped prefix');
    for (let i = 0; i < 12 && (await state(server)).due; i++) await server.pushRun(now += 100, 204);
    assert.equal((await state(server)).due, 0);
    console.log('PASS: eviction clears lost reservations and restarts the scan at the oldest waiting offer');
  });
  await run(async (_, mf) => {
    const { server, team, create } = await fixture(mf);
    await server.enablePush(null);
    const { id } = await create('clock');
    await seed(team(id), 2, 20);
    const repair = (await state(server)).alarm;
    await server.holdNextAlarm();
    await server.pushMessage('clock', 'real-alarm');
    const stop = Date.now() + 5000;
    while (Date.now() < stop && !(await server.isHeld())) await wait(10);
    assert.equal(await server.isHeld(), 1, 'real alarm did not enter');
    try {
      assert.deepEqual((await progress(server)).sent, []);
    } finally { await server.release(); }
    await until(server, s => s.sent.length === 20 && s.due === 0 && s.running === 0, progress);
    const finished = await state(server);
    assert.equal(new Set(finished.sent.map(p => p.path)).size, 20);
    assert.equal(finished.alarm, repair);
    assert.equal((await queue(team(id))).rows.length, 0);
    console.log('PASS: automatic push alarms run to idle and preserve the directory repair deadline');
  });
}

// Only this isolated entry can call Fetch. The host below intercepts every subrequest.
const intercepted = `
  export { default, Fixture, CheckWorkspace } from './check.mjs';
  import { CheckServer as Base } from './check.mjs';
  export class CheckServer extends Base {
    intercept() {
      this.sent = [];
      this.sendPush = async request => {
        if (request.redirect !== 'manual') throw Error('Expected manual redirect');
        try {
          const response = await fetch(request);
          response.body?.cancel().catch(() => {});
          this.sent.push(response.body && !response.bodyUsed ? 'not discarded' : response.status);
          return response.status;
        } catch {
          this.sent.push(request.signal.aborted ? 'aborted' : 'error');
          throw Error('Fetch failed');
        }
      };
    }
  }`;

export async function pushDeadline(config) {
  const host = 'not-a-real-browser.push.services.mozilla.com';
  const urls = [1, 2].map(id => `https://${host}/1/2/${id}`);
  const logs = [], calls = [];
  const markers = [host, 'synthetic message', p256dh, auth];
  let phase, ignored, unexpected = 0;
  const closing = Promise.withResolvers(), release = new AbortController();
  const outboundService = { type: 'fetcher', async handler(request) {
    const id = urls.indexOf(request.url) + 1;
    const headers = request.headers;
    const signed = headers.get('authorization')?.match(/^vapid t=([\w.-]+), k=([\w-]+)$/);
    const body = Buffer.from(await request.arrayBuffer());
    if (!id || request.method !== 'POST' || headers.get('content-encoding') !== 'aes128gcm' || headers.get('ttl') !== '43200' ||
        headers.get('urgency') !== 'high' || !signed || body.length <= 100 || body.includes('synthetic')) {
      unexpected++;
      return new Response(null, { status: 403 });
    }
    markers.push(signed[1], signed[2]);
    calls.push(id);
    if (id === 1 && (phase === 'timeout' || phase === 'close')) {
      if (phase === 'close') closing.resolve();
      // Independent host watchdog: never depend on the Worker timer or on abort propagation to Node.
      await wait(15_000, null, { signal: release.signal }).catch(() => {});
      return new Response(null, { status: 504 });
    }
    if (phase === 'timeout') return Response.redirect('https://redirect.invalid/never', 307);
    if (phase === 'slow') {
      await wait(3500);
      // A timely status must win even if the body never ends.
      return new Response(new ReadableStream({
        start(controller) { ignored = controller; controller.enqueue(new Uint8Array([1])); },
        cancel() { ignored = null; },
      }), { status: 201 });
    }
    return new Response(null, { status: 204 });
  } };
  const modules = { ...config.manifest.modules, 'deadline.mjs': { type: 'esm', contents: intercepted } };
  const env = { ...config.env, MOOT_LOG: { type: 'text', value: 'debug' } };
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    handleStructuredLogs: line => logs.push(line.message), workers: [{ dev: { outboundService },
      config: { ...config, env, manifest: { mainModule: 'deadline.mjs', modules } } }] });
  try {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    const boats = team((await create('boats')).id);
    await seed(boats, 1, 2, host);
    const now = Date.now() + 86_400_000;
    await server.enablePush(now);
    const send = async (name, at, answer) => {
      phase = name;
      assert.equal(await server.pushMessage('boats', name), 0);
      await server.pushRun(at, answer);
    };
    // Prime the two independent histories with the existing synthetic receiver. Only the third timeout waits.
    await send('first', now + 100, 'timeout');
    await send('second', now + 200, 'timeout');
    assert.equal((await state(server)).sent.length, 4);
    await server.intercept();
    const quiet = now + 300;
    const start = performance.now();
    await send('timeout', quiet);
    const elapsed = Math.round(performance.now() - start);
    assert.ok(elapsed >= 9900 && elapsed < 13000, `Stalled push took ${elapsed} ms`);
    assert.deepEqual((await until(server, s => s.sent.length >= 2)).sent, [307, 'aborted']);
    assert.deepEqual(calls.splice(0).sort(), [1, 2]);
    const slow = performance.now();
    await send('slow', quiet + 299_999);
    const delayed = Math.round(performance.now() - slow);
    assert.ok(delayed >= 3400 && delayed < 10_000, `Slow push took ${delayed} ms`);
    assert.equal((await state(server)).sent.at(-1), 201);
    assert.deepEqual(calls.splice(0), [2]);
    assert.deepEqual((await queue(boats)).rows, []);
    await send('resume', quiet + 300_000);
    assert.deepEqual(calls.splice(0).sort(), [1, 2]);
    console.log(`PASS: encrypted Fetch, manual redirect, timeout at ${elapsed} ms, success at ${delayed} ms and per-address rest`);

    const member = { cookie: '__Host-moot_session=not-a-real-session-ben', origin: 'https://moot.example' };
    await call('boats/push.unsubscribe', { endpoint: urls[1] }, member);
    const began = performance.now();
    const pending = send('close', quiet + 300_100);
    await Promise.race([closing.promise, pending.then(() => assert.fail('Expected a pending Fetch'))]);
    assert.deepEqual((await queue(boats)).rows, []); // consumed before Fetch
    assert.equal(await server.pushMessage('boats', 'queued'), 0);
    assert.equal((await queue(boats)).rows.length, 1);
    assert.equal((await server.remove('boats'))[0], 200);
    await pending;
    assert.ok(performance.now() - began < 5000, 'Close must abort Fetch before its deadline');
    assert.equal((await state(server)).sent.filter(s => s === 'aborted').length, 2);
    await call('workspace.restore', { address: 'boats' });
    assert.deepEqual((await queue(boats)).rows, []);
    await server.pushRun(quiet + 300_200);
    assert.deepEqual(calls, [1]);
    assert.equal((await state(server)).running, 0);
  } finally { release.abort(); ignored?.close(); await mf.dispose(); }
  assert.equal(unexpected, 0);
  assert.ok(logs.some(line => line.includes("op: 'workspace.create'")));
  assert.ok(logs.every(line => markers.every(value => !line.includes(value))), 'Private push data reached logs');
  console.log('PASS: closing cancels in-flight Fetch and queued pushes without replay after restore, no private data logged');
}
