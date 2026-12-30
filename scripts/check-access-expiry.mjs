// A private Server in local workerd. Run the real alarm under an isolated clock.
import { isolated } from './check-outbound.mjs';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { join } from 'node:path';
import { Miniflare } from 'miniflare';

export async function accessExpiry(config, dir, files) {
  const at = Date.now() + 86_400_000; // Manual delivery only, even after a backwards jump.
  const run = async (name, check, extra = {}) => {
    const env = { ...config.env, ...extra };
    const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
      resourcePersistencePath: join(dir, name), workers: [isolated({ config: { ...config, env } })] });
    try { await check((await mf.getDurableObjectNamespace('SERVER')).getByName('server'), mf); }
    finally { await mf.dispose(); }
  };

  const address = [...createHash('sha256').update('192.0.2.9').digest()];
  const full = at + 120_000;
  await run('disabled', async (server, mf) => {
    assert.equal((await mf.dispatchFetch(`${config.env.MOOT_URL.value}/oidc/start`)).status, 404);
    assert.equal(await server.wakeAt(), null);
  });
  await run('upgrade', async (server, mf) => {
    // No provider and no other visit: the cold redirect still discovers pre-upgrade rows.
    assert.equal((await mf.dispatchFetch(`${config.env.MOOT_URL.value}/oidc/callback`)).status, 404);
    assert.deepEqual(await server.linkDebt(), [[full, null]]);
    assert.equal(await server.wakeAt(), full);
    assert.deepEqual(await server.accessTurn(at, 'auth.use_link'), [429, 1]);
    assert.deepEqual(await server.accessTurn(at + 750, 'auth.use_link'), [429, 1]);
    assert.deepEqual(await server.linkDebt(), [[full, at + 750]]);
  }, { BEFORE_EXPIRY: { type: 'text', value: JSON.stringify({ files, address, full }) } });
  await run('upgrade', async server => {
    const back = at - 10_000;
    assert.deepEqual(await server.accessTurn(back, 'auth.use_link'), [429, 1]);
    assert.deepEqual(await server.linkDebt(), [[back + 119_250, back]]);
    assert.deepEqual(await server.accessTurn(back + 249, 'auth.use_link'), [429, 1]);
    assert.deepEqual(await server.accessTurn(back + 250, 'auth.use_link'), [404, null]);
    assert.deepEqual(await server.accessTurn(back + 250, 'auth.use_link'), [429, 1]);
    assert.equal(await server.accessWake(), back + 119_250); // Traffic cannot postpone the first wake.
    // A separate cleanup guard can wake first. It must not move access expiry.
    assert.equal(await server.wakeAt(), back + 60_000);
    await server.accessTurn(back + 60_000, 'delivery');
    assert.equal(await server.wakeAt(), back + 119_250);
    await server.accessTurn(back + 119_250, 'alarm');
    assert.equal(await server.wakeAt(), back + 120_250);
    await server.accessTurn(back + 120_250, 'alarm');
    assert.equal(await server.wakeAt(), null);
  });

  await run('first-use', async server => {
    await server.seed();
    const [[created]] = await server.tokenTimes();
    const first = created - 10_000, idle = 90 * 86_400_000;
    await server.accessTurn(created, 'server.info');
    assert.equal(await server.accessWake(), created + idle);
    const use = time => server.accessTurn(time, 'account.list_tokens');
    await server.faultAt('before arm');
    assert.deepEqual(await use(first), [200, null]); // Never lose a committed reply to a failed refresh.
    assert.deepEqual(await server.tokenTimes(), [[created, null]]);
    await server.faultAt(null);
    assert.deepEqual(await use(first), [200, null]);
    assert.deepEqual(await server.tokenTimes(), [[created, first]]);
    assert.equal(await server.accessWake(), first + idle);
    assert.deepEqual(await use(first + idle), [401, null]);
    assert.deepEqual(await server.tokenTimes(), [[created, first]]);
    await server.accessTurn(first + idle, 'alarm');
    assert.deepEqual(await server.tokenTimes(), []);
    assert.equal(await server.accessWake(), created + idle);
    await server.accessTurn(created + idle, 'alarm');
    assert.equal(await server.wakeAt(), null);
  });

  const rows = n => [n, n, n, n, n, 1, 1];
  await run('batches', async server => {
    await server.expiryRows(at);
    const reads = await server.expiryReads();
    assert.ok(reads > 0 && reads <= 12, `Deadline lookup read ${reads} rows`);
    await server.accessTurn(at - 1, 'server.info');
    assert.equal(await server.wakeAt(), at);
    await server.extendAccess(at + 4000);
    assert.equal(await server.accessTurn(at - 1, 'alarm'), true);
    assert.deepEqual(await server.accessCounts(), rows(68));
    assert.equal(await server.wakeAt(), at);
    await server.accessTurn(at, 'alarm', 'before');
    assert.deepEqual(await server.accessCounts(), rows(68));
    assert.equal(await server.accessWake(), at + 60_000);
    assert.equal(await server.wakeAt(), at + 49); // The earlier anonymous bucket still wakes first.
  });
  await run('batches', async server => {
    assert.equal(await server.accessWake(), at + 60_000);
    assert.equal(await server.wakeAt(), at + 49); // The earlier anonymous bucket still wakes first.
    assert.equal(await server.accessTurn(at, 'alarm'), true);
    assert.deepEqual(await server.accessCounts(), rows(4));
    assert.equal(await server.accessWake(), at + 1000); // Every category has an overdue batch.
    await server.accessTurn(at, 'alarm');
    assert.deepEqual(await server.accessCounts(), rows(3));
    await server.accessTurn(at + 1, 'alarm');
    assert.deepEqual(await server.accessCounts(), rows(2));
    assert.equal(await server.accessWake(), at + 2000);
    await server.accessTurn(at + 2000, 'alarm');
    assert.deepEqual(await server.accessCounts(), rows(1));
    assert.equal(await server.wakeAt(), at + 4000);
    await server.accessTurn(at + 4000, 'alarm');
    assert.deepEqual(await server.accessCounts(), rows(0));
    assert.equal(await server.wakeAt(), null);
  });
  await run('addresses', async server => {
    await server.expiryRows(at);
    assert.deepEqual(await server.accessTurn(at, 'auth.use_link'), [404, null]);
    assert.equal((await server.linkDebt()).length, 68 - 8 + 1);
    const wake = await server.wakeAt();
    assert.equal(wake, at + 1000);
    await server.accessTurn(at + 2000, 'auth.use_link');
    assert.equal(await server.wakeAt(), wake); // Do not move an overdue alarm on a request.
  });
  await run('clock', async server => {
    await server.reverseBuckets(at);
    await server.accessTurn(at, 'alarm');
    assert.equal((await server.linkDebt()).filter(([, charged]) => charged === at).length, 63);
    assert.equal(await server.wakeAt(), at + 1000);
    await server.accessTurn(at + 500, 'server.info');
    assert.equal(await server.wakeAt(), at + 1000);
    await server.accessTurn(at + 1000, 'alarm');
    assert.equal(await server.wakeAt(), at + 5000);
    await server.retainWorkspace(at);
    await server.accessTurn(at + 5000, 'alarm');
    assert.equal(await server.wakeAt(), at + 6000);
    await server.accessTurn(at + 6000, 'alarm');
    assert.deepEqual(await server.linkDebt(), []);
    assert.equal(await server.wakeAt(), at + 6000 + 3_600_000);
  });
  const browser = { cookie: '__Host-moot_session=not-a-real-session-ana' };
  const program = { authorization: 'Bearer moot_server_not-a-real-token-manage' };
  async function call(mf, who, op, body, status) {
    const site = config.env.MOOT_URL.value;
    const response = await mf.dispatchFetch(`${site}/api/v1/${op}`, { method: 'POST',
      headers: { 'content-type': 'application/json', origin: site, ...who }, body: JSON.stringify(body) });
    assert.equal(response.status, status, op);
    return response.json();
  }
  await run('session', async (server, mf) => {
    await server.seed();
    const { error } = await call(mf, browser, 'passkey.create', {}, 403);
    assert.equal(error.code, 'needs_person');
    await call(mf, browser, 'passkey.start', {}, 200);
    const end = Date.now() + 10_000;
    await server.ageAccess(end, false);
    for (const fault of ['before', 'unknown']) {
      await server.accessTurn(end, 'alarm', fault);
      assert.equal(await server.memoryUntil(), error.expires_at);
    }
    await server.accessTurn(end, 'alarm', 'after');
    assert.equal(await server.memoryUntil(), 0); // Lost receipt, confirmed deletion. Both steps ended.
    await call(mf, browser, 'auth.list_sessions', {}, 401);
  });
  await run('token', async (server, mf) => {
    await server.seed();
    const ask = async name => {
      const { error } = await call(mf, program, 'account.create_token', { name }, 403);
      assert.equal(error.code, 'needs_person');
      return { secret: new URL(error.open_url).hash.slice(1), question: error.question };
    };
    const done = await ask('Answered');
    await call(mf, browser, 'allow.answer', { secret: done.secret, allow: false }, 200);
    const pending = await ask('Pending');
    const end = Date.now() + 10_000;
    await server.ageAccess(end, true);
    await server.accessTurn(end, 'alarm');
    await call(mf, browser, 'allow.show', { secret: pending.secret }, 410);
    const reply = await call(mf, program, 'account.create_token', { name: 'Answered', question: done.question }, 403);
    assert.equal(reply.error.code, 'forbidden');
  });
  await run('mixed', async (server, mf) => {
    await server.seed();
    const ben = { cookie: '__Host-moot_session=not-a-real-session-ben' };
    const other = await call(mf, ben, 'passkey.create', {}, 403);
    for (const who of [browser, program]) {
      const pending = await call(mf, who, 'passkey.create', {}, 403);
      assert.equal(pending.error.code, 'needs_person');
    }
    await call(mf, browser, 'passkey.start', {}, 200);
    const end = Date.now() + 10_000;
    await server.ageAccess(end, false);
    await server.ageAccess(end, true);
    await server.fillExpiryBatch(end);
    await server.accessTurn(end, 'alarm', 'after'); // One lost receipt for 64 sessions and 64 tokens.
    assert.deepEqual((await server.accessCounts()).slice(1, 3), [2, 6]);
    assert.equal(await server.memoryUntil(), other.error.expires_at);
    await call(mf, ben, 'auth.logout', {}, 200);
    assert.equal(await server.memoryUntil(), 0);
  });
  await run('repair', async (server, mf) => {
    await server.seed();
    await server.faultAt('before arm');
    await call(mf, {}, 'auth.use_link', { token: 'wrong' }, 503);
    assert.deepEqual(await server.linkDebt(), []);
    await server.faultAt('before Probe');
    await call(mf, browser, 'workspace.create', { address: 'test', name: 'Test' }, 503);
    await server.reverseBuckets(at);
    assert.equal(await server.accessTurn(at, 'alarm'), false);
    assert.equal(await server.wakeAt(), at + 1000); // Earlier local work survives a failed probe.
    await server.faultAt(null);
    await server.accessTurn(at + 1000, 'alarm', 'before');
    assert.equal((await server.info('test')).ready, 1); // Local rollback did not block repair.
    assert.equal(await server.wakeAt(), at + 61_000);
  });
  console.log('PASS: Server upgrade debt, refusal and clock reversal, atomic expiry, restart, bounded catch-up, retention and idle alarms');
}
