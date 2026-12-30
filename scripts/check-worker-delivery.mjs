// Default Worker and real bindings only, even for setup. No seeded credentials or database access.
import assert from 'node:assert/strict';
import { createHash, createHmac, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { setTimeout as wait } from 'node:timers/promises';
import { Miniflare } from 'miniflare';
import { wire } from './check-mcp-wire.mjs';

const site = 'https://moot.example';
const setup = randomBytes(32).toString('base64url');
const text = value => ({ type: 'text', value });
const object = exportName => ({ type: 'durable-object', worker: 'delivery', exportName });
const modules = {};
for (const name of ['worker', 'storage', 'r2', 'push', 'streams', 'presence', 'memory']) {
  const file = `${name}.mjs`;
  modules[file] = { type: 'esm', contents: readFileSync(`../../crates/moot-cloudflare/${file}`, 'utf8') };
}
const wasm = readFileSync('default/moot_cloudflare_bg.wasm');
const names = WebAssembly.Module.exports(new WebAssembly.Module(wasm)).map(item => item.name);
assert.ok(names.includes('database_mcp') && names.includes('database_incoming') && names.includes('database_delivery_run'));
assert.ok(!names.some(name => /^(check_|database_(check_|end_test_|webhook_step|seed|attach_files)|mcp_(tools|wire|file_case))/.test(name)));
assert.ok(!wasm.includes('https://hooks.example/receive'));
modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: wasm };
modules['moot_cloudflare.js'] = { type: 'esm', contents: readFileSync('default/moot_cloudflare.js', 'utf8') };
const config = {
  name: 'delivery', compatibilityDate: '2026-12-17', compatibilityFlags: ['global_fetch_strictly_public'],
  manifest: { mainModule: 'worker.mjs', modules },
  exports: Object.fromEntries(['Server', 'Workspace'].map(name => [name, { type: 'durable-object', storage: 'sqlite' }])),
  env: { MOOT_URL: text(site), MOOT_SETUP_KEY: text(setup), MOOT_LOG: text('debug'),
    VERSION: { type: 'json', value: { id: '00000000-0000-4000-8000-000000000001' } },
    SERVER: object('Server'), WORKSPACES: object('Workspace'), FILES: { type: 'r2' } },
};
const logs = [];
const receiver = 'https://hooks.example:8443/path?key=marker-never-log';
const stall = 'https://second.hooks.example/slow';
const release = new AbortController(), posts = [];
let unexpected = 0, accepting = false, unfinished;
const outboundService = { type: 'fetcher', async handler(request) {
  const { url, headers } = request;
  const attempt = 1 + posts.filter(post => post.url === url).length;
  if (!accepting || ![receiver, stall].includes(url) || attempt > (url === stall ? 1 : 2) || request.method !== 'POST' ||
      !headers.has('webhook-signature') || headers.has('authorization') || headers.has('cookie')) {
    unexpected++;
    return new Response(null, { status: 403 });
  }
  posts.push({ url, headers, body: await request.text(), at: Date.now() });
  if (url === stall) {
    // Bound a stalled receiver independently of the Worker's ten-second deadline.
    await wait(15_000, null, { signal: release.signal }).catch(() => {});
    return new Response(null, { status: 504 });
  }
  if (attempt === 1) return Response.redirect('https://redirect.invalid/never', 307);
  await wait(3500);
  return new Response(new ReadableStream({
    start(controller) { unfinished = controller; controller.enqueue(new Uint8Array([1])); },
    cancel() { unfinished = null; },
  }), { status: 201 });
} };
const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
  handleStructuredLogs: line => logs.push(line.message), workers: [{ config, dev: { outboundService } }] });

// The same software authenticator as crates/moot-server/tests/it/passkey.rs. An ephemeral
// P-256 credential, CBOR 'none' attestation, and an assertion over the actual Allow challenge.
function authenticator() {
  const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const { x, y } = publicKey.export({ format: 'jwk' });
  const raw = randomBytes(16), id = raw.toString('base64url');
  const digest = data => createHash('sha256').update(data).digest();
  const concat = (...parts) => Buffer.concat(parts.map(p => Buffer.from(p)));
  let userHandle;
  return ({ attempt, options: { publicKey: options } }) => {
    const creating = !!options.user;
    const type = creating ? 'webauthn.create' : 'webauthn.get';
    const client = Buffer.from(JSON.stringify({ type, challenge: options.challenge, origin: site, crossOrigin: false }));
    const data = concat(digest(options.rp?.id ?? options.rpId), [creating ? 0x5d : 0x1d, 0, 0, 0, 0]);
    const response = { clientDataJSON: client.toString('base64url') };
    if (creating) {
      userHandle = options.user.id;
      const cose = concat([0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32], Buffer.from(x, 'base64url'),
        [0x22, 0x58, 32], Buffer.from(y, 'base64url'));
      const auth = concat(data, Buffer.alloc(16), [0, raw.length], raw, cose);
      response.attestationObject = concat([0xa3, 0x63], 'fmt', [0x64], 'none', [0x67], 'attStmt', [0xa0, 0x68],
        'authData', [0x59, 0, auth.length], auth).toString('base64url');
      response.transports = ['internal'];
    } else {
      response.userHandle = userHandle;
      response.authenticatorData = data.toString('base64url');
      response.signature = sign('sha256', concat(data, digest(client)), privateKey).toString('base64url');
    }
    return { attempt, credential: { type: 'public-key', id, rawId: id, response, clientExtensionResults: {} } };
  };
}

const browser = { origin: site, 'content-type': 'application/json' };
const bearer = made => ({ authorization: `Bearer ${made.secret}` });
const rpcHeaders = { accept: 'application/json, text/event-stream', 'content-type': 'application/json' };
const invoke = (name, args) => ({ jsonrpc: '2.0', method: 'tools/call', id: 7, params: { name, arguments: args } });
const numbers = new Set(), records = [], secrets = [setup, 'marker-never-log', 'hooks.example', 'ci.example'];
async function post(url, body, who, status = 200) {
  const response = await mf.dispatchFetch(url, { method: 'POST', headers: { 'x-request-id': '00000000', ...who },
    body: typeof body === 'string' ? body : JSON.stringify(body) });
  if (Array.isArray(status)) {
    assert.ok(status.includes(response.status), `Unexpected status ${response.status}`);
    status = response.status;
  } else assert.equal(response.status, status);
  const number = response.headers.get('x-request-id');
  assert.match(number, /^[0-9a-hjkmnp-tv-z]{8}$/);
  assert.ok(number !== '00000000' && !numbers.has(number));
  numbers.add(number);
  if (url.includes('/hooks/')) records.push({ number, via: 'hook', op: '/{workspace}/hooks/{token}' });
  if (url.endsWith('/mcp') && body.method === 'tools/call' && body.params.name !== 'marker-never-log') {
    records.push({ number, via: 'mcp', op: status === 200 ? body.params.name.replace('_', '.') : new URL(url).pathname.replace('/test/', '/{workspace}/') });
  }
  assert.equal(response.headers.get('cache-control'), 'no-store');
  if (who === browser && response.headers.has('set-cookie')) browser.cookie = response.headers.get('set-cookie').split(';')[0];
  else assert.equal(response.headers.has('set-cookie'), false);
  if (browser.cookie) secrets.push(browser.cookie.split('=')[1]);
  if (url.endsWith('/mcp') || url.includes('/hooks/')) {
    assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
    assert.equal(response.headers.get('referrer-policy'), 'same-origin');
  }
  if (url.includes('/hooks/') && status === 200) {
    assert.equal(response.headers.get('content-type'), 'text/plain');
    assert.equal(await response.text(), 'ok');
    return;
  }
  const value = await response.json();
  if (value.result?.isError) {
    const error = value.result.structuredContent.error;
    assert.equal(error.request, number);
    assert.equal(JSON.parse(value.result.content[0].text).error.request, number);
  }
  if (status >= 400) assert.equal(value.error.request, number);
  if (status === 401 && url.endsWith('/mcp')) assert.equal(response.headers.get('www-authenticate'), 'Bearer');
  if (status === 429) {
    assert.ok(value.error.retry_after > 0);
    assert.equal(response.headers.get('retry-after'), String(value.error.retry_after));
  }
  return value;
}
function call(op, input = {}, status = 200, who = browser) {
  const url = site + '/' + op.replace(/([^/]+)$/, 'api/v1/$1');
  return post(url, input, who === browser ? browser : { 'content-type': 'application/json', ...who }, status);
}
const rpc = (workspace, who, body, status) => post(site + (workspace ? '/test' : '') + '/mcp', body, { ...rpcHeaders, ...who }, status);
async function tool(who, name, args = {}, code) {
  const { result } = await rpc(true, who, invoke(name, args));
  assert.equal(result.isError, !!code, name);
  const answer = result.structuredContent;
  if (code) assert.equal(answer.error.code, code);
  return code ? answer.error : answer;
}

try {
  for (const path of ['/_wire/server', '/_incoming/test/hooks/marker-never-log', '/check-log', '/check-assets']) {
    assert.equal((await mf.dispatchFetch(site + path, { method: 'POST' })).status, 404);
  }
  for (const url of ['http://moot.example/mcp', 'https://other.example/test/mcp', 'https://other.example/test/hooks/marker-never-log']) {
    assert.equal((await mf.dispatchFetch(url, { method: 'POST' })).status, 404);
  }
  const proof = authenticator();
  const start = await call('setup.start', { token: setup, workspace_name: 'Local', workspace_address: 'test', name: 'Owner', handle: 'owner' });
  await call('setup.finish', proof(start));
  assert.ok(browser.cookie);
  await wire(mf, true);
  const fixtures = JSON.parse(readFileSync('mcp.json', 'utf8'));
  assert.deepEqual(fixtures.map(f => f.workspace), [false, true]);
  for (const { workspace, expected } of fixtures) {
    const version = '2026-07-28';
    for (const method of ['tools/list', 'server/discover']) {
      const { result } = await rpc(workspace, { 'mcp-method': method, 'mcp-protocol-version': version }, {
        jsonrpc: '2.0', method, id: 1, params: { _meta: { 'io.modelcontextprotocol/protocolVersion': version,
          'io.modelcontextprotocol/clientCapabilities': {} } },
      });
      if (method === 'tools/list') assert.deepEqual(result, expected.catalogue);
      else assert.equal(result.instructions, expected.instructions);
    }
  }
  console.log('PASS: default Wasm, native MCP inventory and discovery on both URLs');
  const issued = await call('test/token.create', { name: 'Local', may: 'manage' });
  const manager = bearer(issued);
  const read = bearer(await call('test/token.create', { name: 'Read', may: 'read' }));
  const server = bearer(await call('account.create_token', { name: 'Local', may: 'manage' }));
  for (const who of [manager, read, server]) secrets.push(who.authorization.split(' ')[1]);
  assert.equal((await rpc(false, server, invoke('account_show', {}))).result.structuredContent.account.handle, 'owner');
  await rpc(false, manager, invoke('account_show', {}), 401);
  await rpc(true, server, invoke('webhook_list', {}), 401);
  await rpc(true, { ...manager, origin: 'https://other.example' }, '{', 403);
  await rpc(true, manager, 'x'.repeat(256 * 1024 + 1), 413);
  await tool(browser, 'webhook_list', {}, 'unauthorized');
  await tool(manager, 'push_subscribe', {}, 'unavailable');
  await rpc(true, manager, { jsonrpc: '2.0', method: 'tools/call', id: 1, params: { name: 'marker-never-log' } });
  const refused = await tool(read, 'webhook_list', {}, 'forbidden');
  assert.equal(refused.message, (await call('test/webhook.list', {}, 403, read)).error.message);
  const outgoing = { kind: 'outgoing', url: receiver };
  for (const host of ['localhost', 'INTRANET.', 'sub.LOCALHOST.', 'one.local', 'one.internal', 'one.lan', 'one.home',
    'home.arpa', 'sub.HOME.arpa.', '127.1', '0x7f000001', '2130706433', '8.8.8.8', '[::1]', '[::ffff:127.0.0.1]',
    'user:pass@hooks.example', 'user@hooks.example', 'bad..example', '-bad.example', 'bad_.example', 'x'.repeat(64) + '.example']) {
    const { error } = await call('test/webhook.create', { ...outgoing, url: `https://${host}/` }, 400);
    assert.deepEqual([error.code, error.field], ['invalid', 'url']);
  }
  for (const url of ['http://hooks.example/', 'https://box.%6cocal/']) {
    const failure = await tool(manager, 'webhook_create', { ...outgoing, url }, 'invalid');
    assert.deepEqual([failure.field, failure.question, failure.about], ['url', null, null]);
  }
  await tool(read, 'webhook_create', outgoing, 'forbidden');
  assert.equal((await tool(manager, 'webhook_list')).count, 0);
  console.log('PASS: real server and workspace identity, HTTP parity, normalized IP, local name, credential and non-HTTPS refusals before approval');
  const file = await tool(manager, 'file_upload', { name: 'marker-never-log.txt', content: Buffer.from('local transfer').toString('base64') });
  const download = await rpc(true, read, invoke('file_download', { file_id: file.file.id, inline: true }));
  assert.equal(download.result.content[1].text, 'local transfer');
  const { upload_url } = await tool(manager, 'file_upload', { name: 'one-use.txt' });
  secrets.push(new URL(upload_url).searchParams.get('key'));
  for (const status of [200, 410]) assert.equal((await mf.dispatchFetch(upload_url, { method: 'POST', body: 'raw' })).status, status);
  console.log('PASS: default MCP transfers use the real R2 and single-use upload path');
  const channel = await call('test/channel.create', { name: 'plans', kind: 'private' });
  const input = { name: 'Local alerts', kind: 'incoming', channel: 'plans' };
  const cancelled = await call('test/token.create', { name: 'Temporary', may: 'manage' });
  const other = await tool(bearer(cancelled), 'webhook_create', input, 'needs_person');
  const lost = { secret: new URL(other.open_url).hash.slice(1) };
  const preview = await call('allow.show', lost);
  await call('test/token.revoke', { token_id: cancelled.token.id, sure: true });
  await call('allow.answer', { ...lost, allow: true, ...proof(preview.start) }, 410);
  await rpc(true, bearer(cancelled), invoke('webhook_create', { ...input, question: other.question }), 401);
  assert.equal((await tool(manager, 'webhook_list')).count, 0);
  const { seq } = await call('test/client.boot');
  const needed = await tool(manager, 'webhook_create', input, 'needs_person');
  const page = { secret: new URL(needed.open_url).hash.slice(1) };
  const shown = await call('allow.show', page);
  assert.equal(shown.asked_how, 'mcp');
  assert.equal(shown.prove, 'passkey');
  const poll = { ...input, question: needed.question };
  await tool(manager, 'webhook_create', { ...poll, name: 'Other' }, 'invalid');
  assert.equal((await call('allow.answer', { ...page, allow: true, ...proof(shown.start) })).outcome, 'done');
  const made = await tool(manager, 'webhook_create', poll);
  const { post_url: url, webhook } = made;
  assert.ok(url.startsWith(site + '/test/hooks/') && made.secret === null);
  secrets.push(needed.question, page.secret, url.split('/').at(-1));
  assert.equal(webhook.channel_id, channel.id);
  assert.ok((await tool(manager, 'webhook_create', poll)).post_url === url);
  const message = { text: '@owner <https://ci.example|Build> &lt;ok&gt;', nonce: 'one', channel: 'general' };
  await post(url.replace('/test/', '/missing/'), message, {}, 404);
  await post(url, 'x'.repeat(256 * 1024 + 1), {}, 413);
  await post(url, '{', {}, 400);
  await post(url, message, { ...server, cookie: browser.cookie, origin: 'https://other.example' });
  await post(url, message);
  await post(url, { ...message, text: 'different' }, {}, 409);
  const events = (await call('test/event.list', { since: seq })).items;
  assert.deepEqual(events.map(item => item.type), ['user.created', 'member.joined', 'message.created']);
  const bot = events[0].data.user;
  assert.equal(bot.id, webhook.user_id);
  assert.equal(bot.kind, 'bot');
  const sent = events.at(-1).data.message;
  assert.deepEqual([sent.user_id, sent.channel_id, sent.text], [bot.id, channel.id, '@owner [Build](https://ci.example) <ok>']);
  const list = await tool(manager, 'webhook_list');
  assert.equal(list.count, 1);
  assert.equal(list.items[0].last_hour, 2);
  assert.ok(!JSON.stringify(list).includes(url));
  assert.equal(list.items[0].reason, 'conflict');
  assert.deepEqual((await call('server.check')).webhooks, [{ workspace_id: 1, id: webhook.id, sent: 2, failed: 3, waiting: 0 }]);
  const refusedHook = logs.filter(line => line.includes("event: 'hook.refused'"));
  assert.equal(refusedHook.length, 1, 'group verified refusals, not unknown keys');
  assert.match(refusedHook[0], /code: 'too_large'/);
  assert.ok(refusedHook[0].includes(`request: '${records.filter(r => r.via === 'hook')[1].number}'`));
  const back = logs.filter(line => line.includes("event: 'hook.works_again'"));
  assert.equal(back.length, 1);
  assert.match(back[0], /tries: 2/);
  assert.match(back[0], /waiting: 0/);
  await tool(manager, 'webhook_delete', { webhook_id: webhook.id, sure: true });
  await post(url, message, {}, 404);
  assert.equal((await tool(manager, 'webhook_list')).count, 0);
  assert.equal((await call('test/message.show', { message_id: sent.id })).user_id, bot.id);
  const direct = await call('test/webhook.create', input);
  assert.ok(direct.post_url.startsWith(site + '/test/hooks/'));
  secrets.push(direct.post_url.split('/').at(-1));
  // Thirty arrivals fit. Allow for refill while workerd runs, but never a second charge per post.
  let arrivals = 0;
  while (arrivals < 60 && !await post(direct.post_url, message, {}, [200, 429])) arrivals++;
  assert.ok(arrivals >= 30 && arrivals < 60);
  assert.equal((await call('test/webhook.list')).items[0].last_hour, arrivals);
  assert.ok(logs.some(line => line.includes("event: 'hook.refused'") && line.includes("code: 'rate_limited'")));
  await call('test/webhook.delete', { webhook_id: direct.webhook.id, sure: true });
  await post(direct.post_url, message, {}, 404);
  console.log('PASS: default MCP approval with a passkey, private bot post, nonce replay, events, rate limit, counts and deletion');
  await outgoingDelivery(outgoing, proof, manager, issued.token.id);
} finally { release.abort(); unfinished?.close(); await mf.dispose(); }
assert.equal(unexpected, 0);
for (const { number, via, op } of records) {
  const found = logs.filter(line => line.includes(`request: '${number}'`) && line.includes("event: 'http."));
  assert.equal(found.length, 1, 'Expected one request line');
  assert.ok(found[0].includes(`via: '${via}'`) && found[0].includes(`op: '${op}'`), `Wrong request context for ${op}`);
}
assert.ok(logs.some(line => line.includes("op: 'webhook.create'") && line.includes("via: 'mcp'") &&
  line.includes('http.refused') && line.includes("code: 'invalid'")));
assert.ok(secrets.every(secret => secret && !logs.some(line => line.includes(secret))), 'A private value reached a request line');
console.log('PASS: one correlated redacted line per post and tool, no fixture exports or unexpected Fetch');

async function outgoingDelivery(input, proof, manager, token) {
  const needed = await tool(manager, 'webhook_create', input, 'needs_person');
  const page = { secret: new URL(needed.open_url).hash.slice(1) };
  const shown = await call('allow.show', page);
  assert.equal(shown.asked_how, 'mcp');
  assert.deepEqual(shown.lines, ['“hooks.example”, to hooks.example. It gets what is written in public channels.']);
  assert.doesNotMatch(JSON.stringify(shown), /marker-never-log/);
  const poll = { ...input, question: needed.question };
  await tool(manager, 'webhook_create', { ...poll, url: receiver + '2' }, 'invalid');
  assert.equal((await call('allow.answer', { ...page, allow: true, ...proof(shown.start) })).outcome, 'done');
  const signed = await tool(manager, 'webhook_create', poll);
  assert.ok(signed.secret.startsWith('whsec_') && signed.post_url === null);
  assert.ok((await tool(manager, 'webhook_create', poll)).secret === signed.secret);
  const slow = await call('test/webhook.create', { ...input, url: stall });
  secrets.push(needed.question, page.secret, signed.secret, slow.secret, 'public marker', 'private marker');
  const audit = (await call('test/workspace.list_actions')).items.filter(row => row.op === 'webhook.create').slice(0, 2);
  assert.deepEqual(audit.map(row => [row.target_id, row.by_id, row.key, row.asked_by_token_id]),
    [[slow.webhook.id, 1, 'session', null], [signed.webhook.id, 1, 'session', token]]);
  assert.doesNotMatch(JSON.stringify(audit), /whsec_|marker-never-log/);
  assert.equal(posts.length, 0);
  console.log('PASS: default browser and MCP outgoing creation, passkey proof, exact approval input, secret replay and audit attribution');

  accepting = true;
  await call('test/message.send', { channel: 'plans', text: 'private marker' });
  const sent = await call('test/message.send', { channel: 'general', text: 'public marker' });
  const stop = Date.now() + 14_000;
  let hooks;
  do {
    await wait(250);
    hooks = (await call('test/webhook.list')).items;
    if (hooks[0].arrived_at && hooks[1].failed_at) break;
  } while (Date.now() < stop);
  accepting = false;
  assert.doesNotMatch(JSON.stringify(hooks), /whsec_|marker-never-log/);
  assert.deepEqual(hooks.map(h => [h.host, h.reason, h.last_hour, h.waiting]),
    [['hooks.example', 'status', 1, 0], ['second.hooks.example', 'timeout', 0, 1]]);
  assert.deepEqual((await call('server.check')).webhooks.map(h => [h.id, h.sent, h.failed, h.waiting]),
    [[signed.webhook.id, 1, 1, 0], [slow.webhook.id, 0, 1, 1]]);
  assert.equal(posts.length, 3);
  for (const { url, body, headers, at } of posts) {
    const { webhook, secret } = url === receiver ? signed : slow;
    const event = JSON.parse(body), id = headers.get('webhook-id'), time = headers.get('webhook-timestamp');
    assert.equal(event.type, 'message.created');
    assert.equal(event.data.message.id, sent.id);
    assert.equal(event.data.message.text, 'public marker');
    assert.equal(event.workspace.url, site + '/test');
    assert.equal(id, `${webhook.id}-${event.seq}`);
    assert.ok(Math.abs(Number(time) * 1000 - at) < 2000);
    assert.equal(headers.get('content-type'), 'application/json');
    assert.match(headers.get('user-agent'), /^moot\//);
    const expected = createHmac('sha256', Buffer.from(secret.slice('whsec_'.length), 'base64')).update(`${id}.${time}.${body}`).digest('base64');
    assert.ok(headers.get('webhook-signature') === `v1,${expected}`);
    secrets.push(expected);
  }
  const [first, retry] = posts.filter(post => post.url === receiver);
  assert.equal(retry.body, first.body);
  assert.ok(retry.headers.get('webhook-signature') !== first.headers.get('webhook-signature'));
  assert.ok(retry.at >= hooks[0].failed_at + 5000);
  const elapsed = hooks[1].failed_at - posts.find(post => post.url === stall).at;
  const delayed = hooks[0].arrived_at - retry.at;
  assert.ok(elapsed >= 9900 && elapsed < 13000, `Stalled webhook took ${elapsed} ms`);
  assert.ok(delayed >= 3400 && delayed < 6000, `Slow webhook took ${delayed} ms`);
  const problems = (await call('server.list_problems')).items.filter(row => row.event.startsWith('hook.'));
  assert.deepEqual(problems.map(row => [row.event, row.level, row.count, row.requests]),
    [['hook.failed', 'warn', 1, []], ['hook.failed', 'warn', 1, []]]);
  assert.match(problems[0].line, /reason=timeout/);
  assert.match(problems[1].line, /reason=status status=307/);
  assert.doesNotMatch(JSON.stringify(problems), /hooks\.example|whsec_|marker|signature/);
  const hookLines = (event, id) => logs.filter(line => line.includes(`event: 'hook.${event}'`) && line.includes(`webhook: ${id}`));
  for (const [hook, why] of [[signed.webhook, 'status'], [slow.webhook, 'timeout']]) {
    const failures = hookLines('failed', hook.id);
    assert.equal(failures.length, 1);
    for (const field of ["level: 'warn'", 'workspace: 1', `reason: '${why}'`, 'tries: 1', 'again_seconds: 5', `seq: ${JSON.parse(first.body).seq}`]) {
      assert.ok(failures[0].includes(field), field);
    }
    assert.equal(failures[0].includes('status: 307'), why === 'status');
    assert.doesNotMatch(failures[0], /request:|cause:|user:|account:/);
  }
  const delivered = hookLines('sent', signed.webhook.id);
  assert.equal(delivered.length, 1);
  assert.match(delivered[0], /level: 'debug'/);
  assert.ok(delivered[0].includes(`seq: ${JSON.parse(first.body).seq}`));
  const measured = Number(delivered[0].match(/ms: (\d+)/)?.[1]);
  assert.ok(measured >= 3400 && measured < 6000, `Unexpected successful delivery duration: ${measured} ms`);
  assert.equal(hookLines('sent', slow.webhook.id).length, 0);
  const recovered = hookLines('works_again', signed.webhook.id);
  assert.equal(recovered.length, 1);
  assert.match(recovered[0], /tries: 1/);
  assert.match(recovered[0], /waiting: 0/);
  console.log('PASS: typed 307 and timeout warnings and problems, one debug success and confirmed recovery');
  for (const hook of hooks) await call('test/webhook.delete', { webhook_id: hook.id, sure: true });
  assert.deepEqual((await call('server.check')).webhooks, []);
  console.log(`PASS: public event only, signed Fetch, no redirect, fresh retry, body discarded at ${delayed} ms, timeout at ${elapsed} ms, diagnostics and deletion`);
}
