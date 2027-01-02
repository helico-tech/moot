// Real Server and Workspace calls, with separate clocks at the three Server and two Workspace boundaries.
import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';
import { fixture, held } from './check-routing.mjs';

const minute = 60_000;
const state = async server => JSON.parse(await server.timingState());
const general = { channel: 'general' };
const high = (slowest_op, slowest_ms, longest_wait_ms) => ({ slowest_op, slowest_ms, longest_wait_ms });
const member = { cookie: '__Host-moot_session=not-a-real-session-ben', origin: 'https://moot.example' };
const secret = /not-a-real|private-name|harbour|bikes|cookie|session|account|user|request|192\.0\.2/;

async function installation(mf, seed = true) {
  const { server, call, create, team } = await fixture(mf);
  await server.healthMode();
  if (seed) {
    await server.seed();
    await create('harbour');
    await create('bikes');
  }
  await server.diagnosticFault(null); // Count actual slot writes in the SQL runner.
  const harbour = team(1);
  async function measure(at, duration, serverWait, workspaceWait, op = 'channel.show', input = general, status = 200) {
    await server.timingClock(at - duration, at - duration + serverWait, at);
    // Use a different epoch to catch any attempt to compare timestamps across two objects.
    await harbour.timingClock(1000, 1000 + workspaceWait);
    return call(`harbour/${op}`, input, undefined, status);
  }
  async function sample(at, missing = false) {
    await server.timingClock(at, at, at);
    const reply = await call('server.check', {}, undefined, missing ? 503 : 200);
    if (missing) {
      assert.deepEqual(Object.keys(reply), ['error']);
      return reply.error.request;
    }
    assert.doesNotMatch(JSON.stringify(reply.workspaces), secret);
    return reply.workspaces.map(({ slowest_op, slowest_ms, longest_wait_ms }) =>
      slowest_op === null ? null : high(slowest_op, slowest_ms, longest_wait_ms));
  }
  return { server, call, create, team, harbour, sample, measure };
}

export async function checkTimings(run) {
  const start = (Math.floor(Date.now() / minute) + 2) * minute + 1000;
  await run(async mf => {
    const { server, call, harbour } = await installation(mf);
    const change = async (op, input, status, duration) => {
      await server.timingClock(start, start + 2, start + duration, start + 5);
      await harbour.timingClock(1000, 1003, 11);
      await call('harbour/' + op, input, undefined, status);
    };
    await server.enablePush(start);
    await server.faultAt('after Send');
    await change('message.send', { ...general, text: 'Lost reply' }, 503, 90);
    await server.faultAt('after Directory');
    await change('user.update', { status: 'Away' }, 503, 70);
    await server.faultAt('after Commit');
    await change('invite.revoke', { invite_id: await harbour.memberInvite(1), sure: true }, 503, 80);
    assert.deepEqual((await state(server)).slots, [], 'lost terminal replies have no completion time');
    await server.faultAt(null);
    await change('user.update', { status: 'Here' }, 200, 30);
    assert.equal((await state(server)).slots[0].slowest_ms, 30);
    await change('invite.revoke', { invite_id: await harbour.memberInvite(1), sure: true }, 200, 40);
    assert.equal((await state(server)).slots[0].slowest_ms, 40);
    await change('message.edit', { message_id: 999, text: 'Missing' }, 404, 50);
    const { slots, writes } = await state(server);
    assert.deepEqual([writes, slots[0].op, slots[0].slowest_ms, slots[0].longest_wait_ms], [3, 'message.edit', 50, 11]);
    await change('message.send', { ...general, text: 'Terminal reply' }, 200, 60);
    const sent = await state(server);
    assert.deepEqual([sent.writes, sent.slots[0].op, sent.slots[0].slowest_ms, sent.slots[0].longest_wait_ms],
      [4, 'message.send', 60, 11]);
  }, 'timing-commit');
  console.log('PASS: terminal Send, Directory and Commit timings include refusals but not lost replies');
  await run(async mf => {
    const { server, call, harbour, sample } = await installation(mf);
    for (const fault of ['after CheckApproval', 'after CreateInvite', null]) {
      await server.faultAt(fault);
      await server.timingClock(start, start + 2, start + 50, start + 5);
      await harbour.timingClock(1000, 1003, 11);
      await call('harbour/invite.create', {}, undefined, fault === 'after CreateInvite' ? 500 : fault ? 503 : 200);
      if (fault) assert.deepEqual((await state(server)).slots, []);
    }
    assert.deepEqual(await sample(start + 50), [high('invite.create', 50, 11), null]);
    const { writes, approvals } = await state(server);
    assert.deepEqual([writes, approvals], [1, 3], 'one admission per call, only one completed sample');
  }, 'timing-approval');
  console.log('PASS: only a terminal approval receipt supplies the timing, including the longest gate wait');
  await run(async mf => {
    const { server, call, harbour } = await installation(mf);
    const upload = 'harbour/file.upload', download = 'harbour/file.download';
    const input = { name: 'private-name.txt', content: 'aGk=' };
    await server.faultAt('after publication');
    await call(upload, input, undefined, 503);
    assert.equal(JSON.parse(await harbour.fileCounts()).files, 1, 'a lost receipt must not replay publication');
    await server.faultAt('after confirmation');
    await call(download, { file_id: 1, inline: true }, undefined, 503);
    assert.deepEqual((await state(server)).slots, [], 'neither preliminary file plan is a completed call');
    await server.faultAt(null);
    await harbour.seedWriter();
    await held(server, 'hold get', () => call(download, { file_id: 1, inline: true },
      { authorization: 'Bearer moot_not-a-real-writer' }, 401), () => harbour.revokeWriter());
    assert.deepEqual((await state(server)).slots, [], 'a failed terminal lookup is not a handler reply');
    await call(upload, { name: input.name });
    assert.deepEqual((await state(server)).slots.map(row => row.op), ['file.upload'], 'address issuance is terminal');
  }, 'timing-file');
  for (const op of ['upload', 'download']) {
    await run(async mf => {
      const { server, call, harbour } = await installation(mf);
      const input = { name: 'private-name.txt', content: 'aGk=' };
      if (op === 'download') {
        await server.faultAt('after publication');
        await call('harbour/file.upload', input, undefined, 503);
      }
      const fields = op === 'upload' ? input : { file_id: 1, inline: true };
      const at = Date.now();
      await server.timingClock(at, at, at + 2, at + 2);
      await harbour.timingClock(1000, 1003, 11);
      await held(server, op === 'upload' ? 'hold put' : 'hold get', () => call(`harbour/file.${op}`, fields), async () => {
        assert.equal((await state(server)).writes, 0, 'no sample before the terminal turn');
        await wait(30);
      });
      const { slots, writes, calls } = await state(server);
      assert.deepEqual([writes, slots[0].op, slots[0].longest_wait_ms], [1, `file.${op}`, 11]);
      assert.ok(slots[0].slowest_ms >= 30);
      assert.equal(calls, op === 'upload' ? 2 : 4, 'one initial and one terminal Workspace call per transfer');
    }, 'timing-file-' + op);
  }
  console.log('PASS: lost file receipts leave no timing; confirmed transfers include R2 and the terminal wait once');
  await run(async mf => {
    const { server, call } = await installation(mf);
    const upload = status => call('harbour/file.upload', { name: 'same.txt', content: 'aGk=' }, undefined, status);
    const received = Date.now();
    await server.timingClock(received, received, received + 2, received + 2);
    let cleanup;
    await held(server, 'hold put', () => upload(503), async () => {
      await upload(200); // The other publication wins. The stale receipt requires a discard.
      await held(server, 'hold discard', () => server.release(), async () => {
        cleanup = Date.now();
        await wait(30);
        await call('server.set_log', { log: 'http=debug' });
      });
    });
    const { writes, slots } = await state(server);
    assert.equal(writes, 2);
    assert.ok(slots.every(row => row.slowest_ms <= cleanup - received), 'discard is not part of Workspace time');
    assert.ok(JSON.parse(await server.logState()).levels, 'the earlier receipt must not turn back the override clock');
  }, 'timing-file-discard');
  console.log('PASS: stale publication ends Workspace timing before discard but reconciles the override after cleanup');
  const peak = high('channel.show', 21, 14);
  let ringStart;
  await run(async mf => {
    const { server, call, measure, sample } = await installation(mf);
    // Even the preceding minute must be after this installation's log run starts.
    const { started_at } = JSON.parse(await server.logRun());
    const start = ringStart = (Math.floor(started_at / minute) + 2) * minute + 1000;
    await call('account.show', {});
    await call('harbour/channel.show', general, member, 404);
    await call('missing/channel.show', general, undefined, 404);
    await call('harbour/channel.show', general, { authorization: 'Bearer moot_not-a-real-token' }, 401);
    await call('harbour/channel.show', { unknown: 'not-a-real-secret' }, undefined, 400);
    await server.faultAt('after Call');
    await call('harbour/channel.show', general, undefined, 503);
    await server.faultAt(null);
    const before = await state(server);
    assert.deepEqual(before.slots, []);
    await measure(start, 0, 0, 0);
    assert.deepEqual(await sample(start), [high('channel.show', 0, 0), null]);
    await measure(start, 21, 9, 2, 'channel.show', { channel: 'private-name' }, 404);
    assert.deepEqual(await sample(start), [high('channel.show', 21, 9), null]);
    await measure(start, 19, 5, 14, 'workspace.list_actions', {});
    await measure(start, 21, 1, 1, 'client.boot', {}, 200);
    await measure(start, 3, 1, 0);
    assert.deepEqual(await sample(start), [peak, null]);
    const { slots, calls, writes } = await state(server);
    assert.equal(calls - before.calls, 5);
    assert.equal(writes, 3, 'zero, new duration and new longest wait only');
    const at = Math.floor(start / minute);
    assert.deepEqual(slots, [{ workspace_id: 1, slot: at % 60, generation: 1, minute: at, op: 'channel.show',
      slowest_ms: 21, longest_wait_ms: 14 }]);
    assert.doesNotMatch(JSON.stringify(slots), secret);
    // No injected readings for this call. Browser-supplied headers cannot set the clocks.
    await call('bikes/channel.show', general, { cookie: '__Host-moot_session=not-a-real-session-ana',
      origin: 'https://moot.example', 'x-waited-ms': '999999', 'x-received': '0' });
    const actual = (await sample(start))[1];
    assert.equal(actual.slowest_op, 'channel.show');
    assert.ok(actual.slowest_ms >= actual.longest_wait_ms && actual.slowest_ms < 999999);
  }, 'timing-ring');
  await run(async mf => {
    const { server, measure, sample } = await installation(mf, false);
    const start = ringStart;
    assert.deepEqual((await sample(start))[0], peak);
    const { started_at } = JSON.parse(await server.logRun());
    const request = await sample(started_at - 1, true); // A clock older than the trusted run cannot verify timings.
    const failed = JSON.parse(await server.takeReports()).filter(line => line.event === 'server.check_failed');
    assert.deepEqual(failed.map(line => [line.step, line.request]), [['timings', request]]);
    assert.equal((await sample(start - minute))[0], null, 'future minutes are hidden');
    assert.deepEqual((await sample(start + 59 * minute))[0], peak);
    assert.equal((await sample(start + 60 * minute))[0], null);
    for (let i = 1; i <= 60; i++) await measure(start + i * minute, i, 0, 0);
    assert.deepEqual(await sample(start + 60 * minute), [high('channel.show', 60, 0), null]);
    const full = await state(server);
    assert.deepEqual([full.slots.length, full.writes], [61, 60]); // 60 for harbour, 1 for bikes.
    await measure(start, 1000, 0, 0); // Never replace a newer minute on a clock reversal.
    assert.deepEqual((await state(server)).slots, full.slots);
    assert.equal((await sample(start))[0], null);
    await server.serverVersion('00000000-0000-4000-8000-000000000002');
    assert.deepEqual(await sample(start + 60 * minute), [null, null]);
    assert.deepEqual((await state(server)).slots, full.slots, 'a version change does not sweep workspaces');
    await server.serverVersion('00000000-0000-4000-8000-000000000001');
    assert.deepEqual(await sample(start + 60 * minute), [null, null]);
    await measure(start + 60 * minute, 2, 1, 0);
    assert.deepEqual((await sample(start + 60 * minute))[0], high('channel.show', 2, 1));
    const renewed = await state(server);
    assert.equal(renewed.slots.length, 61);
    assert.equal(renewed.slots.filter(s => s.generation === 3).length, 1);
    assert.equal((await server.remove('harbour'))[0], 200);
    assert.equal((await state(server)).slots.length, 61, 'retention is not permanent deletion');
    await server.age('harbour', 15, false);
    assert.equal(await server.runRepair(), true);
    assert.deepEqual((await state(server)).slots, full.slots.filter(s => s.workspace_id === 2));
  }, 'timing-ring');
  console.log('PASS: authenticated timings, real zero, independent maxima, high-only writes, bounded UTC ring, eviction, rollback and purge');

  await run(async mf => {
    const { server, call, harbour, measure, sample } = await installation(mf);
    await measure(start, 2, 3, 0); // Server completion went backwards.
    await measure(start, 2, -1, 0);
    await measure(start, 2, 0, -1);
    await measure(start, 2, 0, 3);
    await measure(0, 0, 0, 0); // Earlier than the trusted run.
    await server.timingClock(-1, 0, start);
    await call('harbour/channel.show', general);
    await harbour.timingClock(-1, 0);
    await call('harbour/channel.show', general);
    await server.faultAt('stale timing');
    await measure(start, 5, 0, 0);
    await server.faultAt(null);
    assert.deepEqual((await state(server)).slots, []);
    for (const fault of ['timing read', 'timing write', 'commit']) {
      await server.diagnosticFault(fault);
      await measure(start, 100, 1, 0);
      await measure(start, 100, 2, 0, 'channel.show', { channel: 'private-name' }, 404);
      assert.deepEqual((await state(server)).slots, []);
    }
    await server.diagnosticFault(null);
    await measure(start, 20, 2, 1);
    assert.deepEqual(await sample(start), [high('channel.show', 20, 2), null]);
    await server.diagnosticFault('timing read');
    await sample(start, true);
    await server.diagnosticFault(null);
    for (const op of ['not-a-real-secret', 'server.check']) {
      await server.corruptTiming(op);
      await sample(start, true);
      await measure(start, 40, 4, 2); // Corruption cannot mask a completed handler.
    }
  }, 'timing-faults');
  console.log('PASS: no sample across invalid clocks, stale runs and failed commits; corrupt timings fail closed without masking operations');
}
