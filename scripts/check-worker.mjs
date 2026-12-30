// Local fixtures only. No external requests or persistent test installation.
import { accessExpiry } from './check-access-expiry.mjs';
import { login } from './check-login.mjs';
import { providerBindings, providerBrowser } from './check-provider-browser.mjs';
import { cliLogin } from './check-cli-login.mjs';
import { webhookAlarms } from './check-webhook-alarms.mjs';
import { pushRefresh } from './check-push-refresh.mjs';
import { pushQueue } from './check-push-queue.mjs';
import { incoming } from './check-incoming.mjs';
import { admission } from './check-mcp.mjs';
import { deliveryRouting, fileDelete, filePages, messageDelete, profileRetry, profileUpdate, routing, uploadCleanup, uploadLimits, workspacePurge } from './check-routing.mjs';
import { streams } from './check-streams.mjs';
import { reconnect } from './check-reconnect.mjs';
import assert from 'node:assert/strict';
import { createHmac } from 'node:crypto';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Miniflare } from 'miniflare';

const migrations = '../../crates/moot-server/migrations';
const version = kind => [kind, `worker/${kind}`].flatMap(dir => readdirSync(join(migrations, dir)))
  .filter(name => name.endsWith('.sql')).length;
// A stamp counts files in the exact order already integrated, not the numbers on the files.
const common = (kind, count) => readdirSync(join(migrations, kind)).filter(name => name.endsWith('.sql'))
  .sort().slice(0, count).map(name => `${kind}/${name}`);
const sql = path => readFileSync(join(migrations, path), 'utf8');
const server = [...common('server', 5), 'worker/server/0001_directory.sql'];
const workspace = [...common('workspace', 12), 'worker/workspace/0001_identity.sql'];
const limits = (kind, prefix) => [...prefix, `worker/${kind}/000${kind === 'server' ? 3 : 2}_limits.sql`,
  `worker/${kind}/000${kind === 'server' ? 4 : 3}_bucket_clock.sql`];
const serverLimits = limits('server', server);
const workspaceLimits = limits('workspace', [...workspace, 'workspace/0013_upload_quota.sql',
  'worker/workspace/0007_membership_epoch.sql', 'worker/workspace/0008_upload_cleanup.sql']);
const server09 = [...serverLimits, 'worker/server/0005_special_limits.sql'];
const server11 = [...server09, 'worker/server/0002_access.sql', 'worker/server/0013_access_expiry.sql'];
const workspace21 = [...workspaceLimits, 'worker/workspace/0005_special_limits.sql', 'workspace/0014_invite_ids.sql',
  'workspace/0015_bot_renames.sql'];
const workspace23 = [...workspace21, 'worker/workspace/0010_invite_index.sql', 'worker/workspace/0009_membership_expiry.sql'];
function beforeLimits(kind, addresses) {
  if (kind === 'workspace') return workspaceLimits.map(sql);
  return (addresses ? [...server11, 'worker/server/0008_push.sql', 'worker/server/0006_public_limits.sql',
    'worker/server/0007_address_clock.sql'] : serverLimits).map(sql);
}
const worker = `
  export { Fixture } from './check-storage.mjs';
  export { CheckServer, CheckWorkspace } from './check-routing-objects.mjs';
  import worker from './worker.mjs';
  import { provider } from './check-provider.mjs';
  import { withUploadBuffers } from './r2.mjs';
  import { incoming_begin, incoming_unavailable, mcp_begin, mcp_broken_body, mcp_file_case, mcp_tools, mcp_unavailable, mcp_wire, openapi, scope } from './moot_cloudflare.js';
  // One deadline for the entire body. Retain the extra byte for deferred oversize
  // errors and let Rust distinguish raw, malformed UTF-8 from an interrupted read.
  const bodyCapacity = 256 * 1024 + 1;
  async function bounded(request) {
    if (!request.body) return new Uint8Array();
    const reader = request.body.getReader();
    let timer;
    const read = async () => {
      const bytes = new Uint8Array(bodyCapacity);
      let used = 0;
      while (used < bytes.length) {
        const { done, value } = await reader.read();
        if (done) break;
        const take = value.subarray(0, bytes.length - used);
        bytes.set(take, used);
        used += take.length;
        if (!take.length) await new Promise(resolve => setTimeout(resolve, 0));
      }
      return bytes.subarray(0, used);
    };
    try {
      const deadline = new Promise((_, reject) => { timer = setTimeout(reject, 30_000); });
      return await Promise.race([read(), deadline]);
    } finally {
      clearTimeout(timer);
      // A stalled peer may never finish cancellation. Do not lose the read outcome.
      reader.cancel().catch(() => {});
      reader.releaseLock();
    }
  }
  // Axum leaves malformed percent escapes literal, but rejects invalid UTF-8.
  const capturePart = part => decodeURIComponent(part.replace(/%(?![0-9a-f]{2})/gi, '%25'));
  async function post(request, env, hook) {
    let token;
    try {
      capturePart(hook[1]); // Validate both captures. Route by the original spelling below.
      token = capturePart(hook[2]);
    } catch { token = undefined; }
    const [number, hash] = JSON.parse(incoming_begin(token));
    const headers = new Headers({ 'cache-control': 'no-store', 'x-request-id': number });
    const bytes = await bounded(request).catch(() => undefined);
    let status, result;
    try {
      const reply = await env.SERVER.getByName('server').incoming(hook[1], hash, bytes);
      [status, result] = JSON.parse(reply);
    } catch { [status, result] = JSON.parse(incoming_unavailable()); }
    if (status === 200) {
      headers.set('content-type', 'text/plain');
      return new Response('ok', { headers });
    }
    result = JSON.parse(result);
    result.error.request = number;
    if (result.error.retry_after) headers.set('retry-after', String(result.error.retry_after));
    return Response.json(result, { status, headers });
  }
  const entry = {
    fetch(request, env, ctx) {
      const url = new URL(request.url);
      const hook = /^[/]_incoming[/]([^/]+)[/]hooks[/]([^/]+)$/.exec(url.pathname);
      if (!hook) return this.other(request, env, url.pathname, ctx);
      if (url.origin !== env.MOOT_URL || request.method !== 'POST') return new Response(null, { status: 404 });
      // One bounded read and admission, even when the client goes away before the reply.
      const response = post(request, env, hook);
      ctx.waitUntil(response);
      return response;
    },
    async other(request, env, path, ctx) {
      const match = /^[/]_admit[/](?:([^/]+)[/])?mcp$/.exec(path);
      if (match || path === '/_wire/server' || path === '/_wire/workspace') {
        const site = env.MOOT_URL;
        if (match && new URL(request.url).origin !== site) return new Response(null, { status: 404 });
        const [number, refusal] = match ? JSON.parse(mcp_begin(site, request.headers.get('origin'))) : [];
        const send = ({ status, kind, body }) => {
          const out = new Headers({ 'cache-control': 'no-store' });
          if (number) out.set('x-request-id', number);
          if (kind) out.set('content-type', kind);
          if (status === 405) out.set('allow', 'POST');
          if (status === 401) out.set('www-authenticate', 'Bearer');
          return new Response(new TextEncoder().encode(body), { status, headers: out });
        };
        if (refusal) return send(refusal);
        // Forward only transport headers. Keep the JSON-RPC payload as bytes, including large integer ids.
        const names = ['accept', 'content-type', 'mcp-method', 'mcp-name', 'mcp-protocol-version', 'mcp-session-id'];
        const headers = Object.fromEntries(names.map(name => [name, request.headers.get(name)]));
        // The returned subarray retains the full buffer until the RPC finishes.
        return withUploadBuffers(bodyCapacity, async () => {
          const bytes = await bounded(request).catch(() => undefined);
          // Only the synthetic wire fixture uses a fixed request number.
          if (bytes === undefined) return send(JSON.parse(mcp_broken_body(number ?? '00000000')));
          if (!match) return send(JSON.parse(mcp_wire(path === '/_wire/workspace', request.method, JSON.stringify(headers), bytes)));
          const authorization = request.headers.get('authorization');
          const head = JSON.stringify({ workspace: match[1], method: request.method, authorization, headers });
          const response = await withUploadBuffers(2 * head.length + bytes.buffer.byteLength,
            () => env.SERVER.getByName('server').mcp(head, bytes, number));
          return send(JSON.parse(response));
        }).catch(() => send(JSON.parse(mcp_unavailable(number ?? '00000000'))));
      }
      if (env.TEST_SHELL && request.method === 'GET' && request.url === env.MOOT_URL + '/harbour/c/1') {
        return new Response(env.TEST_SHELL, { headers: { 'content-type': 'text/html' } });
      }
      if (new URL(request.url).pathname === '/socket-fixture') {
        return new Response(await env.SERVER.getByName('server').socketFixture(await request.text()));
      }
      if (new URL(request.url).pathname !== '/') return worker.fetch(request, env, ctx);
      if (request.headers.has('file-memory')) return Response.json(await env.SERVER.getByName('server').fileMemory());
      if (request.headers.has('slow-raw')) {
        const headers = { cookie: '__Host-moot_session=not-a-real-session-ana', origin: env.MOOT_URL };
        const issued = await worker.fetch(new Request(env.MOOT_URL + '/harbour/api/v1/file.upload', {
          method: 'POST', headers: { ...headers, 'content-type': 'application/json' }, body: JSON.stringify({ name: 'plan.pdf' }),
        }), env, ctx);
        const { upload_url: url } = await issued.json();
        // Supply the header independently of the stream, as a client disconnect can.
        const send = async (body, length) => {
          const headers = new Headers();
          if (length !== undefined) headers.set('content-length', length);
          const response = await worker.fetch({ url, method: 'POST', headers, body }, env, ctx);
          const value = await response.json();
          return [response.status, value.error?.message ?? value.size];
        };
        const large = await send(null, '18446744073709551615');
        let left = 50000001;
        const counted = await send(new ReadableStream({
          pull(controller) {
            const length = Math.min(65536, left);
            controller.enqueue(new Uint8Array(length));
            left -= length;
            if (!left) controller.close();
          },
        }));
        const short = await send(new Response('one').body, '4');
        const start = Date.now();
        const stalled = await send(new ReadableStream({
          start(controller) { controller.enqueue(Uint8Array.of(1)); },
          pull() { return new Promise(() => {}); },
        }, { highWaterMark: 0 }));
        const elapsed = Date.now() - start;
        const retry = await send(new Response('one').body);
        return withUploadBuffers(50 * 1024 * 1024, () => Response.json({ elapsed, replies: [large, counted, short, stalled, retry] }));
      }
      if (request.headers.has('slow-assets')) {
        const cancelled = [];
        const stall = () => new Promise(() => {});
        const late = Promise.withResolvers();
        const asset = (name, status = 200) => new Response(new ReadableStream({
          pull: stall, cancel() { cancelled.push(name); return stall(); },
        }), { status, headers: { 'content-type': 'text/html' } });
        const call = async fetch => {
          const url = env.MOOT_URL + '/harbour/files/1/a';
          const response = await worker.fetch(new Request(url, { headers: { accept: 'text/html' } }),
            { MOOT_URL: env.MOOT_URL, SERVER: env.SERVER, ASSETS: { fetch } }, ctx);
          return [response.status, (await response.json()).error.code];
        };
        const results = await Promise.all([
          call(() => { throw new Error('unavailable'); }), call(() => asset('rejected', 503)),
          call(() => late.promise), call(async () => {
            // A second deadline after acquisition would overrun the test client's 40 seconds.
            await new Promise(resolve => setTimeout(resolve, 15_000));
            return asset('slow');
          }),
        ]);
        late.resolve(asset('late'));
        await new Promise(resolve => setTimeout(resolve, 0));
        return withUploadBuffers(50 * 1024 * 1024, () => Response.json([results, cancelled.sort()]));
      }
      if (request.headers.has('mcp-buffers')) {
        const budget = 50 * 1024 * 1024, capacity = bodyCapacity;
        let reads = 0, dispatches = 0, held = false;
        const server = { getByName: name => ({
          async mcp(...args) {
            dispatches++;
            held = await withUploadBuffers(budget - capacity, () => false).catch(() => true);
            return env.SERVER.getByName(name).mcp(...args);
          },
        }) };
        const call = async () => {
          const body = new ReadableStream({ pull(controller) {
            reads++;
            controller.enqueue(new TextEncoder().encode(JSON.stringify({ jsonrpc: '2.0', method: 'tools/list', id: 1 })));
            controller.close();
          } }, { highWaterMark: 0 });
          const input = new Request(env.MOOT_URL + '/_admit/mcp', { method: 'POST', body,
            headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream' } });
          const reply = await entry.fetch(input, { ...env, SERVER: server }, ctx);
          const error = (await reply.json()).error;
          return [reply.status, error?.code, !!error && error.request === reply.headers.get('x-request-id')];
        };
        const noRead = await withUploadBuffers(budget - capacity + 1, call);
        const noRpc = await withUploadBuffers(budget - capacity, call);
        const normal = await call();
        return withUploadBuffers(budget, () => Response.json({ noRead, noRpc, normal, reads, dispatches, held }));
      }
      if (request.headers.has('slow-json')) {
        const budget = 50 * 1024 * 1024;
        let cancelled = 0;
        const callers = [{}, { authorization: 'Bearer moot_not-a-real-token' },
          { cookie: '__Host-moot_session=not-a-real-session-ana', origin: env.MOOT_URL }];
        const ready = callers.map(() => Promise.withResolvers());
        const call = (body, headers) => worker.fetch(new Request(env.MOOT_URL + '/harbour/api/v1/file.upload',
          { method: 'POST', body, headers }), env, ctx);
        const results = await withUploadBuffers(budget - callers.length * 256 * 1024, async () => {
          const pending = callers.map((headers, i) => call(new ReadableStream({
            start(controller) { controller.enqueue(Uint8Array.of(123)); },
            pull() { ready[i].resolve(); return new Promise(() => {}); },
            cancel() { cancelled++; },
          }, { highWaterMark: 0 }), headers));
          await Promise.all(ready.map(r => r.promise));
          const extra = await call('{}');
          const expired = await Promise.all(pending);
          return [extra.status, ...expired.map(r => r.status), (await expired[2].json()).error.message, cancelled];
        });
        return withUploadBuffers(budget, () => Response.json(results));
      }

      const { ids, workspace, calls } = await request.json();
      if (calls) return new Response(mcp_tools(workspace, JSON.stringify(calls)));
      // Miniflare drops an empty header on its HTTP hop. Check a present, empty Origin directly.
      const origins = ['', 'null, https://moot.example', 'null,https://MOOT.EXAMPLE', 'https://moot.example, null',
        'https://moot.example:8443', 'http://MOOT.EXAMPLE', 'https://moot.example', null];
      const refused = origins.map(origin => JSON.parse(mcp_begin(env.MOOT_URL, origin))[1]?.status ?? null);
      return Response.json({ provider: await provider(), file: mcp_file_case(), document: openapi(), scopes: ids.map(id => scope(id)), refused });
    }
  };
  // Drive the real entry with a stream that never finishes, even when cancelled. Only
  // the local test clock is accelerated. Keep the actual request deadline observable.
  async function capture(request, env, mode) {
    const tasks = [], deadlines = [];
    let cancelled = false, first = true, dispatches = 0, sent;
    const bytes = await bounded(request);
    const body = new ReadableStream({
      pull(controller) {
        if (first) { first = false; controller.enqueue(bytes); }
        else if (mode === 'error') controller.error(Error('private body failure'));
        else if (mode === 'complete') controller.close();
        else return new Promise(() => {});
      },
      cancel() { cancelled = true; return new Promise(() => {}); },
    });
    const input = new Request(request.url, { method: 'POST', headers: request.headers, body });
    const server = { getByName: name => ({
      incoming(...args) {
        dispatches++;
        sent = args[2]?.byteLength ?? null;
        return env.SERVER.getByName(name).incoming(...args);
      },
      mcp(...args) {
        dispatches++;
        return env.SERVER.getByName(name).mcp(...args);
      },
    }) };
    let pending;
    const timer = globalThis.setTimeout;
    try {
      globalThis.setTimeout = (fn, ms, ...args) => {
        deadlines.push(ms);
        return timer(fn, ms === 30_000 ? 10 : ms, ...args);
      };
      pending = entry.fetch(input, { ...env, SERVER: server }, { waitUntil(task) { tasks.push(task); } });
    } finally { globalThis.setTimeout = timer; }
    let guard;
    try {
      // Stop waiting on the caller's handle. Only the retained task should be needed.
      const limit = new Promise(resolve => { guard = timer(() => resolve(null), 1500); });
      const reply = await Promise.race([tasks[0] ?? pending, limit]);
      if (!reply) return Response.json({ timedOut: true });
      return Response.json({ status: reply.status, result: await reply.text(), number: reply.headers.get('x-request-id'),
        kind: reply.headers.get('content-type'), cache: reply.headers.get('cache-control'), challenge: reply.headers.get('www-authenticate'),
        locked: input.body.locked, cancelled, dispatches, sent, deadlines, retained: tasks.length === 1 && tasks[0] === pending });
    } finally { clearTimeout(guard); }
  }
  export default {
    fetch(request, env, ctx) {
      const mode = request.headers.get('x-check-stream');
      return mode && request.method === 'POST' && /^[/]_(incoming|admit)[/]/.test(new URL(request.url).pathname)
        ? capture(request, env, mode) : entry.fetch(request, env, ctx);
    }
  };
`;
const config = {
  name: 'check', compatibilityDate: '2026-12-17',
  manifest: {
    mainModule: 'check.mjs',
    modules: {
      'check.mjs': { type: 'esm', contents: worker },
      'push.mjs': { type: 'esm', contents: readFileSync('push.mjs', 'utf8') },
      'r2.mjs': { type: 'esm', contents: readFileSync('r2.mjs', 'utf8') },
      'worker.mjs': { type: 'esm', contents: readFileSync('worker.mjs', 'utf8') },
      'streams.mjs': { type: 'esm', contents: readFileSync('streams.mjs', 'utf8') },
      'presence.mjs': { type: 'esm', contents: readFileSync('presence.mjs', 'utf8') },
      'check-routing-objects.mjs': { type: 'esm', contents: readFileSync('check-routing-objects.mjs', 'utf8') },
      'memory.mjs': { type: 'esm', contents: readFileSync('memory.mjs', 'utf8') },
      'storage.mjs': { type: 'esm', contents: readFileSync('storage.mjs', 'utf8') },
      'check-provider.mjs': { type: 'esm', contents: readFileSync('check-provider.mjs', 'utf8') },
      'check-storage.mjs': { type: 'esm', contents: readFileSync('check-storage.mjs', 'utf8') },
      'moot_cloudflare.js': { type: 'esm', contents: readFileSync('moot_cloudflare.js', 'utf8') },
      'moot_cloudflare_bg.wasm': { type: 'wasm', contents: readFileSync('moot_cloudflare_bg.wasm') },
    },
  },
  exports: Object.fromEntries(['Fixture', 'CheckServer', 'CheckWorkspace'].map(name =>
    [name, { type: 'durable-object', storage: 'sqlite' }])),
  env: {
    MOOT_URL: { type: 'text', value: 'https://moot.example' },
    SERVER: { type: 'durable-object', worker: 'check', exportName: 'CheckServer' },
    WORKSPACES: { type: 'durable-object', worker: 'check', exportName: 'CheckWorkspace' },
    FILES: { type: 'r2' },
    OBJECTS: { type: 'durable-object', worker: 'check', exportName: 'Fixture' },
    FIRST: { type: 'text', value: readFileSync(join(migrations, 'workspace/0001_start.sql'), 'utf8') + '\nSELECT 1;' },
  },
};
const expected = readFileSync('../../docs/openapi.json', 'utf8');
const { paths, info } = JSON.parse(expected);
const rows = Object.entries(paths)
  .filter(([path, item]) => item.post && path.endsWith('/api/v1/' + item.post.operationId));
const ids = rows.map(([, item]) => item.post.operationId);
assert.ok(ids.includes('auth.start') && ids.includes('message.send'));
// Build each prior prefix independently of the current Rust list. The stamp
// counts positions on each host, not the numbers on the files.
async function upgrades(object) {
  assert.deepEqual([server11.length, workspace23.length], [11, 23]);
  for (const [kind, prefix] of [['server', server], ['server', server09], ['server', server11], ['workspace', workspace],
    ['workspace', workspace21], ['workspace', workspace23]]) {
    const db = object(`upgrade-${kind}-${prefix.length}`);
    await db.prefix(kind, prefix.map(sql));
    const before = await state(db);
    assert.equal(before.version, prefix.length);
    assert.equal(await db.migrate(kind, 'commit'), failed);
    assert.deepEqual(await state(db), before);
    assert.equal(await db.migrate(kind), version(kind));
    assert.equal(await db.migrate(kind), version(kind));
    if (kind === 'workspace') {
      assert.deepEqual(await db.tokenKinds(), [0, 1]);
      assert.deepEqual(await db.inviteUpgrade(), [17, 18]);
      assert.deepEqual(JSON.parse(await db.index()), [1, 0, 0, 1, 0, 1]);
    }
  }
  console.log('PASS: M5.9-04, uploads, live event and access prefixes, transactional rollback, retained invites, token kinds and FTS');
}

async function bindings(mf) {
  const response = await mf.dispatchFetch('http://127.0.0.1/', {
    method: 'POST', body: JSON.stringify({ ids: [...ids, 'unknown.operation'] }),
  });
  assert.equal(response.status, 200);
  const { document, scopes, file, refused, provider } = await response.json();
  assert.deepEqual(refused, [403, 403, 403, 403, 403, null, null, null]);
  const { id, result } = exact(file);
  assert.equal(id, -9223372036854775808n);
  assert.equal(exact(result.content[0].text).file.id, 9223372036854775807n);
  assert.deepEqual(result.content[1], { type: 'image', data: 'AAECAw==', mimeType: 'image/png' });
  assert.equal(result.structuredContent, undefined);
  assert.equal(provider, true);
  console.log('PASS: local OIDC discovery, one-use state, PKCE, token exchange and signed ID token checks');
  assert.equal(document, expected, 'Worker and native OpenAPI documents differ');
  assert.deepEqual(scopes, [...rows.map(([path]) => path.startsWith('/{workspace}/') ? 'workspace' : 'server'), null]);
  console.log(`PASS: workerd generated the native OpenAPI document and resolved ${rows.length} operations and steps`);
  const fixtures = JSON.parse(readFileSync('mcp.json', 'utf8'));
  assert.deepEqual(fixtures.map(f => f.workspace), [false, true]);
  for (const { workspace, calls, expected } of fixtures) {
    const result = await mf.dispatchFetch('http://127.0.0.1/', {
      method: 'POST', body: JSON.stringify({ workspace, calls }),
    });
    assert.equal(result.status, 200);
    assert.deepEqual(await result.json(), expected);
  }
  console.log('PASS: workerd matches native rmcp instructions, catalogues, scope, tool results, errors and inline files');
}

// Only the test assertion parses an RPC body. Use the original number token, not a rounded double.
const exact = body => JSON.parse(body, (_, value, context) =>
  typeof value === 'number' && Number.isInteger(value) ? BigInt(context.source) : value);
async function wire(mf, real = false) {
  const probes = JSON.parse(readFileSync('mcp-wire.json', 'utf8'));
  for (const path of ['/mcp', '/test/mcp']) {
    const response = await mf.dispatchFetch('https://moot.example' + path, { method: 'POST', body: '{}' });
    assert.equal(response.status, 404, 'MCP is not public on the Worker');
  }
  for (const { label, request: { workspace, method, headers, body }, expected } of probes) {
    const path = workspace ? 'workspace' : 'server';
    const url = real ? 'https://moot.example/_admit/' + (workspace ? 'test/' : '') + 'mcp' : 'http://127.0.0.1/_wire/' + path;
    const response = await mf.dispatchFetch(url, {
      method, headers, body: body ? new TextEncoder().encode(body) : undefined,
    });
    const get = name => response.headers.get(name);
    const actual = { status: response.status, kind: get('content-type'), allow: get('allow'), body: await response.text() };
    assert.equal(get('mcp-session-id'), null);
    if (expected.kind === 'application/json' && actual.kind === expected.kind) {
      if (real) {
        const number = get('x-request-id');
        assert.match(number, /^[0-9a-hjkmnp-tv-z]{8}$/);
        actual.body = actual.body.replaceAll(number, '00000000');
      }
      expected.body = exact(expected.body);
      actual.body = exact(actual.body);
    }
    assert.deepEqual(actual, expected, path + ': ' + label);
  }
  console.log(`PASS: ${probes.length} native MCP HTTP probes matched in workerd (${real ? 'real dispatch' : 'wire fixture'})`);
}

const dir = mkdtempSync(join(tmpdir(), 'moot-sql-'));
async function run(check, root = dir, assets) {
  const env = { ...config.env, MANUAL_REPAIR: { type: 'text', value: 'yes' } };
  if (typeof assets === 'function') env.ASSETS = { type: 'fetcher', handler: assets };
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath: root, workers: [assets?.config ? assets : { config: { ...config, env } }] });
  try {
    const objects = await mf.getDurableObjectNamespace('OBJECTS');
    await check(name => objects.getByName(name), mf);
  } finally { await mf.dispose(); }
}
async function writers(team, offset) {
  const before = await team.nameOfTeam();
  assert.equal(await team.rename(32, true), false);
  assert.equal(await team.nameOfTeam(), before);
  assert.deepEqual(JSON.parse(await team.history()), []);
  const indexes = Array.from({ length: 32 }, (_, i) => i);
  const results = await Promise.all(indexes.map(i => team.rename(i, false)));
  assert.deepEqual(results, indexes.map(i => i !== 7));
  const published = JSON.parse(await team.history());
  const events = published.map(text => JSON.parse(text));
  const names = events.map(e => e.data.workspace.name);
  assert.deepEqual(events.map(e => e.seq), indexes.slice(1).map(i => offset + i));
  assert.equal(await team.nameOfTeam(), names.at(-1));
  assert.deepEqual(names.sort(), indexes.filter(i => i !== 7).map(i => `Team ${i}`).sort());
  return published;
}

async function checkPost(team, seq, now, missed) {
  const [headers, body] = JSON.parse(await team.signedPost(now));
  const id = `2-${seq}`, time = String(Math.floor(now / 1000));
  const key = Buffer.from('not/a/real/key/not/a/real/key/not/a/real/00=', 'base64');
  const signature = createHmac('sha256', key).update(`${id}.${time}.${body}`).digest('base64');
  assert.equal(headers.length, 5);
  assert.deepEqual(Object.fromEntries(headers), {
    'content-type': 'application/json', 'user-agent': `moot/${info.version}`,
    'webhook-id': id, 'webhook-timestamp': time, 'webhook-signature': `v1,${signature}`,
  });
  const [, , [frame]] = JSON.parse(await team.replay(seq - 1));
  assert.ok(body.startsWith(frame.slice(0, -1) + ','), 'the stored frame changed');
  const { workspace, missed: gap, channel, user, ...event } = JSON.parse(body);
  assert.deepEqual(event, JSON.parse(frame));
  assert.equal(event.seq, seq);
  assert.equal(gap, missed);
  assert.deepEqual(workspace, { id: 42, address: 'team', name: 'Team', url: 'https://moot.example/team' });
  if (event.type === 'message.created') {
    assert.equal(event.data.message.text, 'Public 🚲');
    assert.equal(channel.name, 'general');
    assert.equal(user.handle, 'ada');
  } else {
    assert.equal(channel, null);
    assert.equal(user, null);
  }
  return body;
}

const state = async obj => JSON.parse(await obj.state());
const failed = 'Could not open the database.';
try {
  const original = {};
  let published;
  await run(async (object, mf) => {
    await bindings(mf);
    await wire(mf);
    await upgrades(object);
    for (const kind of ['server', 'workspace']) {
      const db = object(kind);
      assert.equal(await db.migrate(kind), version(kind));
      assert.equal((await state(db)).version, version(kind));
      assert.equal(await db.migrate(kind), version(kind));
    }
    for (const [kind, addresses] of [['workspace', false], ['server', false], ['server', true]]) {
      const db = object(addresses ? 'address-debt' : `${kind}-debt`);
      const files = beforeLimits(kind, addresses);
      const debt = await db.seedDebt(kind, files, addresses);
      assert.equal(await db.migrate(kind, 'commit'), failed);
      assert.equal((await state(db)).version, files.length);
      assert.equal(await db.debt(addresses), debt);
      assert.equal(await db.migrate(kind), version(kind));
      assert.equal(await db.debt(addresses), debt);
      if (addresses) assert.equal(await db.addressRules(), true);
      assert.equal(await db.hookLimits(kind, false), true);
    }
    const old = object('before-cleanup');
    await old.seed('first');
    assert.equal(await old.migrate('workspace', 'backfill'), version('workspace'));
    assert.deepEqual(JSON.parse(await old.backfill()), [
      [{ file_id: 3, created_at: 30 }], [{ sha256: 'shared', object_key: 'kept' }], ['old'],
    ]);
    const team = object('writers');
    assert.equal(await team.values(), true);
    assert.equal(await team.nameOfTeam(), '');
    assert.ok(!(await state(team)).tables.includes('never_committed'));
    published = await writers(team, 0);
    assert.equal(await object('reentrant').ordered(), true);
    const uploads = object('upload-metadata');
    assert.equal(await uploads.uploadMetadata('seed'), 'ok');
    const copies = await Promise.all([uploads.uploadMetadata('copy'), uploads.uploadMetadata('copy')]);
    assert.deepEqual(copies.sort(), ['ok', 'too_large']);
    for (const step of ['over-new', 'over-repair']) assert.equal(await uploads.uploadMetadata(step), 'too_large', step);
    assert.equal(await uploads.uploadMetadata('rollback'), 'ok');
    assert.equal(await uploads.uploadMetadata('repair', true), 'storage');
    assert.equal(await object('server').migrate('workspace'), 'This is not the expected moot database.');
    for (const fault of ['sql', 'commit']) {
      const db = object(fault);
      await db.seed('first');
      original[fault] = await state(db);
      assert.equal(await db.migrate('workspace', fault), failed);
    }
    assert.equal(await object('fresh').migrate('workspace', 'commit'), failed);
    for (const name of ['newer', 'missing', 'unknown']) {
      const db = object(name);
      await db.seed(name);
      original[name] = await state(db);
      const message = { newer: 'This database needs a newer moot.', missing: failed,
        unknown: 'This is not the expected moot database.' }[name];
      assert.equal(await db.migrate('workspace'), message);
    }
  });
  await run(async object => {
    for (const kind of ['workspace', 'server']) assert.equal(await object(`${kind}-debt`).hookLimits(kind, true), true);
    assert.equal(await object('address-debt').hookLimits('server', true), true);
    console.log('PASS: populated bucket upgrades and rollback, address constraints and indexes, isolated webhook limits and exact refill after eviction');
    const uploads = object('upload-metadata');
    for (const step of ['restart', 'attach', 'expire', 'delete', 'last', 'reupload']) {
      assert.equal(await uploads.uploadMetadata(step), 'ok', step);
    }
    assert.equal(await uploads.uploadMetadata('rollback removal'), 'storage');
    assert.equal(await uploads.uploadMetadata('last references'), 'ok');
    const [seq, more, frames] = JSON.parse(await uploads.replay(0));
    assert.deepEqual([seq, more, frames.map(text => JSON.parse(text).type)], [1, false, ['message.deleted']]);
    console.log('PASS: shared upload quota, rollback, repair, stale generation, expiry, upgrade and transactional retirement of files, messages and avatars');
    const team = object('writers');
    published.push(...await writers(team, published.length));
    let cursor = 0;
    for (let i = 0; i < published.length; i += 3) {
      const [seq, more, frames] = JSON.parse(await team.replay(cursor));
      assert.deepEqual(frames, published.slice(i, i + 3));
      assert.equal(seq, cursor + frames.length);
      assert.equal(more, seq < published.length);
      cursor = seq;
    }
    assert.deepEqual(JSON.parse(await team.replay(cursor)), [62, false, []]);
    console.log('PASS: typed bindings, read isolation, reentry refusal, 32 writers and rollback before and after restart, ordered replay');
    assert.deepEqual((await state(object('fresh'))).tables, []);
    for (const [name, before] of Object.entries(original)) assert.deepEqual(await state(object(name)), before);
    for (const fault of ['sql', 'commit']) {
      const db = object(fault);
      assert.equal(await db.migrate('workspace'), version('workspace'));
      assert.equal((await state(db)).version, version('workspace'));
      assert.equal(await db.migrate('workspace'), version('workspace'));
      assert.deepEqual(await db.tokenKinds(), [0, 1]);
      assert.deepEqual(await db.inviteUpgrade(), [17, 18]);
      assert.deepEqual(JSON.parse(await db.index()), [1, 0, 0, 1, 0, 1]);
      assert.equal(await db.searchPages(), true);
    }
  });
  console.log('PASS: both schemas, refusal, rollback before and after the stamp, restart, retry, FTS triggers and shared Rust search pages');
  await run(async object => assert.equal(await object('push').pushProtocol(), true));
  console.log('PASS: shared push service and key checks, recipient and payload refresh, VAPID verification and browser decryption');
  await run(async object => {
    const db = object('webhook-create');
    assert.equal(await db.webhookStep('create'), true);
    assert.equal(await db.webhookStep('preview'), true);
    assert.equal(await db.webhookStep('incoming-create', true), false, 'rollback after event and action inserts');
    assert.equal(await db.webhookStep('incoming-create'), true);
  });
  await run(async object => {
    const db = object('webhook-create');
    assert.equal(await db.webhookStep('incoming-saved'), true);
    assert.equal(await db.webhookStep('full'), true);
  });
  console.log('PASS: shared incoming webhook preview and transaction, channel and role rechecks, bot handles, rollback, private events, audit and capacity');
  let firstPost;
  for (const steps of [['create', 'rights', 'protocol', 'fail'], ['retry', 'cleanup'], ['gaps', 'delete']]) {
    await run(async object => {
      const team = object('webhooks');
      for (const step of steps) {
        if (step === 'fail') firstPost = await checkPost(team, 5, 1773325800123, false);
        if (step === 'retry') assert.equal(await checkPost(team, 5, 1773325805123, false), firstPost);
        if (step === 'gaps') await checkPost(team, 8, 1773325810999, true);
        assert.equal(await team.webhookStep(step), true, step);
      }
    });
  }
  console.log('PASS: shared webhook queries, incoming bot, signed bytes, private audiences, ordered retries, cleanup gaps and deletion across restarts');
  await run((_, mf) => admission(mf, exact, wire), join(dir, 'mcp'));
  await incoming(check => run(check, join(dir, 'incoming')));
  await webhookAlarms(check => run(check, join(dir, 'webhook-alarms')));
  await deliveryRouting(check => run(check, join(dir, 'delivery-routing')));
  await cliLogin(run, config, dir);
  await pushRefresh((check, name = 'default') => run(check, join(dir, 'push-refresh', name), name === 'automatic' ? { config } :
    name === 'provider.disconnect' ? { config: { ...config, env: { ...config.env, ...providerBindings() } } } : undefined));
  await pushQueue(check => run(check, join(dir, 'push-queue'), { config }));
  await accessExpiry(config, join(dir, 'expiry'), migrations);
  await providerBrowser(config, join(dir, 'provider'));
  await login(config, join(dir, 'login'));
  await workspacePurge(check => run(check, join(dir, 'purge')));
  await uploadCleanup(check => run(check, join(dir, 'cleanup')));
  await uploadLimits(check => run(check, join(dir, 'upload-limits')));
  await fileDelete(check => run(check, join(dir, 'file-delete')));
  await messageDelete(check => run(check, join(dir, 'message-delete')));
  await profileRetry(check => run(check, join(dir, 'profile-retry')));
  await profileUpdate(check => run(check, join(dir, 'profile-update')));
  // Same contract value that the native pages_have_the_policy test checks against the built shell.
  const page = readFileSync('../../docs/design/contract.md', 'utf8').split('| `Content-Security-Policy` | `')[1].split('`')[0];
  await filePages((check, assets) => run(check, join(dir, 'file-pages'), assets), page);
  await routing((check, folder = '') => run(check, join(dir, folder)));
  await streams(config, join(dir, 'sockets'));
  await reconnect(config, join(dir, 'reconnect'));
} finally { rmSync(dir, { recursive: true, force: true }); }
