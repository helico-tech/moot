// A real entry request across the private Server and Workspace, with separate diagnostic RPC faults.
import assert from 'node:assert/strict';
import { held } from './check-routing.mjs';
import { alarm, counts, fixture, sample, state } from './check-report.mjs';

const site = 'https://moot.example';
const browser = name => ({ cookie: `__Host-moot_session=not-a-real-session-${name}`, origin: site });
const admin = browser('ana'), member = browser('ben');
const general = { channel: 'general' };
const slow = { 'x-check-delay': '1', 'x-check-slow': '1ms' };
const privateText = /not-a-real|__Host|192\.0\.2|private-name|00000000-0000|diagnostic_/;

async function installation(mf, seed = false) {
  const { server, list, send } = await fixture(mf);
  if (seed) await server.seed();
  await server.faultAt('unavailable list');
  await server.reportMode('info', 'off', true);
  const team = (await mf.getDurableObjectNamespace('WORKSPACES')).getByName('1');
  async function call(op, status = 200, input = {}, settings = {}, who = admin) {
    const path = op.replace(/([^/]+)$/, 'api/v1/$1');
    const response = await mf.dispatchFetch(`${site}/${path}?not-a-real-secret`, { method: 'POST',
      headers: { 'content-type': 'application/json', 'x-check-log': 'debug', 'x-request-id': '00000000',
        'cf-connecting-ip': '192.0.2.123', 'x-workspace': '555', 'x-user': '777', ...who, ...settings },
      body: JSON.stringify(input) });
    const result = await response.json();
    const { number, body, lines, observations, dispatches } = result;
    assert.equal(result.status, status, JSON.stringify(body));
    assert.equal(dispatches, 1);
    assert.match(number, /^[0-9abcdefghjkmnpqrstvwxyz]{8}$/);
    assert.notEqual(number, '00000000');
    assert.ok(lines.length <= 1 && observations.length <= 1);
    assert.doesNotMatch(JSON.stringify({ lines, observations }), privateText);
    assert.doesNotMatch(JSON.stringify(body), /"(?:observations|diagnostic_|enabled|versionDigest)"/);
    if (status !== 200) assert.equal(body.error.request, number);
    if (lines.length) assert.equal(lines[0].request, number);
    if (observations.length) {
      assert.equal(observations[0].number, number);
      assert.doesNotMatch(JSON.stringify(observations), /"(?:user|account|via|line|path|cause|message)":/);
    }
    return result;
  }
  const unavailable = (headers = {}) => call('harbour/webhook.list', 503, {}, headers);
  const lookup = async number => (await list({ request: number })).items;
  if (seed) await call('workspace.create', 200, { name: 'Team', address: 'harbour' });
  return { server, team, list, send, call, unavailable, lookup };
}

async function transfers(run) {
  const name = 'private-name.txt';
  const upload = 'harbour/file.upload', download = 'harbour/file.download';
  const quiet = { 'x-check-log': 'error' };
  await run(async mf => {
    const { call, lookup, team, server } = await installation(mf, true);
    const token = 'moot_not-a-real-tools';
    await team.token(token, 'manage');
    const tool = async (name, args, headers = slow, code) => {
      const response = await mf.dispatchFetch(site + '/harbour/mcp', { method: 'POST',
        headers: { authorization: 'Bearer ' + token, 'content-type': 'application/json', accept: 'application/json, text/event-stream',
          'x-check-log': 'debug', 'x-request-id': '00000000', ...headers },
        body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }) });
      const result = await response.json();
      assert.deepEqual([result.status, result.dispatches, result.renewed], [200, 1, false]);
      assert.equal(result.body.result.structuredContent?.error?.code, code);
      if (code) assert.equal(result.body.result.structuredContent.error.request, result.number);
      assert.doesNotMatch(JSON.stringify(result.body), /diagnostics|generation|http=debug/);
      return result;
    };
    const observed = async (reply, op, via, workspace = 1, event = 'http.slow') => {
      const { lines, observations, number } = reply;
      assert.deepEqual(observations.map(o => [o.number, o.http.op, o.http.workspace]), [[number, op, workspace]]);
      assert.doesNotMatch(JSON.stringify({ lines, observations }), /private-name|aGk=|not-a-real|__Host|digest/);
      assert.deepEqual((await lookup(number)).map(p => p.event), [event]);
      for (const line of lines) assert.deepEqual([line.event, line.via, line.request, line.user, line.workspace],
        [event, via, number, workspace ?? undefined, workspace ?? undefined]);
    };
    await server.keyMode('info');
    await team.expiryFault('touch');
    const info = await tool('server_info', {});
    await team.expiryFault(null);
    assert.deepEqual(info.observations.map(o => [o.http.op, o.http.workspace]), [['server.info', null]]);
    assert.deepEqual(info.lines.map(l => [l.event, l.user, l.workspace]), [['http.slow', undefined, undefined]]);
    assert.deepEqual(JSON.parse(await server.takeReports()).map(l => [l.event, l.user, l.workspace, l.request]),
      [['db.not_noted', 1, 1, info.number]]);
    assert.deepEqual((await lookup(info.number)).map(p => p.event).sort(), ['db.not_noted', 'http.slow']);
    const failed = await tool('webhook_list', {}, {}, 'unavailable');
    await observed(failed, 'webhook.list', 'mcp', 1, 'http.unavailable');
    assert.equal(failed.lines.length, 1, 'logical refusal, not HTTP 200');
    await server.faultAt(null);
    const made = await tool('file_upload', { name, content: 'aGk=' });
    await observed(made, 'file.upload', 'mcp');
    assert.equal(made.lines.length, 1);
    const file_id = made.body.result.structuredContent.file.id;
    const get = { file_id, inline: true };
    const read = await call(download, 200, get, slow);
    await observed(read, 'file.download', 'web');
    assert.equal(read.lines.length, 1);
    await observed(await call(upload, 401, { name }, slow, {}), 'file.upload', 'web', null);
    await observed(await tool('file_download', { file_id }), 'file.download', 'mcp');
    await call('server.set_log', 200, { log: 'http=debug' });
    const cleared = await held(server, 'hold get', () => tool('file_download', get, quiet),
      () => call('server.set_log', 200, {}));
    assert.deepEqual([cleared.body.result.content[1].text, cleared.extra, cleared.lines], ['hi', null, []]);
    const bucket = await mf.getR2Bucket('FILES');
    await bucket.delete((await bucket.list()).objects[0].key);
    await observed(await tool('file_download', get, slow, 'not_found'), 'file.download', 'mcp');
    await observed(await call(download, 404, { file_id }, slow), 'file.download', 'web');
    await server.rejectLogWrite('problem');
    const saved = await call(upload, 200, { name, content: 'eA==' }, slow);
    await server.rejectLogWrite(null);
    assert.deepEqual([saved.observations.length, saved.lines.length, await lookup(saved.number)], [1, 1, []]);
    assert.equal(JSON.parse(await team.fileCounts()).files, 2);
    const lost = await call(upload, 503, { name }, { ...quiet, 'x-check-lost': '1' });
    assert.deepEqual([lost.observations, lost.extra, lost.renewed], [[], null, false]);
    assert.ok(await server.fits(50 * 1024 * 1024));
  }, 'http-transfer');
  console.log('PASS: terminal HTTP and resolved MCP file observations, logical refusals, missing R2 data and failed history writes');

  await run(async mf => {
    const { call, server, team } = await installation(mf, true);
    const raise = () => call('server.set_log', 200, { log: 'http=debug' });
    const send = content => call(upload, 200, { name, content }, quiet);
    await raise();
    const made = await held(server, 'hold put', () => send('aGk='), () => server.logDeadline(-1));
    assert.deepEqual([made.extra, made.lines], [null, []], 'expired while staging');
    await raise();
    const get = { file_id: made.body.file.id, inline: true };
    const read = () => call(download, 200, get, quiet);
    const blocked = await held(server, 'hold get', read, () => server.rejectLogWrite('resume'));
    assert.deepEqual([blocked.body.content, blocked.extra, blocked.lines], ['hi', null, []]);
    await server.rejectLogWrite(null);
    const ok = await read();
    assert.equal(ok.lines[0].event, 'http.request');
    const stale = await held(server, 'hold get', read, async () => {
      await server.serverVersion('00000000-0000-4000-8000-000000000002');
      await raise();
      await server.serverVersion('00000000-0000-4000-8000-000000000001');
      await raise(); // A to B to A: a matching deployment alone cannot revive the old run.
    });
    assert.deepEqual([stale.body.content, stale.extra, stale.lines], ['hi', null, []]);
    const discarded = await held(server, 'hold put', () => call(upload, 401, { name, content: 'eA==' }, slow),
      () => server.forget(11));
    assert.deepEqual([discarded.renewed, discarded.observations.length, discarded.observations[0].http.workspace], [false, 1, 1]);
    assert.equal((await (await mf.getR2Bucket('FILES')).list()).objects.length, 1, 'no staged bytes after refusal');
    assert.equal(JSON.parse(await team.fileCounts()).files, 1);
    assert.ok(await server.fits(50 * 1024 * 1024));
  }, 'http-transfer-run');
  console.log('PASS: a transfer uses its original run and final policy, never loses a committed reply to a failed refresh');
}

export async function httpProblems(run) {
  await transfers(run);
  await run(async mf => {
    const { call, lookup } = await installation(mf, true);
    const approval = await call('harbour/invite.create', 200, {}, slow);
    assert.deepEqual(approval.lines.map(line => [line.event, line.workspace, line.user]), [['http.slow', 1, 1]]);
    assert.deepEqual(approval.observations.map(o => [o.http.op, o.http.workspace]), [['invite.create', 1]]);
    assert.equal((await lookup(approval.number))[0].count, 1);
  }, 'http-slow-approval');
  console.log('PASS: slow approval has one trusted Workspace observation and caller only on the line');
  const versionA = '00000000-0000-4000-8000-000000000001';
  const versionB = '00000000-0000-4000-8000-000000000002';
  const defer = { 'x-check-observation': 'defer' };
  let pending, initial;
  const runState = async server => JSON.parse(await server.logRun());
  await run(async mf => {
    const before = Date.now();
    const { unavailable, server } = await installation(mf, true);
    pending = (await unavailable(defer)).observations[0];
    initial = await runState(server);
    assert.equal(initial.generation, 1);
    assert.ok(initial.started_at >= before && initial.started_at <= Date.now());
  }, 'http-deployment');
  await run(async mf => {
    const { server, call, unavailable, list, lookup } = await installation(mf);
    assert.deepEqual(await runState(server), initial);
    await server.httpProblem(JSON.stringify(pending));
    assert.equal((await lookup(pending.number)).length, 1, 'same deployment after eviction');
    const stale = (await unavailable(defer)).observations[0];
    await server.serverVersion(null);
    await call('account.show');
    assert.deepEqual(await runState(server), initial);
    await server.serverVersion(versionB);
    await server.diagnosticFault('restart');
    await call('account.show');
    assert.deepEqual(await runState(server), initial);
    assert.equal((await state(server)).problems, 1);
    await server.diagnosticFault(null);
    const restart = Date.now();
    await call('account.show');
    const second = await runState(server);
    assert.equal(second.generation, 2);
    assert.ok(second.started_at >= restart && second.started_at <= Date.now());
    await server.serverVersion(versionA);
    await call('account.show');
    assert.equal((await runState(server)).generation, 3);
    const active = await call('server.set_log', 200, { log: 'http=debug' });
    await server.httpProblem(JSON.stringify(stale), active.body.expires_at);
    assert.equal(JSON.parse(await server.logState()).expires, active.body.expires_at);
    assert.deepEqual((await list()).items, [], 'an old observation cannot cross a rollback');
    await unavailable();
    await server.lastRun();
    await server.serverVersion(versionB);
    await call('account.show');
    assert.equal((await runState(server)).generation, Number.MAX_SAFE_INTEGER);
    assert.equal((await state(server)).problems, 1, 'a failed increment cannot clear the run');
  }, 'http-deployment');
  console.log('PASS: HTTP observations survive eviction but not a committed A to B to A transition; no reset on failure');
  await run(async mf => {
    const { server, call, unavailable, lookup } = await installation(mf, true);
    for (const jump of ['expiry', 'backward', 'forward']) {
      const change = await call('server.set_log', 200, { log: 'http=debug' });
      const delayed = await unavailable(defer);
      assert.ok(delayed.extra);
      const at = jump === 'expiry' ? change.body.expires_at : Date.now() + (jump === 'backward' ? -60_000 : 60_000);
      await server.httpProblem(JSON.stringify(delayed.observations[0]), at);
      // Now the real clock is back within the override's original lifetime.
      const next = await call('account.show', 200, {}, { 'x-check-log': 'error' });
      assert.deepEqual([next.extra, next.lines], [null, []], jump);
      assert.equal(JSON.parse(await server.logState()).expires, null);
      assert.equal((await lookup(delayed.number)).length, 1);
    }
  }, 'http-expiry');
  console.log('PASS: delayed HTTP observations reconcile temporary log expiry and clock reversals only for their own run');
  let previous;
  await run(async mf => {
    const { server, call, list, send, unavailable, lookup } = await installation(mf, true);
    await call('workspace.create', 200, { name: 'Other', address: 'bikes' });
    const fast = await call('harbour/channel.show', 200, general);
    const refused = await call('harbour/channel.show', 404, { channel: 'private-name' });
    const reading = await call('account.show', 200, {}, { 'x-check-read': 'slow', 'x-check-slow': '150ms' });
    for (const result of [fast, refused, reading]) {
      assert.deepEqual(result.observations, []);
      assert.equal(result.lines[0].level, 'debug');
      assert.doesNotMatch(JSON.stringify(result.lines), /"(?:account|user|workspace)":/);
    }
    const lost = await call('harbour/channel.show', 503, general, { 'x-check-lost': '1' });
    assert.deepEqual(lost.observations, []);
    assert.equal(lost.lines[0].event, 'http.unavailable');
    assert.ok(!('workspace' in lost.lines[0]));
    assert.equal((await list()).count, 0);
    const quiet = await unavailable({ 'x-check-log': 'error' });
    assert.deepEqual(quiet.lines, []);
    assert.equal(quiet.observations[0].enabled, false);
    assert.equal((await lookup(quiet.number))[0].count, 1);
    const one = await unavailable(slow); // Failure wins even over the slow threshold.
    assert.deepEqual([one.lines[0].event, one.lines[0].user, one.lines[0].workspace], ['http.unavailable', 1, 1]);
    const repeated = await unavailable();
    assert.deepEqual(repeated.lines, []);
    const [same] = await lookup(repeated.number);
    assert.deepEqual(same.requests, [quiet.number, one.number, repeated.number]);
    assert.equal(same.count, 3);
    assert.match(same.line, /^Could not be done now\. ms=\d+\.0 cause=unavailable op=webhook\.list workspace=1$/);
    const other = await call('bikes/webhook.list', 503);
    assert.equal(other.lines[0].workspace, 2);
    const who = await call('account.show', 200, {}, slow);
    assert.deepEqual([who.lines[0].event, who.lines[0].account], ['http.slow', 11]);
    assert.ok(who.lines[0].ms >= 10);
    for (const key of ['user', 'workspace', 'db_ms', 'waited_ms', 'seq']) assert.ok(!(key in who.lines[0]));
    const page = await call('harbour/channel.show', 200, general, slow);
    assert.deepEqual([page.lines[0].workspace, page.lines[0].user], [1, 1]);
    const missing = await call('harbour/channel.show', 404, { channel: 'private-name' }, slow);
    assert.deepEqual(missing.lines, []);
    assert.equal((await lookup(page.number))[0].count, 2);
    for (const address of ['harbour', 'missing']) {
      const denied = await call(`${address}/channel.show`, 404, general, slow, member);
      assert.equal(denied.observations[0].http.workspace, null);
      assert.doesNotMatch(JSON.stringify(denied.lines), /"(?:user|workspace|account)":/);
      assert.doesNotMatch((await lookup(denied.number))[0].line, /workspace=/);
    }
    await send(sample);
    previous = await list();
    assert.equal(previous.count, 6);
    assert.equal(previous.items[0].event, 'app.failed');
    assert.doesNotMatch(JSON.stringify(previous), /user=|account=|via=|private-name|not-a-real|192\.0\.2/);
    const raw = await server.reportFields();
    assert.doesNotMatch(raw, privateText);
    assert.doesNotMatch(raw, /"(?:user|account|via|request|line|path|cause|message)"\s*:/);
    const first = await list({ limit: 2 });
    const rest = await list({ cursor: first.next_cursor });
    assert.deepEqual([...first.items, ...rest.items], previous.items);
    await list({}, 403, member);
  }, 'http-history');
  await run(async mf => {
    const { server, list, unavailable, call, lookup } = await installation(mf);
    assert.deepEqual(await list(), previous);
    const again = await unavailable();
    assert.deepEqual(again.lines, []);
    await alarm(server, 60_000);
    const lines = await counts(server);
    assert.equal(lines.length, 3);
    const held = lines.find(line => line.event === 'http.unavailable');
    assert.deepEqual([held.count, held.op, held.workspace, held.cause, held.ms],
      [2, 'webhook.list', 1, 'unavailable', again.observations[0].http.ms]);
    assert.equal(lines.filter(line => line.event === 'http.slow').length, 2);
    assert.doesNotMatch(JSON.stringify(lines), /"(?:request|account|user|via)":/);
    await alarm(server, 600_000);
    assert.deepEqual(await counts(server), []);
    assert.equal((await state(server)).keys, 0);
    await call('server.set_log', 200, { log: 'http=warn', slow: '1ms' });
    const unknown = await call('private-name', 404, {}, { 'x-check-delay': '1', 'x-check-log': 'error' });
    assert.deepEqual([unknown.lines[0].event, unknown.lines[0].op], ['http.slow', '/api/v1/{op}']);
    assert.match((await lookup(unknown.number))[0].line, /op=\/api\/v1\/\{op\}$/);
  }, 'http-history');
  console.log('PASS: typed HTTP problems and mixed history, filtered lines, verified workspace grouping, admission privacy, counting and eviction');

  await run(async mf => {
    const { server, team, call, lookup, list, unavailable } = await installation(mf, true);
    await team.expiryFault('handler');
    const numbers = [];
    for (let i = 0; i < 63; i++) {
      const broken = await call('harbour/channel.show', 500, general);
      if (i < 60) assert.deepEqual([broken.lines[0].event, broken.lines[0].cause, broken.lines[0].user], ['http.failed', 'internal', 1]);
      else assert.deepEqual(broken.lines, []);
      numbers.push(broken.number);
    }
    await team.expiryFault(null);
    const [issue] = (await list()).items;
    assert.deepEqual([issue.count, issue.requests, issue.level], [63, numbers.slice(-20), 'error']);
    assert.deepEqual(await lookup(numbers[0]), []);
    assert.equal((await state(server)).keys, 0, 'each failure has its own line, never a keyed hold');
    assert.equal((await unavailable()).lines.length, 1, 'budgets are per event');
    await alarm(server, 60_000);
    const [overflow] = await counts(server);
    assert.deepEqual(overflow, { event: 'http.failed', time: overflow.time, since: overflow.since,
      level: 'error', message: 'Failed. This is a bug.', others: 3 });
  }, 'http-budget');
  console.log('PASS: 60 individual http.failed lines per minute, grouped history, bounded request numbers and independent overflow');

  await run(async mf => {
    const { server, call, list, unavailable, lookup } = await installation(mf, true);
    const noBinding = await unavailable({ 'x-check-observation': 'binding' });
    assert.deepEqual(noBinding.observations, []);
    assert.equal(noBinding.lines[0].event, 'http.unavailable');
    assert.deepEqual(await lookup(noBinding.number), []);
    await server.diagnosticFault('commit');
    const completed = await call('account.show', 200, {}, slow);
    assert.equal(completed.lines[0].event, 'http.slow');
    const filtered = await unavailable({ 'x-check-log': 'error' });
    assert.deepEqual(filtered.lines, []);
    await server.diagnosticFault(null);
    assert.equal((await list()).count, 0);
    for (const fault of ['unavailable', 'full', 'commit']) {
      await server.diagnosticFault(fault);
      const result = await unavailable();
      assert.equal(result.lines[0].event, 'http.unavailable');
      await server.diagnosticFault(null);
      assert.deepEqual(await lookup(result.number), []);
    }
    for (const fault of ['bad', 'version']) {
      const result = await unavailable({ 'x-check-observation': fault });
      assert.equal(result.lines.length, 1);
      await server.serverVersion(versionA);
      assert.deepEqual(await lookup(result.number), []);
    }
    const rejected = await unavailable({ 'x-check-observation': 'reject' });
    assert.deepEqual(rejected.lines, []);
    assert.equal((await lookup(rejected.number))[0].count, 1);
    const late = await call('server.check', 503, {}, { 'x-check-observation': 'late' });
    assert.equal(late.lateAfterResponse, true);
    assert.deepEqual(late.lines, []);
    assert.equal((await lookup(late.number))[0].count, 1);
    const second = await unavailable({ 'x-check-observation': 'reject' });
    assert.deepEqual(second.lines, []);
    assert.equal((await lookup(second.number))[0].count, 2);
    await alarm(server, 60_000);
    assert.equal((await counts(server))[0].count, 1);
    await unavailable();
    await server.corruptHttp();
    await alarm(server, 600_000);
    assert.deepEqual(await counts(server), []);
    await server.corruptHttpProblem();
    assert.equal((await list({}, 500)).error.code, 'internal');
  }, 'http-faults');
  console.log('PASS: HTTP problem rollback, ambiguous and late decisions, stale run refusal and malformed persisted fields');
}
