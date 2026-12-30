// Real requests in a separate local installation. The private sink sees the typed record before grouping.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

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
  async function send(input, expected = 200, who = ben) {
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
    return { record, key, shared: JSON.parse('{' + shared.slice(1) + '}'), problem };
  }
  return { server, send };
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
    await send(sample, 401, {});
    await send(sample, 401, browser('expired'));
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
    assert.equal(again.record.at, location);
    assert.equal(again.record.error, 'URIError');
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
    assert.equal((await send(sample)).record.error, 'TypeError');
  });
  console.log('PASS: private client.report, exact built UI paths, redaction, repeat keys, browser-only admission and account windows across eviction');
}
