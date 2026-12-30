// Only this module receives public requests. Server accepts WebSocket upgrades through its private binding.
import { DurableObject } from 'cloudflare:workers';
import { Pushes } from './push.mjs';
import { MemoryLease } from './memory.mjs';
import {
  StageRefused, discardFresh, downloadInline, downloadStream, present, purgePage, removeUploads, shareable,
  stageInline, upload, withUploadBuffers,
} from './r2.mjs';
import { empty as isEmpty, open } from './storage.mjs';
import { Streams } from './streams.mjs';
import { address_setting, ServerSettings, download_refusal, initSync, missing_download, nothing_here, page_policy, upload_refusal } from './moot_cloudflare.js';
import wasm from './moot_cloudflare_bg.wasm';
initSync({ module: wasm });

const minute = 60_000;
const limit = 256 * 1024;
const removesFiles = op => op === 'file.delete' || op === 'message.delete';
const address = address_setting();
function sessionCookie(headers, session) {
  if (session == null) return;
  headers.append('set-cookie', `__Host-moot_session=${session}; Path=/; HttpOnly; SameSite=Lax; Max-Age=${session ? 7776000 : 0}; Secure`);
  if (!session) headers.set('clear-site-data', '"cache"');
}
function answer(status, body, session, deployment, tie) {
  const headers = new Headers({ 'cache-control': 'no-store' });
  if (deployment) headers.set('moot-deployment', deployment);
  sessionCookie(headers, session);
  if (tie) headers.append('set-cookie', `__Host-moot_oidc=${tie}; Path=/; HttpOnly; SameSite=Lax; Max-Age=300; Secure`);
  const retry = status >= 400 ? JSON.parse(body).error?.retry_after : null;
  if (retry != null) headers.set('retry-after', String(retry));
  headers.set('content-type', 'application/json');
  return new Response(body, { status, headers });
}
const failure = (status, code, message) => answer(status, JSON.stringify({ error: { code, message } }));

async function text(request) {
  const bytes = [];
  let length = 0;
  if (request.body) {
    for await (const chunk of request.body) {
      length += chunk.byteLength;
      if (length > limit) return null;
      bytes.push(chunk);
    }
  }
  return decode(await new Blob(bytes).arrayBuffer());
}

function decode(buffer) {
  try { return new TextDecoder('utf-8', { fatal: true }).decode(buffer); }
  catch {
    // A lone NUL is never valid JSON. Report the input error only after checking admission.
    return '\0';
  }
}

// One deadline for the whole body, including acquisition of the app shell.
// A fixed buffer avoids keeping an arbitrary number of tiny chunks alive.
async function timedText(source) {
  let timer, reader, ended = false;
  const read = async () => {
    const body = (await source())?.body;
    if (!body) return '';
    if (ended) { body.cancel().catch(() => {}); return; }
    reader = body.getReader();
    const bytes = new Uint8Array(limit);
    let used = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return decode(bytes.subarray(0, used));
      if (value.byteLength > limit - used) return null;
      bytes.set(value, used);
      used += value.byteLength;
      if (!value.byteLength) await new Promise(resolve => setTimeout(resolve, 0));
    }
  };
  try {
    const deadline = new Promise((_, reject) => { timer = setTimeout(reject, 30_000); });
    return await Promise.race([read(), deadline]);
  } catch { return undefined; }
  finally {
    ended = true;
    clearTimeout(timer);
    reader?.cancel().catch(() => {});
    reader?.releaseLock();
  }
}

// The assets binding sees only the configured root, never the file URL or credentials.
async function appShell(env) {
  const root = env[address] + '/';
  const asset = await env.ASSETS.fetch(new Request(root, { redirect: 'manual' }));
  if (asset.status === 200 && !asset.redirected && (!asset.url || asset.url === root) &&
      !asset.headers.has('location') && !asset.headers.has('content-range') &&
      /^text\/html(?:\s*;|$)/i.test(asset.headers.get('content-type'))) return asset;
  asset.body?.cancel().catch(() => {});
}

const pageHeaders = { 'x-content-type-options': 'nosniff', 'referrer-policy': 'same-origin' };
async function filePage(env, policy, status, head) {
  try {
    if (!env.ASSETS) return;
    const html = await withUploadBuffers(limit, () => timedText(() => appShell(env)));
    if (!html?.trim() || html.includes('\0')) return;
    return new Response(head ? null : html, { status, headers: {
      'content-type': 'text/html; charset=utf-8', 'content-security-policy': policy,
      'cache-control': 'no-store', ...pageHeaders,
    } });
  } catch { /* A missing or broken asset must not change the original denial. */ }
}

// A client disconnect must not strand reservations or end an admitted transfer early.
function finish(ctx, pending) {
  ctx.waitUntil(pending.catch(() => {}));
  return pending;
}

// Only the protocol builds these requests. Neither browser headers nor a public RPC can supply a destination.
function https(url) {
  const parsed = new URL(url);
  return parsed.protocol === 'https:' && !parsed.username && !parsed.password && !parsed.hash;
}

// A private Fetch adapter for the Server constructor. No binding is installed by default.
function providerHttp(send) {
  return async (method, url, headers, body) => {
    if (!https(url) || !(method === 'POST' || (method === 'GET' && !body.length))) throw Error('Invalid destination');
    const controller = new AbortController();
    const read = async () => {
      const request = new Request(url, { method, headers, body: method === 'POST' ? body : undefined,
        redirect: 'manual', signal: controller.signal });
      const response = await send(request);
      if (response.redirected || (response.status >= 300 && response.status < 400)) throw Error('Redirect');
      const max = 1024 * 1024;
      if (Number(response.headers.get('content-length')) > max) throw Error('Too large');
      let size = 0;
      // Bound the buffer even if the answer arrives one byte at a time.
      let bytes = new Uint8Array(4096);
      if (response.body) {
        for await (const chunk of response.body) {
          const end = size + chunk.byteLength;
          if (end > max) throw Error('Too large');
          if (end > bytes.length) {
            const grown = new Uint8Array(Math.min(max, Math.max(end, bytes.length * 2)));
            grown.set(bytes);
            bytes = grown;
          }
          bytes.set(chunk, size);
          size = end;
        }
      }
      return [response.status, response.headers.get('content-type'), bytes.subarray(0, size)];
    };
    let timer;
    try {
      const deadline = new Promise((_, reject) => { timer = setTimeout(() => reject(Error('Timeout')), 10_000); });
      return await Promise.race([read(), deadline]);
    } catch {
      controller.abort();
      throw Error('Provider unavailable');
    } finally { clearTimeout(timer); }
  };
}

function redirect(to, session) {
  const headers = new Headers({ 'cache-control': 'no-store', 'referrer-policy': 'no-referrer', location: to });
  sessionCookie(headers, session);
  return new Response(null, { status: 303, headers });
}

async function providerRedirect(env, url, browser) {
  const fields = url.pathname === '/oidc/start' ? ['attempt'] : ['state', 'code', 'error', 'iss'];
  const said = Object.fromEntries(fields.filter(key => url.searchParams.has(key)).map(key => [key, url.searchParams.get(key)]));
  const message = JSON.stringify({ ...browser, op: url.pathname, body: JSON.stringify(said) });
  const result = await env.SERVER.getByName('server').redirect(message);
  if (result !== null) return redirect(...JSON.parse(result));
  // The provider may have been removed while the browser was away. Never render a page at the code URL.
  if (url.pathname === '/oidc/callback' && url.search) return redirect('/login?provider=late');
  return new Response(null, { status: 404 });
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (url.protocol !== 'https:' || url.origin !== env[address]) return new Response(null, { status: 404 });
    const match = /^\/(?:([^/]+)\/)?api\/v1\/([^/]+)$/.exec(url.pathname);
    const get = name => request.headers.get(name);
    if (match?.[1] && match[2] === 'events' && request.method === 'GET') {
      if (request.headers.get('upgrade')?.toLowerCase() !== 'websocket') {
        return failure(400, 'invalid', 'Open this address as a WebSocket.');
      }
      if (!/^bearer(?: |$)/i.test(get('authorization') ?? '') && get('cookie') &&
          (get('origin') !== env[address] || (get('sec-fetch-site') && get('sec-fetch-site') !== 'same-origin'))) {
        return failure(403, 'forbidden', 'This request came from another site.');
      }
      // Do not forward identity, lookup or routing headers supplied by the caller.
      const headers = new Headers({ upgrade: 'websocket' });
      for (const key of ['authorization', 'cookie', 'origin', 'sec-fetch-site']) {
        if (get(key) !== null) headers.set(key, get(key));
      }
      return env.SERVER.getByName('server').fetch(url.href, { headers });
    }
    let creating;
    try {
      const browser = { site: env[address], cookie: get('cookie'), address: get('cf-connecting-ip'),
        user_agent: get('user-agent')?.slice(0, 600) };
      if (request.method === 'GET' && (url.pathname === '/oidc/start' || url.pathname === '/oidc/callback')) {
        return await providerRedirect(env, url, browser);
      }
      if (request.method === 'GET' || request.method === 'HEAD') {
        const file = /^\/([^/]+)\/files\/([^/]+)\/[^/]+$/.exec(url.pathname);
        if (!file) return new Response(null, { status: 404 });
        const head = request.method === 'HEAD';
        // Native /api/* and /files/* win on the literal path, before authentication or key lookup.
        if (file[1] === 'api' || file[1] === 'files') {
          const response = answer(...JSON.parse(nothing_here()));
          for (const [name, value] of Object.entries(pageHeaders)) response.headers.set(name, value);
          return head ? new Response(null, response) : response;
        }
        const key = url.searchParams.getAll('key').at(-1);
        let id;
        try { id = decodeURIComponent(file[2]); } catch { id = ''; }
        const bytes = { id, key, head, range: get('range'), if_range: get('if-range'), if_none_match: get('if-none-match') };
        const message = JSON.stringify({ site: env[address], workspace: file[1], op: 'file.download', bytes,
          authorization: key === undefined ? get('authorization') : null, cookie: key === undefined ? get('cookie') : null });
        const result = await env.SERVER.getByName('server').request(message);
        const response = typeof result === 'string' ? answer(...JSON.parse(result)) : result;
        if (response.status === 401 || response.status === 404) {
          const policy = page_policy(get('sec-fetch-mode'), get('accept'));
          // The native web app returns an empty 404 for a missing asset, never the shell.
          if (policy && file[1] === 'assets') {
            return new Response(null, { status: 404, headers: { 'cache-control': 'no-cache', ...pageHeaders } });
          }
          const page = policy && await finish(ctx, filePage(env, policy, response.status, head));
          if (page) return page;
        }
        return head ? new Response(null, response) : response;
      }
      if (!match || request.method !== 'POST') return new Response(null, { status: 404 });
      if (match[1] && match[2] === 'files') {
        const last = name => url.searchParams.getAll(name).at(-1);
        const key = last('key');
        const raw = { key, name: last('name'), width: last('width'), height: last('height'), length: get('content-length') };
        const message = JSON.stringify({ site: env[address], workspace: match[1], op: 'file.upload', raw,
          authorization: key === undefined ? get('authorization') : null, cookie: key === undefined ? get('cookie') : null,
          origin: get('origin'), fetch_site: get('sec-fetch-site'), content_type: get('content-type') });
        const send = () => env.SERVER.getByName('server').request(message, request.body);
        return answer(...JSON.parse(await finish(ctx, withUploadBuffers(2 * message.length, send))));
      }
      const fileWrite = match[2] === 'file.upload' || match[2] === 'user.update' || removesFiles(match[2]);
      const fileCall = fileWrite || match[2] === 'file.download';
      const body = fileCall ? await finish(ctx, withUploadBuffers(limit, () => timedText(() => request))) : await text(request);
      // Defer file write input errors until admission. Send only the overflow flag, never a partial body.
      if (body === null && !fileWrite) return failure(413, 'too_large', 'The request is too large.');
      if (match[1]) creating = match[2];
      const message = JSON.stringify({ ...browser, workspace: match[1], op: match[2],
        ...(body === null ? { oversized: true } : { body }),
        authorization: get('authorization'), origin: get('origin'),
        fetch_site: get('sec-fetch-site'), content_type: get('content-type') });
      const send = () => env.SERVER.getByName('server').request(message);
      if (!fileCall) return answer(...JSON.parse(await send()));
      // The public isolate can differ from Server's. Charge both strings as UTF-16 while
      // awaiting RPC.
      const pending = withUploadBuffers(2 * ((body?.length ?? 0) + message.length), send);
      return answer(...JSON.parse(await finish(ctx, pending)));
    } catch {
      if (request.method === 'GET' && url.pathname === '/oidc/callback') return redirect('/login?provider=failed');
      // Collection can still recover an answer held by Server. A new request could repeat the write.
      if (creating === 'invite.create') return failure(503, 'unavailable', 'The invite link may have been created. If you have a question, send it again. Check your invites and revoke any unwanted link before asking for another.');
      if (creating === 'user.set_role') return failure(503, 'unavailable', 'The role may have changed. If you have a question, send it again. Check the person’s role before asking again.');
      if (creating === 'webhook.create') return failure(503, 'unavailable', 'The webhook may have been created. If you have a question, send it again. Check your webhooks and delete any unwanted one before asking for another.');
      if (creating === 'token.create') return failure(503, 'unavailable', 'The token may have been created. If you have a question, send it again. Check your tokens and revoke any unwanted token before asking for another.');
      return failure(503, 'unavailable', 'That didn’t work. Try again.');
    }
  },
};

// A rejected turn must not reset the object and cancel unrelated requests. No Workspace turn
// calls back into Server. The lock spans the remote handoff, never a SQLite transaction.
export async function turn(ctx, work) {
  const result = await ctx.blockConcurrencyWhile(async () => {
    try { return { value: await work() }; } catch { return {}; }
  });
  if (!('value' in result)) throw new Error('Object unavailable');
  return result.value;
}

// One absolute deadline per handoff sequence. Only the raw Workspace RPC can outlive
// the gate. Rust and the code applying the reply must finish before the next turn.
const handoffBudget = 2000;
function handoffTime(deadline) {
  const left = deadline - Date.now();
  if (!Number.isSafeInteger(deadline) || left <= 0) throw new Error('Workspace unavailable');
  return left;
}

// Order both the change and any later handoff that can settle its repair or departure.
// Ordinary requests and stream reads must not turn into durable counter writes.
function ordered(command) {
  return command === 'Probe' || command === 'VerifyPurge' || command === 'Forget' ||
    !!(command.Initialize || command.Advance || command.Reconcile || command.Join || command.Directory ||
      command.Refresh?.commit || command.Push?.Expire || command.Call?.op === 'push.unsubscribe' ||
      command.SameMember || command.TokenWorks || command.Commit?.op === 'token.revoke' ||
      command.Create || command.CheckRoleLoss || command.ConfirmToken || command.UndoToken ||
      command.HandleOfBot || command.MayJoin || command.Commit?.op === 'invite.revoke');
}

function lastOrder(kv) {
  const value = kv.get('handoffOrder');
  if (value === undefined) return 0;
  if (!Number.isSafeInteger(value) || value <= 0) throw new Error('Invalid handoff order');
  return value;
}

function nextOrder(kv) {
  const next = lastOrder(kv) + 1;
  if (!Number.isSafeInteger(next)) throw new Error('Handoff order exhausted');
  kv.put('handoffOrder', next);
  return next;
}

async function workspaceReply(deadline, call) {
  const left = handoffTime(deadline);
  if (left > handoffBudget) throw new Error('Workspace unavailable');
  let timer;
  try {
    const timeout = new Promise((_, reject) => { timer = setTimeout(reject, left); });
    const reply = await Promise.race([call(), timeout]);
    handoffTime(deadline);
    return reply;
  } finally { clearTimeout(timer); }
}

// Only Server's verified workspace and user select a slot. Keep it through publication
// and cleanup, including when a cancelled transfer or a failed binding rejects.
async function withUploadSlot(active, { key, membership: { user } }, work) {
  const owner = `${key.id}/${key.stamp}/${user}`;
  const count = active.get(owner) ?? 0;
  const refused = upload_refusal(count);
  if (refused !== undefined) return refused;
  active.set(owner, count + 1);
  try { return await work(); }
  finally {
    const left = active.get(owner) - 1;
    if (left) active.set(owner, left);
    else active.delete(owner);
  }
}

// A page may need more files than can travel at once. Hand each released place to
// the oldest waiter. A timed-out waiter owns nothing and cannot consume a release.
async function downloadSlot(active, { key, membership: { user } }) {
  const owner = `${key.id}/${key.stamp}/${user}`;
  const slots = active.get(owner) ?? { count: 0, waiting: new Set() };
  const refused = download_refusal(slots.count);
  if (refused === undefined) {
    active.set(owner, slots);
    slots.count++;
  } else {
    const ready = Promise.withResolvers();
    slots.waiting.add(ready);
    const timer = setTimeout(() => {
      if (slots.waiting.delete(ready)) ready.resolve(false);
    }, 30_000);
    const available = await ready.promise;
    clearTimeout(timer);
    if (!available) return refused;
  }
  return () => {
    const next = slots.waiting.values().next().value;
    if (next) {
      slots.waiting.delete(next);
      next.resolve(true);
    } else if (--slots.count === 0) active.delete(owner);
  };
}

// FixedLengthStream preserves the length through RPC. Hold the slot while backpressure
// stops the next write, and release it even when the reader cancels or R2 breaks off.
async function stream(body, output, release) {
  const reader = body.getReader(), writer = output.getWriter();
  let timer;
  const idle = Promise.withResolvers();
  const reset = () => {
    clearTimeout(timer);
    timer = setTimeout(idle.reject, minute);
  };
  async function copy() {
    reset();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return writer.close();
      if (value.byteLength) {
        await writer.write(value);
        reset();
      } else await new Promise(resolve => setTimeout(resolve, 0));
    }
  }
  try { await Promise.race([copy(), writer.closed, idle.promise]); }
  catch {
    reader.cancel().catch(() => {});
    writer.abort().catch(() => {});
  } finally {
    clearTimeout(timer);
    release();
  }
}

export class Server extends DurableObject {
  memory = new MemoryLease();
  #downloads = new Map();
  #uploads = new Map();
  #purging = new Set();

  #cold = true;

  constructor(ctx, env, sendProvider) {
    super(ctx, env);
    this.deployment = env.VERSION?.id ?? '';
    const settings = new ServerSettings(env, sendProvider && providerHttp(sendProvider));
    this.db = open(ctx.storage, 'server');
    this.pushes = new Pushes(this, turn);
    this.db.configure(settings, this.deployment);
    this.streams = new Streams(ctx, this.db, () => this.sequence());
    // Only one deactivation or token revocation can be in flight under Server's gate. On a cold start,
    // resolve it before any reader, push check or new declaration can restore a word.
    this.departure = ctx.storage.kv.get('departure');
    const expiry = this.pushes.expiry(this.pushNow());
    if (this.departure || expiry !== Infinity) ctx.blockConcurrencyWhile(async () => {
      if (expiry !== Infinity) await this.pushes.arm(expiry);
      if (this.departure) await this.recoverDeparture();
    });
  }

  pushNow = () => Date.now();
  trackPushes = attempts => {
    for (const attempt of attempts) this.ctx.waitUntil(attempt);
  };

  beforeSend = async address => {
    const { key, looking } = await this.pushes.before(address);
    return JSON.stringify([key, looking]);
  };

  async recoverDeparture(send = this.sequence()) {
    const source = this.departure;
    const phase = await this.db.probe_departure(source, send);
    this.finishDeparture(source, phase);
  }

  finishDeparture(source, phase) {
    if (this.departure !== source) throw new Error('Unexpected departure');
    if (phase !== 'keep') {
      const [key, target] = JSON.parse(source);
      this.streams.withdraw(key, target, phase === 'ended');
    }
    this.ctx.storage.kv.delete('departure');
    this.departure = undefined;
  }

  // The push coordinator asks once for a room, then for one recipient just before sending.
  looking = (key, now, only) => {
    const { presence } = this.streams;
    if (!presence.started) presence.snapshot(this.streams.readers(), null, now, true);
    return presence.looking(key, now, only);
  };

  handoff = (id, message, deadline, order) => this.env.WORKSPACES.getByName(id).receive(message, deadline, order);

  sequence = (deadline = Date.now() + handoffBudget) => (id, message) => this.send(id, message, deadline);

  send = async (id, message, deadline) => {
    try {
      const result = await workspaceReply(deadline, () => {
        const order = id !== '0' && ordered(JSON.parse(message)[1]) ? nextOrder(this.ctx.storage.kv) : undefined;
        return this.handoff(id, message, deadline, order);
      });
      if (result.recheck) this.streams.changed.add(id);
      if (result.count) this.streams.publish(result.key, result.count);
      if (result.signal) {
        const { Typing, Presence } = JSON.parse(result.signal);
        if (Typing) this.streams.typing = { key: result.key, ...Typing };
        if (Presence) this.streams.said = Presence;
      }
      return result.reply;
    } catch (error) {
      // A transport failure may have happened after commit.
      this.streams.changed.add(id);
      throw error;
    }
  };

  fetch(request) {
    const url = new URL(request.url);
    const match = /^\/([^/]+)\/api\/v1\/events$/.exec(url.pathname);
    if (!match || url.origin !== this.env[address] || request.headers.get('upgrade')?.toLowerCase() !== 'websocket') {
      return new Response(null, { status: 404 });
    }
    return turn(this.ctx, () => this.streams.open(request, url.origin, match[1], url.searchParams.getAll('since')));
  }

  webSocketMessage(socket, message) {
    const bytes = typeof message === 'string' ? new TextEncoder().encode(message).byteLength : message.byteLength;
    if (bytes > 4096) socket.close(1009, 'too large');
  }

  webSocketClose(socket, code, reason, clean) {
    if (!clean && socket.readyState === WebSocket.OPEN) socket.close(1001, 'restarting');
    return turn(this.ctx, () => this.streams.leave(socket));
  }

  webSocketError(socket) {
    socket.close(1001, 'restarting');
    return turn(this.ctx, () => this.streams.leave(socket));
  }

  async #remember(result) {
    try { return await result; }
    finally { this.memory.holdUntil(this.db.memory_until()); }
  }

  webhookActive(key) { return this.db.webhook_active(key); }

  async arm(access = false) {
    const next = this.pushNow() + minute;
    return this.streams.wakeAt(next, access ? { armAccess: next } : { arm: next });
  }

  // Only replace the temporary access guard. Preserve a pre-existing heartbeat or repair.
  async #plan(wake) {
    this.pushes.cancelStale();
    try {
      await this.pushes.arm(this.pushes.expiry(this.pushNow()));
      if (!wake) return; // A restore can start a scan even without an access change.
      const access = Math.min(wake.previous ?? Infinity, this.db.next_wake(false) ?? Infinity);
      const arm = this.#cold ? this.db.next_wake(true) : undefined;
      await this.streams.wakeAt(wake.earlier, { arm, access: access === Infinity ? null : access });
      this.#cold = false;
    } catch { /* Leave the durable retry in place. */ }
  }

  #check(message) {
    const request = JSON.parse(message);
    if (request.site !== this.env[address] || this.ctx.id.toString() !== this.env.SERVER.idFromName('server').toString()) {
      throw Error('Wrong server');
    }
    return request;
  }

  async redirect(message) {
    const { op } = this.#check(message);
    if (op !== '/oidc/start' && op !== '/oidc/callback') throw Error('Wrong route');
    // Take the state once, then let other calls run during discovery and code exchange.
    let send;
    const redirect = await this.#remember(this.db.provider_redirect(message, (...args) => send(...args)));
    if (redirect === null && !this.#cold) return null;
    return turn(this.ctx, async () => {
      if (redirect === null) {
        // A disabled provider can still be the first visit after a schema upgrade.
        if (this.#cold) await this.#plan(await this.arm(true));
        return null;
      }
      let wake;
      if (this.#cold || op === '/oidc/callback') {
        try { wake = await this.arm(true); } catch { return JSON.stringify([redirect.failed(), null]); }
      }
      const unreachable = op === '/oidc/start' ? redirect.unreachable() : null;
      let reply;
      send = this.sequence(); // The handoff budget starts after the provider wait.
      try { reply = await redirect.finish(() => this.arm()); }
      finally {
        this.memory.holdUntil(this.db.memory_until());
        if (wake) await this.#plan(wake);
        await this.streams.flush();
      }
      const [to] = JSON.parse(reply);
      if (op === '/oidc/start' && !https(new URL(to, this.env[address]))) {
        return JSON.stringify([unreachable, null]);
      }
      return reply;
    });
  }

  async request(message, body) {
    try { return await this.dispatch(message, body); }
    finally { if (body && !body.locked) body.cancel().catch(() => {}); }
  }

  // An isolate-local function, not an RPC method. Local MCP can resolve a tool inside
  // the same admission turn; only the ordinary file continuation may leave the gate.
  dispatch = async (message, body, prepare) => {
    let uploadCookie;
    const first = await turn(this.ctx, async () => {
      const send = this.sequence();
      const active = room => {
        const snapshot = this.streams.presence.snapshot(this.streams.readers(), null, Date.now(), true);
        return JSON.stringify(snapshot.active(JSON.parse(room)));
      };
      if (this.departure) await this.recoverDeparture(send);
      const withdraw = (source, phase) => {
        if (phase === 'inactive') {
          const [key, user] = JSON.parse(source);
          return this.streams.withdraw(key, { user }, true);
        }
        if (phase === 'begin') {
          this.ctx.storage.kv.put('departure', source);
          this.departure = source;
          return;
        }
        this.finishDeparture(source, phase);
      };
      const before = this.pushes.enabled ? this.beforeSend : undefined;
      let wake;
      const arm = async access => {
        if (access) wake ??= await this.arm(true);
        else await this.arm();
      };
      try {
        if (prepare) {
          message = await prepare(send, arm);
          if (!message) return '';
        }
        const request = this.#check(message);
        if (this.#cold || this.db.needs_access_alarm(request.op)) await arm(true);
        const reply = await this.db.request(message, send, active, before, withdraw, arm, cookie => { uploadCookie = cookie; });
        if (request.op !== 'server.info') return reply;
        // Receipt from the object that committed the configuration, not the ingress version.
        const fields = JSON.parse(reply);
        if (fields[0] === 200) fields[3] = this.deployment;
        return JSON.stringify(fields);
      } finally {
        try {
          await this.#plan(wake);
          if (this.departure) await this.recoverDeparture(send);
          await this.streams.flush();
        } finally { this.memory.holdUntil(this.db.memory_until()); }
      }
    });
    const reply = typeof first === 'string' ? first : await this.#transfer(message, body, first);
    if (!uploadCookie) return reply;
    const wire = JSON.parse(reply);
    if (wire[0] !== 200) return reply;
    // A shared upload can still wait for cleanup after publication. A failed
    // refresh must neither lose that receipt nor restore an older credential.
    const current = await turn(this.ctx, () => this.db.refresh_file(uploadCookie)).catch(() => false);
    if (!current) return reply;
    wire[2] = uploadCookie;
    return JSON.stringify(wire);
  };

  async #transfer(message, body, first) {
    if (first[0] === 'stream') {
      const [, plan, incoming] = first;
      const transfer = withUploadBuffers(2 * (message.length + 2 * plan.length), () => {
        const owner = JSON.parse(plan);
        return withUploadSlot(this.#uploads, owner, () => this.#upload(owner.key, incoming, body));
      });
      // Dropping the claim consumes or releases its address before we read the deadline.
      return finish(this.ctx, this.#remember(transfer.finally(() => incoming.free())));
    }
    if (first[0] === 'download') {
      const budget = 2 * (message.length + 3 * first[1].length);
      return finish(this.ctx, withUploadBuffers(budget, () => this.#download(message, first[1])));
    }
    if (first[0] !== 'stage') throw new Error('Invalid upload plan');

    // Hold the original request, serialized plan and parsed strings as UTF-16. Only
    // admission supplies the plan. No storage wait inside either object's turn.
    const transfer = withUploadBuffers(2 * (message.length + 2 * first[1].length), async () => {
      const [plan, content] = JSON.parse(first[1]);
      return withUploadSlot(this.#uploads, plan, async () => {
        let file;
        try { file = await stageInline(this.env.FILES, plan.key, plan.checked, content, plan.digest, this.#stage(plan.key)); }
        catch (error) {
          if (error instanceof StageRefused) return turn(this.ctx, () => this.db.inline_stage_refused(message));
          throw error;
        }
        const staged = JSON.stringify({ plan, ...file });
        // Re-run the unchanged request, including auth, routing, membership and token rights.
        const result = await turn(this.ctx, () => this.db.finish_file(message, this.sequence(), staged));
        if (typeof result === 'string') return result;
        if (result[0] !== 'discard') throw new Error('Invalid publication reply');
        if (file.name !== plan.checked) await this.#discard(plan.key, file);
        return result[1];
      });
    });
    return finish(this.ctx, transfer);
  }

  #stage(key) {
    return async (name, digest) => {
      const message = JSON.stringify([key, { Stage: { name, digest } }]);
      const { Ok: intent, Err: refusal } = JSON.parse(await this.send(String(key.id), message, Date.now() + handoffBudget));
      // Only the workspace gate returns not_found. A missing or lost reply is not a refusal.
      if (refusal?.code === 'not_found') throw new StageRefused();
      if (!Number.isSafeInteger(intent) || intent < 1) throw new Error('Upload unavailable');
      return intent;
    };
  }

  async #discard(key, { name, intent }) {
    if (!await discardFresh(this.env.FILES, key, name)) return;
    const message = JSON.stringify([key, { Discarded: { name, intent } }]);
    try { await this.send(String(key.id), message, Date.now() + handoffBudget); } catch { /* The alarm can repeat this removal. */ }
  }

  async #upload(key, incoming, body) {
    const headers = incoming.headers();
    if (typeof headers === 'string') return headers;
    const bucket = this.env.FILES;
    let file;
    try { file = await upload(bucket, key, body, ...headers, this.#stage(key)); }
    catch (error) {
      if (error instanceof StageRefused) return turn(this.ctx, () => incoming.stage_refused());
      return incoming.failure(error.message);
    }
    let discard = true;
    try {
      const metadata = JSON.stringify({ ...file, head: [...file.head] });
      const result = await turn(this.ctx, () => incoming.inspect(metadata, this.sequence()));
      if (typeof result === 'string') return result;
      const [checked] = result;
      const shared = checked !== null && await shareable(bucket, key, checked, file);
      // Once publication starts we can lose its reply. The fresh name is safe to remove
      // only if we published a different object or got a definite refusal.
      discard = shared;
      const published = await turn(this.ctx, () => incoming.publish(shared, this.sequence()));
      if (typeof published === 'string') return published;
      if (published[0] !== 'discard') throw new Error('Invalid publication reply');
      discard = true;
      return published[1];
    } finally {
      if (discard) await this.#discard(key, file);
    }
  }

  async #download(message, plan) {
    const [source, delivery, error] = JSON.parse(plan);
    const checked = JSON.stringify(source);
    const confirm = bytes => turn(this.ctx, () => this.#remember(this.db.finish_file(message, this.sequence(), checked, bytes)));
    const bucket = this.env.FILES;
    if (!delivery) {
      // Room for incoming bytes, the Wasm copy, and the encoded answer and its serialization.
      if (!source.inline) return await present(bucket, source) ? confirm() : missing_download();
      return withUploadBuffers(12 * source.file.size, async () => {
        const bytes = await downloadInline(bucket, source);
        return bytes ? confirm(bytes) : missing_download();
      });
    }
    const { status, headers, start, count } = delivery;
    if (status === 304) return new Response(null, { status, headers });
    if (status === 416) return Response.json(error, { status, headers: [...headers, ['cache-control', 'no-store']] });
    const release = await downloadSlot(this.#downloads, source);
    if (typeof release === 'string') return release;
    let body, streaming = false;
    try {
      if (JSON.parse(message).bytes.head) {
        if (!await present(bucket, source)) return missing_download();
      } else {
        body = await downloadStream(bucket, source, start, count);
        if (!body) return missing_download();
      }
      const result = await confirm();
      if (typeof result !== 'string') throw new Error('Invalid read reply');
      if (JSON.parse(result)[0] !== 200) return result;
      if (!body) return new Response(null, { status, headers });
      const { readable, writable } = new FixedLengthStream(count);
      const response = new Response(readable, { status, headers });
      this.ctx.waitUntil(stream(body, writable, release));
      streaming = true;
      return response;
    } finally {
      if (!streaming) {
        body?.cancel().catch(() => {});
        release();
      }
    }
  }

  async alarm() {
    const { purges, pushes } = await this.repair(false);
    // Do not keep another alarm (including the heartbeat) waiting for R2.
    for (const work of purges) this.ctx.waitUntil(work);
    return this.trackPushes(pushes.map(attempt => this.pushes.attempt(attempt)));
  }

  repair = async (force = true) => {
    const plan = await turn(this.ctx, async () => {
      const storage = this.ctx.storage;
      const now = this.pushNow();
      // Each task keeps its own retry. Discover an older database on the first delivery.
      const { earlier, repair, due, accessDue, access } = await this.streams.wakeAt(now + 5000, { alarm: now, force });
      let nextAccess = access;
      if (accessDue) {
        try { nextAccess = this.db.expire_access(this.sequence(), BigInt(now)) ?? null; }
        catch { nextAccess = now + minute; }
        finally { this.pushes.cancelStale(); this.memory.holdUntil(this.db.memory_until()); }
        if (nextAccess !== null && nextAccess < now + 5000) await this.streams.wakeAt(nextAccess, { armAccess: nextAccess });
      }
      let result = { failed: false, sealed: [] };
      let next = repair;
      const expire = !force && await this.pushes.guard(now);
      const deadline = Date.now() + handoffBudget;
      if (due) {
        try {
          result = JSON.parse(await this.db.repair(this.sequence(deadline), deadline));
          if (!result.failed && !result.sealed.length) next = result.next;
        } catch { result.failed = true; }
      }
      const live = await this.streams.flush(true);
      const pushes = force ? [] : await this.pushes.plan(expire);
      const pending = await this.pushes.schedule(now);
      await this.streams.wakeAt(Math.min(earlier, live), { finish: next, access: nextAccess, push: pending });
      await storage.sync();
      for (const attempt of pushes) this.pushes.running.set(attempt, new AbortController());
      return { ...result, deadline, pushes };
    });
    return { failed: plan.failed, pushes: plan.pushes, purges: plan.sealed.map(key => this.#purge(key, plan.deadline)) };
  };

  async #purge(key, deadline) {
    if (this.#purging.has(key.id)) return false;
    this.#purging.add(key.id);
    try {
      if (!await purgePage(this.env.FILES, key)) return false;
      // Leave the retry in place: a new earlier alarm may also have arrived during I/O.
      await turn(this.ctx, () => {
        // If R2 used the remaining budget, record the drain but leave Forget to the retry.
        return this.db.files_removed(this.sequence(deadline), JSON.stringify(key)).finally(async () => {
          await this.pushes.arm(this.pushes.expiry(this.pushNow()));
        });
      });
      return true;
    } catch { return false; } // The next alarm resumes from the last durable step.
    finally { this.#purging.delete(key.id); }
  }
}

const hooks = 'webhooks';
const counts = 'webhook-counts';

// Only an alarm removes events. Re-read the oldest row after one committed batch, not after each delete.
function eventWake(workspace, consuming, now) {
  const db = workspace.db;
  const [key, at] = JSON.parse(db.event_expiry() ?? '[]');
  if (!key || !owns(workspace, key.id)) return undefined;
  if (!consuming || at === null || at > now) return at;
  const lost = JSON.parse(db.expire_events(JSON.stringify(key), BigInt(now)));
  if (lost.length) workspace.eventsLost?.(lost);
  return JSON.parse(db.event_expiry() ?? '[]')[1] ?? null;
}

function delivery(workspace, now, claim, rejected) {
  const storage = workspace.ctx.storage;
  const state = storage.kv.get(hooks) ?? {};
  const events = eventWake(workspace, claim, now);
  let next = null;
  // Both expiry and the delivery scan can move cursors. Check ownership before either write.
  if (events === undefined) {
    if (state.schedule) storage.kv.delete(hooks);
    return { events: null, delivery: null, claims: [] };
  }
  let claims = [];
  // While another prefix is due, do not claim a delivery from it or search through
  // the rest of the expired backlog for a public event.
  const catchingUp = events !== null && events <= now;
  if (workspace.sendWebhook && !catchingUp) {
    const active = JSON.stringify([...workspace.sending.keys()]);
    const plan = JSON.parse(workspace.db.webhook_plan(state.schedule ?? '', BigInt(now), claim, active, rejected));
    for (const id of plan.cancel) workspace.sending.get(id)?.abort();
    state.schedule = JSON.stringify(plan.schedule);
    if (plan.wake !== null) next = Math.min(next ?? Infinity, plan.wake);
    if (plan.more) next = Math.min(next ?? Infinity, storage.kv.get('deadlines')?.delivery ?? Infinity, now + 100);
    claims = plan.claims;
  }
  if (state.schedule) storage.kv.put(hooks, state);
  return { events, delivery: next, claims };
}

// The trusted binding receives only one post and a cancellation signal. Only the status comes back.
async function sendPost(workspace, post, controller) {
  if (!post) return 'broken_key';
  let timer;
  try {
    const expired = new Promise(resolve => {
      timer = setTimeout(() => { resolve(null); controller.abort(); }, 10_000);
    });
    const status = await Promise.race([workspace.sendWebhook(post, controller.signal), expired]);
    if (controller.signal.aborted) return 'timeout';
    return Number.isInteger(status) && status >= 100 && status <= 599 ? { status } : 'other';
  } catch { return 'other'; } finally {
    clearTimeout(timer);
  }
}

// A close commits in Server before Advance reaches Workspace. Ask outside the
// Workspace turn, never while Server might be waiting for that turn to finish.
// Only false is definitive. Publication in progress, timeout and RPC failure all defer.
async function directoryActive(workspace, key) {
  let timer;
  try {
    const expired = new Promise(resolve => { timer = setTimeout(resolve, 10_000); });
    const active = workspace.env.SERVER.getByName('server').webhookActive(key);
    return await Promise.race([active, expired]);
  } catch { return undefined; } finally { clearTimeout(timer); }
}

async function attempt(workspace, db, claim) {
  const storage = workspace.ctx.storage;
  const controller = workspace.sending.get(claim.id);
  const handoff = workspace.handoff;
  let outcome, active;
  try {
    active = await directoryActive(workspace, claim.key);
    if (active === true) {
      const saved = storage.kv.get(hooks)?.schedule;
      if (!saved || db !== workspace.db) return;
      const site = workspace.env.MOOT_URL;
      // Re-read the lease, lifecycle and current head after the wait. No await
      // between the final local decision and starting the synthetic receiver.
      const prepared = db.prepare_webhook(saved, JSON.stringify(claim), site, BigInt(workspace.now()));
      if (prepared && !controller.signal.aborted) {
        const [tag, post] = JSON.parse(prepared);
        const answer = await sendPost(workspace, post, controller);
        const received = workspace.now();
        active = await directoryActive(workspace, claim.key);
        if (active === true) outcome = JSON.stringify({ claim, tag, answer, received });
      }
    }
  } finally {
    workspace.sending.delete(claim.id);
  }
  await turn(workspace.ctx, async () => {
    if (db !== workspace.db) return;
    const state = storage.kv.get(hooks);
    if (outcome && state?.schedule) {
      // Lease validity is decided now, not at receipt.
      const now = BigInt(workspace.now());
      state.schedule = db.finish_webhook(state.schedule, outcome, workspace.env.MOOT_URL, now, workspace.webhookCounts);
      storage.kv.put(hooks, state);
    }
    const rejected = active === false && handoff === workspace.handoff ? JSON.stringify(claim) : undefined;
    await schedule(workspace, undefined, rejected);
  });
}

function owns(workspace, id) {
  return Number.isSafeInteger(id) && id >= 0 && workspace.ctx.id.toString() ===
    workspace.env.WORKSPACES.idFromName(String(id)).toString();
}

// One contributor to the Workspace alarm. A stale alarm after a touch simply reads the new deadline.
function membershipExpiry(workspace, now, cleanup) {
  const [key, at] = JSON.parse(workspace.db.membership_expiry() ?? '[]');
  if (!key || !owns(workspace, key.id)) return null;
  if (!cleanup || at > now) return at;
  return workspace.db.expire_membership(JSON.stringify(key), BigInt(now)) ?? null;
}

// Keep absolute deadlines together with the alarm they select. A change can advance
// the guard, never consume a due batch or discard a displaced, unrelated wake.
const tasks = ['membership', 'uploads', 'events', 'delivery', 'other', 'guard'];
function wake(storage, now, deadlines, { consuming, deadline } = {}) {
  return storage.transaction(async tx => {
    const current = await tx.getAlarm();
    const saved = await tx.get('deadlines');
    if (deadline !== undefined) handoffTime(deadline);
    const state = { ...saved };
    if (current !== null && !tasks.some(task => current === state[task])) {
      state.other = current;
    }
    if (consuming) {
      for (const task of tasks) {
        if (state[task] <= now) delete state[task];
      }
    }
    // A fallback after a failed turn is not a paced continuation. An earlier retry
    // must still discover the batch that rolled back.
    if (!deadlines) state.guard = Math.min(state.guard ?? Infinity, now + minute);
    else {
      delete state.guard;
      for (const [task, at] of Object.entries(deadlines)) {
        if (at === null) delete state[task];
        else if (at > now) state[task] = at;
        else state[task] = Math.min(state[task] ?? Infinity, now + (task === 'membership' ? 1000 : 100));
      }
    }
    const next = Math.min(...tasks.map(task => state[task] ?? Infinity));
    if (next !== (current ?? Infinity)) {
      if (next === Infinity) await tx.deleteAlarm();
      else await tx.setAlarm(next);
    }
    if (next === Infinity) {
      if (saved) await tx.delete('deadlines');
    } else if (tasks.some(task => saved?.[task] !== state[task])) {
      await tx.put('deadlines', state);
    }
    if (deadline !== undefined) handoffTime(deadline); // Roll back a slow prearm.
    // A due guard means the write may have committed without a new plan. Check
    // all tasks then, and discover any missing deadline on an older database.
    if (consuming) {
      const retry = saved?.guard <= now;
      return {
        membership: retry || saved?.membership == null || saved.membership <= now,
        uploads: retry || saved?.uploads == null || saved.uploads <= now,
      };
    }
  });
}

async function schedule(workspace, cleanup, rejected) {
  const now = workspace.now();
  const membership = membershipExpiry(workspace, now, cleanup?.membership);
  const plan = take => JSON.parse(workspace.db.upload_plan(BigInt(now), take));
  let batch = plan(false);
  if (batch && (!owns(workspace, batch.key.id) || batch.key.id === 0)) batch = null;
  if (cleanup?.uploads && batch?.wake != null && batch.wake <= now) batch = plan(true);
  const { events, delivery: at, claims } = delivery(workspace, now, !!cleanup, rejected);
  await wake(workspace.ctx.storage, now, { membership, uploads: batch?.wake ?? null, events, delivery: at });
  await workspace.ctx.storage.sync();
  workspace.planned = true;
  return { batch, claims };
}

export class Workspace extends DurableObject {
  webhookCounts = value => {
    const kv = this.ctx.storage.kv;
    if (value === undefined) return kv.get(counts);
    if (value === '') kv.delete(counts);
    else kv.put(counts, value);
  };
  sending = new Map();
  trackAttempts = attempts => {
    for (const work of attempts) this.ctx.waitUntil(work);
  };

  // An empty object has no durable high-water mark, including after deleteAll.
  // Only the very next dispatch after a negative probe may initialize it.
  #reservation;
  now = () => Date.now();

  tokenCalls = (user, value) => {
    const kv = this.ctx.storage.kv;
    const key = `token-calls:${user}`;
    if (value === undefined) return kv.get(key);
    if (value === '') kv.delete(key);
    else kv.put(key, value);
  };

  async alarm() {
    const plan = await turn(this.ctx, async () => {
      if (!this.db && isEmpty(this.ctx.storage)) return;
      const due = await wake(this.ctx.storage, this.now(), null, { consuming: true });
      this.db ??= open(this.ctx.storage, 'workspace');
      const { batch, claims } = await schedule(this, due);
      for (const claim of claims) this.sending.set(claim.id, new AbortController());
      return { batch, claims, db: this.db };
    });
    if (!plan) return;
    const { batch, claims, db } = plan;
    const attempts = this.trackAttempts(claims.map(claim => attempt(this, db, claim)));
    if (!batch?.removals.length) return attempts;
    try { await removeUploads(this.env.FILES, batch.key, batch.removals); }
    catch { return; } // The claim already armed its retry.
    await turn(this.ctx, async () => {
      if (db !== this.db) return;
      db.uploads_removed(JSON.stringify(batch.key), JSON.stringify(batch.removals), BigInt(this.now()));
      await schedule(this);
    });
    return attempts;
  }

  receive(message, deadline, order) {
    return turn(this.ctx, async () => {
      // A newer projection may have cleared Server's repair mark while this RPC waited.
      handoffTime(deadline);
      const [key, command] = JSON.parse(message);
      if (!owns(this, key.id)) throw new Error('Wrong object');
      const storage = this.ctx.storage;
      const creating = Object.hasOwn(command, 'Initialize');
      const forgetting = command === 'Forget';
      const sequenced = key.id !== 0 && ordered(command);
      if (sequenced) {
        const probe = this.#reservation;
        if (!key.id || !Number.isSafeInteger(order) || order <= lastOrder(storage.kv) || (probe && order <= probe.order)) {
          throw new Error('Stale handoff');
        }
        this.#reservation = undefined;
        if (creating && (probe?.order !== order - 1 || probe.key !== JSON.stringify(key))) {
          throw new Error('Missing probe');
        }
      }
      // A lookup, restore or purge must not create a missing database.
      const empty = !this.db && isEmpty(storage);
      if (empty && !creating && key.id !== 0) {
        // Forget is issued only after the directory recorded successful removal of all files.
        if (forgetting) return { reply: JSON.stringify({ Ok: null }) };
        if (command === 'Probe') {
          this.#reservation = { key: JSON.stringify(key), order };
          return { reply: JSON.stringify({ Ok: false }) };
        }
        throw new Error('Missing workspace');
      }
      this.db ??= open(storage, 'workspace');
      // Only verified commands can introduce earlier cleanup. The gate spans the
      // prearm; check the deadline and repeat admission in the synchronous write.
      const profile = command.Directory?.pending.change.Profile;
      const directory = profile ? profile.changes_avatar || profile.changes_profile : command.Directory;
      const changing = key.id !== 0 && (creating || command.Advance || command.Reconcile || command.Create || command.UndoToken || command.Commit ||
        directory || command.Stage || command.Discarded || command.Call?.staged || command.Send ||
        command.Push?.Message || command.Post?.looking || ((command.Call || command.Join) && this.db.event_guard(message)));
      if (changing) {
        try { await wake(storage, this.now(), null, { deadline }); }
        catch (error) {
          if (!command.Post) throw error;
          // Record the failed prearm without permitting the post to commit.
          command.Post.looking = null;
          message = JSON.stringify([key, command]);
        }
      }
      handoffTime(deadline);
      // Keep the fence outside the command's SQL transaction, even for rolled-back reads.
      if (sequenced) storage.kv.put('handoffOrder', order);
      let reply, signal, count, check;
      try { [reply, signal] = this.db.receive(message, this.tokenCalls, this.webhookCounts, BigInt(this.now())); }
      finally { [count, check] = this.db.take_changes(); }
      const recheck = check || Object.hasOwn(command, 'Advance');
      const result = JSON.parse(reply);
      if (command === 'Probe' && result.Ok === false) this.#reservation = { key: JSON.stringify(key), order };
      const ok = Object.hasOwn(result, 'Ok');
      if (ok && command.Commit?.op === 'webhook.delete' && result.Ok?.Ok) {
        this.sending.get(command.Commit.checked.input.webhook_id)?.abort();
      }
      if (ok && command.Advance?.closed) {
        for (const controller of this.sending.values()) controller.abort();
      }
      const bootstrap = command.Push?.Expire?.Scan?.after === 0;
      if (ok && (creating || command.Advance || command.Reconcile || bootstrap)) {
        // Invalidate outstanding refusals even on a same-generation handoff.
        // Clear a durable suspension before replanning so the guard can recover it.
        this.handoff = Symbol();
        const state = storage.kv.get(hooks);
        if (state?.schedule && JSON.parse(state.schedule).suspended) {
          delete state.schedule;
          storage.kv.put(hooks, state);
        }
      }
      const admitted = ok && result.Ok?.Ok !== 'NoMembership' && !result.Ok?.Err &&
        (!command.Listen || result.Ok.some(answer => answer?.Admitted));
      if (ok && bootstrap) await schedule(this);
      else if (changing || (!this.planned && admitted && key.id !== 0 && !forgetting)) {
        try { await schedule(this); }
        catch {
          this.planned = false;
          // Never turn a committed result into a retry. Writes already armed recovery.
          if (!changing) {
            try { await wake(storage, this.now()); } catch { /* Retry after the next admission. */ }
          }
        }
      }
      if (!ok) return { reply, recheck, count, key };
      if (forgetting) {
        await storage.deleteAlarm();
        handoffTime(deadline);
        await storage.deleteAll();
        this.db?.free();
        this.db = undefined;
        this.planned = false;
      }
      return { reply, recheck, count, key: count || signal ? key : undefined, signal };
    });
  }
}
