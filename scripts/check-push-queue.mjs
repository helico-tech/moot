// A real Server and Workspace, with test-only message writes and a receiver that never connects.
import assert from 'node:assert/strict';
import { createECDH } from 'node:crypto';
import { setTimeout as wait } from 'node:timers/promises';
import { fixture } from './check-routing.mjs';

const google = 'fcm.googleapis.com';
const apple = 'web.push.apple.com';
const browser = createECDH('prime256v1');
browser.setPrivateKey(Buffer.alloc(32, 7));
const seed = (team, users = 1, count = 1, host = google) => team.browsers({ users, count, host,
  p256dh: browser.getPublicKey().toString('base64url'), auth: Buffer.alloc(16, 9).toString('base64url') });

const state = async server => JSON.parse(await server.pushState());
const queue = async team => JSON.parse(await team.pushRows());

async function until(server, test) {
  const stop = Date.now() + 5000;
  while (Date.now() < stop) {
    const current = await state(server);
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
    assert.equal((await boats.hookState()).alarm, null);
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
    assert.equal((await boats.hookState()).alarm, null);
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
    assert.equal((await state(server)).alarm, null);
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

    const pages = team((await create('pages')).id);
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

    // A genuinely saturated prefix must still give the next person a turn.
    await server.sayPush('pages', 3, now);
    for (let i = 0; i < 3; i++) await server.pushMessage('pages', `prefix-${i}`);
    await server.sayPush('pages', 3, null);
    await server.pushMessage('pages', 'both');
    const beforeHeld = (await state(server)).sent.length;
    const saturated = step('hold');
    await until(server, s => s.sent.length === beforeHeld + 4);
    await step(204); // all 32 offers still belong to the first person
    await step(204); // another 28 blocked, then four for the second person
    const other = (await state(server)).sent.slice(beforeHeld + 4);
    assert.equal(other.length, 4);
    assert.ok(other.every(post => post.path.split('/')[2] === '3'));
    await server.resumePush(204);
    await saturated;
    await step(204);
    assert.equal((await queue(pages)).rows[0].browser, 9, 'release restores the head of the queue');
    assert.equal((await server.remove('pages'))[0], 200);
    console.log('PASS: a saturated prefix permits later eligible offers, then resumes from the head on release');

    const beforeSignout = (await state(server)).sent.length;
    await server.pushMessage('boats', 'signout');
    await server.forget(12);
    await step(204);
    assert.equal((await queue(boats)).browsers, 0);
    assert.equal((await state(server)).sent.length, beforeSignout);
    await step(204);
    assert.equal((await state(server)).due, 0);
    console.log('PASS: session revoked while waiting cancels the queued push and ends its subscription');
  });
  await run(async (_, mf) => {
    const { server, team, create } = await fixture(mf);
    await server.enablePush(null);
    const { id } = await create('clock');
    await seed(team(id), 2, 20);
    const repair = (await state(server)).alarm;
    await server.pushMessage('clock', 'real-alarm');
    const finished = await until(server, s => s.sent.length === 20 && s.due === 0 && s.running === 0);
    assert.equal(new Set(finished.sent.map(p => p.path)).size, 20);
    assert.equal(finished.alarm, repair);
    assert.equal((await queue(team(id))).rows.length, 0);
    console.log('PASS: automatic push alarms run to idle and preserve the directory repair deadline');
  });
}
