// Default Worker and real bindings only, even for setup. No seeded credentials or database access.
import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { readFileSync } from 'node:fs';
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
assert.ok(names.includes('database_mcp') && names.includes('database_incoming'));
assert.ok(!names.some(name => /^(check_|database_(check_|end_test_|webhook_step|seed|attach_files|delivery_run)|mcp_(tools|wire|file_case))/.test(name)));
assert.ok(!wasm.includes('https://hooks.example/receive'));
modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: wasm };
modules['moot_cloudflare.js'] = { type: 'esm', contents: readFileSync('default/moot_cloudflare.js', 'utf8') };
const config = {
  name: 'delivery', compatibilityDate: '2026-12-17', manifest: { mainModule: 'worker.mjs', modules },
  exports: Object.fromEntries(['Server', 'Workspace'].map(name => [name, { type: 'durable-object', storage: 'sqlite' }])),
  env: { MOOT_URL: text(site), MOOT_SETUP_KEY: text(setup), MOOT_LOG: text('debug'),
    SERVER: object('Server'), WORKSPACES: object('Workspace'), FILES: { type: 'r2' } },
};
const logs = [];
let outbound = 0;
const outboundService = { type: 'fetcher', handler() { outbound++; return new Response(null, { status: 403 }); } };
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
  const manager = bearer(await call('test/token.create', { name: 'Local', may: 'manage' }));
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
  const outgoing = { kind: 'outgoing', url: 'https://hooks.example/receive' };
  for (const failure of [(await call('test/webhook.create', outgoing, 503)).error,
    await tool(manager, 'webhook_create', outgoing, 'unavailable')]) {
    assert.equal(failure.question, null);
    assert.equal(failure.about, null);
  }
  assert.equal((await tool(manager, 'webhook_list')).count, 0);
  console.log('PASS: real server and workspace identity, HTTP parity and refusal before outbound approval');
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
  await call('test/webhook.delete', { webhook_id: direct.webhook.id, sure: true });
  await post(direct.post_url, message, {}, 404);
  console.log('PASS: default MCP approval with a passkey, private bot post, nonce replay, events, rate limit, counts and deletion');
} finally { await mf.dispose(); }
assert.equal(outbound, 0);
for (const { number, via, op } of records) {
  const found = logs.filter(line => line.includes(`request: '${number}'`));
  assert.equal(found.length, 1, 'Expected one request line');
  assert.ok(found[0].includes(`via: '${via}'`) && found[0].includes(`op: '${op}'`), `Wrong request context for ${op}`);
}
assert.ok(logs.some(line => line.includes("op: 'webhook.create'") && line.includes("via: 'mcp'") && line.includes('http.unavailable')));
assert.ok(secrets.every(secret => secret && !logs.some(line => line.includes(secret))), 'A private value reached a request line');
console.log('PASS: one correlated redacted line per post and tool, no fixtures or outbound traffic');
