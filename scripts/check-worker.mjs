// Local fixtures only. No external requests or persistent test installation.
import { isolated } from './check-outbound.mjs';
import { Miniflare } from './check-large.mjs';
import { producers } from './check-producers.mjs';
import { reports } from './check-report.mjs';
import { httpProblems } from './check-http-problems.mjs';
import { serverCheck } from './check-server-check.mjs';
import { checkTimings } from './check-timings.mjs';
import { temporary } from './check-temporary-log.mjs';
import { authenticator } from './check-authenticator.mjs';
import { sharedBuffers, bodyAdmission, admission, fixtureLifetime, workspaceExpiry } from './check-routing.mjs';
import { accessExpiry } from './check-access-expiry.mjs';
import { login } from './check-login.mjs';
import { providerBindings, providerBrowser } from './check-provider-browser.mjs';
import { cliLogin } from './check-cli-login.mjs';
import { webhookAlarms } from './check-webhook-alarms.mjs';
import { pushRefresh } from './check-push-refresh.mjs';
import { pushDeadline, pushQueue } from './check-push-queue.mjs';
import { incoming } from './check-incoming.mjs';
import { exact, wire } from './check-mcp-wire.mjs';
import { admission as mcpAdmission } from './check-mcp.mjs';
import { deliveryRouting, fileDelete, filePages, messageDelete, profileRetry, profileUpdate, routing, uploadCleanup, uploadLimits, workspacePurge } from './check-routing.mjs';
import { faults } from './check-faults.mjs';
import { streams } from './check-streams.mjs';
import { reconnect } from './check-reconnect.mjs';
import assert from 'node:assert/strict';
import { createHmac } from 'node:crypto';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

// `node check-worker.mjs 1` and `2` run half each, on two machines at once: together they are all of it.
const [part = 'all'] = process.argv.slice(2);
assert.ok(['all', '1', '2'].includes(part), 'Usage: check-worker.mjs [1|2]');
const migrations = '../../crates/moot-server/migrations';
const version = kind => [kind, `worker/${kind}`].flatMap(dir => readdirSync(join(migrations, dir)))
  .filter(name => name.endsWith('.sql')).length;
// Stamps count positions, not file numbers. Check historical prefixes independently of the
// Rust registration and use the same positions for debt and log-run upgrades.
const history = {
  server: [
    'server/0001_start.sql', 'server/0002_tokens.sql', 'server/0003_deleted.sql', 'server/0004_actions.sql',
    'server/0005_uploads.sql', 'worker/server/0001_directory.sql', 'worker/server/0003_limits.sql',
    'worker/server/0004_bucket_clock.sql', 'worker/server/0005_special_limits.sql',
    'worker/server/0002_access.sql', 'worker/server/0013_access_expiry.sql',
    'worker/server/0006_public_limits.sql', 'worker/server/0007_address_clock.sql',
    'worker/server/0009_diagnostics.sql', 'worker/server/0010_temporary_log.sql', 'worker/server/0012_log_run.sql',
    'worker/server/0014_timings.sql', 'worker/server/0016_rate_clock.sql',
    'worker/server/0008_push.sql', 'worker/server/0011_webhook_limits.sql', 'worker/server/0015_push_expiry.sql',
    'worker/server/0017_guessing.sql',
  ],
  workspace: [
    'workspace/0001_start.sql', 'workspace/0002_files.sql', 'workspace/0003_push.sql',
    'workspace/0004_webhooks.sql', 'workspace/0005_place.sql', 'workspace/0006_deliveries.sql',
    'workspace/0007_rights.sql', 'workspace/0008_pushes_off.sql', 'workspace/0009_token_ids.sql',
    'workspace/0010_webhook_delivery.sql', 'workspace/0011_actions.sql', 'workspace/0012_uploads.sql',
    'worker/workspace/0001_identity.sql', 'workspace/0013_upload_quota.sql',
    'worker/workspace/0007_membership_epoch.sql', 'worker/workspace/0008_upload_cleanup.sql',
    'worker/workspace/0002_limits.sql', 'worker/workspace/0003_bucket_clock.sql',
    'worker/workspace/0005_special_limits.sql', 'workspace/0014_invite_ids.sql', 'workspace/0015_bot_renames.sql',
    'worker/workspace/0010_invite_index.sql', 'worker/workspace/0009_membership_expiry.sql',
    'worker/workspace/0011_rate_clock.sql', 'worker/workspace/0004_webhook_retry.sql', 'worker/workspace/0006_push.sql',
  ],
};
const sql = path => readFileSync(join(migrations, path), 'utf8');
for (const [kind, paths] of Object.entries(history)) {
  const source = readFileSync('../../crates/moot-server/src/store/migrations.rs', 'utf8');
  const registered = [...source.matchAll(/include_str!\(".*?migrations\/([^"]+\.sql)"\)/g)].map(([, path]) => path);
  assert.deepEqual(registered.filter(path => path.startsWith(`${kind}/`) || path.startsWith(`worker/${kind}/`)), paths);
}
function before(kind, migration) {
  const count = history[kind].indexOf(`worker/${kind}/${migration}`);
  assert.ok(count > 0);
  return { type: 'text', value: JSON.stringify(history[kind].slice(0, count).map(sql)) };
}
const worker = `
  import { Fixture as StorageFixture } from './check-storage.mjs';
  import { CheckServer, CheckWorkspace } from './check-routing-objects.mjs';
  export { CheckServer, CheckWorkspace };
  // No route to this object. Node calls its built-in fetch directly through OBJECTS.
  export class Fixture extends StorageFixture {
    async fetch(request) {
      const { id, method, args } = await request.json();
      const server = id === null;
      const prototype = server ? CheckServer.prototype : CheckWorkspace.prototype;
      // intercept belongs to the isolated push subclass; recordWebhook is inherited.
      const extra = server && ['intercept', 'recordWebhook'].includes(method);
      if (typeof method !== 'string' || method === 'constructor' || !(Object.hasOwn(prototype, method) || extra)) {
        return new Response(null, { status: 404 });
      }
      const stub = server ? this.env.SERVER.getByName('server') : this.env.WORKSPACES.getByName(id);
      try {
        return Response.json({ value: await stub[method](...args.map(arg => arg.value)) });
      } catch { return new Response(null, { status: 500 }); }
    }
  }
  import { provider } from './check-provider.mjs';
  import { withBuffers as withUploadBuffers } from './r2.mjs';
  import { mcp_origin, mcp_file_case, mcp_tools, mcp_wire, openapi, scope } from './moot_cloudflare.js';
  import worker, { settings } from './worker.mjs';
  import { bodyTimer, checkLog, capture as captureLog } from './check-log.mjs';
  import { check_assets } from './moot_cloudflare.js';
  async function fileReservations(site) {
    const budget = 50 * 1024 * 1024;
    for (const op of ['file.upload', 'file.download', 'file.delete', 'message.delete', 'user.update']) {
      const entered = Promise.withResolvers(), held = Promise.withResolvers();
      const SERVER = { getByName: () => ({ request(message) {
        entered.resolve(message);
        return held.promise;
      } }) };
      const body = JSON.stringify({ text: 'é'.repeat(1024) });
      const controller = new AbortController();
      const request = new Request(site + '/harbour/api/v1/' + op, { method: 'POST', body, signal: controller.signal });
      let pending;
      const reply = worker.fetch(request, { SERVER, MOOT_URL: site }, { waitUntil: p => { pending = p; } });
      const message = await Promise.race([entered.promise, reply]);
      controller.abort();
      const free = budget - 2 * (body.length + message.length);
      if (!pending || !await withUploadBuffers(free, () => true) ||
          await withUploadBuffers(free + 1, () => true).catch(() => false)) throw Error('Wrong file RPC reservation');
      held.reject(Error('Interrupted'));
      await pending;
      if ((await reply).status !== 503) throw Error('Lost interruption');
      await withUploadBuffers(budget, () => true);
    }
  }
  async function deployment() {
    const site = 'https://moot.example:8443';
    await fileReservations(site);
    const other = 'https://other.example';
    const sent = [];
    const SERVER = { getByName: () => ({ request(message) {
      sent.push(JSON.parse(message).site);
      return JSON.stringify([200, '{"id":9007199254740993}']);
    } }) };
    const request = origin => new Request(origin + '/api/v1/server.info', { method: 'POST', headers: {
      origin: site, host: 'moot.example:8443', 'x-forwarded-host': origin === site ? 'other.example' : 'moot.example:8443',
      'x-forwarded-proto': 'https',
    } });
    const env = { SERVER, MOOT_URL: site };
    const statuses = [];
    for (const origin of [other, 'https://moot.example', 'http://moot.example:8443', site]) {
      const response = await worker.fetch(request(origin), env);
      if (response.ok && await response.text() !== '{"id":9007199254740993}') throw Error('Lost opaque integer');
      statuses.push(response.status);
    }
    const secret = 'not-a-real-secret';
    for (const bad of [
      { MOOT_URL: undefined }, { MOOT_URL: 123 }, { MOOT_URL: site + '/' }, { MOOT_URL: site + '?' + secret },
      { MOOT_LOG: secret }, { MOOT_LOG: 'http=trace' }, { MOOT_LOG_SLOW: '0ms' },
      { MOOT_MAX_UPLOAD: null }, { MOOT_MAX_UPLOAD: 5 }, { MOOT_MAX_UPLOAD: '' }, { MOOT_MAX_UPLOAD: secret },
      { get MOOT_MAX_UPLOAD() { throw Error(secret); } },
    ]) {
      const broken = Object.defineProperties({ ...env }, Object.getOwnPropertyDescriptors(bad));
      let error;
      try { settings(broken); } catch (e) { error = e.message; }
      if (error !== 'Invalid Worker settings.') throw Error('Expected a redacted configuration error');
      const response = await worker.fetch(request(site), broken);
      if (response.status !== 503 || (await response.text()).includes(secret)) throw Error('Invalid settings accepted or disclosed');
    }
    const reads = [];
    const extra = { ...env, MOOT_ADDR: secret, MOOT_DATA: secret, MOOT_DATABASE: secret, MOOT_LOG_FILE: secret,
      MOOT_OIDC_CLIENT_SECRET_FILE: secret, MOOT_SETUP_KEY: secret, MOOT_RESCUE_KEY: secret };
    const checked = settings(new Proxy(extra, { get(target, key) { reads.push(key); return target[key]; } }));
    return { sent, statuses, reads, checked,
      custom: settings({ ...env, MOOT_MAX_UPLOAD: '7 mb' }), capped: settings({ ...env, MOOT_MAX_UPLOAD: '2GB' }) };
  }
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
  const entry = {
    async fetch(request, env, ctx) {
      const path = new URL(request.url).pathname;
      if (path === '/_wire/server' || path === '/_wire/workspace') {
        const names = ['accept', 'content-type', 'mcp-method', 'mcp-name', 'mcp-protocol-version', 'mcp-session-id'];
        const headers = Object.fromEntries(names.map(name => [name, request.headers.get(name)]));
        const bytes = await bounded(request);
        const { status, kind, body } = JSON.parse(mcp_wire(path === '/_wire/workspace', request.method, JSON.stringify(headers), bytes));
        const out = new Headers();
        if (kind) out.set('content-type', kind);
        if (status === 405) out.set('allow', 'POST');
        return new Response(new TextEncoder().encode(body), { status, headers: out });
      }

      if (path === '/check-assets') return Response.json(check_assets());
      if (path === '/check-log') return checkLog(env);
      if (request.headers.has('x-check-log')) return captureLog(request, env);
      if (env.TEST_SHELL && request.method === 'GET' && request.url === env.MOOT_URL + '/harbour/c/1') {
        return new Response(env.TEST_SHELL, { headers: { 'content-type': 'text/html' } });
      }
      if (new URL(request.url).pathname === '/socket-fixture') {
        return new Response(await env.SERVER.getByName('server').socketFixture(await request.text()));
      }
      if (new URL(request.url).pathname !== '/') return worker.fetch(request, env, ctx);
      if (request.headers.has('file-memory')) return Response.json(await env.SERVER.getByName('server').fileMemory());
      if (request.headers.has('buffer-owners')) {
        const site = env.MOOT_URL, session = '__Host-moot_session=not-a-real-session-ana';
        const peer = '2001:db8:1:1::1', other = '2001:db8:2::1';
        const gate = Promise.withResolvers(), pending = [];
        let entered, count = 0, forwarded = true;
        const SERVER = { getByName: () => ({ request(message) {
          const value = JSON.parse(message);
          if (value.address === other) return withUploadBuffers(value.raw ? 5 * 1024 * 1024 : 0, () => JSON.stringify([200, '{}']), 'other');
          if (value.bytes) {
            forwarded &&= value.cookie === session;
            count++;
            // Charge a second copy like Server, but do not retain another actual string.
            return withUploadBuffers(2 * message.length, () => gate.promise);
          }
          throw Error('Unexpected request');
        } }) };
        const fetch = input => worker.fetch(input, { SERVER, MOOT_URL: site }, ctx);
        const headers = { 'cf-connecting-ip': peer, cookie: 'other=' + 'x'.repeat(120000) + '; ' + session + '; trailing=1' };
        const path = site + '/harbour/files/1/a';
        const file = new Request(path, { headers });
        for (let i = 0; i < 178; i++) pending.push(fetch(file));
        const statuses = [];
        for (const op of ['api/v1/server.info', 'harbour/api/v1/files?name=a']) {
          const reply = await fetch(new Request(site + '/' + op, { method: 'POST', headers: { 'cf-connecting-ip': other }, body: ' '.repeat(180000) }));
          statuses.push(reply.status);
        }
        const compact = await withUploadBuffers(49 * 1024 * 1024, () => true).catch(() => false);
        gate.resolve(JSON.stringify([200, '{}']));
        await Promise.all(pending);
        const oversized = [];
        for (const [name, max] of [['authorization', 512], ['cookie', 128], ['range', 512], ['if-range', 512], ['if-none-match', 2048]]) {
          const value = (name === 'cookie' ? session : '').padEnd(max + 1, 'x');
          const reply = await fetch(new Request(path, { headers: { [name]: value } }));
          oversized.push([reply.status, (await reply.json()).error.code]);
        }
        const tooLong = await fetch(new Request(path + '?key=' + 'k'.repeat(4097)));
        oversized.push([tooLong.status, (await tooLong.json()).error.code]);
        // Keep two 960 KB RPCs per /64 open after the JSON buffers have gone.
        // The third exceeds that address's share; the fifth /64 exceeds the /48.
        const calls = [], held = Promise.withResolvers();
        SERVER.getByName = () => ({ request() { entered.resolve(200); return held.promise; } });
        for (const address of [peer, peer, peer, ...[2, 3, 4, 5].flatMap(i => Array(2).fill('2001:db8:1:' + i + '::1')), other]) {
          entered = Promise.withResolvers();
          const reply = fetch(new Request(site + '/api/v1/server.info', { method: 'POST',
            headers: { 'cf-connecting-ip': address }, body: ' '.repeat(240000) }));
          pending.push(reply);
          calls.push(await Promise.race([entered.promise, reply.then(r => r.status)]));
        }
        held.resolve(JSON.stringify([200, '{}']));
        await Promise.all(pending);
        return withUploadBuffers(50 * 1024 * 1024, () => Response.json({ forwarded, count, compact, statuses, oversized, calls }));
      }
      if (request.headers.has('phone-body')) {
        const clock = Date.now, input = await request.bytes();
        let now = clock(), at = 0;
        const body = new ReadableStream({ pull(controller) {
          now += 1000;
          controller.enqueue(input.subarray(at, at += 32_000));
          if (at >= input.length) controller.close();
        } }, { highWaterMark: 0 });
        const headers = { origin: env.MOOT_URL, cookie: '__Host-moot_session=not-a-real-session-ana', 'content-type': 'application/json' };
        Date.now = () => now;
        try {
          const result = await worker.fetch(new Request(env.MOOT_URL + '/harbour/api/v1/file.upload', { method: 'POST', headers, body }), env, ctx);
          return Response.json([result.status, (await result.json()).file?.size]);
        } finally { Date.now = clock; }
      }
      if (request.headers.has('silent-posts') || request.headers.has('half-posts')) {
        const half = request.headers.has('half-posts');
        const site = env.MOOT_URL;
        const bodies = [], pending = [];
        // 200 silent peers, then 13 bodies large enough to fill the large-body share.
        let blocked = 0;
        for (let i = 0; i < (half ? 20 : 213); i++) {
          const started = Promise.withResolvers();
          const body = new ReadableStream({
            start(controller) {
              bodies.push(controller);
              if (half) {
                for (const kib of [64, 64, 4]) controller.enqueue(new Uint8Array(kib * 1024));
              } else if (i >= 200) controller.enqueue(new Uint8Array(256 * 1024));
            },
            pull() { blocked++; started.resolve(); return new Promise(() => {}); },
          }, { highWaterMark: 0 });
          const path = ['/api/v1/server.info', '/mcp', '/harbour/hooks/not-a-real-hook'][i < 200 ? i % 3 : 0];
          const peer = half ? '2001:db8:1::' + (i + 1) : i < 200 ? '192.0.2.1' : i < 208 ? '192.0.2.2' : '192.0.2.3';
          const headers = { 'cf-connecting-ip': peer, 'x-forwarded-for': '192.0.2.' + (i + 1) };
          const reply = worker.fetch(new Request(site + path, { method: 'POST', headers, body }), env, ctx);
          pending.push(reply);
          await Promise.race([started.promise, reply]);
        }
        const send = (path, body, who = {}) => worker.fetch(new Request(site + path, { method: 'POST',
          headers: { origin: site, 'content-type': 'application/json', 'cf-connecting-ip': '2001:db8:2::1', ...who }, body }), env, ctx);
        const api = (op, input, who) => send('/api/v1/' + op, JSON.stringify(input), who);
        if (half) {
          const proof = await request.text();
          const replies = await Promise.all([
            send('/harbour/api/v1/message.send', JSON.stringify({ channel: 'general', text: 'é'.repeat(4096) }),
              { cookie: '__Host-moot_session=not-a-real-session-ana' }),
            send('/api/v1/passkey.finish', proof.padEnd(2048), { cookie: '__Host-moot_session=not-a-real-session-cal' }),
            send('/mcp', JSON.stringify({ jsonrpc: '2.0', method: 'tools/list', id: 1 }).padEnd(2048),
              { accept: 'application/json, text/event-stream' }),
          ]);
          for (const body of bodies) body.error(Error('ended'));
          const refused = (await Promise.all(pending)).filter(r => r.status === 503).length;
          return Response.json([replies.map(r => r.status), blocked, refused]);
        }
        const ASSETS = { fetch: () => new Response('<html></html>', { headers: { 'content-type': 'text/html' } }) };
        const full = await api('server.info', 'a'.repeat(250 * 1024), { 'cf-connecting-ip': '::ffff:192.0.2.2' });
        const results = await Promise.all([worker.fetch(new Request(site), { ...env, ASSETS }, ctx),
          api('server.info', {}), api('auth.use_link', { token: await request.text() })]);
        for (const body of bodies) body.error(Error('ended'));
        await Promise.all(pending);
        return Response.json([results.map(r => r.status), results[2].headers.has('set-cookie'), full.status, blocked]);
      }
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
        const budget = 50 * 1024 * 1024, capacity = 1024;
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
          const input = new Request(env.MOOT_URL + '/mcp', { method: 'POST', body,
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
            start(controller) { controller.enqueue(new Uint8Array(256 * 1024).fill(123)); },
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
      const refused = origins.map(origin => JSON.parse(mcp_origin(env.MOOT_URL, origin, '00000000') ?? 'null')?.status ?? null);
      return Response.json({ deployment: await deployment(), provider: await provider(), file: mcp_file_case(), document: openapi(), scopes: ids.map(id => scope(id)), refused });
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
        sent = args[1]?.byteLength ?? null;
        return env.SERVER.getByName(name).incoming(...args);
      },
      mcpSite(...args) { return env.SERVER.getByName(name).mcpSite(...args); },
      mcp(...args) {
        dispatches++;
        return env.SERVER.getByName(name).mcp(...args);
      },
    }) };
    let pending;
    const timer = globalThis.setTimeout;
    try {
      globalThis.setTimeout = bodyTimer(timer, deadlines);
      pending = worker.fetch(input, { ...env, SERVER: server }, { waitUntil(task) { tasks.push(task); } });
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
      return mode && request.method === 'POST' && /^[/]([^/]+[/]hooks[/]|(?:[^/]+[/])?mcp$)/.test(new URL(request.url).pathname)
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
      'memory.mjs': { type: 'esm', contents: readFileSync('memory.mjs', 'utf8') },
      'worker.mjs': { type: 'esm', contents: readFileSync('worker.mjs', 'utf8') },
      'check-log.mjs': { type: 'esm', contents: readFileSync('check-log.mjs', 'utf8') },
      'streams.mjs': { type: 'esm', contents: readFileSync('streams.mjs', 'utf8') },
      'presence.mjs': { type: 'esm', contents: readFileSync('presence.mjs', 'utf8') },
      'check-routing-objects.mjs': { type: 'esm', contents: readFileSync('check-routing-objects.mjs', 'utf8') },
      'r2.mjs': { type: 'esm', contents: readFileSync('r2.mjs', 'utf8') },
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
    BEFORE_SERVER: before('server', '0005_special_limits.sql'),
    BEFORE_LOG_RUN: before('server', '0012_log_run.sql'),
    BEFORE_WORKSPACE: before('workspace', '0005_special_limits.sql'),
    FIRST: { type: 'text', value: readFileSync(join(migrations, 'workspace/0001_start.sql'), 'utf8') + '\nSELECT 1;' },
  },
};
const expected = readFileSync('../../docs/openapi.json', 'utf8');
const { paths, info } = JSON.parse(expected);
const rows = Object.entries(paths)
  .filter(([path, item]) => item.post && path.endsWith('/api/v1/' + item.post.operationId));
const ids = rows.map(([, item]) => item.post.operationId);
assert.ok(ids.includes('auth.start') && ids.includes('message.send'));
// The directory, integrated upload and live-stream prefixes, including 0010 before 0009.
async function upgrades(object) {
  for (const [kind, count] of [['server', 6], ['server', 9], ['server', 11], ['server', 18], ['server', 21],
    ['workspace', 13], ['workspace', 21], ['workspace', 23], ['workspace', 24], ['workspace', 26]]) {
    const prefix = history[kind].slice(0, count);
    const db = object(`upgrade-${kind}-${prefix.length}`);
    await db.prefix(kind, prefix.map(sql));
    const before = await state(db);
    assert.equal(before.version, count);
    assert.equal(await db.migrate(kind, 'commit'), failed);
    assert.deepEqual(await state(db), before);
    const saved = [4, count >= 9 && 50, count >= 11 && 1000, count >= 11 && 100];
    if (kind === 'server') assert.deepEqual(await db.serverPrefix(count), saved);
    assert.equal(await db.migrate(kind), version(kind));
    if (kind === 'server') assert.deepEqual(await db.serverPrefix(count), saved);
    assert.equal(await db.migrate(kind), version(kind));
    if (kind === 'workspace') {
      assert.deepEqual(await db.tokenKinds(), [0, 1]);
      assert.deepEqual(await db.inviteUpgrade(), [17, 18]);
      assert.deepEqual(JSON.parse(await db.index()), [1, 0, 0, 1, 0, 1]);
    }
  }
  console.log('PASS: M5.9-04, 07, 06, 05, 09 (18/24) and 08 (21/26) prefixes, transactional rollback, retained invites, token kinds and FTS');
}

async function bindings(mf) {
  const response = await mf.dispatchFetch('http://127.0.0.1/', {
    method: 'POST', body: JSON.stringify({ ids: [...ids, 'unknown.operation'] }),
  });
  assert.equal(response.status, 200);
  const { document, scopes, file, refused, provider, deployment } = await response.json();
  assert.deepEqual(refused, [403, 403, 403, 403, 403, null, null, null]);
  const { id, result } = exact(file);
  assert.equal(id, -9223372036854775808n);
  assert.equal(exact(result.content[0].text).file.id, 9223372036854775807n);
  assert.deepEqual(result.content[1], { type: 'image', data: 'AAECAw==', mimeType: 'image/png' });
  assert.equal(result.structuredContent, undefined);
  const site = 'https://moot.example:8443';
  assert.deepEqual(deployment, {
    sent: [site], statuses: [404, 404, 404, 200], reads: ['MOOT_URL', 'MOOT_MAX_UPLOAD', 'MOOT_LOG', 'MOOT_LOG_SLOW'],
    checked: { site, max_upload: 50_000_000 }, custom: { site, max_upload: 7_000_000 }, capped: { site, max_upload: 1_000_000_000 },
  });
  console.log('PASS: pending file RPCs keep both strings reserved through disconnect and release them on interruption');
  console.log('PASS: trusted origin, direct bindings only, upload default and cap, invalid settings fail closed without disclosure');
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

const dir = mkdtempSync(join(tmpdir(), 'moot-sql-'));
async function run(check, root = dir, assets, manual = false, deployment) {
  const env = { ...config.env };
  if (deployment) env.VERSION = { type: 'json', value: { id: deployment } };
  if (manual) env.MANUAL_REPAIR = { type: 'text', value: 'yes' };
  if (typeof assets === 'function') env.ASSETS = { type: 'fetcher', handler: assets };
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath: root, workers: [isolated(assets?.config ? assets : { config: { ...config, env } })] });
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
  if (part !== '2') await first();
  if (part !== '1') await second();
} finally { rmSync(dir, { recursive: true, force: true }); }
async function first() {
  const original = {};
  let published;
  await run(async (object, mf) => {
    await bindings(mf);
    await wire(mf);
    await upgrades(object);
    for (const kind of ['server', 'workspace']) {
      const upgrade = object(`upgrade-${kind}`);
      const debt = await upgrade.seedDebt(kind);
      assert.equal(await upgrade.migrate(kind, 'commit'), failed);
      assert.deepEqual(await upgrade.debt(), debt);
      assert.equal(await upgrade.migrate(kind), version(kind));
      assert.deepEqual(await upgrade.debt(), debt);
      assert.equal(await upgrade.refill(kind), true);
      const legacy = [null, 54000, 1], first = [100, 15099, 64], second = [1100, 16099, 64], last = [2100, 17099, 1];
      assert.deepEqual(JSON.parse(await object(`rate-clock-${kind}`).rateClock(kind)), [
        [1100, legacy, first, [120000, 134999, 65]],
        [2100, legacy, first, second, [120000, 134999, 1]],
        [kind === 'server' ? 15099 : 62100, legacy, first, second, last],
        [kind === 'server' ? 122100 : 63100, legacy, second, last],
        [kind === 'server' ? 182100 : 64100, legacy, last],
        [null],
      ], kind);
      const db = object(kind);
      assert.equal(await db.migrate(kind), version(kind));
      assert.equal((await state(db)).version, version(kind));
      assert.equal(await db.migrate(kind), version(kind));
    }
    for (const [kind, addresses] of [['workspace', false], ['server', false], ['server', true]]) {
      const db = object(addresses ? 'address-debt' : `${kind}-debt`);
      const files = history[kind].slice(0, addresses ? 18 : kind === 'server' ? 8 : 18).map(sql);
      const debt = await db.seedDebt(kind, files, addresses);
      assert.equal(await db.migrate(kind, 'commit'), failed);
      assert.equal((await state(db)).version, files.length);
      assert.equal(await db.debt(addresses), debt);
      assert.equal(await db.migrate(kind), version(kind));
      assert.equal(await db.debt(addresses), debt);
      if (addresses) assert.equal(await db.addressRules(), true);
      assert.equal(await db.hookLimits(kind, false), true);
    }
    console.log('PASS: both populated bucket upgrades preserve clocks, legacy debt, expiry index and exact refill');
    console.log('PASS: idle clock correction, exact refill and repeated bounded alarm batches on Server and Workspace');
    const previous = object('log-run-upgrade');
    const active = await previous.seedLogRun();
    assert.equal(await previous.migrate('server', 'commit'), failed);
    assert.equal(await previous.logRun(), active);
    assert.ok(!(await state(previous)).tables.includes('workspace_timings'));
    assert.equal(await previous.migrate('server'), version('server'));
    assert.ok((await state(previous)).tables.includes('workspace_timings'));
    assert.deepEqual(JSON.parse(await previous.logRun()), { ...JSON.parse(active), generation: 1, started_at: null });
    console.log('PASS: log run upgrade preserves an active override across rollback and retry');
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
    assert.equal(await object('limits').limits(false), true);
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
    assert.equal(await object('limits').limits(true), true);
    console.log('PASS: bucket debt and exact refill across a backwards clock jump, eviction and legacy rows');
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
  const controlled = (check, path, assets) => run(check, path, assets, true);
  await controlled((_, mf) => fixtureLifetime(mf), join(dir, 'fixture-lifetime'));
  await controlled((_, mf) => mcpAdmission(mf, exact, wire), join(dir, 'mcp'));
  await incoming((check, group = 'incoming') => controlled(check, join(dir, group)));
  await webhookAlarms((check, group = 'delivery') => controlled(check, join(dir, 'webhook-alarms', group)));
  await deliveryRouting(check => controlled(check, join(dir, 'delivery-routing')));
  await cliLogin(controlled, config, dir);
  await pushRefresh((check, name = 'default') => controlled(check, join(dir, 'push-refresh', name), name === 'automatic' ? { config } :
    name === 'provider.disconnect' ? { config: { ...config, env: { ...config.env, ...providerBindings() } } } : undefined));
  await pushDeadline(config);
  await pushQueue(check => run(check, join(dir, 'push-queue'), { config }));
  await accessExpiry(config, join(dir, 'expiry'), history.server.slice(0, 10).map(sql));
  await providerBrowser(config, join(dir, 'provider'));
  await login(config, join(dir, 'login'));
  await admission(check => run(check, join(dir, 'admission')));
  await run((_, mf) => bodyAdmission(mf), join(dir, 'bodies'));
  await workspaceExpiry(check => run((_, mf) => check(mf), join(dir, 'workspace-expiry')));
  await temporary((check, version) => run((_, mf) => check(mf), join(dir, 'temporary'), undefined, false, version));
  await producers((check, group) => run((_, mf) => check(mf), join(dir, group)));
  await checkTimings((check, group) => run((_, mf) => check(mf), join(dir, group)));
  await serverCheck((check, group) => run((_, mf) => check(mf), join(dir, group)));
  await httpProblems((check, group) => run((_, mf) => check(mf), join(dir, group)));
  await reports((check, group = 'reports') => run((_, mf) => check(mf), join(dir, group)));
  await workspacePurge(check => controlled(check, join(dir, 'purge')));
  await uploadCleanup(check => controlled(check, join(dir, 'cleanup')));
  await controlled((_, mf) => sharedBuffers(mf, authenticator), join(dir, 'shared-buffers'));
  await uploadLimits(check => controlled(check, join(dir, 'upload-limits')));
  await fileDelete(check => controlled(check, join(dir, 'file-delete')));
  await messageDelete(check => controlled(check, join(dir, 'message-delete')));
  await profileRetry(check => controlled(check, join(dir, 'profile-retry')));
  await profileUpdate(check => controlled(check, join(dir, 'profile-update')));
}

// What waits longest: real deadlines of 30 seconds.
async function second() {
  // Same contract value that the native pages_have_the_policy test checks against the built shell.
  const page = readFileSync('../../docs/design/contract.md', 'utf8').split('| `Content-Security-Policy` | `')[1].split('`')[0];
  await filePages((check, assets) => run(check, join(dir, 'file-pages'), assets, true), page);
  await routing((check, folder = '') => run(check, join(dir, 'routing', folder), undefined, true));
  await faults(config, join(dir, 'faults'));
  await streams(config, join(dir, 'sockets'));
  await reconnect(config, join(dir, 'reconnect'));
}
