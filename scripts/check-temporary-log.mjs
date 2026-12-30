// Server and entry versions can differ during a rollout. Only the Server may authorise or end an override.
import assert from 'node:assert/strict';
import { alarm, counts, fixture, sample, state } from './check-report.mjs';

const site = 'https://moot.example';
const secret = 'not-a-real-secret';
const versionA = '00000000-0000-4000-8000-000000000001';
const versionB = '00000000-0000-4000-8000-000000000002';
const browser = name => ({ cookie: `__Host-moot_session=not-a-real-session-${name}`, origin: site });
const manager = { authorization: 'Bearer moot_server_not-a-real-manager', 'user-agent': 'moot/cli' };
const ana = browser('ana');
const admin = browser('cal');
const base = { log: 'error,push=debug', slow: '1s', by_id: null, expires_at: null };
const wishes = { log: ' HTTP=DEBUG , push=warn, app=warn ', slow: '2 S' };
const stored = async server => JSON.parse(await server.logState());

async function installation(mf) {
  const { server, send, list } = await fixture(mf);
  async function call(op, input = {}, expected = 200, who = ana, headers = {}) {
    const path = op.replace(/^(.*\/)?([^/]+)$/, (_, prefix, name) => `${prefix ?? ''}api/v1/${name}`);
    const response = await mf.dispatchFetch(`${site}/${path}?${secret}`, {
      method: 'POST', headers: { 'content-type': 'application/json', 'x-check-log': 'error', 'x-check-entry': versionA,
        'cf-connecting-ip': '192.0.2.199', ...who, ...headers }, body: JSON.stringify(input),
    });
    const result = await response.json();
    const { status, number, body, lines, extra } = result;
    assert.equal(status, expected, JSON.stringify(body));
    assert.match(number, /^[0-9abcdefghjkmnpqrstvwxyz]{8}$/);
    if (expected !== 200) assert.equal(body.error.request, number);
    assert.doesNotMatch(JSON.stringify(result), /not-a-real|__Host|192\.0\.2|00000000-0000|temporary_log|diagnostic_/);
    assert.ok(lines.length <= 1);
    if (lines.length) assert.equal(lines[0].request, number);
    if (extra) assert.equal(extra.length, 3);
    return result;
  }
  async function change(input, minutes, who = ana, expected = 200) {
    const before = Date.now();
    const result = await call('server.set_log', input, expected, who);
    const changed = JSON.parse(await server.takeReports());
    if (expected !== 200) {
      assert.deepEqual(changed, []);
      return result;
    }
    const account = who === admin ? 13 : 11;
    if (minutes) {
      assert.equal(result.body.by_id, account);
      const started = result.body.expires_at - minutes * 60_000;
      assert.ok(started >= before && started <= Date.now());
    }
    assert.equal(changed.length, 1);
    const { time } = changed[0];
    assert.deepEqual(changed[0], { time, level: 'info', event: 'server.log_changed',
      message: 'The level of the log was changed for a while.', account, minutes,
      op: 'server.set_log', request: result.number, via: who === manager ? 'cli' : 'web' });
    return result;
  }
  return { server, send, list, call, change };
}

export async function temporary(run) {
  let saved, history;
  await run(async mf => {
    const { server, send, list, call, change } = await installation(mf);
    await server.seed();
    await change(wishes, null, ana, 503); // No numbered context until this fixture supplies its own run.
    await server.reportMode(base.log, base.slow);
    await change(wishes, null, {}, 401);
    await change({ log: secret }, null, browser('ben'), 403);
    await change(wishes, null, { authorization: 'Bearer moot_server_not-a-real-token' }, 403);
    await change(wishes, null, { cookie: ana.cookie }, 403);
    for (const [field, input] of [['log', { log: secret }], ['log', { log: `${secret}=debug` }], ['slow', { slow: '0ms' }],
      ['for', { for: '1h' }], ...['0m', '1s', '1441m', '9999999999999999999999h'].map(value => ['for', { log: 'debug', for: value }])]) {
      assert.equal((await change(input, null, ana, 400)).body.error.field, field);
    }
    assert.equal((await stored(server)).changes, 0);
    assert.equal((await send(sample)).record, null);
    const more = await change(wishes, 15, manager);
    assert.deepEqual(more.body, { log: 'error,http=debug,push=debug,app=warn', slow: '1s', by_id: 11, expires_at: more.body.expires_at });
    assert.equal(more.lines[0].event, 'http.request');
    const receipt = await mf.dispatchFetch(`${site}/api/v1/server.info`, { method: 'POST',
      headers: { 'content-type': 'application/json', 'moot-deployment': versionB }, body: '{}' });
    assert.equal(receipt.status, 200);
    assert.equal(receipt.headers.get('moot-deployment'), versionA);
    assert.equal(receipt.headers.get('cache-control'), 'no-store');
    assert.doesNotMatch(JSON.stringify([...receipt.headers]) + await receipt.text(), /debug|push=warn|expires_at|by_id|not-a-real/);
    assert.deepEqual(more.extra, ['error,http=debug,push=warn,app=warn', '2s', more.body.expires_at]);
    assert.equal((await call('account.show', {}, 401, {})).lines[0].event, 'http.refused');
    assert.equal((await call('workspace.create', { address: 'harbour', name: 'Team' })).lines[0].event, 'http.request');
    const hop = await call('harbour/channel.show', { channel: 'general' }, 200, ana, { 'x-check-entry': versionB });
    assert.deepEqual(hop.extra, more.extra);
    assert.equal(hop.lines[0].event, 'http.request');
    const stale = await call('account.show', {}, 200, ana, { 'x-check-stale': '1' });
    assert.deepEqual(stale.lines, []);
    const quicker = await call('account.show', {}, 200, ana, { 'x-check-slow': '1ms', 'x-check-delay': '1' });
    assert.equal(quicker.lines[0].event, 'http.slow');
    const large = await call('account.show', { huge: 'x'.repeat(256 * 1024) }, 413);
    const interrupted = await call('account.show', {}, 400, ana, { 'x-check-read': 'broken' });
    for (const result of [large, interrupted]) {
      assert.equal(result.dispatches, 1);
      assert.deepEqual(result.extra, more.extra);
      assert.equal(result.lines[0].event, 'http.refused');
      assert.equal(result.lines[0].code, result.body.error.code);
    }
    const lost = await call('account.show', {}, 503, ana, { 'x-check-lost': '1' });
    assert.deepEqual([lost.dispatches, lost.extra, lost.lines], [1, null, []]);
    const method = await mf.dispatchFetch(`${site}/api/v1/account.show`, { headers: { ...ana, 'x-check-log': 'error' } });
    const wrong = await method.json();
    assert.deepEqual([wrong.status, wrong.dispatches, wrong.retained, wrong.lines, wrong.extra], [404, 0, false, [], null]);
    assert.equal((await send(sample)).record.event, 'app.failed');
    assert.equal((await send(sample)).record, null);
    const slow = await change({ slow: '1ms', for: '24h' }, 1440, admin);
    assert.deepEqual(slow.body, { ...base, slow: '1ms', by_id: 13, expires_at: slow.body.expires_at });
    assert.equal((await call('account.show', {}, 200, ana, { 'x-check-log': 'warn', 'x-check-delay': '1' })).lines[0].event, 'http.slow');
    assert.equal((await call('account.show', {}, 200, ana, { 'x-check-log': 'debug' })).lines.length, 1);
    const longest = '18446744073709551615ms';
    const off = await change({ log: 'error', slow: longest, for: '1m' }, 1);
    assert.equal(off.body.slow, '1s');
    assert.equal((await stored(server)).slow, longest);
    assert.equal((await call('account.show', {}, 200, ana, { 'x-check-log': 'debug' })).lines[0].event, 'http.request');
    const reset = await change({}, 0);
    assert.deepEqual(reset.body, base);
    assert.deepEqual([reset.lines, reset.extra], [[], null]);
    const actions = (await call('server.list_actions')).body.items.filter(item => item.op === 'server.set_log');
    assert.deepEqual(actions.map(a => [a.key, a.by_id, a.token_id, a.on]), [
      ['session', 11, null, 'server'], ['session', 11, null, 'server'], ['session', 13, null, 'server'], ['token', 11, 7, 'server'],
    ]);
    await change(wishes, 15);
    await change(wishes, 15);
    saved = await stored(server);
    assert.deepEqual(saved, { levels: more.extra[0], slow: '2s', by_id: 11, expires: saved.expires, changes: 6, bytes: 32 });
    history = await list();
    assert.equal(history.items[0].count, 3);
  }, versionA);
  await run(async mf => {
    const { server, list, call, change } = await installation(mf);
    await server.reportMode(base.log, base.slow);
    assert.deepEqual(await list(), history);
    assert.deepEqual(await stored(server), saved);
    for (const entry of [versionB, versionA, secret]) {
      const result = await call('account.show', {}, 200, ana, { 'x-check-entry': entry });
      assert.equal(result.lines[0].event, 'http.request');
      assert.deepEqual(result.extra, [saved.levels, saved.slow, saved.expires]);
    }
    for (const fault of ['change full', 'action', 'commit']) {
      await server.diagnosticFault(fault);
      await change({}, null, ana, 503);
      await change({ log: 'debug' }, null, manager, 503);
      await server.diagnosticFault(null);
      assert.deepEqual(await stored(server), saved);
    }
    for (const fault of ['allowance', 'override', 'audit']) {
      await server.rejectLogWrite(fault);
      for (const input of [{}, { log: 'debug' }]) {
        const refused = await change(input, null, manager, fault === 'allowance' ? 500 : 503);
        assert.equal(refused.dispatches, 1);
        assert.deepEqual(await stored(server), saved);
      }
      await server.rejectLogWrite(null);
      assert.deepEqual((await call('account.show')).extra, [saved.levels, saved.slow, saved.expires]);
    }
    await server.diagnosticFault('log read');
    assert.deepEqual((await call('account.show')).lines, []);
    await change(wishes, null, ana, 503);
    await server.expireRequests();
    await server.expireReports();
    await server.seedExpiredAddress();
    const retry = await alarm(server);
    assert.ok(retry.wake > Date.now() && retry.wake <= Date.now() + 60_000);
    assert.equal(await server.hasExpiredAddress(), false);
    await server.diagnosticFault(null);
    assert.deepEqual(await stored(server), saved);
    const earlier = await server.logDeadline(10_000);
    assert.equal((await alarm(server)).wake, earlier);
    await server.logDeadline(-1);
    await server.diagnosticFault('unavailable');
    await server.seedExpiredAddress();
    await alarm(server);
    assert.equal(await server.hasExpiredAddress(), false);
    await server.diagnosticFault(null);
    assert.equal((await stored(server)).expires, null);
    assert.deepEqual((await call('account.show')).lines, []);
    await change(wishes, 15);
    await server.reverseLogClock();
    assert.deepEqual((await call('account.show')).lines, []);
    assert.equal((await stored(server)).expires, null);
    await change(wishes, 15);
    await server.logDeadline(-1);
    assert.deepEqual((await call('account.show')).lines, []); // Expiry also works before the next alarm.
    await change(wishes, 15);
    const beforeRestart = await stored(server);
    await server.serverVersion(versionB);
    await server.diagnosticFault('restart');
    assert.deepEqual((await call('account.show')).lines, []);
    assert.equal((await state(server)).problems, 1); // Failed transition rolled back the history reset.
    await server.diagnosticFault(null);
    await alarm(server, 60_000); // A deployment may first be observed by the count alarm.
    assert.deepEqual(await counts(server), []);
    assert.equal((await stored(server)).expires, null);
    assert.equal((await list()).count, 0);
    await server.serverVersion(versionA);
    assert.deepEqual((await call('account.show')).lines, []);
    assert.equal((await list()).count, 0);
    assert.equal((await stored(server)).changes, beforeRestart.changes);
    for (const bad of [null, secret]) {
      await change(wishes, 15);
      await server.serverVersion(bad);
      await change(wishes, null, manager, 503);
      await server.serverVersion(versionA);
      assert.deepEqual((await call('account.show')).lines, []);
    }
    const beforeSink = await stored(server);
    await server.faultAt('individual sink');
    const committed = await call('server.set_log', wishes);
    await server.faultAt(null);
    assert.deepEqual(JSON.parse(await server.takeReports()), []);
    const afterSink = await stored(server);
    assert.equal(afterSink.changes, beforeSink.changes + 1);
    assert.equal(afterSink.expires, committed.body.expires_at);

    // Only the Server's clock changes, after an actual Workspace call. A failed completion
    // write must not forward the increase or turn a completed operation into an error.
    const hop = async ms => {
      await server.jumpAfterCall(ms);
      const result = await call('harbour/channel.show', { channel: 'general' });
      assert.deepEqual([result.extra, result.lines], [null, []]);
    };
    await server.faultAt('stale timing'); // Even a recognised version cannot vouch for a later generation.
    await hop(0);
    await server.faultAt(null);
    await server.diagnosticFault('log completion');
    await hop(1000);
    await hop(3_600_000);
    assert.deepEqual(await stored(server), afterSink);
    await server.diagnosticFault(null);
    await server.jumpAfterCall(60_000); // A later but still valid completion advances the durable baseline.
    assert.equal((await call('harbour/channel.show', { channel: 'general' })).lines[0].event, 'http.request');
    assert.deepEqual((await call('account.show')).lines, []);
    assert.equal((await stored(server)).expires, null);
    for (const jump of [3_600_000, -60_000]) {
      await change(wishes, 15);
      await hop(jump);
      assert.equal((await stored(server)).expires, null);
      assert.deepEqual((await call('account.show')).lines, []); // Returning to the original clock cannot revive it.
    }
    // The change committed but the entry got no trusted reply. Keep the configured level, never retry.
    const beforeLost = await stored(server);
    const lostChange = await call('server.set_log', wishes, 503, manager, { 'x-check-lost': '1' });
    assert.deepEqual([lostChange.dispatches, lostChange.extra, lostChange.lines], [1, null, []]);
    assert.equal((await stored(server)).changes, beforeLost.changes + 1);
    assert.equal(JSON.parse(await server.takeReports()).length, 1);
    const afterLost = await call('account.show');
    assert.equal(afterLost.lines[0].event, 'http.request');
    assert.doesNotMatch(JSON.stringify(afterLost.body), /http=debug|expires_at|levels/);
    const lostDebug = await call('account.show', {}, 503, ana, { 'x-check-log': 'debug', 'x-check-lost': '1' });
    assert.deepEqual([lostDebug.dispatches, lostDebug.extra, lostDebug.lines[0].event], [1, null, 'http.unavailable']);
  }, versionA);
  console.log('PASS: private temporary logging, floors, actions, eviction, expiry, version boundaries and fail-closed storage');
}
