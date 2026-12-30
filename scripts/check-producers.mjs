// A private Server sink, separate from the entry's single HTTP outcome.
import assert from 'node:assert/strict';
import { fixture, renew } from './check-routing.mjs';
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

async function terminalUses(run) {
  for (const kind of ['address', 'upload', 'download']) {
    await run(async mf => {
      const { server, call, create, team } = await fixture(mf);
      await server.seed();
      await create('harbour');
      const browser = await renew(mf, admin, await call('account.sign_in_link', {}));
      const inline = { name: 'private-name.txt', content: 'aGk=' };
      const input = kind === 'address' ? { name: inline.name } : kind === 'upload' ? inline
        : { file_id: (await call('harbour/file.upload', inline, browser)).file.id, inline: true };
      const op = kind === 'download' ? 'file.download' : 'file.upload';
      await server.producerMode('info');
      await server.providerSession(browser.cookie, true);
      await server.diagnosticFault('touch');
      const response = await mf.dispatchFetch(`${site}/harbour/api/v1/${op}`, { method: 'POST',
        headers: { ...browser, 'content-type': 'application/json' }, body: JSON.stringify(input) });
      const number = response.headers.get('x-request-id');
      assert.equal(response.status, 200);
      assert.equal(response.headers.has('set-cookie'), false);
      const result = await response.json();
      if (kind === 'download') assert.equal(result.content, 'hi');
      else assert.ok(kind === 'upload' ? result.file : result.upload_url);
      assert.equal(JSON.parse(await team(1).fileCounts()).files, kind === 'address' ? 0 : 1);
      await server.diagnosticFault(null);
      const lines = await take(server);
      assert.deepEqual(lines.map(l => [l.event, l.what, l.op, l.via, l.workspace, l.user, l.request]),
        [['db.not_noted', 'session', op, 'web', 1, 1, number]]);
      assert.equal((await call('server.list_problems', { request: number }, browser)).items[0].count, 1);
      assert.ok(await server.fits(50 * 1024 * 1024));
      // The list call renewed the session. A second file call cannot fail a write that is not due.
      await server.diagnosticFault('touch');
      await call('harbour/file.upload', { name: inline.name }, browser);
      await server.diagnosticFault(null);
      assert.deepEqual(await take(server), []);
      assert.equal((await call('server.list_problems', { request: number }, browser)).items[0].count, 1);
    }, 'producer-file-' + kind);
  }
  console.log('PASS: failed hourly file renewals warn once without renewing a cookie or replaying a transfer');

  const rpc = async (mf, path, who, name, args = {}, code) => {
    const response = await mf.dispatchFetch(`${site}/${path}mcp`, { method: 'POST',
      headers: { ...who, 'content-type': 'application/json', accept: 'application/json, text/event-stream',
        'user-agent': 'moot/cli', 'x-request-id': '00000000' },
      body: JSON.stringify({ jsonrpc: '2.0', method: 'tools/call', params: { name, arguments: args }, id: 1 }) });
    assert.equal(response.status, 200);
    const number = response.headers.get('x-request-id');
    assert.notEqual(number, '00000000');
    const { result } = await response.json();
    assert.equal(result.structuredContent.error?.code, code, name);
    if (code) assert.equal(result.structuredContent.error.request, number);
    return number;
  };
  await run(async mf => {
    const { server, create, team, list } = await installation(mf);
    await create('harbour');
    await team(1).seedWriter();
    await server.producerMode('info');
    await team(1).seedWriter('temporary');
    await team(1).expiryFault('touch');
    await server.faultAt('revoke after lookup');
    await rpc(mf, 'harbour/', token('not-a-real-temporary'), 'server_info', {}, 'unauthorized');
    assert.deepEqual(await take(server), [], 'an expired credential is not a failed write');
    const info = () => rpc(mf, 'harbour/', token('not-a-real-writer'), 'server_info');
    await server.faultAt('lost MCP touch');
    await info();
    assert.deepEqual(await take(server), [], 'an unanswered touch is not a confirmed failed write');
    await server.faultAt(null);
    const number = await info();
    assert.equal(await team(1).writerUsage(), null);
    const lines = await take(server);
    assert.deepEqual(lines.map(l => [l.event, l.what, l.op, l.via, l.workspace, l.user, l.request]),
      [['db.not_noted', 'token', 'server.info', 'mcp', 1, 1, number]]);
    assert.deepEqual((await list()).map(p => [p.count, p.requests]), [[1, [number]]]);
    await team(1).expiryFault(null);
    await info();
    assert.ok(await team(1).writerUsage());
    assert.deepEqual(await take(server), []);
  }, 'producer-mcp-info');
  console.log('PASS: only a confirmed failed workspace bearer touch warns on the MCP server.info exception');
  await run(async mf => {
    const { server } = await installation(mf);
    await server.producerMode('info');
    assert.equal(await server.usedToken('check'), null);
    await server.diagnosticFault('touch');
    const refused = await rpc(mf, '', reader, 'server_check', {}, 'forbidden');
    const warnings = await take(server);
    assert.deepEqual(warnings.map(l => [l.event, l.what, l.op, l.via, l.request]),
      [['db.not_noted', 'server_token', 'server.check', 'mcp', refused]]);
    assert.equal(await server.usedToken('check'), null);
    await server.diagnosticFault(null);
    await rpc(mf, '', reader, 'server_check', {}, 'forbidden');
    assert.ok(await server.usedToken('check'), 'a refused resolved server.check still uses the token');
    assert.deepEqual(await take(server), []);
  }, 'producer-mcp-check');
  console.log('PASS: a refused MCP server.check notes token use without a wrong-key warning');
  await run(async mf => {
    const { server } = await installation(mf);
    await server.producerMode('info');
    const number = await rpc(mf, '', manager, 'server_set_log', { log: 'http=debug' });
    const lines = await take(server);
    assert.deepEqual(lines.map(l => [l.event, l.op, l.via, l.request]),
      ['action.done', 'server.log_changed'].map(event => [event, 'server.set_log', 'mcp', number]));
    assert.equal(JSON.parse(await server.logState()).changes, 1);
  }, 'producer-mcp-log');
  console.log('PASS: the MCP log change and its audit use the same trusted source and request number');
}

export async function producers(run) {
  await terminalUses(run);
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
    await server.producerMode('info,http=error');
    assert.deepEqual((await send('account.show', 401, wrong)).lines, []);
    assert.equal(await server.addressBucket('token', '192.0.2.77'), 1);
    assert.deepEqual((await send('account.show', 429, wrong)).lines, []);
    await alarm(server, 60_000);
    const lines = await counts(server);
    assert.deepEqual(lines, [{ level: 'info', event: 'auth.bad_key', time: lines[0].time, since: lines[0].since,
      count: 4, kind: 'token', message: 'A key that does not work.' }]);
    assert.deepEqual((await list()).map(p => [p.line, p.requests]), [['Too many tries. limit=others', []]]);
    await server.producerMode('error');
    assert.deepEqual((await send('account.show', 401, session('unknown'))).lines, []);
    await send('server.set_log', 200, admin, { log: 'auth=info' });
    await server.diagnosticFault('unavailable');
    assert.deepEqual((await send('account.show', 401, session('unknown'))).lines, []);
    await server.diagnosticFault(null);
    assert.equal((await send('account.show', 401, session('unknown'))).lines[0].kind, 'session');
  }, 'producer-keys');
  console.log('PASS: typed wrong keys after lookup only, not missing keys, grants or wrong sites; only warnings enter history');
  await addresses(run);
  await transportKeys(run);

  await run(async mf => {
    const { server, team, create, send, list } = await installation(mf);
    await create('harbour');
    const harbour = team(1);
    const key = 'moot_not-a-real-approver';
    await harbour.token(key, 'manage');
    const who = { authorization: 'Bearer ' + key };
    await server.producerMode('info');
    await server.almostExpired();
    await server.diagnosticFault('touch');
    await harbour.expiryFault('touch');
    const session = await send('harbour/invite.create');
    const approval = await send('harbour/invite.create', 403, who);
    assert.equal(approval.body.error.code, 'needs_person');
    const registration = await send('harbour/invite.start', 404, who,
      { name: 'Dia', handle: 'dia', token: 'not-a-real-wrong-invite' });
    for (const [result, what] of [[session, 'session'], [approval, 'token']]) {
      const warnings = result.lines.filter(line => line.event === 'db.not_noted');
      assert.deepEqual(warnings.map(line => [line.what, line.workspace, line.user]), [[what, 1, 1]]);
    }
    await server.diagnosticFault(null);
    // Registration is the second token warning. It counts without repeating the individual line.
    assert.deepEqual(registration.lines.map(line => [line.event, line.kind, line.via]), [['auth.bad_key', 'invite', 'api']]);
    assert.doesNotMatch(JSON.stringify(registration.lines), /workspace|user|account|digest/);
    assert.equal((await server.guesses('192.0.2.77')).tries, 1);
    const problems = (await list()).filter(p => p.event === 'db.not_noted');
    assert.deepEqual(problems.map(p => p.count).sort(), [1, 2]);
    assert.deepEqual(problems.flatMap(p => p.requests).sort(), [session.number, approval.number, registration.number].sort());
  }, 'producer-approval');
  console.log('PASS: failed approval and registration touches retain trusted member context once');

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

async function addresses(run) {
  const a = '2001:db8:1:2::', b = '192.0.2.77';
  const guessing = { event: 'auth.guessing', level: 'warn',
    message: 'Many wrong keys come from one address. Often a script with an old one.' };
  const limited = { event: 'http.limited', level: 'warn', message: 'Too many tries.', limit: 'others' };
  async function setup(mf) {
    const { server, call } = await fixture(mf);
    await server.producerMode('warn');
    const send = async (ip, status = 401, who = wrong, op = 'account.show', body = {}) => {
      const answer = await call(op, body, { ...who, 'cf-connecting-ip': ip, 'x-forwarded-for': '192.0.2.42' }, status);
      assert.doesNotMatch(JSON.stringify(answer), /not-a-real|2001:db8|192\.0\.2|diagnostic_|guessing|limited limit/);
      return JSON.parse(await server.takeReports());
    };
    const quiet = async (...args) => assert.deepEqual(await send(...args), []);
    const list = async () => (await call('server.list_problems', {})).items;
    return { server, send, quiet, list };
  }
  let first, refusal;
  await run(async mf => {
    const { server, send, quiet } = await setup(mf);
    const setupInput = { token: 'not-a-real-key', workspace_name: 'Team', workspace_address: 'team', name: 'Owner', handle: 'owner' };
    await quiet(a + '1', 404, { origin: site }, 'setup.start', setupInput);
    await server.seed();
    await quiet(a + '2', 401, session('expired'));
    await quiet(a + '3', 404, admin, 'auth.use_link', { token: 'not-a-real-key' });
    await quiet(a + '4', 404, admin, 'invite.show', { url: site + '/harbour/invite#not-a-real-invite' });
    await quiet(a + '5', 401, wrong, 'missing/channel.show');
    await quiet(a + '6', 403, { cookie: admin.cookie });
    await quiet(a + '7', 401, {});
    await quiet(a + '8', 400, admin, 'auth.use_link', {});
    await quiet('not-a-real-ip');
    await quiet('2001:db8:1:3::1');
    await quiet('::ffff:' + b);
    for (let i = 0; i < 14; i++) await quiet(a + 'cafe');
    assert.equal((await server.guesses(a)).tries, 19);
    assert.equal((await server.guesses(b)).tries, 1);
    assert.equal((await server.guesses(a)).windows, 3);
    assert.equal(await server.addressBucket('token', a), 1);
    const lines = await send(a + 'abcd', 429);
    [first, refusal] = lines.map(l => l.time);
    assert.deepEqual(lines, [{ ...guessing, time: first, ip: a, tries: 20 }, { ...limited, time: refusal, ip: a }]);
    await quiet(a + '9', 401, session('expired'));
    await quiet(a + '8', 403, { cookie: admin.cookie }); // A new bucket may have collected the earlier one.
    assert.equal(await server.addressBucket('site', a), 1);
    await quiet(a + '8', 429, { cookie: admin.cookie }); // Counts for the limit, not guessing.
    assert.ok((await state(server)).wake);
  }, 'producer-addresses');
  await run(async mf => {
    const { server, quiet, list } = await setup(mf);
    await quiet(a + '11', 401, session('expired'));
    assert.equal((await server.guesses(a)).tries, 22);
    const problems = await list();
    assert.deepEqual(problems.map(p => [p.event, p.count, p.line, p.requests]), [
      ['auth.guessing', 3, guessing.message + ' tries=22', []], ['http.limited', 2, 'Too many tries. limit=others', []],
    ]);
    const fields = JSON.parse(await server.reportFields()).map(row => JSON.parse(row.fields));
    assert.deepEqual(fields.filter(f => f.Guessing), Array(2).fill({ Guessing: { tries: 22 } }));
    assert.deepEqual(fields.filter(f => f.Limited), Array(2).fill({ Limited: { limit: 'others' } }));
    await alarm(server, -86_400_000);
    assert.deepEqual(await counts(server), []);
    await alarm(server, 60_000);
    const lines = (await counts(server)).sort((l, r) => l.event.localeCompare(r.event));
    assert.deepEqual(lines, [
      { ...guessing, time: lines[0].time, tries: 22, count: 2, since: first },
      { ...limited, time: lines[1].time, count: 1, since: refusal },
    ]);
    await quiet(a + '1', 401, session('expired'));
    assert.equal((await server.guesses(a)).tries, 23);
    await server.serverVersion('00000000-0000-4000-8000-000000000002');
    await alarm(server, 600_000);
    assert.deepEqual(await counts(server), []);
    assert.deepEqual(await list(), []);
    assert.equal((await server.guesses(a)).windows, 0);
    await server.serverVersion('00000000-0000-4000-8000-000000000001');
    await quiet(a + '2', 401, session('expired'));
    assert.equal((await server.guesses(a)).tries, 1);
  }, 'producer-addresses');
  console.log('PASS: mixed wrong keys, /64 and mapped IPv4, twentieth on 429, redacted repeats across eviction, reversal and deployment');

  await run(async mf => {
    const { server, send, quiet, list } = await setup(mf);
    await server.seed();
    const start = Date.now();
    for (const [offset, tries] of [[0, 1], [599_999, 2], [600_000, 1], [600_001, 2]]) {
      const at = start + offset;
      await server.timingClock(at, at, at, at);
      await quiet(b);
      assert.equal((await server.guesses(b)).tries, tries);
    }
    await quiet(b, 404, admin, 'auth.use_link', { token: 'not-a-real-key' });
    await server.emptyLinks(b);
    const links = await send(b, 429, admin, 'auth.use_link', { token: 'not-a-real-key' });
    assert.deepEqual(links, [{ ...limited, limit: 'links', ip: b, time: links[0].time }]);
    assert.equal((await server.guesses(b)).tries, 3); // No lookup took place on the pre-admission refusal.
    await quiet(b, 200, {}, 'server.info');
    assert.equal(await server.addressBucket('anonymous', b), 1);
    const anonymous = await send(b, 429, {}, 'server.info');
    assert.deepEqual(anonymous, [{ ...limited, ip: b, time: anonymous[0].time }]);
    for (let i = 0; i < 16; i++) await quiet(b);
    await server.rejectLogWrite('problem');
    await quiet(b);
    assert.equal(await server.addressBucket('token', b), 1);
    await quiet(b, 429);
    assert.equal((await server.guesses(b)).tries, 19);
    await server.rejectLogWrite(null);
    assert.equal((await list()).length, 2);
    const recovered = await send(b, 401, session('expired'));
    assert.deepEqual(recovered, [{ ...guessing, tries: 20, ip: b, time: recovered[0].time }]);
    await alarm(server, 600_000);
    assert.equal((await server.guesses(b)).windows, 0);
  }, 'producer-address-clock');

  await run(async mf => {
    const { server, quiet, send, list } = await setup(mf);
    await server.seed();
    for (let i = 0; i < 19; i++) {
      await quiet(a + '1');
      await quiet(b);
    }
    await server.producerMode('error');
    await quiet(a + '2');
    await server.producerMode('warn');
    for (const [ip, tries] of [[a, 21], [b, 20]]) {
      const lines = await send(ip);
      assert.deepEqual(lines, [{ ...guessing, ip, tries, time: lines[0].time }]);
    }
    await quiet(a + '3');
    await quiet(b);
    await quiet(b);
    assert.deepEqual((await list()).map(p => [p.count, p.requests]), [[3, []], [3, []]]);
    await alarm(server, 60_000);
    assert.deepEqual((await counts(server)).map(l => [l.tries, l.count, l.ip]).sort(), [[22, 1, undefined], [22, 2, undefined]]);
  }, 'producer-separate-addresses');

  await run(async mf => {
    const { server, quiet, send, list } = await setup(mf);
    await server.seed();
    for (let i = 0; i < 19; i++) await quiet(b);
    await server.fillGuesses();
    for (let i = 1; i <= 21; i++) await quiet(`198.51.100.${i}`);
    assert.deepEqual(await list(), []);
    assert.equal((await server.guesses(a)).windows, 1000);
    const warned = await send(b);
    assert.deepEqual(warned, [{ ...guessing, ip: b, tries: 20, time: warned[0].time }]);
    await server.fillKeys();
    for (const ip of ['198.51.100.1', '198.51.100.2']) {
      await quiet(ip);
      assert.equal(await server.addressBucket('token', ip), 1);
      await quiet(ip, 429);
    }
    assert.deepEqual((await list()).map(p => [p.event, p.count]), [['http.limited', 1], ['http.limited', 1], ['auth.guessing', 1]]);
    assert.equal((await state(server)).others, null);
    await alarm(server, 600_000);
    const after = await server.guesses(a);
    assert.ok(after.windows > 0 && after.windows <= 968);
    assert.ok((await state(server)).wake <= Date.now() + 1000);
    await quiet(a + '1');
    assert.equal((await server.guesses(a)).tries, 1);
  }, 'producer-address-cap');
  console.log('PASS: first-key windows, independent limits, failed diagnostic SQL, bounded indexed expiry and no pooled address overflow');
}

// Use the real entry and existing private adapters. Only the fixture sets the MCP and hook peer.
async function transportKeys(run) {
  const group = '2001:db8:4:5::';
  const other = { ...admin, origin: 'https://other.example' };
  const request = { name: 'Dia', handle: 'dia', token: 'not-a-real-invite' };
  await run(async mf => {
    const { server, create, team, send } = await installation(mf);
    await create('harbour');
    await team(1).seed();
    await server.producerMode('info');
    const invite = 'harbour/invite.';
    await send(invite + 'start', 200, {}, request);
    await send(invite + 'start', 400, {}, {});
    await send(invite + 'use_provider', 403, other, request);
    assert.equal((await server.guesses('192.0.2.77')).tries, null);
    // Native link_of classifies the handler result, even if a missing provider prevented lookup.
    const absent = await send(invite + 'use_provider', 404, {}, request);
    assert.equal(absent.body.error.message, 'This server has no login provider.');
    assert.equal(absent.lines[0].kind, 'invite');
    const bad = await send(invite + 'start', 404, {}, { ...request, token: 'not-a-real-wrong-invite' });
    assert.notEqual(bad.body.error.message, absent.body.error.message);
    assert.equal((await server.guesses('192.0.2.77')).tries, 2);
  }, 'producer-provider-invite');
  console.log('PASS: native link classification includes missing providers, not malformed inputs or origin refusals');

  await run(async mf => {
    const { server, create, call, team } = await fixture(mf);
    await server.seed();
    await create('harbour');
    await team(1).seed();
    await call('invite.join', { url: site + '/harbour/invite#not-a-real-invite' }, member);
    await team(1).seedWebhookOperations(Date.now());
    await server.setPeer(group + '2');
    const tries = async n => assert.equal((await server.guesses(group)).tries, n);
    const from = who => ({ 'cf-connecting-ip': group + '1', 'x-forwarded-for': '192.0.2.42', 'x-request-id': '00000000', ...who });
    const http = async (path, status, who, method = 'POST', body = '{}') => {
      const response = await mf.dispatchFetch(site + path, { method, headers: from(who), body: method === 'POST' ? body : undefined });
      const text = await response.text();
      assert.equal(response.status, status, `${path}: ${text.slice(0, 256)}`);
      assert.doesNotMatch(text, /not-a-real|2001:db8|diagnostic_|auth\.bad_key|auth\.guessing/);
      if (status === 429) {
        assert.equal(response.headers.get('retry-after'), String(JSON.parse(text).error.retry_after));
        assert.ok(Number(response.headers.get('retry-after')) > 0);
      }
      return response.headers.get('x-request-id');
    };
    const invoke = (name, args = {}) => ({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } });
    const mcp = (status, who, path = '', message = { jsonrpc: '2.0', id: 1, method: 'tools/list' }) =>
      http(`/${path}mcp`, status, { ...who, 'content-type': 'application/json', accept: 'application/json, text/event-stream',
        'cf-connecting-ip': '192.0.2.42' }, 'POST', JSON.stringify(message));
    const hook = (status, key = 'not-a-real-wrong-secret') =>
      http('/harbour/hooks/' + key, status, { ...wrong, 'cf-connecting-ip': '192.0.2.42' });
    const upload = (status, who) => http('/harbour/api/v1/files?name=private-name', status, who);
    const download = (status, who, query = '') => http('/harbour/files/1/private-name' + query, status, who, 'GET');
    const socket = who => http('/harbour/api/v1/events', 429, { ...who, upgrade: 'websocket' }, 'GET');
    const empty = async kind => assert.equal(await server.addressBucket(kind, group), 1, kind);
    const bad = async (kind, op, via, number) => {
      const [line, ...extra] = await take(server);
      assert.deepEqual(extra, []);
      assert.deepEqual([line?.event, line?.kind, line?.op, line?.via, line?.request], ['auth.bad_key', kind, op, via, number ?? undefined]);
      if (number) assert.notEqual(number, '00000000');
    };
    await mcp(401, wrong);
    await server.producerMode('info');
    await mcp(200, {});
    await mcp(200, workspace, 'harbour/');
    await mcp(403, { ...other, ...wrong });
    await hook(404, '%ff');
    const refused = await hook(400, 'not-a-real-incoming-secret');
    assert.deepEqual((await take(server)).map(l => [l.event, l.code, l.request, l.op, l.via]),
      [['hook.refused', 'invalid', refused, '/{workspace}/hooks/{token}', 'hook']]);
    await upload(403, other);
    await empty('site');
    await download(401, {});
    await download(410, wrong, '?key=not-a-real-grant');
    await server.faultAt('before Incoming');
    await hook(503);
    await server.faultAt(null);
    assert.deepEqual(await take(server), []);
    await tries(null);
    await bad('token', '/mcp', 'mcp', await mcp(401, wrong));
    await tries(1);
    await mcp(401, reader, 'harbour/');
    await tries(2);
    await bad('webhook', '/{workspace}/hooks/{token}', 'hook', await hook(404));
    await tries(3);
    const debt = JSON.parse(await server.addresses()).find(row => row.kind === 'webhook');
    assert.equal(debt.full_at - debt.charged_at, 50);
    await empty('webhook');
    await bad('session', '/{workspace}/files/{id}/{name}', 'web', await download(401, session('expired')));
    await upload(401, wrong);
    await tries(5);
    const link = { url: site + '/harbour/invite#not-a-real-wrong-invite' };
    await bad('invite', 'invite.show', 'mcp', await mcp(200, {}, '', invoke('invite_show', link)));
    await tries(6);
    await mcp(200, {}, '', invoke('server_info'));
    await empty('anonymous');
    await server.producerMode('warn');
    for (let i = 0; i < 13; i++) await call('account.show', {}, from(wrong), 401);
    await tries(19);
    await empty('token');
    await socket(wrong);
    await tries(20);
    const lines = async () => JSON.parse(await server.takeReports());
    assert.deepEqual((await lines()).map(l => [l.event, l.ip, l.tries, l.limit, l.request]),
      [['auth.guessing', group, 20, undefined, undefined], ['http.limited', group, undefined, 'others', undefined]]);
    await mcp(200, {}, '', invoke('server_info'));
    await socket(other);
    await mcp(429, { ...other, ...wrong });
    await tries(20);
    await hook(429);
    await empty('token');
    await mcp(429, wrong);
    await upload(429, wrong);
    await download(429, wrong);
    await tries(24);
    await server.diagnosticFault('unavailable');
    await hook(429);
    await server.diagnosticFault(null);
    await tries(24);
    assert.deepEqual(await lines(), []);
    assert.doesNotMatch(await server.reportFields(), /not-a-real|2001:db8|192\.0\.2|private-name|harbour/);
    const problems = (await call('server.list_problems', {})).items;
    assert.deepEqual(problems.map(p => [p.event, p.count, p.requests]).sort(), [['auth.guessing', 5, []], ['http.limited', 8, []]]);
    await alarm(server, 60_000);
    const summaries = await counts(server);
    assert.doesNotMatch(JSON.stringify(summaries), /not-a-real|2001:db8|192\.0\.2|private-name|harbour|request|\/mcp|hooks\//);
    assert.deepEqual(summaries.filter(l => l.event === 'auth.bad_key').map(l => [l.kind, l.count]), [['token', 2]]);
    await alarm(server, 600_000); // The next quiet period releases the token repeat key.
    await server.producerMode('info,http=error');
    const fresh = { 'cf-connecting-ip': '2001:db8:6:7::1' };
    await bad('token', '/{workspace}/api/v1/files', 'api', await upload(401, { ...wrong, ...fresh }));
    await server.producerMode('warn');
    await call('account.show', {}, { ...session('expired'), ...fresh }, 401);
    assert.equal(await server.addressBucket('session', '2001:db8:6:7::'), 1);
    await server.producerMode('info,http=error');
    await bad('session', '/{workspace}/api/v1/events', 'web', await socket({ ...session('expired'), ...fresh }));
  }, 'producer-transports');
  console.log('PASS: one private mixed-key window across MCP, webhooks, files, sockets and operations, including refusals');
}
