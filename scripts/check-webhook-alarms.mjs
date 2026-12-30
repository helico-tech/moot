// Local Workspace alarms, with only an in-process receiver.
import assert from 'node:assert/strict';
import { fixture } from './check-routing.mjs';
import { setTimeout as wait } from 'node:timers/promises';

const day = 86_400_000;
const retention = 30 * day;
const ids = posts => posts.map(post => Object.fromEntries(post.headers)['webhook-id']);
const teamOf = async mf => {
  const teams = await mf.getDurableObjectNamespace('WORKSPACES');
  return id => teams.getByName(String(id));
};

async function until(team, test, read = () => team.hookState()) {
  const stop = Date.now() + 5000;
  while (Date.now() < stop) {
    const state = await read();
    if (test(state)) return state;
    await wait(20);
  }
  assert.fail('Workspace did not make progress');
}

async function checking(server) {
  const stop = Date.now() + 5000;
  while (!await server.checking() && Date.now() < stop) await wait(10);
  assert.equal(await server.checking(), true);
}

async function directoryIdle(run) {
  const now = Date.now() + day;
  const advance = (ws, id, generation = 0) => ws.hookCommand(JSON.stringify([
    { id, address: `team-${id}`, stamp: 'test', generation }, { Advance: { closed: false } },
  ]));
  await run(async (_, mf) => {
    const { server, team } = await fixture(mf);
    assert.equal(await server.armed(), false, 'idle checks must not inherit a Server alarm');
    for (const id of [107, 108, 109]) {
      const ws = team(id);
      await ws.seedHooks(id, now);
      if (id !== 109) await ws.changeHook('one event');
      if (id === 107) await server.missingDirectory(id);
      else await server.hookDirectory(id, 'other');
      const before = (await ws.hookState()).hooks;
      if (id === 109) await ws.armHooks(now + 90_000);
      assert.deepEqual(await ws.runHooks(now), []);
      const { hooks, alarm, expiry } = await ws.hookState();
      assert.deepEqual(hooks, before);
      assert.equal(alarm, id === 109 ? now + 90_000 : null, 'definitive rejection must stop delivery polling');
      if (id === 109) {
        assert.equal(expiry, now + retention);
        assert.equal((await ws.hookState()).deadlines.events, expiry);
      }
    }
  });
  await run(async (_, mf) => {
    const { server, team } = await fixture(mf);
    const before = await server.directoryChecks();
    for (const id of [107, 108]) {
      const ws = team(id);
      assert.deepEqual(await ws.runHooks(now + 30_000), []);
      assert.equal((await ws.hookState()).alarm, null);
    }
    assert.equal(await server.directoryChecks(), before, 'even unrelated turns after eviction do not poll');
    const ws = team(107);
    await server.hookDirectory(107);
    await ws.expiryCase('interrupt', 0);
    assert.ok('Ok' in JSON.parse(await advance(ws, 107)));
    assert.equal((await ws.hookState()).alarm, now + 90_000);
    assert.deepEqual(ids(await ws.runHooks(now + 90_000)), ['2-6']);
    assert.equal((await ws.hookState()).alarm, null);

    const opening = team(110);
    await opening.seedHooks(110, now);
    await opening.changeHook('one event');
    await server.opening(110, true);
    assert.deepEqual(await opening.runHooks(now), []);
    assert.equal((await opening.hookState()).alarm, now + 30_000, 'publication can finish without a new handoff');
    await server.opening(110, false);
    assert.deepEqual(ids(await opening.runHooks(now + 30_000)), ['2-6']);

    const newer = team(111);
    await newer.seedHooks(111, now);
    await newer.changeHook('one event');
    await server.faultAt('delay check');
    const late = newer.runHooks(now);
    await checking(server);
    await server.hookDirectory(111, 'test', 1);
    assert.ok('Ok' in JSON.parse(await advance(newer, 111, 1)));
    await server.faultAt(null);
    await server.resumeCheck();
    assert.deepEqual(await late, []);
    assert.equal((await newer.hookState()).alarm, now + 100, 'an old rejection cannot silence a newer owner');
    assert.deepEqual(ids(await newer.runHooks(now + 100)), ['2-6']);
    console.log('PASS: definitive rejection idles across eviction, keeps other deadlines and resumes only the matching lifecycle');
  });
}

async function receiptTimes(run) {
  await run(async (_, mf) => {
    const { server, team } = await fixture(mf);
    assert.deepEqual(JSON.parse(await server.expiryState()).work, [], 'receipts must not inherit directory cleanup');
    const receipt = Math.ceil((Date.now() + day) / 60_000) * 60_000 - 1;
    for (const [id, status, delay] of [[112, 500, 1], [113, 204, 2], [114, 204, 30_000]]) {
      const ws = team(id);
      await ws.seedHooks(id, receipt - 3 * day);
      const attempt = ws.runHooks(receipt, 'hold');
      await until(ws, s => s.posted === 1);
      await server.faultAt('delay check');
      await ws.resumeHook(receipt, status);
      await checking(server);
      await ws.setNow(receipt + delay);
      await server.faultAt(null);
      await server.resumeCheck();
      assert.deepEqual(ids(await attempt), ['2-5']);
      const { hooks: [hook], alarm } = await ws.hookState();
      if (status === 500) {
        assert.deepEqual([hook.failed_at, hook.cursor_seq, hook.missed, hook.retry_stage, alarm],
          [receipt, 1, 0, 1, receipt + 5000], 'three days exactly at receipt must retry');
        assert.deepEqual(await ws.runHooks(receipt + 4999), []);
        assert.deepEqual(ids(await ws.runHooks(receipt + 5000, 500)), ['2-5']);
        assert.equal((await ws.hookState()).hooks[0].missed, 1);
      } else if (delay === 30_000) {
        assert.deepEqual([hook.arrived_at, hook.cursor_seq, alarm], [null, 1, receipt + delay],
          'a lease that expired before commit cannot grant credit');
        assert.equal(await ws.savedCounts(), undefined);
        assert.deepEqual(ids(await ws.runHooks(receipt + delay)), ['2-5']);
      } else {
        assert.equal(hook.arrived_at, receipt, 'arrival is the receiver time, not the directory check');
        assert.equal(JSON.parse(await ws.savedCounts()).hooks[2].newest, Math.floor(receipt / 60_000));
      }
    }
    console.log('PASS: delayed receipt checks preserve the receiver timestamp, age, retry and minute bin but not expired leases');
  });
}

async function directoryFence(run) {
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    const boats = team(1);
    let now = Date.now() + day;
    await server.seed();
    await create('boats');
    await boats.seedReader(1);
    const pending = (await boats.hookState()).hooks;
    const close = async () => {
      const before = await server.info('boats');
      const [status, deleted] = await server.remove('boats');
      assert.equal(status, 200); // Directory deletion committed; only Advance needs repair.
      assert.ok(deleted.gone_at);
      const after = await server.info('boats');
      assert.deepEqual([after.dirty, after.deletions], [1, before.deletions + 1]);
    };
    await server.faultAt('before Advance');
    await close();
    assert.equal((await boats.runHooks(now)).length, 0, 'directory closed before Advance reached Workspace');
    assert.deepEqual((await boats.hookState()).hooks, pending);
    assert.equal(await boats.savedCounts(), undefined);
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    assert.equal((await boats.hookState()).alarm, null);
    await call('workspace.restore', { address: 'boats' });
    const [post] = await boats.runHooks(now += 100);
    assert.deepEqual(ids([post]), ['1-1']);
    console.log('PASS: a committed close with a failed handoff cannot start a webhook before repair; restore resumes its cursor');

    const failed = await boats.runHooks(now += 100, 500);
    assert.deepEqual(ids(failed), ['1-2']);
    const retry = (await boats.hookState()).hooks;
    const counts = await boats.savedCounts();
    assert.equal(retry[0].retry_stage, 1);
    await server.faultAt('failed check');
    assert.deepEqual(await boats.runHooks(now += 5000), []);
    assert.deepEqual((await boats.hookState()).hooks, retry);
    assert.equal((await boats.hookState()).alarm, now + 30_000, 'uncertainty leaves only the lease');
    await server.faultAt(null);
    // The address and id still resolve. Neither a stale generation nor a different stamp is enough.
    const { incarnation, generation } = await server.info('boats');
    await boats.generation(generation - 1);
    assert.deepEqual(await boats.runHooks(now += 30_000), []);
    await boats.generation(generation);
    await boats.replaceStamp('different');
    assert.deepEqual(await boats.runHooks(now += 30_000), []);
    await boats.replaceStamp(incarnation);
    assert.deepEqual((await boats.hookState()).hooks, retry);

    for (const [status, fault, repair] of [[500, 'failed check', false], [204, 'before Advance', false],
      [500, 'before Advance', true]]) {
      const held = boats.runHooks(now += 30_000, 'hold');
      await until(boats, s => s.posted === 1);
      await server.faultAt(fault);
      if (fault === 'before Advance') await close();
      if (repair) {
        await server.faultAt(null);
        assert.equal(await server.runRepair(), true);
        assert.equal((await boats.hookState()).aborted, true, 'Advance cancels a send already in progress');
      }
      await boats.resumeHook(++now, status);
      assert.deepEqual(ids(await held), ['1-2']);
      const { hooks, alarm, expiry } = await boats.hookState();
      assert.deepEqual(hooks, retry, 'do not consume the retry or accept a stale result');
      if (!repair) assert.equal(alarm, fault === 'failed check' ? now - 1 + 30_000 : expiry,
        'only an uncertain receipt check keeps a delivery wake');
      assert.equal(await boats.savedCounts(), counts);
      await server.faultAt(null);
      if (fault === 'before Advance') {
        if (!repair) assert.equal(await server.runRepair(), true);
        await call('workspace.restore', { address: 'boats' });
      }
    }

    // Delay the directory check itself. Another Server -> Workspace turn must still finish,
    // and a local eligibility change while waiting must be seen before the receiver starts.
    await server.faultAt('delay check');
    const delayed = boats.runHooks(now += 30_000);
    await checking(server);
    await call('boats/channel.show', { channel: 'general' });
    await boats.changeHook('demote');
    await server.faultAt(null);
    await server.resumeCheck();
    assert.deepEqual(await delayed, []);
    assert.equal((await boats.hookState()).hooks[0].missed, 1);
    assert.equal(await boats.savedCounts(), counts);
    console.log('PASS: exact directory key, delayed and failed checks, stale replies and cancellation on delayed Advance');
  });
}

async function futureCursor(run) {
  await run(async (_, mf) => {
    const team = await teamOf(mf);
    const now = Date.now() + day;
    const busy = team(104);
    await busy.seedHooks(104, now, 4);
    await busy.seedReader(1, 8);
    const four = busy.runHooks(now, 'hold all');
    await until(busy, s => s.posted === 4);
    const future = (await busy.hookState()).hooks.at(-1);
    await busy.changeHook('append'); // seq 8 now exists, before another attempt can be claimed.
    await busy.resumeHook(now + 1, 204);
    await four;
    assert.deepEqual([future.id, future.cursor_seq, future.missed], [6, 0, 1], 'reset before a place is available');
    const resumed = await busy.runHooks(now + 101);
    const first = resumed.find(post => ids([post])[0] === '6-1');
    assert.equal(JSON.parse(first.body).missed, true);
    assert.equal((await busy.hookState()).hooks.at(-1).missed, 0);
    const planning = team(105);
    await planning.seedHooks(105, now);
    await planning.changeHook('reset');
    const key = { id: 105, address: 'team-105', generation: 0, stamp: 'test' };
    await planning.setNow(now);
    await planning.hookCommand(JSON.stringify([key, { Advance: { closed: false } }]));
    const planned = await planning.hookState();
    assert.deepEqual([planned.hooks[0].cursor_seq, planned.hooks[0].missed, planned.posted], [0, 1, 0]);
    const cleanup = team(106);
    await cleanup.seedHooks(106, now - retention);
    await cleanup.changeHook('reset');
    await cleanup.changeHook('disable');
    await cleanup.expiryCase('rollback');
    assert.equal(await cleanup.runHooks(now), false);
    assert.equal((await cleanup.hookState()).hooks[0].cursor_seq, 99);
    assert.deepEqual((await cleanup.eventState()).lost, []);
    await cleanup.changeHook('allow write');
    assert.deepEqual(await cleanup.runHooks(now + 60_000), []);
    assert.deepEqual((await cleanup.eventState()).lost, [[106, 2, 3]], 'exact public share after rewind');
    console.log('PASS: future cursor resets without a free place, on non-claiming plans and before expiry loss accounting');
  });
}

export async function webhookAlarms(run) {
  // Reopening a workspace leaves a cleanup scan that rearms Server on startup.
  // Keep each directory check separate, but restart idle with its own store.
  await directoryFence(check => run(check, 'fence'));
  await directoryIdle(check => run(check, 'idle'));
  await receiptTimes(run);
  await futureCursor(run);
  await eventExpiry(run);
  const now = Date.now() + day; // deterministic turns without firing the real alarm
  await run(async (_, mf) => {
    const team = await teamOf(mf);
    const legacy = team(141);
    await legacy.seedHooks(141, now);
    let at = now;
    for (const [url, delay] of [['http://hooks.example/', 5000], ['https://0x7f000001/', 30_000],
      ['https://[::1]/', 120_000], ['https://sub.HOME.arpa./', 600_000], ['https://user@hooks.example/', 1_800_000]]) {
      await legacy.storedHookDestination(url);
      assert.deepEqual(await legacy.runHooks(at), []);
      const { hooks: [hook], alarm } = await legacy.hookState();
      assert.deepEqual([hook.reason, hook.retry_seq, hook.cursor_seq, alarm], ['not_allowed', 5, 1, at + delay]);
      at += delay;
    }
    await legacy.storedHookDestination('https://Hooks.Example:8443/path?key=not-a-real-key');
    const [postAgain] = await legacy.runHooks(at);
    assert.equal(postAgain.url, 'https://hooks.example:8443/path?key=not-a-real-key');
    assert.deepEqual(ids([postAgain]), ['2-5']);
    console.log('PASS: stored destinations checked on every retry, even after a legacy or rejected address');
    const retry = team(42);
    await retry.seedHooks(42, now);
    const [post] = await retry.runHooks(now, 302);
    assert.deepEqual(ids([post]), ['2-5']);
    assert.equal(JSON.parse(post.body).workspace.id, 42);
    assert.equal(Object.fromEntries(post.headers)['webhook-timestamp'], String(Math.floor(now / 1000)));
    const { alarm, hooks: [one], hints } = await retry.hookState();
    assert.equal(alarm, now + 5000);
    assert.deepEqual(one, { id: 2, cursor_seq: 1, failed_at: now, reason: 'status', tries: 1, missed: 0,
      arrived_at: null, retry_seq: 5, retry_stage: 1 });
    assert.doesNotMatch(JSON.stringify(hints), /hooks\.example|whsec|signature|Public|secret|body/);
    const interrupted = team(43);
    await interrupted.seedHooks(43, now);
    assert.equal(await interrupted.runHooks(now, 204, 'before'), false);
    const before = await interrupted.hookState();
    assert.equal(before.alarm, now + 30_000);
    assert.equal(before.posted, 1);
    assert.equal(before.hooks[0].cursor_seq, 1);
    const committed = team(47);
    await committed.seedHooks(47, now);
    assert.equal(await committed.runHooks(now, 204, 'after'), false);
    assert.equal((await committed.hookState()).hooks[0].cursor_seq, 5);
    const skipped = team(67);
    await skipped.seedHooks(67, now - 3 * day - 1, 1, now);
    assert.equal(await skipped.runHooks(now, 500, 'after'), false);
    const [gap] = (await skipped.hookState()).hooks;
    assert.deepEqual([gap.cursor_seq, gap.tries, gap.retry_seq, gap.retry_stage], [5, 1, null, 0]);
    assert.deepEqual((await skipped.eventState()).lost, [[67, 2, 1]], 'the SQL commit preceded the lost receipt');
    const rollback = team(68);
    await rollback.seedHooks(68, now - 3 * day - 1);
    await rollback.changeHook('refuse pass-over');
    assert.equal(await rollback.runHooks(now, 500), false);
    const [unchanged] = (await rollback.hookState()).hooks;
    assert.deepEqual([unchanged.cursor_seq, unchanged.tries, unchanged.failed_at, unchanged.retry_seq, unchanged.retry_stage],
      [1, 0, null, null, 0]);
    assert.deepEqual((await rollback.eventState()).lost, [], 'no loss when the cursor update rolled back');
  });
  await run(async (_, mf) => {
    const team = await teamOf(mf);
    const retry = team(42);
    let at = now;
    for (const delay of [5000, 30_000, 120_000, 600_000, 1_800_000, 1_800_000]) {
      at += delay;
      assert.deepEqual(await retry.runHooks(at - 1), []);
      assert.equal((await retry.hookState()).alarm, at);
      assert.deepEqual(ids(await retry.runHooks(at, 'throw')), ['2-5']);
      assert.equal((await retry.hookState()).hooks[0].reason, 'other');
    }
    at += 1_800_000;
    assert.deepEqual(ids(await retry.runHooks(at, 299)), ['2-5']);
    const recovered = (await retry.hookState()).hooks[0];
    assert.deepEqual([recovered.arrived_at, recovered.tries, recovered.cursor_seq], [at, 0, 5]);
    assert.deepEqual(ids(await retry.runHooks(at + 100)), ['2-6']);
    assert.deepEqual(await retry.runHooks(at + 200), []);
    assert.equal((await retry.hookState()).alarm, now + retention);
    const interrupted = team(43);
    assert.deepEqual(await interrupted.runHooks(now + 29_999), []);
    assert.deepEqual(ids(await interrupted.runHooks(now + 30_000)), ['2-5']);
    // The same hook id in a different workspace incarnation cannot inherit a success.
    const recreated = team(47);
    const previous = JSON.parse(await recreated.savedCounts());
    await recreated.replaceStamp('new-incarnation');
    await (await fixture(mf)).server.hookDirectory(47, 'new-incarnation');
    assert.deepEqual(ids(await recreated.runHooks(now + 30_000)), ['2-6']);
    const current = JSON.parse(await recreated.savedCounts());
    assert.notDeepEqual(current.owner, previous.owner);
    assert.equal(current.hooks[2].each.reduce((a, b) => a + b), 1);
    // After a committed pass-over, even stale hints must not postpone the next event.
    const skipped = team(67);
    assert.deepEqual(ids(await skipped.runHooks(now + 100, 500)), ['2-6']);
    const [failed] = (await skipped.hookState()).hooks;
    assert.deepEqual([failed.tries, failed.retry_seq, failed.retry_stage], [2, 6, 1]);
    await skipped.changeHook('forget hints');
    assert.deepEqual(await skipped.runHooks(now + 5099), []);
    assert.deepEqual(ids(await skipped.runHooks(now + 5100)), ['2-6']);
    const [sent] = (await skipped.hookState()).hooks;
    assert.deepEqual([sent.tries, sent.retry_seq, sent.retry_stage], [0, null, 0]);
    console.log('PASS: durable attempt, interruption before and after commit, atomic per-event retries and idle after recovery');
  });
  await run(async (_, mf) => {
    const team = await teamOf(mf);
    const { server } = await fixture(mf);
    const busy = team(44);
    await busy.seedHooks(44, now, 6);
    const batch = busy.runHooks(now, 'hold');
    // While the first receiver waits, another input turn sees the other three already committed.
    const during = await until(busy, s => s.hooks[3].cursor_seq === 5);
    assert.equal(during.posted, 4);
    assert.equal(during.hooks[0].cursor_seq, 1);
    await busy.resumeHook(now + 321, 500);
    assert.deepEqual(ids(await batch), ['2-5', '3-5', '4-5', '5-5']);
    assert.equal((await busy.hookState()).hooks[0].failed_at, now + 321);
    assert.deepEqual(ids(await busy.runHooks(now + 421)), ['6-5', '7-5', '3-6', '4-6']);
    assert.deepEqual(ids(await busy.runHooks(now + 521)), ['5-6', '6-6', '7-6']);
    assert.equal((await busy.hookState()).alarm, now + 5321);
    await busy.changeHook('forget hints');
    assert.deepEqual(await busy.runHooks(now + 5320), []);
    assert.deepEqual(ids(await busy.runHooks(now + 5321)), ['2-5']);

    const missing = team(49);
    await missing.seedHooks(49, now);
    const first = missing.runHooks(now, 'hold');
    await until(missing, s => s.posted === 1);
    await missing.changeHook('forget hints');
    await missing.repeatAlarm();
    await missing.repeatAlarm();
    assert.equal((await missing.hookState()).posted, 1);
    await missing.resumeHook(now + 321, 204);
    assert.deepEqual(ids(await first), ['2-5']);
    assert.deepEqual(ids(await missing.runHooks(now + 421)), ['2-5']); // no lease: safe replay

    // Repeated turns with all slots occupied must not multiply the send budget.
    const full = team(69);
    await full.seedHooks(69, now, 8);
    const four = full.runHooks(now, 'hold all');
    await until(full, s => s.posted === 4);
    await full.repeatAlarm();
    await full.repeatAlarm();
    const allBusy = await full.hookState();
    assert.equal(allBusy.posted, 4);
    assert.equal(allBusy.alarm, now + 30_000);
    await full.resumeHook(now + 1, 204);
    assert.deepEqual(ids(await four), ['2-5', '3-5', '4-5', '5-5']);
    assert.deepEqual(ids(await full.runHooks(now + 101)), ['6-5', '7-5', '8-5', '9-5']);

    const duplicate = team(48);
    await duplicate.seedHooks(48, now);
    const held = duplicate.runHooks(now, 'hold');
    await until(duplicate, s => s.posted === 1);
    await duplicate.repeatAlarm();
    await duplicate.resumeHook(now + 321, 204);
    assert.deepEqual(ids(await held), ['2-5']);
    assert.equal((await duplicate.hookState()).hooks[0].arrived_at, now + 321);

    const expired = team(45);
    await expired.seedHooks(45, now - 3 * day);
    assert.deepEqual(ids(await expired.runHooks(now, 500)), ['2-5']);
    assert.deepEqual((await expired.eventState()).lost, [], 'three days exactly still gets a retry');
    assert.deepEqual(ids(await expired.runHooks(now + 5000, 500)), ['2-5']);
    const after = await expired.hookState();
    assert.equal(after.hooks[0].cursor_seq, 5);
    assert.equal(after.hooks[0].missed, 1);
    await expired.changeHook('forget hints');
    const [post] = await expired.runHooks(now + 5100);
    assert.deepEqual(ids([post]), ['2-6']);
    assert.equal(JSON.parse(post.body).missed, true);
    assert.equal((await expired.hookState()).hooks[0].missed, 0);
    assert.deepEqual((await expired.eventState()).lost, [[45, 2, 1]]);
    const reset = team(46);
    await reset.seedHooks(46, now);
    await reset.changeHook('reset');
    assert.deepEqual(await reset.runHooks(now), []);
    const [again] = await reset.runHooks(now + 100);
    assert.equal(JSON.parse(again.body).missed, true);
    assert.deepEqual(ids([again]), ['2-1']);
    assert.deepEqual((await reset.eventState()).lost, [], 'rewinding a future cursor is not a historical gap');
    const historical = team(140);
    await historical.seedHooks(140, now);
    await historical.expiryCase('gap');
    await historical.changeHook('refuse pass-over');
    assert.equal(await historical.runHooks(now), false);
    assert.deepEqual((await historical.eventState()).lost, []);
    await historical.changeHook('allow write');
    assert.deepEqual(await historical.runHooks(now + 60_000), []);
    assert.deepEqual((await historical.eventState()).lost, [[140, 2, null]]);
    const [retained] = await historical.runHooks(now + 60_100);
    assert.equal(JSON.parse(retained.body).missed, true);
    assert.deepEqual((await historical.eventState()).lost, [[140, 2, null]]);
    console.log('PASS: bounded rotating batches, concurrent input while sending, missing hints, expiry boundary and reset');

    for (const [index, change] of ['url', 'key', 'demote', 'cursor', 'delete', 'generation', 'stamp'].entries()) {
      const id = 50 + index, workspace = team(id);
      await workspace.seedHooks(id, now);
      const sending = workspace.runHooks(now, 'hold');
      await until(workspace, s => s.posted === 1);
      if (change === 'generation') {
        for (const generation of [1, 2]) {
          const key = { id, address: `team-${id}`, stamp: 'test', generation };
          await server.hookDirectory(id, 'test', generation);
          const reply = await workspace.hookCommand(JSON.stringify([key, { Advance: { closed: generation === 1 } }]));
          assert.ok('Ok' in JSON.parse(reply));
          if (generation === 1) {
            const closed = await workspace.hookState();
            assert.equal(closed.aborted, true);
            assert.equal(closed.alarm, null);
          }
        }
      } else if (change === 'stamp') {
        await workspace.replaceStamp('another');
        await server.hookDirectory(id, 'another');
      } else await workspace.changeHook(change);
      await workspace.resumeHook(now + 10, change === 'cursor' ? 500 : 204);
      await sending;
      const { hooks, alarm } = await workspace.hookState();
      if (change === 'delete') {
        assert.deepEqual(hooks, []);
        assert.equal(alarm, now + retention);
        continue;
      }
      assert.deepEqual([hooks[0].arrived_at, hooks[0].failed_at, hooks[0].cursor_seq],
        [null, null, change === 'cursor' ? 5 : 1], change);
      const sent = await workspace.runHooks(now + 110);
      if (change === 'url') assert.equal(sent[0].url, 'https://other.example/');
      if (change === 'key') {
        assert.deepEqual(sent, []);
        assert.equal((await workspace.hookState()).hooks[0].reason, 'broken_key');
      } else if (change === 'demote') {
        assert.deepEqual(sent, []);
        assert.equal((await workspace.hookState()).hooks[0].missed, 1);
      } else assert.deepEqual(ids(sent), [change === 'cursor' ? '2-6' : '2-5']);
    }
    console.log('PASS: stale results after destination, signing key, creator role, cursor, deletion and Workspace changes');

    for (const [index, change] of ['disable', 'purge'].entries()) {
      const id = 60 + index, stopped = team(id);
      await stopped.seedHooks(id, now);
      await stopped.changeHook(change);
      assert.deepEqual(await stopped.runHooks(now), []);
      assert.equal((await stopped.hookState()).alarm, change === 'disable' ? now + retention : null);
    }
    for (const [index, delay] of [1000, 120_000].entries()) {
      const id = 62 + index, shared = team(id);
      await shared.seedHooks(id, now);
      await shared.armHooks(now + delay);
      await shared.runHooks(now, 500);
      assert.equal((await shared.hookState()).alarm, now + Math.min(delay, 5000));
      await shared.changeHook('delete');
      await shared.runHooks(now + 100);
      assert.equal((await shared.hookState()).alarm, now + delay);
    }
    const overdue = team(65);
    await overdue.seedHooks(65, now);
    await overdue.runHooks(now, 500);
    await server.hookDirectory(65, 'test', 1);
    const advance = JSON.stringify([{ id: 65, address: 'team-65', stamp: 'test', generation: 1 }, { Advance: { closed: false } }]);
    for (const delay of [5000, 5001, 5101]) {
      await overdue.setNow(now + delay);
      assert.ok('Ok' in JSON.parse(await overdue.hookCommand(advance)));
      assert.equal((await overdue.hookState()).alarm, now + 5000);
    }
    const parallel = team(66);
    await parallel.seedHooks(66, Date.now(), 2);
    await parallel.holdFirst();
    await parallel.armHooks();
    // The raw fixture alarm has no tracked deadline until the first delivery turn.
    await until(parallel, held => held.length > 0, () => parallel.heldHooks());
    const fast = await until(parallel, s => s.hooks[1].cursor_seq === 6);
    assert.equal(fast.hooks[0].cursor_seq, 1);
    assert.equal(fast.posted, 3);
    await parallel.resumeHook(undefined, 204);
    await until(parallel, s => s.hooks[0].cursor_seq === 6 && s.alarm === s.expiry);
    const live = team(64);
    await live.seedHooks(64, Date.now());
    // The normal Workspace handoff must arrange the first wake without an explicit alarm call.
    await server.hookDirectory(64, 'test', 1);
    const key = { id: 64, address: 'team-64', stamp: 'test', generation: 1 };
    const reply = await live.hookCommand(JSON.stringify([key, { Advance: { closed: false } }]));
    assert.ok('Ok' in JSON.parse(reply));
    const done = await until(live, s => s.hooks[0].cursor_seq === 6 && s.alarm === s.expiry);
    assert.equal(done.posted, 2);
    console.log('PASS: independent real alarms, overdue and unrelated deadlines preserved, no idle, purging or disabled polling');
  });
}

async function eventExpiry(run) {
  const now = Date.now() + day, old = now - retention;
  const advance = (object, id, generation, closed) => object.hookCommand(JSON.stringify([
    { id, address: `team-${id}`, stamp: 'test', generation }, { Advance: { closed } },
  ]));
  await run(async (_, mf) => {
    const team = await teamOf(mf);
    for (const [id, length, readers] of [[94, 512, 4], [95, 8192, 4], [96, 8192, 50]]) {
      const tail = team(id);
      await tail.seedHooks(id, old, readers);
      await tail.expiryCase('private tail', now, length);
      await tail.expiryCase('measure');
      assert.deepEqual(await tail.runHooks(now), []);
      const state = await tail.eventState();
      console.log(`Expiry with ${length - 128} retained private events and ${readers} hooks: ${state.read} rows`);
      assert.ok(state.read > 0 && state.read < 700 * readers + 500, 'bounded reads even on the last expiry batch');
      assert.deepEqual([state.first, state.alarm, state.lost], [129, now + 100, []]);
      const { hooks } = await tail.hookState();
      assert.equal(hooks.length, readers);
      assert.ok(hooks.every(h => h.cursor_seq === 256 && !h.missed && !h.tries && h.arrived_at === null));
      assert.equal(await tail.savedCounts(), undefined);
      assert.equal(await tail.expiryCase('reset', 127), true);
      assert.equal(await tail.expiryCase('reset', 128), false);
    }
    const quiet = team(94);
    assert.deepEqual(await quiet.runHooks(now + 100), []);
    assert.deepEqual(await quiet.runHooks(now + 200), []);
    assert.ok((await quiet.hookState()).hooks.every(h => h.cursor_seq === 512 && !h.missed));
    await quiet.expiryCase('measure');
    assert.deepEqual(await quiet.runHooks(now + 300), []);
    const idle = await quiet.eventState();
    assert.equal(idle.alarm, now + retention);
    assert.ok(idle.read < 100, `no repeat of private scan: ${idle.read} rows`);

    const retry = team(97);
    await retry.seedHooks(97, old);
    await retry.expiryCase('private tail', now, 8192, 513);
    await retry.expiryCase('later retry', now);
    assert.deepEqual(await retry.runHooks(now), []);
    await retry.changeHook('refuse pass-over');
    assert.equal(await retry.runHooks(now + 100), false);
    assert.equal((await retry.hookState()).hooks[0].cursor_seq, 256);
    await retry.changeHook('allow write');
    await retry.expiryCase('interrupt scan');
    assert.equal(await retry.runHooks(now + 200), false);
    const interrupted = await retry.hookState();
    assert.equal(interrupted.hooks[0].cursor_seq, 384);
    assert.equal(interrupted.alarm, now + 60_100);

    const earlier = team(98);
    await earlier.seedHooks(98, old, 2);
    await earlier.expiryCase('private tail', now, 700, 513);
    await earlier.expiryCase('earlier retry', now - 4950);
    assert.deepEqual(await earlier.runHooks(now), []);
    assert.equal((await earlier.hookState()).alarm, now + 50);
    assert.deepEqual(ids(await earlier.runHooks(now + 50)), ['3-513']);
    const boundary = team(103);
    await boundary.seedHooks(103, old);
    await boundary.expiryCase('private tail', now, 700, 513);
    await boundary.expiryCase('later retry', now - 4750);
    for (const elapsed of [0, 100, 200]) assert.deepEqual(await boundary.runHooks(now + elapsed), []);
    const exposed = await boundary.hookState();
    assert.equal(exposed.hooks[0].cursor_seq, 512);
    assert.equal(exposed.alarm, now + 250, 'a private page must not delay its own next retry');
    assert.deepEqual(await boundary.runHooks(now + 249), []);
    assert.deepEqual(ids(await boundary.runHooks(now + 250)), ['2-513']);
    const hole = team(99);
    await hole.seedHooks(99, now);
    await hole.expiryCase('private tail', now, 300);
    await hole.expiryCase('hole', 52);
    assert.equal(await hole.runHooks(now), false);
    assert.equal((await hole.hookState()).hooks[0].cursor_seq, 0);
    const wrongObject = team(100);
    await wrongObject.seedHooks(101, now);
    await wrongObject.expiryCase('private tail', now, 512);
    assert.deepEqual(await wrongObject.runHooks(now), []);
    assert.equal((await wrongObject.hookState()).hooks[0].cursor_seq, 0);
    const demoted = team(102);
    await demoted.seedHooks(102, old);
    await demoted.expiryCase('private tail', now, 400, 257);
    assert.deepEqual(await demoted.runHooks(now), []);
    await demoted.changeHook('demote');
    assert.deepEqual(await demoted.runHooks(now + 100), []);
    const [skipped] = (await demoted.hookState()).hooks;
    assert.deepEqual([skipped.cursor_seq, skipped.missed, skipped.arrived_at], [400, 1, null]);
    console.log('PASS: bounded private-only head pages across 50 hooks, earlier retry, stream reset, gaps and idle');
    const backlog = team(81);
    await backlog.seedHooks(81, old, 4);
    await backlog.changeHook('disable');
    await backlog.expiryCase('backlog', now);
    await backlog.runHooks(now - 1);
    assert.equal((await backlog.eventState()).alarm, now);
    await backlog.expiryCase('measure');
    assert.deepEqual(await backlog.runHooks(now), []);
    const { first, last, count, lost, alarm, read } = await backlog.eventState();
    assert.deepEqual([first, last, count, alarm], [129, 300, 172, now + 100]);
    assert.deepEqual(lost, [[81, 2, 33], [81, 3, 32]]);
    assert.ok(read > 0 && read < 1600, `one prefix, two affected hooks: ${read} rows read`);
    const longer = team(92);
    await longer.seedHooks(92, old, 4);
    await longer.expiryCase('backlog', now, 4096);
    await longer.expiryCase('measure');
    assert.deepEqual(await longer.runHooks(now), [], 'do not post events queued for the next removal');
    const large = await longer.eventState();
    assert.deepEqual([large.first, large.count, large.alarm], [129, 4096 - 128, now + 100]);
    assert.ok(large.read <= read + 10, `bounded reads for a longer backlog: ${large.read} versus ${read}`);
    const { hooks } = await backlog.hookState();
    assert.deepEqual(hooks.map(h => [h.cursor_seq, h.missed, h.retry_seq, h.retry_stage, h.tries]),
      [[128, 1, null, 0, 2], [128, 1, null, 0, 0], [128, 0, 132, 2, 2], [299, 0, null, 0, 0]]);
    assert.equal(await backlog.expiryCase('reset', 127), true);
    assert.equal(await backlog.expiryCase('reset', 128), false);
    // Fail an actual delete after the cursor and retry changes. No loss is published on rollback.
    const { server } = await fixture(mf);
    await server.serverVersion('00000000-0000-4000-8000-000000000082'); // Fresh repeat budget.
    const rollback = team(82);
    await rollback.seedHooks(82, old, 1, now);
    await rollback.changeHook('disable');
    await rollback.expiryCase('rollback');
    const before = (await rollback.hookState()).hooks;
    assert.equal(await rollback.runHooks(now), false);
    assert.deepEqual((await rollback.hookState()).hooks, before);
    const failed = await rollback.eventState();
    assert.deepEqual([failed.count, failed.lost, failed.alarm], [7, [], now + 60_000]);
    await rollback.changeHook('allow write');
    await rollback.expiryCase('interrupt', 1); // expiry committed, next deadline read interrupted
    assert.equal(await rollback.runHooks(now + 60_000), false);
    const committed = await rollback.eventState();
    assert.deepEqual([committed.first, committed.lost, committed.alarm], [6, [[82, 2, 1]], now + 120_000]);
    await rollback.runHooks(now + 120_000);
    assert.deepEqual((await rollback.eventState()).lost, [[82, 2, 1]]);
    const reports = JSON.parse(await server.takeReports()).filter(line => line.event === 'hook.lost' && line.workspace === 82);
    assert.deepEqual(reports.map(({ level, webhook, events }) => [level, webhook, events]), [['error', 2, 1]]);
    assert.equal(JSON.parse(await server.reportState()).keys, 0, 'unkeyed losses have no repeat window');
    console.log('PASS: hook.lost after commit only, once across interrupted scheduling and retry');
  });
  await run(async (_, mf) => {
    const team = await teamOf(mf);
    const { server: observer } = await fixture(mf);
    await observer.reportMode('info');
    const resumed = team(97);
    assert.equal((await resumed.hookState()).alarm, now + 60_100);
    await resumed.changeHook('forget hints');
    for (const elapsed of [300, 400, 4999]) assert.deepEqual(await resumed.runHooks(now + elapsed), []);
    const { hooks: [waiting], alarm } = await resumed.hookState();
    assert.deepEqual([waiting.cursor_seq, waiting.missed, waiting.tries, waiting.retry_seq, waiting.retry_stage, alarm],
      [512, 1, 1, 513, 1, now + 5000]);
    assert.equal(await resumed.savedCounts(), undefined);
    await resumed.expiryCase('measure');
    const posts = await resumed.runHooks(now + 5000);
    assert.deepEqual(ids(posts), ['2-513']);
    assert.equal(JSON.parse(posts[0].body).missed, true);
    const delivered = await resumed.hookState();
    assert.deepEqual([delivered.hooks[0].cursor_seq, delivered.hooks[0].missed, delivered.hooks[0].retry_seq,
      delivered.alarm], [513, 0, null, now + 5100]);
    const reads = (await resumed.eventState()).read;
    const recovery = JSON.parse(await observer.takeReports()).filter(l => l.event === 'hook.works_again');
    assert.deepEqual(recovery.map(l => [l.workspace, l.webhook, l.tries, 'waiting' in l]), [[97, 2, 1, false]]);
    await observer.reportMode(null);
    assert.ok(reads > 0 && reads < 1000, `recovery did not count the remaining private history: ${reads} rows`);
    assert.deepEqual(await resumed.runHooks(now + 5100), []);
    console.log(`PASS: interrupted scan resumes after restart, retained retry delivered once, ${reads} recovery rows`);
    const backlog = team(81);
    await backlog.changeHook('disable');
    assert.equal((await backlog.eventState()).alarm, now + 100);
    await backlog.runHooks(now + 100);
    const second = await backlog.eventState();
    assert.deepEqual([second.first, second.count, second.alarm, second.lost],
      [257, 44, now + 200, [[81, 2, 32], [81, 3, 32], [81, 4, 32]]]);
    const after = (await backlog.hookState()).hooks[2];
    assert.deepEqual([after.cursor_seq, after.retry_seq, after.retry_stage], [256, null, 0]);
    await backlog.runHooks(now + 200);
    await backlog.runHooks(now + 300);
    const done = await backlog.eventState();
    assert.deepEqual([done.first, done.last, done.count, done.alarm], [300, 300, 1, null]);
    assert.deepEqual(done.lost, [...second.lost, [81, 2, 10], [81, 3, 10], [81, 4, 10]]);
    assert.equal((await backlog.hookState()).hooks[3].missed, 0);
    const { server } = await fixture(mf);
    await server.serverVersion('00000000-0000-4000-8000-000000000082'); // Fresh repeat budget.
    const rollback = team(82);
    await rollback.changeHook('disable');
    await rollback.runHooks(now + 180_000);
    assert.deepEqual((await rollback.eventState()).lost, []);
    assert.equal((await rollback.eventState()).alarm, now + retention);
    console.log('PASS: bounded event prefixes without transport, committed private-aware hook loss, retry fences, rollback and restart');

    const retry = team(83);
    await retry.seedHooks(83, old);
    await retry.expiryCase('younger', now); // 5 is young, but 6 and 7 are old
    await retry.runHooks(now - 1, 500);
    assert.equal((await retry.eventState()).alarm, now);
    assert.deepEqual(await retry.runHooks(now), []);
    const privateOnly = await retry.eventState();
    assert.deepEqual([privateOnly.first, privateOnly.count, privateOnly.alarm, privateOnly.lost], [5, 3, now + 4999, []]);
    const [head] = (await retry.hookState()).hooks;
    assert.deepEqual([head.cursor_seq, head.missed, head.retry_seq, head.retry_stage], [4, 0, 5, 1]);
    const [again] = await retry.runHooks(now + 4999);
    assert.deepEqual(ids([again]), ['2-5']);
    assert.equal(JSON.parse(again.body).missed, false);
    await retry.changeHook('disable');
    await retry.runHooks(now + 5000);
    assert.equal((await retry.eventState()).alarm, now + retention);
    await retry.runHooks(now + retention);
    assert.deepEqual((await retry.eventState()).lost, [[83, 2, 1]]);
    assert.equal((await retry.eventState()).alarm, null);
    const gap = team(84);
    await gap.seedHooks(84, old);
    await gap.changeHook('disable');
    await gap.expiryCase('gap');
    await gap.runHooks(now);
    assert.deepEqual((await gap.eventState()).lost, [[84, 2, null]]);

    for (const [id, status, kept] of [[85, 204, false], [86, 500, false], [87, 204, true]]) {
      const object = team(id);
      await object.seedHooks(id, old, 1, now);
      if (kept) await object.expiryCase('younger', now);
      const held = object.runHooks(now - 1, 'hold');
      await until(object, state => state.posted === 1);
      await object.setNow(now);
      await object.repeatAlarm();
      await object.resumeHook(now + 10, status);
      await held;
      const [hook] = (await object.hookState()).hooks;
      assert.deepEqual([hook.cursor_seq, hook.tries, hook.missed, hook.arrived_at, hook.failed_at],
        [5, 0, kept ? 0 : 1, kept ? now + 10 : null, null]);
      const [post] = await object.runHooks(now + 110);
      assert.deepEqual(ids([post]), ['2-6']);
      assert.equal(JSON.parse(post.body).missed, !kept);
      assert.equal((await object.hookState()).hooks[0].missed, 0);
    }
    console.log('PASS: clock disorder, reset counts, private-only prefix, live retained delivery and stale success or failure after expiry');

    const closed = team(88);
    await closed.seedHooks(88, old);
    await closed.changeHook('disable');
    await closed.expiryCase('no hooks');
    await closed.setNow(now);
    await advance(closed, 88, 1, true);
    await closed.runHooks(now);
    assert.equal((await closed.eventState()).alarm, null);
    assert.equal((await closed.eventState()).count, 7);
    await closed.expiryCase('interrupt', 0);
    assert.ok('Ok' in JSON.parse(await advance(closed, 88, 2, false))); // keep the committed reply
    assert.equal((await closed.eventState()).alarm, now + 60_000);
    assert.equal(await closed.expiryCase('old key', 88), false);
    await closed.runHooks(now + 60_000);
    assert.equal((await closed.eventState()).count, 1);
    assert.equal((await closed.eventState()).alarm, null);
    // The single survivor needs no alarm until another event arrives. Interrupt the
    // scheduler after that append and ensure the prearmed turn can still remove it.
    await closed.expiryCase('interrupt', 0);
    const restored = { id: 88, address: 'team-88', generation: 2, stamp: 'test' };
    const append = { Push: { Message: { nonce: 'another', looking: [] } } };
    assert.ok('Ok' in JSON.parse(await closed.hookCommand(JSON.stringify([restored, append]))));
    const appended = await closed.eventState();
    assert.deepEqual([appended.first, appended.last, appended.alarm], [7, 8, now + 120_000]);
    assert.deepEqual(await closed.runHooks(now + 120_000), []);
    const single = await closed.eventState();
    assert.deepEqual([single.first, single.last, single.alarm], [8, 8, null]);
    const purge = team(89);
    await purge.seedHooks(89, old);
    await purge.changeHook('purge');
    await purge.runHooks(now);
    assert.equal((await purge.eventState()).count, 7);
    assert.equal((await purge.eventState()).alarm, null);
    const wrong = team(90);
    await wrong.seedHooks(91, old);
    await wrong.runHooks(now);
    assert.equal((await wrong.eventState()).count, 7);
    assert.equal((await wrong.eventState()).alarm, null);
    const live = team(93);
    await live.seedHooks(93, Date.now() - retention);
    await live.changeHook('disable');
    await advance(live, 93, 1, false);
    const finished = await until(live, state => state.alarm === null);
    assert.equal(finished.posted, 0);
    assert.equal((await live.eventState()).count, 1);
    console.log('PASS: expiry stops on close and purge, fences object and generation, and recovers interrupted reopen without hooks');
  });
}
