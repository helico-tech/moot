// Local Workspace alarms, with only an in-process receiver.
import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';

const day = 86_400_000;
const ids = posts => posts.map(post => Object.fromEntries(post.headers)['webhook-id']);
const teamOf = async mf => {
  const teams = await mf.getDurableObjectNamespace('WORKSPACES');
  return id => teams.getByName(String(id));
};

async function until(team, test) {
  const stop = Date.now() + 5000;
  while (Date.now() < stop) {
    const state = await team.hookState();
    if (test(state)) return state;
    await wait(20);
  }
  assert.fail('Workspace did not make progress');
}

export async function webhookAlarms(run) {
  const now = Date.now() + day; // deterministic turns without firing the real alarm
  await run(async (_, mf) => {
    const team = await teamOf(mf);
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
    const rollback = team(68);
    await rollback.seedHooks(68, now - 3 * day - 1);
    await rollback.changeHook('refuse pass-over');
    assert.equal(await rollback.runHooks(now, 500), false);
    const [unchanged] = (await rollback.hookState()).hooks;
    assert.deepEqual([unchanged.cursor_seq, unchanged.tries, unchanged.failed_at, unchanged.retry_seq, unchanged.retry_stage],
      [1, 0, null, null, 0]);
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
    assert.equal((await retry.hookState()).alarm, null);
    const interrupted = team(43);
    assert.deepEqual(await interrupted.runHooks(now + 29_999), []);
    assert.deepEqual(ids(await interrupted.runHooks(now + 30_000)), ['2-5']);
    // The same hook id in a different workspace incarnation cannot inherit a success.
    const recreated = team(47);
    const previous = JSON.parse(await recreated.savedCounts());
    await recreated.replaceStamp('new-incarnation');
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
    assert.deepEqual(ids(await expired.runHooks(now + 5000, 500)), ['2-5']);
    const after = await expired.hookState();
    assert.equal(after.hooks[0].cursor_seq, 5);
    assert.equal(after.hooks[0].missed, 1);
    await expired.changeHook('forget hints');
    const [post] = await expired.runHooks(now + 5100);
    assert.deepEqual(ids([post]), ['2-6']);
    assert.equal(JSON.parse(post.body).missed, true);
    assert.equal((await expired.hookState()).hooks[0].missed, 0);
    const reset = team(46);
    await reset.seedHooks(46, now);
    await reset.changeHook('reset');
    assert.deepEqual(await reset.runHooks(now), []);
    const [again] = await reset.runHooks(now + 100);
    assert.equal(JSON.parse(again.body).missed, true);
    assert.deepEqual(ids([again]), ['2-1']);
    console.log('PASS: bounded rotating batches, concurrent input while sending, missing hints, expiry boundary and reset');

    for (const [index, change] of ['url', 'key', 'demote', 'cursor', 'delete', 'generation', 'stamp'].entries()) {
      const id = 50 + index, workspace = team(id);
      await workspace.seedHooks(id, now);
      const sending = workspace.runHooks(now, 'hold');
      await until(workspace, s => s.posted === 1);
      if (change === 'generation') {
        for (const generation of [1, 2]) {
          const key = { id, address: 'team', stamp: 'test', generation };
          const reply = await workspace.receive(JSON.stringify([key, { Advance: { closed: generation === 1 } }]));
          assert.ok('Ok' in JSON.parse(reply));
          if (generation === 1) {
            const closed = await workspace.hookState();
            assert.equal(closed.aborted, true);
            assert.equal(closed.alarm, null);
          }
        }
      } else if (change === 'stamp') await workspace.replaceStamp('another');
      else await workspace.changeHook(change);
      await workspace.resumeHook(now + 10, change === 'cursor' ? 500 : 204);
      await sending;
      const { hooks, alarm } = await workspace.hookState();
      if (change === 'delete') {
        assert.deepEqual(hooks, []);
        assert.equal(alarm, null);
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
      assert.equal((await stopped.hookState()).alarm, null);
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
    const advance = JSON.stringify([{ id: 65, address: 'team', stamp: 'test', generation: 1 }, { Advance: { closed: false } }]);
    for (const delay of [5000, 5001, 5101]) {
      await overdue.setNow(now + delay);
      assert.ok('Ok' in JSON.parse(await overdue.receive(advance)));
      assert.equal((await overdue.hookState()).alarm, now + 5000);
    }
    const parallel = team(66);
    await parallel.seedHooks(66, Date.now(), 2);
    await parallel.holdFirst();
    await parallel.armHooks();
    const fast = await until(parallel, s => s.hooks[1].cursor_seq === 6);
    assert.equal(fast.hooks[0].cursor_seq, 1);
    assert.equal(fast.posted, 3);
    await parallel.resumeHook(undefined, 204);
    await until(parallel, s => s.hooks[0].cursor_seq === 6 && s.alarm === null);
    const live = team(64);
    await live.seedHooks(64, Date.now());
    // The normal Workspace handoff must arrange the first wake without an explicit alarm call.
    const key = { id: 64, address: 'team', stamp: 'test', generation: 1 };
    const reply = await live.receive(JSON.stringify([key, { Advance: { closed: false } }]));
    assert.ok('Ok' in JSON.parse(reply));
    const done = await until(live, s => s.hooks[0].cursor_seq === 6 && s.alarm === null);
    assert.equal(done.posted, 2);
    console.log('PASS: independent real alarms, overdue and unrelated deadlines preserved, no idle, purging or disabled polling');
  });
}
