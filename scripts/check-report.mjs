// Real requests in a separate local installation. The private sink sees the result only after commit.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';

const site = 'https://moot.example';
const secret = 'not-a-real-secret';
const dist = '../../crates/moot-web/ui/dist';
const page = readFileSync(join(dist, 'index.html'), 'utf8');
const build = page.match(/<script type="module"[^>]+src="(\/assets\/index-[\w-]{8}\.js)"/)[1];
const paths = readdirSync(dist, { recursive: true, withFileTypes: true }).filter(file => file.isFile() && !file.name.endsWith('.gz'))
  .map(file => join(file.parentPath, file.name).slice(dist.length)).sort();
const chunk = paths.find(path => path.startsWith('/assets/') && path.endsWith('.js') && path !== build);
const location = chunk + ':1:42';
const sample = { kind: 'crash', page: '/c/:channel', version: 'this', error: 'TypeError', build, location };
const browser = name => ({ cookie: `__Host-moot_session=not-a-real-session-${name}`, origin: site });
const ben = browser('ben'), other = browser('second');

async function fixture(mf) {
  const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
  async function list(input = {}, expected = 200, who = browser('ana')) {
    const response = await mf.dispatchFetch(site + '/api/v1/server.list_problems', { method: 'POST',
      headers: { 'content-type': 'application/json', ...who }, body: JSON.stringify(input) });
    const body = await response.json();
    assert.equal(response.status, expected, JSON.stringify(body));
    assert.doesNotMatch(JSON.stringify(body), /not-a-real|__Host-moot|\/assets\/| account=| at=| via=| request=|diagnostic_/);
    if (expected !== 200) {
      assert.deepEqual(Object.keys(body), ['error']);
      assert.equal(body.error.request, response.headers.get('x-request-id'));
    }
    return body;
  }
  async function send(input, expected = 200, who = ben, dropped = false) {
    const response = await mf.dispatchFetch(site + '/api/v1/client.report?' + secret, { method: 'POST',
      headers: { 'content-type': 'application/json', 'user-agent': secret, 'x-request-id': '00000000', ...who },
      body: JSON.stringify(input) });
    const body = await response.json(), number = response.headers.get('x-request-id');
    assert.match(number, /^[0-9abcdefghjkmnpqrstvwxyz]{8}$/);
    assert.notEqual(number, '00000000');
    assert.equal(response.status, expected, JSON.stringify(body));
    const records = JSON.parse(await server.takeReports());
    assert.doesNotMatch(JSON.stringify({ records, body }), /not-a-real|oldbuild|__Host-moot|00000000/);
    if (expected !== 200) {
      assert.deepEqual(records, []);
      assert.equal(body.error.request, number);
      if (expected === 429) {
        assert.equal(body.error.code, 'rate_limited');
        assert.ok(body.error.retry_after > 3500 && body.error.retry_after <= 3600);
        assert.equal(response.headers.get('retry-after'), String(body.error.retry_after));
      }
      return body.error;
    }
    assert.deepEqual(body, {});
    if (dropped) return assert.deepEqual(records, []);
    assert.equal(records.length, 1);
    const { line, key, shared, problem } = records[0];
    assert.doesNotMatch(problem, /account=| via=| at=|\/assets\/| request=/);
    assert.doesNotMatch(shared, /page|request|account|via|"op"/);
    const record = JSON.parse(line);
    if (record) {
      assert.equal(record.request, number);
      assert.equal(new Date(record.time).toISOString(), record.time);
    }
    assert.match(shared, /^,/);
    return { number, record, key, shared: JSON.parse('{' + shared.slice(1) + '}'), problem };
  }
  return { server, send, list };
}

export async function reports(run) {
  await run(async mf => {
    const { server, send } = await fixture(mf);
    await server.seed();
    await server.anotherBrowser();
    assert.ok(chunk && paths.includes(build));
    const assets = await (await mf.dispatchFetch(site + '/check-assets')).json();
    assert.deepEqual(assets.sort(), paths);
    const wasm = readFileSync('moot_cloudflare_bg.wasm');
    for (const suffix of ['', '.gz']) assert.equal(wasm.includes(readFileSync(join(dist, build + suffix))), false);
    // Even in this test build the ordinary dispatch cannot activate the incomplete sink.
    await send(sample, 503);
    await server.reportMode('info');
    await send(sample, 403, {});
    await send(sample, 401, { origin: site });
    const expired = await server.expiredBrowser();
    assert.ok(expired <= Date.now() - 90 * 86_400_000);
    await send(sample, 401, browser('expired'));
    assert.equal(await server.expiredBrowser(), expired);
    await send(sample, 403, { cookie: ben.cookie });
    await send(sample, 403, { ...ben, origin: 'https://other.example' });
    for (const key of ['token', 'manager']) {
      await send(sample, 403, { ...ben, authorization: 'Bearer moot_server_not-a-real-' + key });
    }
    for (const [field, value] of [
      ['kind', secret], ['page', '/c/32'], ['version', secret], ['message', secret], ['build', build + '?' + secret],
      ['build', '/assets/index-../../me.js'], ['location', chunk + ':1:4294967296'], ['location', chunk + ':-1:2'],
      ['request', '7k2m9xqd'],
    ]) assert.equal((await send({ ...sample, [field]: value }, 400)).field, field);
    await send({ ...sample, kind: 'answer', request: secret }, 400);
    for (const file of [chunk.slice(1), '/other/' + chunk.split('/').pop(), chunk + '.gz', build + '?query',
      '/assets/../' + chunk.slice(1), chunk.replace('/assets/', '/%61ssets/'), '/assets/not-a-real-secret.js']) {
      assert.equal((await send({ ...sample, location: file + ':1:2' }, 400)).field, 'location');
    }
    const answer = { ...sample, error: secret, kind: 'answer', request: '7k2m9xqd' };
    const first = await send(answer);
    const { time, request } = first.record;
    assert.deepEqual(first.record, { time, request, event: 'app.failed', level: 'warn', message: 'The web app broke in a browser.',
      op: 'client.report', via: 'web', account: 12, kind: 'answer', error: 'other', page: '/c/:channel', version: 'this',
      at: location, answer_request: '7k2m9xqd' });
    assert.deepEqual(first.shared, { kind: 'answer', at: location, error: 'other', version: 'this' });
    assert.equal(first.problem, ' kind=answer page=/c/:channel error=other version=this answer_request=7k2m9xqd op=client.report');
    const again = await send({ ...answer, page: '/', request: 'abcdefgh', error: 'URIError', location: chunk + ':01:042' }, 200, other);
    assert.equal(first.key, again.key);
    assert.equal(again.record, null);
    assert.equal(again.shared.at, location);
    assert.equal(again.shared.error, 'URIError');
    assert.notEqual(first.key, (await send(sample)).key);
    const entry = await send({ ...answer, location: build + ':1:42' });
    assert.notEqual(first.key, entry.key);
    assert.equal(entry.record.version, 'this');
    assert.equal(entry.record.at, build + ':1:42');
    const old = await send({ ...sample, build: '/assets/index-oldbuild.js', location: secret });
    assert.equal(old.record.version, 'older');
    assert.ok(!('at' in old.record));
    assert.equal(old.key, (await send({ ...sample, build: undefined, location: undefined })).key);
    const marked = await send({ ...sample, kind: 'asset', version: 'older', location: undefined });
    assert.equal(marked.record.version, 'older');
    const root = await send({ ...sample, kind: 'uncaught', build: undefined, location: '/theme.js:2:7' });
    assert.equal(root.record.at, '/theme.js:2:7');
    await server.reportMode('error');
    const quiet = await send(answer);
    assert.equal(quiet.record, null);
    assert.equal(quiet.key, first.key);
    assert.equal(quiet.problem, first.problem);
    // Exactly nine accepted reports so far. Even a repeat or a filtered line costs one, not two.
    for (let i = 9; i < 20; i++) await send(sample, 200, other);
    await send(sample, 429);
    assert.equal((await send({ ...sample, location: secret }, 400)).field, 'location');
    await send(sample, 200, browser('ana'));
  });
  await run(async mf => {
    const { server, send } = await fixture(mf);
    await server.reportMode('error,app=warn');
    await send(sample, 429, other);
    await server.expireReports();
    assert.equal((await send(sample)).record, null, 'the repeat is held across eviction');
  });
  await history(check => run(check, 'history'));
  await flood(check => run(check, 'flood'));
  await failures(check => run(check, 'failures'));
  await recovery(check => run(check, 'recovery'));
  console.log('PASS: private client.report, exact built UI paths, redaction, repeat keys, browser-only admission and account windows across eviction');
}

const state = async server => JSON.parse(await server.reportState());
const counts = async server => JSON.parse(await server.takeCounts());
async function alarm(server, advance = 0) {
  const before = await state(server);
  if (advance) await server.advanceCounts(advance);
  await server.armNow();
  const end = Date.now() + 5000;
  while (Date.now() < end) {
    const after = await state(server);
    if (after.deliveries > before.deliveries) return after;
    await wait(10);
  }
  assert.fail('Server alarm did not finish');
}

async function history(run) {
  let previous;
  const numbers = [];
  const answer = { ...sample, kind: 'answer', error: secret, request: '7k2m9xqd' };
  await run(async mf => {
    const { server, send, list } = await fixture(mf);
    await server.seed();
    await list({}, 503);
    await server.reportMode('error,app=warn');
    await list({}, 401, {});
    await list({ cursor: 'bad' }, 403, ben);
    await list({}, 403, { authorization: 'Bearer moot_server_not-a-real-token' });
    for (const bad of [{ cursor: '0' }, { cursor: '-2' }, { cursor: 'bad' }, { limit: 0 }, { request: secret }]) await list(bad, 400);
    assert.equal((await list()).count, 0);
    for (let i = 0; i < 20; i++) {
      const { record, number } = await send(answer);
      assert.equal(Boolean(record), i === 0);
      numbers.push(number);
    }
    await server.reportMode('error');
    for (let i = 0; i < 3; i++) {
      const { record, number } = await send({ ...answer, page: '/' }, 200, browser('ana'));
      assert.equal(record, null);
      numbers.push(number);
    }
    await send(sample, 200, browser('ana'));
    const stored = await server.reportFields();
    assert.doesNotMatch(stored, /not-a-real|\/assets|account|__Host|192\.0\.2|client.report|The web app|__proto__/);
    const page = await list({}, 200, { authorization: 'Bearer moot_server_not-a-real-manager' });
    assert.equal(page.count, 2);
    const [filtered, repeated] = page.items;
    assert.equal(filtered.count, 1);
    assert.deepEqual(repeated.requests, numbers.slice(-20));
    assert.equal(repeated.count, 23);
    assert.equal(repeated.event, 'app.failed');
    assert.equal(repeated.level, 'warn');
    assert.ok(repeated.first_at <= repeated.last_at);
    assert.equal(repeated.line, 'The web app broke in a browser. kind=answer page=/ error=other version=this answer_request=7k2m9xqd op=client.report');
    assert.equal((await list({ request: numbers[2] })).count, 0);
    assert.deepEqual((await list({ request: numbers[3] })).items, [repeated]);
    const first = await list({ limit: 1 });
    assert.deepEqual(first.items, [filtered]);
    assert.ok(first.truncated && first.next_cursor);
    const rest = await list({ limit: 1, cursor: first.next_cursor });
    assert.deepEqual(rest.items, [repeated]);
    assert.deepEqual([rest.truncated, rest.next_cursor], [false, null]);
    assert.deepEqual((await list({ cursor: '9223372036854775807' })).items, page.items);
    previous = page;
  });
  await run(async mf => {
    const { server, list, send } = await fixture(mf);
    await server.reportMode('info');
    assert.deepEqual(await list(), previous);
    await server.expireRequests(); // No earlier ordinary debt competes with the diagnostic clock.

    const held = await state(server);
    assert.deepEqual([held.keys, held.repeats, held.lines], [1, 19, 1]);
    const back = await alarm(server, -86_400_000);
    assert.equal(back.elapsed, held.elapsed);
    assert.equal(back.wake, back.seen + back.due - back.elapsed);
    assert.deepEqual(await counts(server), []);
    const minute = await alarm(server, 60_000);
    const lines = await counts(server);
    assert.equal(lines.length, 1);
    const { since, time } = lines[0];
    // A duplicate alarm can advance elapsed time again before we inspect the hold.
    // Its absolute deadline still runs from the moment the count was emitted.
    assert.equal(minute.seen + minute.due - minute.elapsed, Date.parse(time) + 600_000);
    assert.equal(minute.wake, Date.parse(time) + 60_000); // The earlier budget expiry.
    assert.equal(new Date(since).toISOString(), since);
    assert.equal(new Date(time).toISOString(), time);
    assert.deepEqual(lines[0], { event: 'app.failed', level: 'warn', time, since, count: 19, kind: 'answer',
      at: location, error: 'other', version: 'this', message: 'The web app broke in a browser.' });
    await alarm(server);
    assert.deepEqual(await counts(server), []);
    assert.equal((await send(answer, 200, browser('ana'))).record, null);
    await server.replaceAsset(); // a later deployment no longer knows this file
    const ten = await alarm(server, 600_000);
    const [changed] = await counts(server);
    assert.equal(ten.seen + ten.due - ten.elapsed, Date.parse(changed.time) + 3_600_000);
    assert.equal(changed.count, 1);
    assert.ok(!('at' in changed));
    assert.equal((await send(answer, 200, browser('ana'))).record, null);
    assert.equal((await alarm(server, 3_600_000)).repeats, 0);
    assert.equal((await counts(server))[0].count, 1);
    const quiet = await alarm(server, 3_600_000);
    assert.deepEqual([quiet.keys, quiet.lines, quiet.elapsed], [0, null, null]);
    assert.equal((await list()).items[0].count, 25);
    assert.ok((await send(answer, 200, browser('ana'))).record);
    await server.faultAt('individual sink');
    await send({ ...sample, kind: 'asset' }, 200, browser('ana'), true);
    await server.faultAt(null);
    assert.equal((await send({ ...sample, kind: 'asset' }, 200, browser('ana'))).record, null);
    assert.equal((await list()).count, 3);
    await server.corruptProblem(); // Reject the whole page, even though its first item is valid.
    assert.equal((await list({}, 500)).error.code, 'internal');
  });
  console.log('PASS: admin-only problem pages, bounded request history, eviction, reversed time, earliest wake, counted lines and quiet expiry');
}

async function flood(run) {
  await run(async mf => {
    const { server, list, send } = await fixture(mf);
    await server.seed();
    await server.reportMode('info');
    const numbers = [];
    const at = i => ({ ...sample, location: `${chunk}:1:${i}` });
    for (let i = 0; i < 65; i++) {
      if (i % 20 === 0 && i) await server.expireReports();
      const { record, number } = await send(at(i));
      assert.equal(Boolean(record), i < 60);
      numbers.push(number);
    }
    const full = await state(server);
    assert.deepEqual([full.problems, full.keys, full.lines, full.others], [50, 60, 60, 5]);
    assert.equal((await list({ request: numbers[14] })).count, 0);
    assert.equal((await list({ request: numbers[15] })).count, 1);
    assert.equal((await send(at(15))).record, null);
    assert.equal((await send(at(65))).record, null);
    assert.equal((await list({ request: numbers[15] })).items[0].count, 2);
    assert.equal((await list({ request: numbers[16] })).count, 0);
    await server.expireRequests();
    const backlog = await alarm(server, 60_000);
    assert.equal(backlog.keys, 29); // 32 examined, one has a repeat
    assert.equal(backlog.wake, backlog.seen + 1000);
    assert.equal((await counts(server))[0].count, 1);
    const done = await alarm(server);
    assert.equal(done.keys, 1);
    const overflow = await counts(server);
    assert.equal(overflow.length, 1);
    assert.equal(overflow[0].others, 6);
    assert.deepEqual(Object.keys(overflow[0]).sort(), ['event', 'level', 'message', 'others', 'since', 'time']);
    assert.equal((await alarm(server, 600_000)).keys, 0);
    await send(at(70));
    await server.fillKeys();
    assert.equal((await send(at(71))).record, null);
    const cap = await state(server);
    assert.deepEqual([cap.keys, cap.others, cap.lines, cap.problems], [1000, 1, 1, 50]);
  });
  console.log('PASS: 50 most recent problems, 60 lines per minute, bounded alarm batches, overflow and 1000 repeat keys');
}

async function recovery(run) {
  await run(async mf => {
    const { server, send } = await fixture(mf);
    await server.seed();
    await server.reportMode('info');
    for (const kind of ['crash', 'asset']) {
      assert.ok((await send({ ...sample, kind })).record);
      assert.equal((await send({ ...sample, kind })).record, null);
    }
    await server.expireRequests();
    await server.expireReports();
    await server.corruptRepeats();
    // A real failure deleting one bad row must roll back even the valid count before it.
    await server.diagnosticFault('discard');
    const retry = await alarm(server, 60_000);
    assert.deepEqual([retry.keys, retry.others, retry.repeats, retry.lines], [33, 1, 33, 2]);
    assert.deepEqual(await counts(server), []);
    await server.diagnosticFault(null);
    const first = await alarm(server);
    assert.deepEqual([first.keys, first.others, first.repeats, first.lines], [3, null, 2, 1]);
    assert.equal(first.wake, first.seen + 1000);
    const lines = await counts(server);
    const second = await alarm(server);
    assert.deepEqual([second.keys, second.repeats, second.lines], [2, 0, 2]);
    lines.push(...await counts(server));
    assert.deepEqual(lines.map(line => [line.kind, line.count]), [['crash', 1], ['asset', 1]]);
    assert.doesNotMatch(JSON.stringify(lines), /not-a-real/);
    const idle = await alarm(server, 600_000);
    assert.deepEqual([idle.keys, idle.lines, idle.elapsed], [0, null, null]);
    assert.equal(idle.wake, await server.accessWake()); // The seeded sessions still expire.
    assert.deepEqual(await counts(server), []);
  });
  console.log('PASS: malformed repeats are discarded in bounded batches without blocking valid counts or idle cleanup');
}

async function failures(run) {
  await run(async mf => {
    const { server, list, send } = await fixture(mf);
    await server.seed();
    await server.reportMode('info');
    for (const fault of ['full', 'commit', 'unavailable']) {
      await server.diagnosticFault(fault);
      await send(sample, 200, ben, true);
      if (fault === 'unavailable') assert.equal((await list({}, 500)).error.code, 'internal');
      await server.diagnosticFault(null);
      const after = await state(server);
      assert.deepEqual([after.problems, after.keys, after.lines, after.elapsed], [0, 0, null, null]);
    }
    assert.equal((await state(server)).charged, 3);
    assert.ok((await send(sample)).record);
    assert.equal((await send(sample)).record, null);
    await server.busyMinute();
    const busy = await alarm(server);
    assert.equal(busy.repeats, 1);
    assert.equal(busy.due, busy.ends);
    assert.deepEqual(await counts(server), []);
    await server.diagnosticFault('commit');
    await server.seedExpiredAddress();
    await server.expireRequests();
    const retry = await alarm(server, 60_000);
    assert.equal(retry.repeats, 1);
    assert.ok(retry.wake > Date.now() && retry.wake <= Date.now() + 60_000);
    assert.equal(await server.hasExpiredAddress(), false);
    assert.deepEqual(await counts(server), []);
    await server.diagnosticFault(null);
    await alarm(server);
    assert.equal((await counts(server))[0].count, 1);
    assert.equal((await send(sample)).record, null);
    await server.faultAt('count sink');
    assert.equal((await alarm(server, 600_000)).repeats, 0);
    await server.faultAt(null);
    await alarm(server);
    assert.deepEqual(await counts(server), []);
    assert.equal((await list()).items[0].count, 3);
    // Counters saturate, and a deadline or cursor beyond exact integer range cannot commit.
    await server.diagnosticBoundary('counts');
    assert.equal((await send(sample)).record, null);
    const saturated = await list();
    assert.equal(saturated.items[0].count, Number.MAX_SAFE_INTEGER);
    assert.equal((await state(server)).repeats, Number.MAX_SAFE_INTEGER);
    for (const boundary of ['elapsed', 'sequence']) {
      await server.diagnosticBoundary(boundary);
      await send(sample, 200, ben, true);
      assert.deepEqual(await list(), saturated);
    }
  });
  console.log('PASS: diagnostic write, commit, read and sink faults: no partial history, replay or missed cleanup');
}

export { alarm, counts, fixture, sample, state };
