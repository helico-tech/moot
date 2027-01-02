// Exercise server.check under isolated clocks and faults. No HTTP request supplies a size.
import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';
import { fixture, renew } from './check-routing.mjs';
import { openSocket } from './check-hibernation.mjs';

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
    await check(503); // This fixture withholds the numbered context until healthMode.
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

  await run(async mf => {
    const { server, call, check, create, team } = await installation(mf, true);
    await server.healthMode();
    await create('private-team');
    const ws = team(1);
    await ws.changeHook('disable');
    await ws.seedReader(1);
    const poll = who => call('account.show', {}, who);
    const outside = session('cal');
    for (const [tries, arrivals, what] of [[0, 200], [1, 0, 'webhook_fails'], [0, 201, 'webhook_busy'], [0, 0]]) {
      await ws.webhookWarning(tries, arrivals);
      assert.deepEqual((await check()).wrong.map(one => one.what), what ? [what] : []);
      const before = await state(server);
      assert.equal((await poll(admin)).server_wrong, !!what);
      assert.equal(await server.lastLookup(), '1:Mine');
      const other = await poll(outside);
      assert.equal(other.server_wrong, !!what);
      assert.deepEqual(other.workspaces, []);
      assert.doesNotMatch(JSON.stringify(other), /private-team|hooks\.example|webhook|not-a-real/);
      assert.equal(await server.lastLookup(), '1:DeliveryWarning');
      assert.ok(!Object.hasOwn(await poll(member), 'server_wrong'));
      assert.equal(await server.lastLookup(), undefined);
      assert.deepEqual(await state(server), before); // No R2 listing or database measurements.
    }
    await server.faultAt('before DeliveryWarning');
    assert.ok(!Object.hasOwn(await poll(outside), 'server_wrong'));
    await server.faultAt(null);
    await ws.webhookWarning(0, null);
    assert.ok(!Object.hasOwn(await poll(admin), 'server_wrong'));
    assert.ok(!Object.hasOwn(await poll(outside), 'server_wrong'));
    await ws.webhookWarning(1, null);
    assert.equal((await poll(admin)).server_wrong, true); // A known failure survives a missing count.
    await server.serverVersion(null);
    assert.ok(!Object.hasOwn(await poll(outside), 'server_wrong'));
    assert.equal(await server.lastLookup(), undefined);
  }, 'account-warning');
  await run(async mf => {
    const { server, call, team } = await installation(mf);
    await server.healthMode();
    const ws = team(1);
    await ws.watchAlarms(true);
    assert.equal((await call('account.show', {}, session('cal'))).server_wrong, true);
    await server.staleMembership();
    const stale = await call('account.show', {}, member);
    assert.deepEqual(stale.workspaces, []);
    assert.ok(!Object.hasOwn(stale, 'server_wrong'));
    assert.equal(await ws.writes(), 0); // Neither a private read nor a stale Mine admits a reader after eviction.
  }, 'account-warning');
  console.log('PASS: admin account warnings match live hooks inside and outside memberships; no details or false health');

  const ids = count => Array.from({ length: count }, (_, i) => i + 1);
  async function sample({ server, check, team }, count) {
    const at = performance.now();
    const reply = await check();
    const elapsed = Math.round(performance.now() - at);
    const { measured, visited, pages } = await state(server);
    assert.equal(measured, 2);
    assert.deepEqual(visited, [...ids(count), ...ids(count)]);
    assert.equal(pages, count);
    const expected = [];
    for (const id of ids(count)) {
      const database = await team(id).databaseSize();
      assert.ok(Number.isSafeInteger(database) && database > 0);
      expected.push({ id, database, files: 0, wal: 0, slowest_op: null, slowest_ms: 0, longest_wait_ms: 0 });
    }
    assert.equal(reply.disk.server, await server.databaseSize());
    assert.deepEqual(reply.workspaces, expected);
    return elapsed;
  }
  async function refuse({ server, check }, status, visits, who = admin) {
    const reply = await check(status, who);
    if (status === 503) assert.doesNotMatch(JSON.stringify(reply), secret);
    const { measured, visited, pages } = await state(server);
    assert.equal(measured, visits ? 1 : 0);
    assert.deepEqual(visited, ids(visits));
    assert.equal(pages, 0);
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
    await one.server.exhaustSession();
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
    await sample(one, 33);
    await retain(one, 34, 36);
    await call('workspace.restore', { address: 'private-team-2' });
    await retain(one, 37, 40);
    const listed = (await call('workspace.list', {})).items;
    assert.ok(listed.filter(w => w.deleted_at != null).length > 32);
    const open = listed.filter(w => w.deleted_at == null).map(w => w.id).sort((a, b) => a - b);
    assert.deepEqual((await one.check()).workspaces.map(w => w.id), open);
  }, 'check-sizes');
  console.log('PASS: private database byte samples for active and retained workspaces, restart, restoration and bounded overflow');

  await run(async mf => {
    const { server, create, team } = await installation(mf, true);
    for (let id = 1; id <= 32; id++) {
      if (id % 8 === 1) await server.expireRequests();
      await create(`dock-${id}`);
    }
    await team(32).changeHook('disable');
    await team(32).seedReader(1);
    await team(32).webhookWarning(1, 0);
    for (let id = 1; id <= 32; id++) await team(id).delayAccountReads(50);
  }, 'check-scale');
  await run(async mf => {
    const { server, call, check, create, team } = await installation(mf);
    await server.healthMode();
    await server.watchAccountReads();
    const at = performance.now();
    const mine = await call('account.show', {});
    console.log(`Measured account.show with 32 cold workspaces: ${Math.round(performance.now() - at)} ms`);
    assert.deepEqual([mine.workspaces.length, mine.server_wrong], [32, true]);
    assert.deepEqual(await server.accountReads(), { cold: 32, mine: 32 });
    const outsideAt = performance.now();
    const outside = await call('account.show', {}, session('cal'));
    console.log(`Measured account.show warning scan outside 32 workspaces: ${Math.round(performance.now() - outsideAt)} ms`);
    assert.deepEqual([outside.workspaces.length, outside.server_wrong], [0, true]);
    await server.healthMode(undefined, 50);
    const elapsed = await sample({ server, check, team }, 32);
    console.log(`Measured server.check with 32 workspaces: ${elapsed} ms`);
    assert.equal((await server.remove('dock-1'))[0], 200);
    await create('replacement');
    await server.healthMode();
    assert.equal((await check()).workspaces.length, 33);
    const health = await mf.dispatchFetch('https://moot.example/healthz/full');
    assert.equal(health.status, 200);
    for (let id = 2; id <= 9; id++) {
      if (id === 2) await server.expireRequests();
      assert.equal((await server.remove(`dock-${id}`))[0], 200);
      await create(`replacement-${id}`);
    }
    await sample({ server, check, team }, 41);
  }, 'check-scale');

  await run(async mf => {
    const one = await installation(mf, true);
    const { server, create } = one;
    await server.healthMode();
    await create('harbour');
    await server.faultAt('after Advance');
    assert.equal((await server.remove('harbour'))[0], 200);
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

  await fileSizes(run);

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
    const browser = await renew(mf, admin, await one.call('account.sign_in_link', {}));
    const used = await one.server.almostExpired();
    await one.server.faultAt('unused'); // The 90-day boundary is reached during a real Workspace await.
    await refuse(one, 401, 1, manager);
    await refuse(one, 401, 1, browser);
    assert.deepEqual(await one.server.credentialsUsed(), [used, null], 'neither expired credential was refreshed');
    await one.server.faultAt(null); // The original clock and valid credentials still allow a refresh.
    const renewed = await mf.dispatchFetch(`${browser.origin}/api/v1/server.check`, { method: 'POST',
      headers: { ...browser, 'content-type': 'application/json' }, body: '{}' });
    assert.equal(renewed.status, 200);
    assert.ok(renewed.headers.get('set-cookie') === `${browser.cookie}; Path=/; HttpOnly; SameSite=Lax; Max-Age=7776000; Secure`, 'Missing check refresh');
    await sample({ ...one, check: () => renewed.json() }, 2);
    await one.check(200, manager);
    const [sessionAt, tokenAt] = await one.server.credentialsUsed();
    assert.ok(sessionAt > used && tokenAt > used);
  }, 'check-unused');
  await run(async mf => {
    const { server, call, create } = await installation(mf, true);
    await create('harbour');
    const browser = await renew(mf, admin, await call('account.sign_in_link', {}));
    await server.healthMode();
    await server.producerMode('info');
    const transfer = async (op, input) => {
      await server.providerSession(browser.cookie, true);
      const response = await mf.dispatchFetch(`${browser.origin}/harbour/api/v1/file.${op}`, { method: 'POST',
        headers: { ...browser, 'content-type': 'application/json' }, body: JSON.stringify(input) });
      assert.equal(response.status, 200, op);
      assert.ok(response.headers.get('set-cookie')?.startsWith(`${browser.cookie};`), `Missing ${op} refresh`);
      assert.ok(response.headers.get('x-request-id'));
      return response.json();
    };
    const { file } = await transfer('upload', { name: 'inline.txt', content: 'aGk=' });
    const downloaded = await transfer('download', { file_id: file.id, inline: true });
    assert.equal(downloaded.content, 'hi');
    assert.ok(await server.fits(50 * 1024 * 1024));
    console.log('PASS: diagnostic inline upload and download use transfer reservations and renew the session');
  }, 'check-inline');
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

async function fileSizes(run) {
  await run(async mf => {
    const { server, check, create, call } = await installation(mf, true);
    const bucket = await mf.getR2Bucket('FILES');
    const prefix = async address => {
      const { id, incarnation } = await server.info(address);
      return `workspaces/${id}/${incarnation}/`;
    };
    await create('harbour');
    await create('bikes');
    const a = await prefix('harbour'), b = await prefix('bikes');
    const other = `workspaces/1/${'x'.repeat(43)}/`;
    for (const [key, bytes] of [[a + 'not-a-real-name', 7], [a + 'old/orphan', 4], [b + 'other', 13],
      [a + 'empty', 0], [other + 'another-incarnation', 200], ['elsewhere', 100]]) {
      await bucket.put(key, Buffer.alloc(bytes));
    }
    for (let i = 0; i < 500; i += 25) {
      await Promise.all(Array.from({ length: 25 }, (_, n) => bucket.put(a + (i + n).toString(16).padStart(64, '0'), 'x')));
    }
    assert.equal((await server.remove('bikes'))[0], 200);
    await server.healthMode();
    await call('account.show', {});
    await server.runRepair();
    assert.equal((await state(server)).pages, undefined);
    await check(400, admin, { prefix: other });
    assert.equal((await state(server)).pages, 0);
    await server.bucket('session', 1, 0);
    const reader = await openSocket(mf, 'https://moot.example/harbour/api/v1/events', admin);
    assert.ok((await reader.next()).data);
    const result = await check(200, { ...admin, 'x-files': '42', 'x-prefix': other, 'x-connected': '42' });
    assert.equal(result.connected, 1);
    reader.socket.close();
    assert.equal(await server.debt('session', 1), 50, 'one admission, not one per phase');
    assert.deepEqual(result.workspaces.map(w => w.files), [511, 13]);
    assert.equal((await state(server)).pages, 3);
    assert.match(result.report, /Workspace 1: .* files 511 bytes\./);
    assert.match(result.report, /Workspace 2: .* files 13 bytes\./);
    const details = JSON.stringify([result, await state(server)]);
    for (const word of [a.split('/')[2], b.split('/')[2], 'harbour', 'bikes', 'orphan', 'not-a-real', 'workspaces/']) {
      assert.ok(!details.includes(word));
    }
    assert.equal((await bucket.head(a + 'old/orphan')).size, 4);
    await bucket.delete(a + 'old/orphan');
    assert.deepEqual((await check(200, manager)).workspaces.map(w => w.files), [507, 13]);
  }, 'check-files');
  console.log('PASS: scoped paginated R2 bytes include unswept and retained objects, not another incarnation; no names or extra admission');

  await run(async mf => {
    const { server, check, create } = await installation(mf, true);
    await create('harbour');
    await create('bikes');
    await server.healthMode();
    for (const [fault, pages = 1] of [['list failure'], ['second page', 2], ['missing cursor'], ['same cursor', 2],
      ['invalid page'], ['empty page'], ['oversized page'], ['duplicate key', 2], ['wrong prefix'], ['unsafe bytes'],
      ['fractional bytes'], ['negative bytes'], ['sum overflow'], ['page budget', 40], ['late list'], ['stall recheck', 2]]) {
      await server.faultAt(fault);
      const reply = await check(503);
      assert.doesNotMatch(JSON.stringify(reply), secret);
      if (fault === 'late list') await server.releaseFiles();
      const after = await state(server);
      assert.equal(after.pages, pages, fault);
      assert.deepEqual(after.visited, fault === 'stall recheck' ? [1, 2, 1] : [1, 2], fault);
    }
    // Each read takes 1100 ms. Two probes and two lists fit in five seconds, but the
    // first recheck takes the total to 5500 ms. Never start the second recheck.
    await server.faultAt('shared deadline');
    await check(503);
    const after = await state(server);
    assert.deepEqual([after.pages, after.visited], [2, [1, 2, 1]]);
    await server.faultAt(null);
    assert.deepEqual((await check()).workspaces.map(w => w.files), [0, 0]);
  }, 'check-file-faults');
  console.log('PASS: R2 page, byte and clock limits, malformed or lost results and late reads fail closed without continued scanning');

  await run(async mf => {
    const { server, team, create, check, call } = await installation(mf, true);
    await create('harbour');
    await server.healthMode();
    async function during(read, status, who = admin) {
      await server.healthMode();
      await server.faultAt('pause list');
      const checking = check(status, who);
      try {
        for (let i = 0; i < 100 && !(await state(server)).pages; i++) await wait(5);
        assert.equal((await state(server)).pages, 1);
        await read();
      } finally { await server.releaseFiles(); }
      const result = await checking;
      await server.faultAt(null);
      return result;
    }
    let changed;
    const fresh = await during(async () => {
      await call('harbour/channel.show', { channel: 'general' }); // Needs both gates.
      changed = await call('server.set_log', { log: 'http=debug' });
    }, 200);
    assert.deepEqual(fresh.log, changed);
    assert.equal(fresh.workspaces[0].slowest_op, 'channel.show');
    await during(() => create('bikes'), 503);
    assert.deepEqual((await state(server)).visited, [1]); // The extra workspace invalidates the entire set.
    const { incarnation } = await server.info('bikes');
    await during(() => team(2).replaceStamp('not-a-real-secret'), 503);
    assert.deepEqual((await state(server)).visited, [1, 2, 1, 2]);
    await team(2).replaceStamp(incarnation);
    await during(() => server.remove('bikes'), 503);
    await during(async () => {
      for (const last of [2, 1]) {
        await server.serverVersion(`00000000-0000-4000-8000-00000000000${last}`);
        await call('account.show', {});
      }
    }, 503);
    const used = await server.almostExpired();
    await server.faultAt('list failure');
    await check(503);
    await check(503, manager);
    const [sessionAt, tokenAt] = await server.credentialsUsed();
    assert.ok(sessionAt > used && tokenAt > used, 'a failed list still counts as use of each valid credential');
    const before = await server.almostExpired();
    await during(() => server.faultAt('unused'), 401, manager);
    await during(() => server.rotate(), 401);
    assert.deepEqual(await server.credentialsUsed(), [before, null], 'neither a rotated nor an expired credential is touched');
    await during(() => server.expireManager(), 403, manager);
    assert.deepEqual((await state(server)).visited, [1, 2]);
    await check(403, manager);
  }, 'check-file-revalidation');
  console.log('PASS: R2 releases both gates; recheck current credentials, run, workspace set and identity and sample fresh log and timings');
}
