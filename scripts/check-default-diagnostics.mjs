// Run with check-default-diagnostics.sh. No fixture entry, injected methods or direct storage access.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { Miniflare } from 'miniflare';
import { chromium } from 'playwright';

const site = 'https://moot.example';
const root = mkdtempSync(resolve('diagnostics-'));
const setup = { token: randomBytes(32).toString('base64url'), workspace_name: 'First', workspace_address: 'first',
  name: 'Owner', handle: 'owner' };
const text = value => ({ type: 'text', value });
const object = exportName => ({ type: 'durable-object', worker: 'check', exportName });
const modules = Object.fromEntries(['worker', 'push', 'memory', 'storage', 'r2', 'streams', 'presence'].map(name =>
  [`${name}.mjs`, { type: 'esm', contents: readFileSync(`../../crates/moot-cloudflare/${name}.mjs`, 'utf8') }]));
modules['moot_cloudflare.js'] = { type: 'esm', contents: readFileSync('default-diagnostics/moot_cloudflare.js', 'utf8') };
modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: readFileSync('default-diagnostics/moot_cloudflare_bg.wasm') };
assert.ok(!/\b(mcp_tools|mcp_wire|check_assets|end_test_session|check_provider)\(/.test(modules['moot_cloudflare.js'].contents));
const version = '00000000-0000-4000-8000-000000000001';
const other = '00000000-0000-4000-8000-000000000002';
const logs = [];
let mf, cookie, outbound = 0;
async function boot(id, bindings = {}) {
  await mf?.dispose();
  const env = { MOOT_URL: text(site), SERVER: object('Server'), WORKSPACES: object('Workspace'), FILES: { type: 'r2' },
    MOOT_SETUP_KEY: text(setup.token), MOOT_DATA: text('not-a-real-setting'), ...bindings };
  if (!env.FILES) delete env.FILES;
  if (id) env.VERSION = { type: 'json', value: { id } };
  const config = { name: 'check', compatibilityDate: '2026-12-17', manifest: { mainModule: 'worker.mjs', modules },
    exports: { Server: { type: 'durable-object', storage: 'sqlite' }, Workspace: { type: 'durable-object', storage: 'sqlite' } }, env };
  const outboundService = { type: 'fetcher', handler() { outbound++; return new Response(null, { status: 403 }); } };
  mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath: root, handleStructuredLogs: line => logs.push(line.message), workers: [{ config, dev: { outboundService } }] });
}
function redacted(text) {
  assert.ok(!text.includes(setup.token) && (!cookie || !text.includes(cookie.split('=')[1])) &&
    !/not-a-real|__Host-moot|temporary_log|diagnostic_|00000000-0000|MOOT_SETUP_KEY|MOOT_DATA|\bdigest\b/.test(text), 'Unredacted diagnostics');
}
async function post(op, input = {}, expected = 200, who = { cookie, origin: site }, workspace = '') {
  const response = await mf.dispatchFetch(`${site}${workspace}/api/v1/${op}?not-a-real-query`, {
    method: 'POST', headers: { 'content-type': 'application/json', 'x-request-id': '00000000', 'user-agent': 'not-a-real-user',
      'moot-deployment': other, 'x-database-size': '42', ...who }, body: JSON.stringify(input) });
  const number = response.headers.get('x-request-id');
  assert.match(number, /^[0-9abcdefghjkmnpqrstvwxyz]{8}$/);
  assert.notEqual(number, '00000000');
  assert.equal(response.status, expected, `${op}: HTTP ${response.status}`);
  const body = await response.json();
  if (expected >= 400) assert.equal(body.error.request, number);
  if (expected === 429) assert.equal(response.headers.get('retry-after'), String(body.error.retry_after));
  if (op !== 'setup.start') redacted(JSON.stringify(body));
  return { body, number, headers: response.headers };
}
const call = async (...args) => (await post(...args)).body;
async function register() {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    await page.route('**/*', route => route.fulfill({ contentType: 'text/html', body: '<title>moot</title>' }));
    await page.goto(site);
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('WebAuthn.enable');
    await cdp.send('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true,
      hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } });
    const { attempt, options } = await call('setup.start', setup, 200, { origin: site });
    const credential = await page.evaluate(async options => {
      const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(options.publicKey);
      return (await navigator.credentials.create({ publicKey })).toJSON();
    }, options);
    const done = await post('setup.finish', { attempt, credential }, 200, { origin: site });
    cookie = done.headers.get('set-cookie').split(';')[0];
    assert.ok(done.body.account.server_admin);
    return done.body.account.id;
  } finally { await browser.close(); }
}

try {
  await boot(version, { MOOT_LOG: text('not-a-real-level') });
  await call('server.info', {}, 503, {});
  await boot(version);
  assert.equal((await post('server.info', {}, 200, {})).headers.get('moot-deployment'), version);
  for (const path of ['/mcp', '/first/mcp']) {
    assert.equal((await mf.dispatchFetch(site + path, { method: 'POST', headers: { origin: 'https://elsewhere.example' } })).status, 403);
  }
  assert.equal((await mf.dispatchFetch(site + '/oidc/start')).status, 404);
  const account = await register();
  const { secret } = await call('account.create_token', { name: 'Reader', may: 'read' });
  for (const op of ['client.report', 'server.check', 'server.list_problems', 'server.set_log']) {
    await call(op, {}, 401, { origin: site });
    await call(op, {}, 403, { cookie, origin: 'https://elsewhere.example' });
    await call(op, {}, 403, { authorization: `Bearer ${secret}`, origin: site });
  }
  const initial = await call('server.check');
  assert.deepEqual(initial.log, { log: 'info', slow: '1s', by_id: null, expires_at: null });
  assert.deepEqual(initial.settings.settings, [{ name: 'url', source: 'MOOT_URL' }]);
  assert.ok(initial.disk.server > 42 && initial.workspaces.length === 1 && initial.workspaces[0].database > 42);
  assert.equal(initial.workspaces[0].files, 0);
  await call('file.upload', { name: 'inline.txt', content: 'aGk=' }, 200, undefined, '/first');
  await call('channel.show', { channel: 'general' }, 200, undefined, '/first');
  const [workspace] = (await call('server.check')).workspaces;
  assert.equal(workspace.files, 2);
  assert.ok(workspace.slowest_op);
  console.log('PASS: default release setup, access, binding sources, database and R2 bytes, Workspace timing');

  await call('server.set_log', { log: 'not-a-real-level' }, 400);
  const raised = await post('server.set_log', { log: 'http=debug', for: '5m' });
  assert.equal(raised.body.by_id, account);
  assert.equal(raised.body.log, 'info,http=debug');
  const transferKey = (await call('token.create', { name: 'Files', may: 'write' }, 200, undefined, '/first')).secret;
  const receipts = [];
  async function file(op, input, status = 200) {
    const reply = await post('file.' + op, input, status, undefined, '/first');
    receipts.push([reply.number, 'file.' + op, 'web', status]);
    return reply.body;
  }
  async function tool(name, args, code, authorization = transferKey, workspace = '/first') {
    const response = await mf.dispatchFetch(`${site}${workspace}/mcp`, { method: 'POST',
      headers: { authorization: 'Bearer ' + authorization, 'content-type': 'application/json',
        accept: 'application/json, text/event-stream', 'x-request-id': '00000000' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }) });
    const number = response.headers.get('x-request-id');
    assert.equal(response.status, 200);
    assert.notEqual(number, '00000000');
    const wire = await response.text();
    redacted(wire);
    assert.doesNotMatch(wire, /diagnostics|http=debug|generation/);
    const answer = JSON.parse(wire).result;
    const result = answer.structuredContent ?? { content: answer.content[1].text };
    assert.equal(result.error?.code, code, name);
    if (code) assert.equal(result.error.request, number);
    receipts.push([number, name.replace('_', '.'), 'mcp', code ? 400 : 200]);
    return result;
  }
  const inline = { name: 'private-file.txt', content: 'aGk=' };
  for (const [upload, download] of [[input => file('upload', input), input => file('download', input)],
    [input => tool('file_upload', input), input => tool('file_download', input)]]) {
    assert.ok((await upload({ name: inline.name })).upload_url);
    const { file: stored } = await upload(inline);
    assert.ok((await download({ file_id: stored.id })).download_url);
    assert.equal((await download({ file_id: stored.id, inline: true })).content, 'hi');
  }
  await file('upload', {}, 400);
  await tool('file_upload', {}, 'invalid');
  await tool('channel_show', { channel: 'general' });
  await tool('server_info', {});
  await tool('account_show', {}, undefined, secret, '');
  const wrongMethod = await mf.dispatchFetch(`${site}/api/v1/server.check`);
  assert.equal(wrongMethod.status, 404);
  assert.ok(wrongMethod.headers.get('x-request-id'));
  const sample = { kind: 'crash', page: '/', version: 'this', error: 'not-a-real-error' };
  const numbers = [];
  for (let i = 0; i < 20; i++) numbers.push((await post('client.report', sample)).number);
  await call('client.report', sample, 429);
  const problems = async () => (await call('server.list_problems')).items;
  const failed = (await problems()).find(p => p.event === 'app.failed');
  assert.equal(failed.count, 20);
  assert.deepEqual(failed.requests, numbers);
  assert.match(failed.line, /error=other/);
  const bad = { authorization: 'Bearer not-a-real-token', 'cf-connecting-ip': '2001:db8:1:2::1' };
  for (let i = 0; i < 18; i++) await call('account.show', {}, 401, bad);
  const socket = await mf.dispatchFetch(`${site}/first/api/v1/events`, {
    headers: { ...bad, upgrade: 'websocket', 'x-moot-address': '192.0.2.42' } });
  assert.equal(socket.status, 101);
  socket.webSocket.accept();
  socket.webSocket.close();
  assert.ok(!(await problems()).some(p => p.event === 'auth.guessing'));
  const transfer = await mf.dispatchFetch(`${site}/first/files/1/not-a-real-name`, {
    headers: { ...bad, 'cf-connecting-ip': '2001:db8:1:2::2' } });
  assert.equal(transfer.status, 401);
  const history = await problems();
  assert.ok(history.some(p => p.event === 'auth.guessing' && p.count === 1 && p.line.endsWith('tries=20')));
  assert.doesNotMatch(JSON.stringify(history), /2001:db8|192\.0\.2/);
  await boot(version);
  assert.deepEqual((await call('server.check')).log, raised.body);
  assert.deepEqual(await problems(), history);
  const audit = async () => (await call('server.list_actions')).items.filter(row => row.op === 'server.set_log');
  assert.deepEqual((await audit()).map(row => row.by_id), [account]);
  // A missing bucket is a real failed list after admission. The entry records it asynchronously.
  await boot(version, { FILES: null });
  const unavailable = await post('server.check', {}, 503);
  let found;
  for (let i = 0; i < 40; i++) {
    const page = await call('server.list_problems', { request: unavailable.number });
    if (page.count) { found = page.items[0]; break; }
    await wait(50);
  }
  assert.equal(found?.event, 'http.unavailable');
  assert.deepEqual(found.requests, [unavailable.number]);
  assert.doesNotMatch(found.line, /account=|user=|at=|via=/);
  await boot(other, { MOOT_LOG: text('warn') });
  assert.equal((await call('server.check')).log.log, 'warn');
  assert.deepEqual(await problems(), []);
  await call('server.set_log', { log: 'debug' });
  await boot();
  await call('server.set_log', { log: 'debug' }, 503);
  await call('server.check', {}, 503);
  await call('server.list_problems', {}, 503);
  await boot(other);
  assert.equal((await call('server.check')).log.by_id, null);
  assert.equal((await audit()).length, 2);
  console.log('PASS: reports charged once, redacted grouped history, audit, eviction, deployment and missing metadata');
  const output = logs.join('\n');
  redacted(output);
  assert.ok(!output.includes(secret) && !output.includes(transferKey));
  assert.doesNotMatch(output, /private-file|aGk=/);
  const lines = event => logs.filter(line => line.includes(`event: '${event}'`));
  const logged = (event, number) => lines(event).filter(line => line.includes(`request: '${number}'`));
  for (const event of ['action.done', 'server.log_changed', 'http.request']) {
    assert.equal(logged(event, raised.number).length, 1, event);
  }
  for (const [number, op, via, status] of receipts) {
    const entries = logged(status === 200 ? 'http.request' : 'http.refused', number);
    assert.equal(entries.length, 1, `${via} ${op} terminal log`);
    assert.ok(entries[0].includes(`op: '${op}'`) && entries[0].includes(`via: '${via}'`));
  }
  console.log('PASS: raised HTTP levels reach numbered file and resolved MCP terminal replies exactly once');
  assert.equal(logged('http.refused', wrongMethod.headers.get('x-request-id')).length, 0);
  assert.equal(lines('app.failed').length, 1);
  assert.equal(logged('app.failed', numbers[0]).length, 1);
  assert.equal(logged('http.unavailable', unavailable.number).length, 1);
  assert.equal(lines('auth.guessing').length, 1);
  assert.match(lines('auth.guessing')[0], /ip: '2001:db8:1:2::'/);
  assert.doesNotMatch(lines('auth.guessing')[0], /request:|user:|account:/);
  assert.equal(outbound, 0);
  console.log('PASS: real Worker console, trusted numbers and redaction, no outbound requests');
} finally { await mf?.dispose(); rmSync(root, { recursive: true, force: true }); }
