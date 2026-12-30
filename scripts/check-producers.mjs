// A private Server sink, separate from the entry's single HTTP outcome.
import assert from 'node:assert/strict';
import { fixture } from './check-routing.mjs';
import { alarm, counts, state } from './check-report.mjs';

const site = 'https://moot.example';
const session = name => ({ origin: site, cookie: `__Host-moot_session=not-a-real-session-${name}` });
const token = name => ({ authorization: `Bearer moot_${name}` });
const admin = session('ana'), member = session('ben');
const manager = { ...token('server_not-a-real-manager'), 'user-agent': 'moot/cli' };
const reader = token('server_not-a-real-token'), workspace = token('not-a-real-token');
const wrong = token('not-a-real-secret');
const channel = { channel: 'general' };
const secret = /not-a-real|__Host|192\.0\.2|private-name|harbour|diagnostic_|UPDATE |SELECT /;
const take = async server => {
  const lines = JSON.parse(await server.takeReports());
  assert.doesNotMatch(JSON.stringify(lines), secret);
  return lines;
};

async function installation(mf, seed = true) {
  const { server, call, team, create } = await fixture(mf);
  if (seed) await server.seed();
  async function send(op, status = 200, who = admin, input = {}) {
    const path = op.replace(/([^/]+)$/, 'api/v1/$1');
    const response = await mf.dispatchFetch(`${site}/${path}?not-a-real-secret`, { method: 'POST',
      headers: { 'content-type': 'application/json', 'cf-connecting-ip': '192.0.2.77', 'x-request-id': '00000000',
        'x-producers': '1', 'x-workspace': '44', 'x-user': '55', ...who }, body: JSON.stringify(input) });
    const body = await response.json(), number = response.headers.get('x-request-id');
    assert.equal(response.status, status, JSON.stringify(body));
    assert.notEqual(number, '00000000');
    if (status !== 200) assert.equal(body.error.request, number);
    assert.doesNotMatch(JSON.stringify(body), /db\.not_noted|action\.done|auth\.bad_key|not-a-real/);
    const lines = await take(server);
    for (const line of lines) {
      assert.equal(line.request, number);
      assert.equal(line.op, op.split('/').at(-1));
      assert.equal(new Date(line.time).toISOString(), line.time);
    }
    return { body, number, lines };
  }
  const list = async () => (await call('server.list_problems', {})).items;
  return { server, team, create, send, list };
}

export async function producers(run) {
  await run(async mf => {
    const { server, create, send, list } = await installation(mf);
    await server.producerMode('info');
    const input = { name: 'private-name', address: 'harbour' };
    await server.faultAt('reenter');
    const made = await send('workspace.create', 200, manager, input);
    assert.equal(await server.reentryRejected(), true);
    assert.deepEqual(made.lines, [{ time: made.lines[0].time, level: 'info', event: 'action.done', message: 'Done.',
      op: 'workspace.create', by: 11, token: 7, on: 'workspace', id: 1, via: 'cli', request: made.number }]);
    await server.faultAt(null);
    assert.deepEqual((await send('workspace.create', 409, admin, input)).lines, []);
    assert.deepEqual((await send('workspace.create', 403, member, input)).lines, []);
    assert.deepEqual((await send('workspace.delete', 403, manager, { address: 'harbour' })).lines, []);
    await server.faultAt('after Advance'); // The action committed, but the reply was lost.
    const removed = await send('workspace.delete', 200, admin, { address: 'harbour' });
    const [closed] = removed.lines;
    assert.deepEqual(closed, { event: 'action.done', message: 'Done.', level: 'info', time: closed.time,
      op: 'workspace.delete', by: 11, on: 'workspace', id: 1, via: 'web', request: removed.number });
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    assert.deepEqual(await take(server), []);
    assert.equal((await send('workspace.restore', 200, admin, { address: 'harbour' })).lines[0].id, 1);
    assert.deepEqual((await send('workspace.restore', 200, admin, { address: 'harbour' })).lines, []);
    await server.faultAt('before Probe');
    await create('pending', 503);
    assert.deepEqual(await take(server), []);
    await server.faultAt(null);
    await alarm(server);
    const [repaired] = await take(server);
    assert.deepEqual(repaired, { time: repaired.time, level: 'info', event: 'action.done', message: 'Done.',
      op: 'workspace.create', by: 11, on: 'workspace', id: 2 });
    await alarm(server);
    assert.deepEqual(await take(server), []);
    for (const fault of ['action', 'commit']) {
      await server.diagnosticFault(fault);
      assert.deepEqual((await send('server.set_log', 503)).lines, []);
    }
    await server.diagnosticFault(null);
    for (let i = 0; i < 61; i++) {
      const { lines } = await send('server.set_log');
      assert.deepEqual(lines.map(line => line.event), ['action.done', 'server.log_changed']);
      assert.equal(lines[0].on, 'server');
    }
    await server.faultAt('individual sink');
    assert.deepEqual((await send('server.set_log')).lines, []);
    await server.faultAt(null);
    assert.equal(JSON.parse(await server.logState()).changes, 62);
    await server.producerMode('error');
    assert.deepEqual((await send('server.set_log', 200, admin, { log: 'action=info' })).lines.map(l => l.event),
      ['server.log_changed']); // The action precedes the new levels.
    assert.deepEqual((await send('server.set_log')).lines.map(l => l.event), ['action.done', 'server.log_changed']);
    assert.deepEqual(await list(), []);
    assert.equal((await state(server)).keys, 0);
  }, 'producer-actions');
  console.log('PASS: confirmed Server actions only, including repair and lost replies, no replay, shared guard and no line budget');

  for (const [mode, offsets, active] of [
    ['expired', [900_000, 10_000], [true, false, false]],
    ['reversed', [30_000, 20_000, 40_000], [true, true, false, false]],
    ['advanced', [30_000], [true, true]],
  ]) {
    await run(async mf => {
      const { server, create, send } = await installation(mf);
      await server.producerMode('error');
      await send('server.set_log', 200, admin, { log: 'action=info' });
      await server.faultAt('before Probe');
      for (const i of offsets.keys()) await create(`pending${i}`, 503);
      const saved = await server.repairAt(offsets);
      const lines = await take(server);
      assert.deepEqual(lines.map(line => line.event), active.slice(1).filter(Boolean).map(() => 'action.done'), mode);
      assert.deepEqual(saved, active, mode);
      for (const i of offsets.keys()) assert.equal((await server.info(`pending${i}`)).actions, 1);
      // Even if all actions were before expiry, returning to wall time reverses an advanced repair clock.
      assert.deepEqual((await send('server.set_log')).lines.map(line => line.event), ['server.log_changed'], mode);
    }, `producer-repair-${mode}`);
  }
  console.log('PASS: repaired creations advance the temporary log clock and never revive an expired or reversed override');

  await run(async mf => {
    const { server, team, send, create, list } = await installation(mf);
    await create('harbour');
    await team(1).seed();
    assert.deepEqual((await send('account.show', 401, wrong)).lines, []); // No public switch.
    await server.producerMode('info');
    for (const [op, status, who] of [['account.show', 401, {}], ['account.show', 403, { cookie: admin.cookie }],
      ['server.list_problems', 403, reader], ['harbour/channel.show', 404, member],
      ['harbour/workspace.list_actions', 403, workspace], ['harbour/channel.show', 404, workspace]]) {
      assert.deepEqual((await send(op, status, who, op.endsWith('show') ? { channel: 'private-name' } : {})).lines, []);
    }
    await server.faultAt('after Call');
    assert.deepEqual((await send('harbour/channel.show', 503, wrong, channel)).lines, []);
    await server.faultAt(null);
    const bad = await send('harbour/channel.show', 401, wrong, channel);
    assert.deepEqual(bad.lines, [{ time: bad.lines[0].time, level: 'info', event: 'auth.bad_key',
      message: 'A key that does not work.', kind: 'token', op: 'channel.show', via: 'api', request: bad.number }]);
    assert.deepEqual((await send('missing/channel.show', 401, wrong, channel)).lines, []);
    assert.deepEqual((await send('account.show', 401, wrong)).lines, []);
    await server.anotherBrowser();
    const used = await server.expiredBrowser();
    assert.ok(used <= Date.now() - 90 * 86_400_000);
    const expired = await send('account.show', 401, session('expired'));
    assert.equal(await server.expiredBrowser(), used);
    assert.equal(expired.lines[0].kind, 'session');
    assert.equal(expired.lines[0].via, 'web');
    assert.deepEqual(await list(), []);
    assert.deepEqual((await state(server)).keys, 2);
    assert.doesNotMatch(await server.reportFields(), secret);
  }, 'producer-keys');
  await run(async mf => {
    const { server, send, list } = await installation(mf, false);
    await server.producerMode('info');
    assert.deepEqual((await send('account.show', 401, wrong)).lines, []);
    assert.equal(await server.addressBucket('token', '192.0.2.77'), 1);
    assert.deepEqual((await send('account.show', 429, wrong)).lines, []);
    await alarm(server, 60_000);
    const lines = await counts(server);
    assert.deepEqual(lines, [{ level: 'info', event: 'auth.bad_key', time: lines[0].time, since: lines[0].since,
      count: 4, kind: 'token', message: 'A key that does not work.' }]);
    assert.deepEqual(await list(), []);
    await server.producerMode('error');
    assert.deepEqual((await send('account.show', 401, session('unknown'))).lines, []);
    await send('server.set_log', 200, admin, { log: 'auth=info' });
    await server.diagnosticFault('unavailable');
    assert.deepEqual((await send('account.show', 401, session('unknown'))).lines, []);
    await server.diagnosticFault(null);
    assert.equal((await send('account.show', 401, session('unknown'))).lines[0].kind, 'session');
  }, 'producer-keys');
  console.log('PASS: typed wrong keys after lookup only, not missing keys, grants or wrong sites; grouping survives eviction without history');

  await run(async mf => {
    const { server, team, create, send, list } = await installation(mf);
    await create('harbour');
    const harbour = team(1);
    await harbour.seed();
    await server.producerMode('info');
    const old = await server.almostExpired();
    await server.diagnosticFault('touch');
    await harbour.expiryFault('touch');
    const message = 'It could not be noted that a key was used. The key still works.';
    const warn = (result, what, op, via, context) => {
      const { lines, number } = result;
      assert.deepEqual(lines, [{ event: 'db.not_noted', message, time: lines[0].time, level: 'warn',
        cause: 'unavailable', what, op, via, request: number, ...context }]);
    };
    const first = await send('account.show');
    warn(first, 'session', 'account.show', 'web', { account: 11 });
    const tokenUse = await send('workspace.list', 200, manager);
    warn(tokenUse, 'server_token', 'workspace.list', 'cli', { account: 11 });
    const refused = await send('harbour/channel.show', 404, workspace, { channel: 'private-name' });
    warn(refused, 'token', 'channel.show', 'api', { workspace: 1, user: 1 });
    const same = await send('harbour/channel.show', 200, admin, channel);
    assert.deepEqual(same.lines, []);
    assert.deepEqual(await server.credentialsUsed(), [old, null]);
    await server.diagnosticFault(null); // The admin list call also records use of this session.
    const page = await list();
    assert.equal(page.length, 3);
    assert.ok(page.every(p => p.event === 'db.not_noted' && p.level === 'warn'));
    assert.deepEqual(page.map(p => p.requests), [[first.number, same.number], [refused.number], [tokenUse.number]]);
    assert.equal(page[0].line, `${message} what=session workspace=1 cause=unavailable op=channel.show`);
    assert.doesNotMatch(JSON.stringify(page), /not-a-real|private-name|account=|user=|via=|request=|192\.0\.2/);
    for (const { fields } of JSON.parse(await server.reportFields())) {
      assert.doesNotMatch(fields, /not-a-real|"user"|"account"|"via"|"request"|192\.0\.2/);
    }
    await alarm(server, 60_000);
    const counted = await counts(server);
    assert.deepEqual(counted, [{ event: 'db.not_noted', level: 'warn', message, time: counted[0].time,
      since: counted[0].since, count: 1, what: 'session', cause: 'unavailable' }]);
    await server.producerMode('error');
    const filtered = await send('harbour/channel.show', 200, workspace, channel);
    assert.deepEqual(filtered.lines, []);
    assert.deepEqual((await list())[0].requests, [refused.number, filtered.number]);
    await server.producerMode('warn');
    for (const fault of ['unavailable', 'commit']) {
      await server.diagnosticFault(fault);
      assert.deepEqual((await send('harbour/channel.show', 200, workspace, channel)).lines, []);
    }
    await server.diagnosticFault(null);
    assert.equal((await list())[0].count, 2);
    await server.faultAt('individual sink');
    assert.deepEqual((await send('harbour/channel.show', 200, workspace, channel)).lines, []);
    await server.faultAt(null);
    assert.equal((await list())[0].count, 3);
    await harbour.expiryFault(null);
    assert.deepEqual((await send('harbour/channel.show', 200, workspace, channel)).lines, []);
    assert.equal((await list())[0].count, 3, 'a successful touch is not a warning');
    await server.serverVersion('00000000-0000-4000-8000-000000000002');
    assert.deepEqual(await list(), []);
    assert.equal((await state(server)).keys, 0);
  }, 'producer-touches');
  await run(async mf => {
    const { server, team, create, send, list } = await installation(mf);
    await create('harbour');
    const harbour = team(1);
    await harbour.seedWriter();
    const writer = token('not-a-real-writer');
    const { body: message } = await send('harbour/message.send', 200, admin, { ...channel, text: 'First' });
    await server.producerMode('info');
    await harbour.expiryFault('touch');
    const profile = await send('harbour/user.update', 200, writer, { status: 'At work' });
    const deleted = await send('harbour/message.delete', 200, writer, { message_id: message.id, sure: true });
    assert.equal(profile.body.user.status, 'At work');
    assert.deepEqual(deleted.body, {});
    assert.equal(await harbour.writerUsage(), null);
    assert.deepEqual(profile.lines.map(line => [line.event, line.what, line.workspace, line.user]),
      [['db.not_noted', 'token', 1, 1]]);
    assert.deepEqual(deleted.lines, []); // Same repeat key; each completion still contributes once.
    const problems = await list();
    assert.deepEqual(problems.map(p => [p.event, p.count, p.requests]),
      [['db.not_noted', 2, [profile.number, deleted.number]]]);
  }, 'producer-commit-touches');
  console.log('PASS: failed terminal token touches on profile changes and confirmed deletions count once');
  console.log('PASS: failed session and token use writes retain redacted warnings without changing results, recursing or double counting');
}
