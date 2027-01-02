// Real Server sessions and Workspace subscriptions. No external push service.
import assert from 'node:assert/strict';
import { createECDH } from 'node:crypto';
import { setTimeout as wait } from 'node:timers/promises';
import { fixture } from './check-routing.mjs';

const origin = 'https://moot.example';
const session = name => ({ origin, cookie: `__Host-moot_session=not-a-real-session-${name}` });
const ana = session('ana'), ben = session('ben');
const day = 86_400_000;
const key = createECDH('prime256v1');
key.setPrivateKey(Buffer.alloc(32, 7));
export const browser = (id, salt = 9) => ({ endpoint: `https://fcm.googleapis.com/${id}`,
  p256dh: key.getPublicKey().toString('base64url'), auth: Buffer.alloc(16, salt).toString('base64url') });

async function open(mf, now) {
  const { call, team, create, server } = await fixture(mf);
  await server.setClock(now);
  const refresh = async (input, who = ben, expected = 200, address = 'harbour') => {
    const value = await call(`${address}/push.keep`, input, who, expected);
    if (expected === 200) assert.deepEqual(value, {});
    return value.error;
  };
  return { call, team, create, server, refresh, ws: team(1), state: async () => JSON.parse(await server.expiryState()) };
}

async function bootstrapEvents(run) {
  const now = Date.now() + day, due = now + 2 * day;
  await run(async (_, mf) => {
    const { server, create, team } = await open(mf, now);
    await server.seed();
    for (const address of ['quiet', 'earlier', 'retry']) await create(address);
    await server.pushRun(now + 60_000);
    for (const id of [1, 2, 3]) await team(id).beforeExpiry(due - 30 * day);
    await team(2).armHooks(now + day);
    await server.beforeWatch();
  }, 'event-upgrade');
  await run(async (_, mf) => {
    const { server, ws, state, team } = await open(mf, now);
    for (const id of [1, 2, 3]) await team(id).changeHook('disable');
    assert.equal((await ws.eventState()).alarm, null);
    await server.pushRun(now);
    assert.equal((await ws.eventState()).alarm, due, 'first upgrade scan schedules retained events without another write');
    await server.pushRun(now + 100);
    assert.equal((await team(2).eventState()).alarm, now + day, 'preserve an earlier alarm');
    await team(3).alarmFault('fail');
    await server.pushRun(now + 200);
    assert.equal((await state()).work[0].after_id, 0, 'unconfirmed bootstrap is retried');
    assert.equal((await state()).alarm, now + 60_200);
    await team(3).alarmFault(null);
    await server.pushRun(now + 60_200);
    assert.equal((await team(3).eventState()).alarm, due);
    assert.equal((await state()).alarm, await server.accessWake());
    assert.equal((await ws.eventState()).count, 5);
    await ws.runHooks(due);
    const done = await ws.eventState();
    assert.deepEqual([done.first, done.count, done.alarm], [5, 1, null]);
    console.log('PASS: upgrade of quiet workspaces schedules event expiry, retries failed bootstrap and stops at one event');
  }, 'event-upgrade');
}

async function purgeWatches(run) {
  let now = Date.now() + day;
  await run(async (_, mf) => {
    const { server, ws, create, state, refresh } = await open(mf, now);
    await server.seed();
    await create('harbour');
    for (let i = 0; i < 65; i++) {
      await server.signIn(11, `device-${i}`, now);
      await refresh(browser(i), session(`device-${i}`));
    }
    assert.equal((await state()).watches, 65);
    assert.equal((await server.remove('harbour'))[0], 200);
    await server.age('harbour', 15, false);
    await server.faultAt('after Forget');
    await server.pushRun(now += 60_000);
    assert.equal((await server.info('harbour')).purging, 1);
    assert.equal((await state()).watches, 65);
    await server.faultAt(null);
    await server.pushRun(now += 60_000);
    assert.equal(await server.info('harbour'), undefined);
    assert.equal(await ws.state(), null);
    assert.equal((await state()).alarm, now + 100, 'final purge brings the session watches forward');
    await server.pushRun(now += 100);
    assert.equal((await state()).watches, 33);
    assert.equal((await state()).checked, undefined, 'no cleanup RPC after purge');
  }, 'purge');
  await run(async (_, mf) => {
    const { server, ws, state } = await open(mf, now);
    for (const remaining of [1, 0]) {
      assert.equal((await state()).alarm, now + 100);
      await server.pushRun(now += 100);
      assert.equal((await state()).watches, remaining);
      assert.equal((await state()).checked, undefined);
    }
    assert.equal(await ws.state(), null);
    assert.deepEqual([(await state()).work, (await state()).alarm], [[], await server.accessWake()]);
    console.log('PASS: final purge drains 65 watches in bounded Server-only pages across restart then stops');
  }, 'purge');
}

async function approvals(run) {
  await run(async (_, mf) => {
    const { call, create, server, ws, state, refresh } = await open(mf, Date.now() + day);
    await server.seed();
    await create('harbour');
    await create('boats');
    const other = session('other');
    const device = await server.signIn(11, 'other', Date.now());
    const path = 'harbour/push.subscribe';
    const phone = browser('approval');
    const ask = async (who = ana, approving = other) => {
      const { error } = await call(path, {}, who, 403);
      assert.equal(error.code, 'needs_person');
      const page = { secret: new URL(error.open_url).hash.slice(1) };
      const show = () => call('allow.show', page, approving);
      const shown = await show();
      assert.deepEqual([shown.operation, shown.asked_how, shown.prove, shown.start, shown.needs_passkey],
        ['push.subscribe', who.authorization ? 'http' : 'web', null, null, false]);
      assert.deepEqual(shown.lines, ['To the browser in which you say yes.']);
      assert.ok(!JSON.stringify(shown).includes(error.question));
      const press = allow => call('allow.answer', { ...page, allow }, approving);
      assert.equal((await press(true)).outcome, 'go');
      assert.equal((await show()).outcome, 'go');
      const poll = status => call(path, { question: error.question }, who, status);
      assert.equal((await poll(403)).error.code, 'needs_person');
      return { poll, page, press, expires: error.expires_at, input: { ...phone, ...page } };
    };
    // Even an account with a passkey needs no extra proof for this browser step.
    await server.providerPasskey('moot.example', 11);
    const q = await ask();
    await refresh(q.input, ana, 410);
    await refresh(q.input, other, 410, 'boats');
    await refresh(q.input, ben, 404);
    await refresh({ ...q.input, auth: 'bad' }, other, 400);
    assert.equal((await state()).watches, 0);
    await wait(5); // The claim's ten minutes must outlive the original question.
    await server.faultAt('late refresh receipt', q.expires + 1);
    await refresh(q.input, other);
    await server.faultAt(null);
    assert.equal(await server.memoryUntil(), q.expires + 1 + 600_000);
    await refresh(q.input, other, 410);
    assert.deepEqual(await q.poll(200), {});
    const cancelled = await ask();
    assert.equal((await cancelled.press(false)).outcome, 'no');
    await refresh(cancelled.input, other, 410);
    assert.equal((await cancelled.poll(403)).error.code, 'forbidden');
    await ws.changeRoleFixture('demote actor');
    assert.deepEqual(await q.poll(200), {});
    assert.equal((await cancelled.poll(403)).error.code, 'forbidden');
    await ws.changeRoleFixture('restore owner');
    assert.deepEqual(await ws.subscriptions(), [[1, device, 0, phone.endpoint]]);
    const refused = await ask();
    await server.faultAt('opt-out during refresh');
    await refresh(refused.input, other, 410);
    await server.faultAt(null);
    assert.equal((await refused.poll(403)).error.code, 'needs_person');
    await ws.changePush('renew');
    await refresh(refused.input, other);
    assert.deepEqual(await refused.poll(200), {});
    await call('harbour/push.unsubscribe', {});
    const blocked = await ask();
    await refresh(blocked.input, other, 410);
    assert.equal((await blocked.poll(403)).error.code, 'needs_person');
    await blocked.press(false);
    const manage = { authorization: 'Bearer moot_not-a-real-subscribe' };
    const token_id = await ws.token('moot_not-a-real-subscribe', 'manage');
    const ended = await ask(manage);
    await call('harbour/token.revoke', { token_id, sure: true });
    await refresh({ ...ended.input, auth: browser('approval', 8).auth }, other, 410);
    const uncertain = await ask();
    await server.faultAt('lost refresh');
    const fresh = { ...uncertain.input, auth: browser('approval', 7).auth };
    await refresh(fresh, other, 503);
    await server.faultAt(null);
    await refresh(fresh, other, 410);
    assert.equal((await uncertain.poll(500)).error.code, 'internal');
    const pending = await ask();
    await server.faultAt('before arm');
    await call('auth.logout', {}, ana, 503);
    await server.faultAt(null);
    await call('account.show', {}, ana);
    await call('auth.logout', {}, ana);
    await refresh(pending.input, other, 410);
    const waiting = await ask(other, other);
    await server.failCommit('after');
    await call('auth.logout', {}, other, 500);
    await waiting.poll(401);
    assert.ok((await state()).alarm <= Date.now() + day + 100);
    await server.pushRun(Date.now() + day + 100);
    assert.deepEqual(await ws.subscriptions(), []);
    console.log('PASS: real browser approval, original session and token, exact proving browser, opt-out, cancellation, lost receipt and sign-out');
  }, 'approvals');
}

async function refreshFences(run) {
  for (const change of ['replace', 'unsubscribe', 'logout']) {
    await run(async (_, mf) => {
      const start = Date.now() + 60_000;
      const { call, create, server, ws, state, refresh } = await open(mf, start);
      await server.seed();
      await create('harbour');
      await server.pushRun(start + 60_000);
      const phone = browser('delayed');
      if (change === 'unsubscribe') await refresh(browser('delayed', 7), ana);
      await server.at(start);
      await server.faultAt('defer refresh commit');
      await refresh(phone, ana, 503);
      await server.at(start + 2010);
      if (change === 'replace') {
        await server.signIn(11, 'other', start);
        await refresh(phone, session('other'));
      } else if (change === 'unsubscribe') {
        await call('harbour/push.unsubscribe', {});
      } else {
        await call('auth.logout', {});
        await server.pushRun(start + 60_100);
        assert.equal((await state()).watches, 0);
      }
      const before = await ws.subscriptions();
      // Workspace would still accept the original deadline. Only ordering protects the newer change.
      await ws.freezeAdmission(start + 1990);
      const accepted = await server.releaseRefresh();
      await ws.freezeAdmission(null);
      await server.at(null);
      assert.equal(accepted, false, change);
      assert.deepEqual(await ws.subscriptions(), before, change);
    }, `delayed-${change}`);
  }
  console.log('PASS: an old keep cannot undo a later refresh, unsubscribe or cleanup under clock skew');
}

async function refreshAccounting(run) {
  await run(async (_, mf) => {
    const { server, create, ws, refresh } = await open(mf, Date.now() + 60_000);
    await server.seed();
    await create('harbour');
    const token = 'moot_not-a-real-refresh';
    const id = await ws.token(token, 'manage');
    const who = { authorization: 'Bearer ' + token };
    const phone = browser('charge');
    await ws.primeAllowance('token', id, 30_000);
    await refresh(phone, who, 429);
    const debt = await ws.primeAllowance('token', id, 5_000);
    await refresh(phone, who, 403);
    assert.equal((await ws.tokenAllowances(id, false)).token - debt, 50);
    assert.equal(JSON.parse(await ws.calls(1)).tokens[id].each.reduce((a, b) => a + b), 1);
    const { session } = await server.allowances(true);
    await refresh(phone, ana);
    assert.equal((await server.allowances(false)).session - session, 50);
    console.log('PASS: ordinary accounting for a refused refresh token and one session charge across both handoffs');

    await server.healthMode();
    await server.diagnosticFault(null);
    const start = Date.now() + 1000;
    for (const fault of ['lost refresh', null]) {
      await server.faultAt(fault);
      await server.timingClock(start, start + 2, start + 50, start + 5);
      await ws.timingClock(1000, 1003, 11);
      await refresh(phone, ana, fault ? 503 : 200);
      const { writes, slots } = JSON.parse(await server.timingState());
      assert.equal(writes, fault ? 0 : 1);
      if (!fault) assert.deepEqual(slots.map(r => [r.op, r.slowest_ms, r.longest_wait_ms]), [['push.keep', 50, 11]]);
    }
    console.log('PASS: one refresh timing across both turns, none after a lost commit reply');
  }, 'accounting');
}

async function endingSessions(run) {
  for (const reason of ['auth.revoke_session', 'passkey.delete', 'provider.disconnect', 'auth.use_link', 'expiry']) {
    await run(async (_, mf) => {
      const now = Date.now() + 60_000;
      const { call, create, server, ws, state, refresh } = await open(mf, now);
      await server.seed();
      await create('harbour');
      const older = session('other');
      const session_id = await server.signIn(11, 'other', Date.now() - day);
      await refresh(browser('earlier'), older);
      await refresh(browser('this'), ana);
      await server.pushRun(now + 60_000);
      const before = await ws.subscriptions();
      assert.equal(before.length, 2);
      const input = {};
      if (reason === 'auth.revoke_session') input.session_id = session_id;
      if (reason === 'provider.disconnect') {
        await server.connectProvider();
        await server.providerPasskey();
      }
      if (reason === 'passkey.delete') {
        await server.providerPasskey();
        await server.providerPasskey('elsewhere.example');
        input.passkey_id = (await call('passkey.list', {})).items.find(key => !key.works_here).id;
      }
      if (reason === 'auth.use_link') {
        for (let i = 0; i < 48; i++) await server.signIn(11, `newer-${i}`, Date.now());
        input.token = new URL((await call('account.sign_in_link', {})).url).hash.slice(1);
      }
      if (reason === 'expiry') {
        // Both watched sessions reach their old deadline. Only one was extended.
        const due = await server.accessWake();
        await server.renew(1, 'ana', due);
        await server.pushRun(now + 91 * day);
      } else {
        await server.renew(session_id, 'other', Date.now() - day);
        const who = reason === 'auth.use_link' ? { origin } : ana;
        await server.faultAt('before arm');
        await call(reason, input, who, 503);
        await server.faultAt(null);
        assert.ok(await server.usedSession(session_id));
        await call(reason, input, who);
        assert.ok((await state()).alarm <= now + 60_100);
        await server.pushRun(now + 60_100);
      }
      await call('account.show', {}, older, 401);
      assert.deepEqual(await ws.subscriptions(), before.filter(([, session]) => session === 1));
    }, reason);
  }
  console.log('PASS: revoke, delete passkey, disconnect, 51st session and access alarm clean only ended subscriptions');
}

export async function pushRefresh(run) {
  await refreshFences(run);
  await refreshAccounting(run);
  await approvals(run);
  await endingSessions(run);
  await bootstrapEvents(run);
  await purgeWatches(run);
  let now = Date.now() + day;
  const phone = browser('phone'), desk = browser('desk');
  await run(async (_, mf) => {
    const { call, create, ws, server, refresh, state } = await open(mf, now);
    await server.seed();
    await create('harbour');
    await ws.seed();
    await call('invite.join', { url: `${origin}/harbour/invite#not-a-real-invite` }, ben);
    await ws.seedMcpMember();
    await server.pushRun(now += 60_000);
    assert.equal((await state()).alarm, await server.accessWake());
    const original = await ws.state();
    await server.faultAt('refresh alarm');
    await refresh(phone, {}, 401);
    await refresh(phone, { cookie: ben.cookie }, 403);
    await refresh(phone, { ...ben, origin: 'https://other.example' }, 403);
    await refresh(phone, { ...ben, authorization: 'Bearer moot_not-a-real-bad-token' }, 401);
    const refusal = await refresh(phone, { ...ben, authorization: 'Bearer moot_not-a-real-member' }, 403);
    assert.equal(refusal.message, 'Only a browser can do this.');
    await refresh(phone, session('cal'), 404);
    await refresh(phone, ben, 404, 'missing');
    await refresh({ ...phone, secret: 'not-a-real-question' }, ben, 410);
    for (const [field, value] of [['auth', 'bad'], ['p256dh', 'bad'], ['endpoint', 'https://fcm.googleapis.com.example'],
      ['endpoint', 'http://fcm.googleapis.com/'], ['session_id', 1], ['user_id', 1], ['commit', true]]) {
      assert.equal((await refresh({ ...phone, [field]: value }, ben, 400)).field, field);
    }
    await refresh(phone, ben, 503);
    assert.equal((await state()).watches, 0);
    assert.deepEqual(await ws.subscriptions(), []);
    await server.faultAt('replan refresh');
    await refresh(phone);
    assert.equal((await state()).alarm, now + 60_000);
    await server.faultAt(null);
    await server.pushRun(now += 60_000);
    assert.equal((await state()).watches, 1);
    assert.equal((await state()).alarm, Math.min((await state()).next, await server.accessWake()));
    assert.deepEqual(await ws.subscriptions(), [[2, 2, 0, phone.endpoint]]);
    await ws.changePush('rollback refresh');
    await refresh(phone, ana, 500);
    assert.deepEqual(await ws.subscriptions(), [[2, 2, 0, phone.endpoint]]);
    await ws.changePush('allow');
    await refresh(phone, ana);
    assert.deepEqual(await ws.subscriptions(), [[1, 1, 0, phone.endpoint]]);
    await refresh(phone);
    await call('harbour/push.unsubscribe', {}, ben);
    assert.equal((await refresh(phone, ben, 410)).message, 'Notifications were turned off on all your devices.');
    await refresh(browser('phone', 10));
    await server.faultAt('lost refresh');
    await refresh(desk, ben, 503);
    await server.faultAt(null);
    assert.equal((await ws.subscriptions()).length, 2);
    for (let i = 0; i < 20; i++) await refresh(browser(i));
    assert.deepEqual(await ws.subscriptions(), Array.from({ length: 20 }, (_, i) => [2, 2, 0, browser(i).endpoint]));
    assert.equal(await ws.state(), original);
    await server.healthMode();
    await refresh(browser(20));
    const none = (await call('server.check', {})).pushes.find(p => p.service === 'none');
    assert.deepEqual(none.skipped, [{ reason: 'too_many', count: 1 }]);
    console.log('PASS: HTTP browser-only refresh, real validation, endpoint transfer, opt-out, 20 browser cap, rollback and lost replies');
  });
  await run(async (_, mf) => {
    const { call, create, server, ws, state, refresh } = await open(mf, now);
    await server.seed();
    await create('harbour');
    await refresh(phone, ana);
    await refresh(desk, ana);
    await call('harbour/push.unsubscribe', {}, ana);
    await server.pushRun(now += 60_000);
    const other = session('other');
    const old = Date.now() - day;
    await server.renew(1, 'ana', old);
    const replacement = await server.signIn(11, 'other', old);
    await server.faultAt('refresh alarm');
    const before = await state();
    await refresh(phone, other, 404, 'missing');
    await refresh({ ...phone, session_id: 1 }, other, 400);
    await refresh(phone, { cookie: other.cookie }, 403);
    assert.equal(await server.usedSession(replacement), old, 'no touch before admission');
    assert.equal((await refresh(phone, other, 410)).code, 'gone', 'the original session is still live');
    assert.ok(await server.usedSession(replacement) > old, 'touch the requesting session on a live opt-out');
    assert.equal(await server.usedSession(1), old, 'do not touch the opt-out owner');
    for (const [invalid, status] of [[{ auth: 'bad' }, 400], [{ secret: 'not-a-real-question' }, 410]]) {
      await server.renew(replacement, 'other', old);
      await refresh({ ...phone, ...invalid }, other, status);
      assert.ok(await server.usedSession(replacement) > old, 'touch on admitted validation errors');
    }
    const recent = Date.now() - 60_000;
    await server.renew(replacement, 'other', recent);
    await refresh(phone, other, 410);
    assert.equal(await server.usedSession(replacement), recent, 'at most once an hour');
    assert.deepEqual(await state(), before, 'no alarm or watch for refusals');
    await server.renew(replacement, 'other', old);
    await server.faultAt('expire refresh');
    await refresh(phone, other, 410);
    assert.ok(await server.usedSession(replacement) <= Date.now() - 90 * day, 'do not revive an expired session');
    await refresh(phone, other, 401);
    await server.renew(replacement, 'other', now);
    await server.faultAt(null);
    const off = [[1, 1, 1, phone.endpoint], [1, 1, 1, desk.endpoint]];
    assert.deepEqual(await ws.subscriptions(), off);
    await server.retire(1);
    await refresh(phone, other); // The original tombstone is still in Workspace.
    const replaced = [1, replacement, 0, phone.endpoint];
    assert.deepEqual(await ws.subscriptions(), [off[1], replaced]);
    await server.faultAt('before expiry 1');
    await server.pushRun(now += 100);
    const retry = now + 60_000;
    assert.equal((await state()).alarm, retry);
    await server.faultAt(null);
    await ws.changePush('rollback refresh');
    await refresh(desk, other, 500);
    assert.deepEqual(await ws.subscriptions(), [off[1], replaced], 'a failed keep rolls back removal of the off row');
    await ws.changePush('allow');
    await refresh(desk, other);
    const active = [replaced, [1, replacement, 0, desk.endpoint]];
    assert.deepEqual(await ws.subscriptions(), active);
    assert.equal((await state()).alarm, retry);
    await server.pushRun(now = retry);
    assert.deepEqual(await ws.subscriptions(), active, 'retirement cannot delete either replacement');
    assert.equal((await state()).watches, 1);
    await call('harbour/push.unsubscribe', {}, other);
    await server.renew(replacement, 'other', Date.now() - 90 * day);
    const latest = await server.signIn(11, 'ana', now);
    await refresh(phone, ana); // Expired but still present in sessions.
    assert.deepEqual((await ws.subscriptions()).at(-1), [1, latest, 0, phone.endpoint]);
    // Same row id, endpoint and keys, but a new opt-out during the handoff.
    await server.faultAt('move opt-out');
    await refresh(desk, ana, 410);
    assert.deepEqual((await ws.subscriptions())[0], [1, latest, 1, desk.endpoint]);
    console.log('PASS: live opt-out, signed-out and expired replacements before cleanup, rollback and delayed retirement');
  }, 'off');
  let retry, newSession;
  await run(async (_, mf) => {
    const { call, create, team, ws, server, refresh, state } = await open(mf, now);
    await create('bikes');
    await refresh(desk, ana, 200, 'bikes');
    await refresh(desk, ana);
    await server.pushRun(now += 60_000);
    const before = await state();
    await server.retire(1, true);
    assert.deepEqual(await state(), before);
    await server.renew(1, 'ana', now);
    assert.deepEqual(await state(), before, 'rotation and extension are not revocation');
    await server.retire(1);
    assert.equal((await state()).alarm, now + 100);
    await server.faultAt('before expiry 1');
    await server.pushRun(now += 100);
    retry = now + 60_000;
    assert.equal((await state()).work[0].retry, retry);
    assert.equal((await state()).alarm, now + 100);
    await server.pushRun(now += 100);
    assert.equal((await state()).checked, '2');
    assert.deepEqual(await team(2).subscriptions(), []);
    assert.equal((await state()).alarm, retry);
    await server.faultAt(null);
    await ws.changePush('rollback expiry');
    await server.pushRun(now = retry);
    assert.equal((await ws.subscriptions()).length, 21);
    assert.equal((await state()).alarm, retry += 60_000);
    await ws.changePush('allow');
    await server.faultAt('lost expiry');
    await server.pushRun(now = retry);
    assert.equal((await ws.subscriptions()).length, 20);
    assert.equal((await state()).alarm, retry += 60_000);
    newSession = await server.signIn(11, 'ana', now);
    assert.ok(newSession > 3, 'a retired session id must never be reused');
    await refresh(desk, ana);
    assert.equal((await state()).alarm, retry);
    await call('harbour/push.unsubscribe', {}, ben);
    console.log('PASS: DELETE-only retirement, rollback, one unavailable workspace cannot starve the next, stale cleanup after a lost reply');
  });
  await run(async (_, mf) => {
    const { ws, server, refresh, state } = await open(mf, now);
    await server.pushRun(now = retry - 1);
    assert.equal((await state()).checked, undefined);
    await server.pushRun(now = retry);
    assert.equal((await state()).watches, 2);
    assert.deepEqual((await ws.subscriptions()).at(-1), [1, newSession, 0, desk.endpoint]);
    const first = (await state()).next;
    await server.renew(2, 'ben', now + day);
    await server.pushRun(now = first);
    assert.equal((await state()).alarm, retry - 60_000 + 90 * day);
    assert.equal((await ws.subscriptions()).length, 21, 'extension preserves active and off');
    const active = (await state()).next;
    await server.pushRun(now = active - 1);
    assert.equal((await ws.subscriptions()).length, 21);
    await server.pushRun(now = active);
    assert.equal((await ws.subscriptions()).length, 20);
    const off = (await state()).next;
    await server.pushRun(now = off - 1);
    assert.equal((await ws.subscriptions()).length, 20);
    await server.pushRun(now = off);
    assert.deepEqual(await ws.subscriptions(), []);
    assert.deepEqual([(await state()).watches, (await state()).alarm], [0, await server.accessWake()]);
    await server.signIn(12, 'return', now);
    await refresh(browser(0), session('return'));
    console.log('PASS: restart preserves retry, keeps a replacement and honors exact 90-day extension and active/off expiry without sends');
  });

  // A cold HTTP call also discovers the hourly directory heartbeat. Stay inside that hour.
  now = Date.now() + 60_000;
  const size = 1025;
  await run(async (_, mf) => {
    const { server, ws, create } = await open(mf, now);
    await server.seed();
    await create('harbour');
    await ws.oldSubscriptions(size);
    await server.pushRun(now += 60_000);
    await server.largeDirectory(2000);
    await server.beforeWatch();
  }, 'upgrade');
  await run(async (_, mf) => {
    const { server, ws, state } = await open(mf, now);
    const cold = await state();
    assert.equal(cold.work.length, 1, 'closed workspaces need no scan');
    // It rings after 100 ms. On a slow machine that can be before we look.
    assert.ok(await server.alarmTries() || (cold.alarm && cold.alarm < now), 'cold upgrade armed');
    await server.faultAt('lost expiry');
    await server.pushRun(now);
    assert.equal((await state()).work[0].after_id, 0);
    assert.equal((await state()).alarm, now + 60_000);
    await server.faultAt(null);
    await ws.expiryCase('measure');
    await server.measureExpiry();
    await server.pushRun(now += 60_000);
    const { work, watches, alarm } = await state();
    assert.equal(work[0].after_id, 32);
    assert.equal(work[0].through_id, size);
    assert.equal(watches, 1);
    assert.equal(alarm, now + 100);
    assert.ok((await ws.eventState()).read < 60);
    assert.ok(await server.pushExpiryReads() < 300);
  }, 'upgrade');
  await run(async (_, mf) => {
    const { server, ws, state, refresh } = await open(mf, now);
    assert.equal((await state()).work[0].after_id, 32);
    await refresh(desk, ana);
    for (let cursor = 64; cursor < size; cursor += 32) {
      await server.pushRun(now += 100);
      assert.equal((await state()).work[0].after_id, cursor);
    }
    await server.pushRun(now += 100);
    assert.equal((await state()).work[0].after_id, null);
    assert.equal((await state()).watches, size - 65 + 2);
    const sought = await server.retire(1, true);
    assert.ok(sought < 50, `DELETE trigger read ${sought} rows with a full backlog`);
    // Even an inconsistent import with 65 subscriptions on the same ended session
    // must not turn a 32-session check into an unbounded deletion.
    let peak = 0;
    for (let i = 0; i < Math.ceil(size / 32); i++) {
      await ws.expiryCase('measure');
      await server.measureExpiry();
      await server.pushRun(now += 100);
      const reads = await server.pushExpiryReads();
      const remote = (await ws.eventState()).read;
      peak = Math.max(peak, reads, remote);
      assert.ok(reads < 500 && remote < 500, `${reads} Server, ${remote} Workspace rows read`);
      assert.equal(JSON.parse(await ws.pushRows()).browsers, 1 + Math.max(0, size - 32 * (i + 1)));
    }
    assert.equal((await state()).watches, 1);
    assert.deepEqual(await ws.subscriptions(), [[1, 1, 0, desk.endpoint]]);
    const reads = await server.retire(1);
    assert.ok(reads < 50, `DELETE trigger read ${reads} rows`);
    await server.pushRun(now += 100);
    assert.equal((await state()).alarm, Math.min(await server.repairWake(), await server.accessWake()));
    console.log(`PASS: bounded 32-row bootstrap and active/off deletion across restart, ${size} subscriptions, 2000 closed workspaces (peak ${peak} rows read)`);
  }, 'upgrade');

  now = Date.now() + 60_000;
  await run(async (_, mf) => {
    const { call, create, server, ws, state, refresh } = await open(mf, now);
    await server.seed();
    await create('harbour');
    await ws.seed();
    await call('invite.join', { url: `${origin}/harbour/invite#not-a-real-invite` }, ben);
    await server.faultAt('rotate');
    await refresh(desk, ben, 401);
    assert.equal((await state()).watches, 0);
    await server.faultAt(null);
    const reader = session('new');
    await refresh(phone, reader);
    await call('harbour/push.unsubscribe', {}, reader);
    await refresh(desk, reader);
    assert.equal(await server.repairWake(), now + 60_000, 'preserved directory wake');
    assert.equal((await state()).alarm, Math.min(now + 60_000, await server.accessWake()));
    await server.pushRun(now += 60_000);
    await server.enablePush(now);
    await server.pushMessage('harbour', 'before');
    assert.equal(JSON.parse(await ws.pushRows()).rows.length, 1);
    await refresh(desk, reader);
    assert.equal(JSON.parse(await ws.pushRows()).rows.length, 0, 'old revision cancelled');
    await server.pushMessage('harbour', 'again');
    await server.retire(2);
    assert.equal((await state()).alarm, now + 100);
    await server.pushRun(now += 100);
    assert.equal(JSON.parse(await ws.pushRows()).rows.length, 0);
    assert.deepEqual(await ws.subscriptions(), []);
    const delivery = JSON.parse(await server.pushState());
    assert.deepEqual([delivery.sent, delivery.takes, delivery.alarm], [[], 0, await server.accessWake()]);
    const returning = await server.signIn(12, 'ben', now);
    await refresh(phone);
    await call('harbour/push.unsubscribe', {}, ben);
    await refresh(desk);
    assert.equal((await server.remove('harbour'))[0], 200);
    await server.retire(returning);
    await server.pushRun(now += 60_000);
    assert.equal((await ws.subscriptions()).length, 2);
    await call('workspace.restore', { address: 'harbour' });
    assert.equal((await state()).alarm, now + 100);
    await server.pushRun(now += 100);
    assert.equal((await state()).work[0].after_id, null);
    await ws.generation(1);
    await server.pushRun(now += 100);
    assert.equal((await ws.subscriptions()).length, 2, 'stale generation is never a successful cleanup');
    assert.equal((await state()).work[0].retry, now + 60_000);
    await ws.generation(2);
    await server.pushRun(now += 60_000);
    assert.deepEqual(await ws.subscriptions(), []);
    assert.equal((await state()).alarm, await server.accessWake());
    assert.ok(await server.signIn(12, 'ben', now) > returning, 'even the highest retired id is not reused');
    await server.faultAt('deactivate');
    await refresh(phone, ben, 404);
    assert.deepEqual(await ws.subscriptions(), []);
    console.log('PASS: recheck the original cookie and membership, co-wake, queue cascade, closure, restore, stale generation and retry');
  }, 'lifecycle');
  await run(async (_, mf) => {
    const { server, create, team, state, refresh } = await open(mf, now);
    await server.seed();
    const count = 32;
    for (let i = 1; i <= count; i++) {
      if (i % 10 === 1) await server.expireRequests();
      await create(`place-${i}`);
      await refresh(browser(i), ana, 200, `place-${i}`);
    }
    await server.expireRequests(); // Test the directory cap independently of the maker's allowance.
    await create('one-too-many', 409);
    await server.largeDirectory(2000);
    const repair = (await state()).alarm;
    await server.setClock(now = repair - 150);
    const rows = await server.retire(1);
    assert.ok(rows < 100, `retirement read ${rows} rows`);
    assert.equal((await state()).work.filter(w => w.due === 0).length, count);
    assert.equal(await server.interruptExpiry(now += 100), true);
    assert.equal((await state()).alarm, repair, 'interrupted cleanup preserves a directory wake 50 ms away');
    assert.equal((await state()).watches, count - 1);
    for (let i = 1; i < count; i++) await server.pushRun(now += 100);
    assert.equal((await state()).watches, 0);
    assert.deepEqual(await team(count).subscriptions(), []);
    console.log('PASS: all 32 open workspaces retire, earlier repair wake survives interrupted cleanup');
  }, 'many workspaces');
  for (const job of ['two-due', 'first-fails', 'co-due']) {
    const delivery = job === 'co-due';
    await run(async (_, mf) => {
      const { server, ws, team, create, call, state, refresh } = await open(mf, now);
      await server.seed();
      await create('harbour');
      await refresh(phone, ana);
      if (delivery) {
        await ws.seed();
        await call('invite.join', { url: `${origin}/harbour/invite#not-a-real-invite` }, ben);
        await refresh(desk);
        await server.enablePush(now);
      } else {
        await create('boats');
        await refresh(phone, ana, 200, 'boats');
      }
      await server.pushRun(now += 60_000); // No intervening directory wake.
      if (delivery) await server.pushMessage('harbour', 'co-due');
      await server.retire(1);
      if (job === 'first-fails') await server.faultAt('before expiry 1');
      assert.equal(await server.interruptExpiry(now += 100), true);
      assert.equal((await state()).checked, '1');
      assert.equal((await state()).alarm, now + 100, delivery ? 'co-due delivery' : 'second due workspace');
      await server.pushRun(now += 100);
      if (delivery) {
        assert.equal(JSON.parse(await server.pushState()).sent.length, 1);
        assert.equal(JSON.parse(await ws.pushRows()).rows.length, 0);
      } else {
        assert.deepEqual(await team(2).subscriptions(), []);
        if (job === 'first-fails') {
          const retry = now - 100 + 60_000;
          assert.equal((await state()).alarm, retry);
          await server.faultAt(null);
          await server.pushRun(now = retry);
          assert.deepEqual(await ws.subscriptions(), []);
        }
        assert.equal((await state()).alarm, await server.accessWake());
      }
    }, job);
  }
  console.log('PASS: interrupted cleanup keeps the short wake for a second due workspace and co-due delivery');
  await run(async (_, mf) => {
    const { server, ws, create, state, refresh } = await open(mf, Date.now());
    await server.seed();
    await create('harbour');
    // Deliver the repair ahead of time. Backdating its guard races a real alarm during setup.
    const repair = await server.repairWake();
    assert.ok(repair > Date.now());
    await server.pushRun(repair);
    await server.setClock(Date.now());
    await refresh(phone, ana);
    await server.pushRun(Date.now()); // Early delivery must not copy cleanup into the heartbeat.
    await server.retire(1);
    const stop = Date.now() + 5000;
    while ((await state()).watches && Date.now() < stop) await wait(25);
    assert.deepEqual(await ws.subscriptions(), []);
    assert.equal((await state()).alarm, await server.accessWake());
    console.log('PASS: automatic Server alarm cleans a signed-out browser with no sender, then stops');
  }, 'automatic');
}
