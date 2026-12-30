// A real server.check, enabled only by the local private fixture. No HTTP request supplies a size.
import assert from 'node:assert/strict';
import { fixture } from './check-routing.mjs';

const session = name => ({ cookie: `__Host-moot_session=not-a-real-session-${name}`, origin: 'https://moot.example' });
const manager = { authorization: 'Bearer moot_server_not-a-real-manager' };
const reader = { authorization: 'Bearer moot_server_not-a-real-token' };
const admin = session('ana'), member = session('ben');
const state = async server => JSON.parse(await server.healthState());
const secret = /not-a-real|__Host|moot\.example|MOOT_DATA|MOOT_RESCUE|00000000-0000|diagnostic_|temporary_log|private-team/;
const base = { log: 'info', slow: '1s', by_id: null, expires_at: null };
const source = name => ({ name, source: `MOOT_${name.toUpperCase()}` });

async function installation(mf, seed = false) {
  const { server, call, create, team } = await fixture(mf);
  if (seed) await server.seed();
  async function check(status = 200, who = admin, input = {}) {
    const reply = await call('server.check', input, who, status);
    if (status !== 200) assert.deepEqual(Object.keys(reply), ['error']);
    else assert.doesNotMatch(JSON.stringify(reply), secret);
    return reply;
  }
  return { server, call, create, team, check };
}

export async function serverCheck(run) {
  let first, changed;
  await run(async mf => {
    const { server, check, call } = await installation(mf, true);
    await check(503); // Even a fixture build has no public dispatch.
    const before = Date.now();
    await server.healthMode();
    first = await check(200, { ...admin, 'x-database-size': '42', 'x-setup-key': 'not-a-real-secret' });
    assert.ok(first.started_at >= before && first.started_at <= Date.now());
    assert.equal(first.started_at, JSON.parse(await server.logRun()).started_at);
    assert.match(first.version, /^\d+\.\d+\.\d+/);
    const bytes = await server.databaseSize();
    assert.ok(Number.isSafeInteger(bytes) && bytes > 42);
    const start = new Date(first.started_at).toISOString().slice(0, 16).replace('T', ' ') + 'Z';
    const size = Math.round(bytes / 100) / 10;
    assert.deepEqual(first, {
      report: [`moot ${first.version}, started ${start}. Connected: 0.`, 'All is well.',
        `Server database: ${size} KB. Log: 0 bytes.`, 'Log: info. Slow requests: 1s.',
        'Settings file: none.', '  url: MOOT_URL'].join('\n'),
      version: first.version, started_at: first.started_at, connected: 0,
      disk: { free: null, server: bytes, log: 0, copies: 0, before: 0, backups: 0 },
      workspaces: [], pushes: [], webhooks: [], provider: null,
      settings: { file: null, settings: [source('url')] }, wrong: [], log: base,
    });
    await server.healthMode('not-a-real-secret');
    assert.doesNotMatch(JSON.stringify(await check(503)), secret);
    assert.equal((await state(server)).measured, 0);
    await server.healthMode('17 MB');
    await server.reportMode('error,push=debug', '200ms');
    const configured = await check(200, manager);
    assert.deepEqual(configured.settings.settings, ['url', 'max_upload', 'log', 'log_slow'].map(source));
    assert.doesNotMatch(JSON.stringify(configured), /17 MB|17000000/);
    assert.deepEqual(configured.log, { ...base, log: 'error,push=debug', slow: '200ms' });
    for (const [status, who, input] of [[401, {}], [403, member], [403, reader], [403, { cookie: admin.cookie }],
      [400, admin, { database: 1 }], [403, reader, { database: 1 }]]) {
      await check(status, who, input);
      assert.equal((await state(server)).measured, 0);
    }
    for (const fault of ['size', 'fraction']) {
      await server.faultAt(fault);
      assert.doesNotMatch(JSON.stringify(await check(503)), secret);
    }
    await server.faultAt(null);
    await server.diagnosticFault('log read');
    await check(503);
    assert.equal((await state(server)).measured, 0);
    await server.diagnosticFault(null);
    changed = await call('server.set_log', { log: 'http=debug', slow: '100ms' }, manager);
    const effective = await check();
    assert.deepEqual(effective.log, changed);
    assert.match(effective.report, /Changed by account 11 until /);
  }, 'check-empty');
  await run(async mf => {
    const { server, check } = await installation(mf);
    await server.healthMode('17 MB');
    await server.reportMode('error,push=debug', '200ms');
    const resumed = await check();
    assert.equal(resumed.started_at, first.started_at);
    assert.deepEqual(resumed.log, changed);
    await server.logDeadline(-1);
    const expired = await check();
    assert.deepEqual(expired.log, { ...base, log: 'error,push=debug', slow: '200ms' });
    assert.doesNotMatch(expired.report, /Changed by account/);
    await server.serverVersion(null);
    await check(503);
    const now = Date.now();
    await server.serverVersion('00000000-0000-4000-8000-000000000002');
    const restarted = await check();
    assert.ok(restarted.started_at >= now && restarted.started_at > first.started_at);
    assert.equal(restarted.started_at, JSON.parse(await server.logRun()).started_at);
  }, 'check-empty');
  console.log('PASS: private server.check, shared report, direct settings sources, log and run lifetime, access and storage failures');

  const ids = count => Array.from({ length: count }, (_, i) => i + 1);
  async function sample({ server, check, team }, count) {
    const reply = await check(503);
    assert.doesNotMatch(JSON.stringify(reply), secret);
    assert.equal(reply.error.code, 'unavailable');
    const { measured, visited, sample } = await state(server);
    assert.equal(measured, 1);
    assert.deepEqual(visited, ids(count));
    const expected = [];
    for (const id of visited) {
      const bytes = await team(id).databaseSize();
      assert.ok(Number.isSafeInteger(bytes) && bytes > 0);
      expected.push([id, bytes, null]);
    }
    assert.deepEqual(sample, [await server.databaseSize(), expected]);
  }
  async function refuse({ server, check }, status, visits, who = admin) {
    const reply = await check(status, who);
    if (status === 503) assert.doesNotMatch(JSON.stringify(reply), secret);
    const { measured, visited, sample } = await state(server);
    assert.equal(measured, visits ? 1 : 0);
    assert.deepEqual(visited, ids(visits));
    assert.equal(sample, undefined);
  }
  async function retain({ server, create }, from, to) {
    for (let id = from; id <= to; id++) {
      const address = `private-team-${id}`;
      if (id % 8 === 0) await server.expireRequests();
      assert.equal((await create(address)).id, id);
      if (id !== to) assert.equal((await server.remove(address))[0], 200);
    }
  }
  await run(async mf => {
    const one = await installation(mf, true);
    await one.server.healthMode();
    await retain(one, 1, 12); // Eleven retained closed workspaces and one active.
    await refuse(one, 403, 0, member);
    await refuse(one, 403, 0, reader);
    await one.server.bucket('session', 1, 15_000);
    await refuse(one, 429, 0);
    await one.server.bucket('session', 1, 0);
    await sample(one, 12);
  }, 'check-sizes');
  await run(async mf => {
    const one = await installation(mf);
    const { server, call } = one;
    await server.healthMode();
    await sample(one, 12);
    await call('workspace.restore', { address: 'private-team-1' });
    await sample(one, 12);
    await retain(one, 13, 32);
    await sample(one, 32);
    await retain(one, 33, 33);
    await refuse(one, 503, 0); // No partial snapshot or unbounded fan-out.
  }, 'check-sizes');
  console.log('PASS: private database byte samples for active and retained workspaces, restart, restoration and bounded overflow');

  await run(async mf => {
    const one = await installation(mf, true);
    const { server, create } = one;
    await server.healthMode();
    await create('harbour');
    await server.faultAt('after Advance');
    assert.equal((await server.remove('harbour'))[0], 503);
    assert.equal((await server.info('harbour')).dirty, 1);
    await refuse(one, 503, 0); // Closed on the Workspace, but the directory still needs the reply.
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    await sample(one, 1);
    await server.faultAt('pending closure');
    await refuse(one, 503, 1); // Recheck even when it was settled at preflight.
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    await sample(one, 1);
  }, 'check-closure');
  console.log('PASS: an interrupted closure blocks database samples before and after the Workspace await until repair');

  await run(async mf => {
    const one = await installation(mf, true);
    const { server, create, team } = one;
    await server.healthMode();
    await create('harbour');
    await create('bikes');
    for (const flags of [[1, 0], [0, 1], [0, 0, 0]]) {
      await server.checkDirectory(...flags);
      await refuse(one, 503, 0);
    }
    await server.checkDirectory(0, 0);
    for (const fault of ['before CheckDatabase', 'after CheckDatabase', 'stall', 'invalid reply']) {
      await server.faultAt(fault);
      await refuse(one, 503, 1);
    }
    await server.faultAt('expire');
    await refuse(one, 403, 1, manager);
    await server.faultAt(null);
    const original = await server.info('bikes');
    await team(2).replaceStamp('not-a-real-secret');
    await refuse(one, 503, 2);
    await team(2).replaceStamp(original.incarnation);
    await sample(one, 2);
    await team(2).newerSchema();
    await refuse(one, 503, 2);
    await team(2).erase();
    await refuse(one, 503, 2);
    assert.equal(await team(2).state(), null);
    await server.faultAt('transition');
    await refuse(one, 503, 1);
    await server.faultAt(null);
    await refuse(one, 503, 1); // Server and Workspace generation no longer agree.
  }, 'check-faults');
  await run(async mf => {
    const one = await installation(mf, true);
    await one.server.healthMode();
    await one.create('harbour');
    await one.create('bikes');
    const used = await one.server.almostExpired();
    await one.server.faultAt('unused'); // The 90-day boundary is reached during a real Workspace await.
    await refuse(one, 401, 1, manager);
    await refuse(one, 401, 1, admin);
    assert.deepEqual(await one.server.credentialsUsed(), [used, null], 'neither expired credential was refreshed');
    await one.server.faultAt(null); // The original clock and valid credentials still allow a refresh.
    await sample(one, 2);
    await one.check(503, manager);
    const [sessionAt, tokenAt] = await one.server.credentialsUsed();
    assert.ok(sessionAt > used && tokenAt > used);
  }, 'check-unused');
  for (const [fault, status] of [['demote', 403], ['revoke', 401]]) {
    await run(async mf => {
      const one = await installation(mf, true);
      await one.server.healthMode();
      await one.create('harbour');
      await one.create('bikes');
      await one.server.faultAt(fault);
      await refuse(one, status, 1);
    }, `check-${fault}`);
  }
  console.log('PASS: no partial sample after a failed, timed-out or stale Workspace, missing storage or loss of admin authority');
}
