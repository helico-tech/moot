// Only this module receives public requests. The two object classes have no fetch method.
import { DurableObject } from 'cloudflare:workers';
import { empty as isEmpty, open } from './storage.mjs';
import { initSync, RequestLog, worker_settings, wrong_method } from './moot_cloudflare.js';
import wasm from './moot_cloudflare_bg.wasm';
initSync({ module: wasm });

const minute = 60_000;
const limit = 256 * 1024;
const didNotWork = 'That didn’t work. Try again.';
function answer(number, status, body) {
  const headers = { 'cache-control': 'no-store' };
  const error = status >= 400 ? body?.error : null;
  if (error?.retry_after != null) headers['retry-after'] = String(error.retry_after);
  if (number) {
    headers['x-request-id'] = number;
    if (error) error.request = number;
  }
  if (body === undefined) return new Response(null, { status, headers });
  if (error) return Response.json(body, { status, headers });
  headers['content-type'] = 'application/json';
  return new Response(body, { status, headers });
}

// Rust owns successful JSON all the way to the wire. Only errors need a request number added.
function unpack(result) {
  const [status, body, extra, context] = JSON.parse(result);
  if (typeof body !== 'string') throw Error('Invalid operation response');
  return [status, status >= 400 ? JSON.parse(body) : body, extra, context];
}

function decode(buffer) {
  try { return new TextDecoder('utf-8', { fatal: true }).decode(buffer); }
  catch {
    // A lone NUL is never valid JSON. Report the input error only after checking admission.
    return '\0';
  }
}

// One deadline for the entire JSON body, not the idle interval for streamed files.
// A fixed buffer avoids keeping an arbitrary number of tiny chunks alive.
async function timedText(request) {
  if (!request.body) return '';
  let reader, timer;
  const read = async () => {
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
    reader = request.body.getReader();
    const deadline = new Promise((_, reject) => { timer = setTimeout(reject, 30_000); });
    return await Promise.race([read(), deadline]);
  } catch { return undefined; }
  finally {
    clearTimeout(timer);
    // A disconnected peer may never finish cancellation. Keep the original read outcome.
    reader?.cancel().catch(() => {});
    reader?.releaseLock();
  }
}

export function settings(env) {
  const [site, max_upload] = worker_settings(env);
  return { site, max_upload };
}

async function route(request, env, log, url, match, number, cli) {
  const site = log.site;
  if (!site) throw Error('Invalid Worker settings');
  if (url.protocol !== 'https:' || url.origin !== site || !match) return [404];
  if (request.method !== 'POST') {
    const refusal = wrong_method(match[2], !!match[1]);
    return refusal ? unpack(refusal) : [404];
  }
  const began = Date.now();
  const body = await timedText(request);
  log.apart(Date.now() - began);
  const get = name => request.headers.get(name);
  const message = JSON.stringify({ site, workspace: match[1], op: match[2],
    ...(body === null ? { oversized: true } : { body }),
    address: get('cf-connecting-ip'), authorization: get('authorization'), cookie: get('cookie'), origin: get('origin'),
    fetch_site: get('sec-fetch-site'), content_type: get('content-type') });
  // The trusted request number travels separately from anything supplied by the browser.
  const result = await env.SERVER.getByName('server').request(message, number, cli);
  return unpack(result);
}

export default {
  fetch(request, env, ctx) {
    const url = new URL(request.url);
    const match = /^\/(?:([^/]+)\/)?api\/v1\/([^/]+)$/.exec(url.pathname);
    const response = respond(request, env, url, match, ctx);
    // Keep this one bounded read and its admission alive across a client disconnect. Never redispatch.
    if (match && request.method === 'POST') ctx?.waitUntil(response);
    return response;
  },
};

async function respond(request, env, url, match, ctx) {
  let log, number, response, error, temporary, context;
  try {
    const bearer = /^bearer(?: |$)/i.test(request.headers.get('authorization') ?? '');
    const cli = request.headers.get('user-agent')?.startsWith('moot/');
    log = new RequestLog(env, match?.[2], !!match?.[1], request.method === 'POST', bearer, cli);
    number = log.number;
    const [status, body, extra, trusted] = number ? await route(request, env, log, url, match, number, cli)
      : [500, { error: { code: 'internal', message: didNotWork } }];
    response = answer(number, status, body);
    temporary = extra;
    context = trusted;
    if (status >= 400) error = body?.error;
  } catch {
    error = { code: 'unavailable', message: didNotWork };
    response = answer(number, 503, { error });
  }
  // A private Server reply may raise this request's levels. Never forward it to the browser.
  try { if (temporary) log?.temporary?.(...temporary); } catch { /* Keep the configured levels. */ }
  try {
    const args = [response.status, error?.code, error?.field];
    const [line, observation] = context && log?.check_finish
      ? log.check_finish(...args, context) : [log?.finish(...args)];
    if (observation && ctx) ctx.waitUntil(observe(env, observation, line));
    else publish(line);
  } catch {
    // A broken log must not turn a committed operation into a retry.
  }
  return response;
}

function publish(line) {
  if (!line) return;
  try {
    const record = JSON.parse(line);
    console[record.level](record);
  } catch { /* Never replay a sink failure. */ }
}

// Only the private Server supplies an observation context. It counts but never prints the
// individual line. An ambiguous reply might have counted us: do not retry or print twice.
async function observe(env, observation, line) {
  let server, timer;
  try { server = env.SERVER.getByName('server'); }
  catch { publish(line); return; }
  try {
    const deadline = new Promise(resolve => { timer = setTimeout(() => resolve(false), 2000); });
    const emit = await Promise.race([server.httpProblem(observation), deadline]);
    if (emit === true) publish(line);
  } catch { /* Unknown commit. The operation has already returned. */ }
  finally { clearTimeout(timer); }
}

// A rejected turn must not reset the object and cancel unrelated requests. No workspace calls
// back into Server. The lock spans the remote handoff, never a SQLite transaction.
async function turn(ctx, work) {
  const result = await ctx.blockConcurrencyWhile(async () => {
    try { return { value: await work() }; } catch { return {}; }
  });
  if (!('value' in result)) throw new Error('Object unavailable');
  return result.value;
}

// A retry is durable before the first write. Keep any earlier deadline from a different job.
async function arm(storage) {
  const pending = await storage.getAlarm() ?? Infinity;
  const next = Date.now() + minute;
  if (pending > next) await storage.setAlarm(next);
  return pending;
}

export class Server extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.db = open(ctx.storage, 'server');
  }

  send = (id, message) => this.env.WORKSPACES.getByName(id).receive(message);

  arm() { return arm(this.ctx.storage); }

  request(message) {
    return turn(this.ctx, async () => {
      // Even a refused request can commit admission debt. Arm before the first write.
      await this.arm();
      return this.db.request(message, this.send);
    });
  }

  alarm() { return serverAlarm(this); }
}

// One wake for local counts, admission expiry and directory repair. A failed drain cannot block repair.
export function serverAlarm(server, drain) {
  return turn(server.ctx, async () => {
    const storage = server.ctx.storage;
    // Leave a retry in place before attempting either transaction or any remote work.
    const retry = Date.now() + minute;
    const pending = await server.arm();
    let local;
    try { local = drain?.() ?? Infinity; }
    catch { local = retry; }
    // The remote turn can be interrupted. Don't strand an earlier local batch behind its retry.
    if (local < Math.min(pending, retry)) await storage.setAlarm(local);
    const repaired = await server.db.repair(server.send, async correction => {
      if (correction < Math.min(pending, local, retry)) await storage.setAlarm(correction);
    });
    const next = Math.min(pending, local, repaired ?? Infinity);
    if (next !== Infinity) await storage.setAlarm(next);
    else await storage.deleteAlarm();
  });
}

async function pushKey() {
  const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const { d } = await crypto.subtle.exportKey('jwk', pair.privateKey);
  return Uint8Array.from(atob(d.replaceAll('-', '+').replaceAll('_', '/')), c => c.charCodeAt(0));
}

// One selector for the Workspace. Recheck after a refusal too: admission commits first.
async function workspaceWake(storage, db, pending, cleanup) {
  try {
    const expiry = db.workspace_expiry(cleanup) ?? Infinity;
    const armed = await storage.getAlarm() ?? Infinity;
    const next = Math.min(pending ?? armed, expiry);
    // Keep a prearmed minute rather than rewriting it a few milliseconds later.
    if (next === armed || (armed < next && next <= Date.now() + minute)) return true;
    if (next === Infinity) await storage.deleteAlarm();
    else await storage.setAlarm(next);
  } catch {
    // Never turn a committed call into a retry. A cold read has no prearmed fallback.
    if (pending == null) {
      try { await arm(storage); }
      catch { return false; } // Discover the deadline again on the next authorized turn.
    }
  }
  return true;
}

export class Workspace extends DurableObject {
  expiryKnown = false;

  alarm() {
    return turn(this.ctx, async () => {
      const storage = this.ctx.storage;
      if (!this.db && isEmpty(storage)) return; // A late alarm after Forget must not recreate the database.
      const pending = await arm(storage);
      this.db ??= open(storage, 'workspace');
      this.expiryKnown = await workspaceWake(storage, this.db, pending, true);
    });
  }

  receive(message) {
    // Only the wait visible between JS receipt and admission to this turn, not platform queueing.
    const received = Date.now();
    return turn(this.ctx, async () => {
      const admitted = Date.now();
      const wait = Number.isSafeInteger(received) && received >= 0 && Number.isSafeInteger(admitted)
        && admitted >= received ? admitted - received : undefined;
      const [key, command] = JSON.parse(message);
      if (!Number.isSafeInteger(key.id) || key.id < 0 || this.ctx.id.toString() !==
          this.env.WORKSPACES.idFromName(String(key.id)).toString()) throw new Error('Wrong object');
      const storage = this.ctx.storage;
      const creating = Object.hasOwn(command, 'Initialize');
      const forgetting = command === 'Forget';
      // A lookup, restore or purge must not create a missing database.
      const empty = !this.db && isEmpty(storage);
      if (empty && !creating && key.id !== 0) {
        // Forget is issued only after the directory recorded successful removal of all files.
        if (forgetting) return JSON.stringify({ Ok: null });
        if (command === 'Probe') return JSON.stringify({ Ok: false });
        throw new Error('Missing workspace');
      }
      this.db ??= open(storage, 'workspace');
      let pending;
      const [authorized, reply] = await this.db.receive(message, creating ? await pushKey() : undefined, async () => {
        pending = await arm(storage);
      }, command.CheckDatabase ? () => storage.sql.databaseSize : undefined, wait);
      // Even a refused call can commit debt. Otherwise discover pre-upgrade rows only after
      // a successful lookup. Recheck on restoration even if this object stayed in memory.
      const discover = authorized && key.id !== 0 && !forgetting
        && (!this.expiryKnown || command.Advance || command.Reconcile);
      if (pending != null || discover) this.expiryKnown = await workspaceWake(storage, this.db, pending, false);
      if (!authorized) return reply;
      if (command === 'VerifyPurge') {
        // Retry from the start after a lost reply. Each turn deletes at most one R2 page.
        const prefix = `workspaces/${key.id}/${key.stamp}/`;
        const page = await this.env.FILES.list({ prefix, limit: 500 });
        if (page.objects.length) await this.env.FILES.delete(page.objects.map(item => item.key));
        if (page.truncated) throw new Error('More files to remove');
      }
      if (forgetting) {
        await storage.deleteAlarm();
        await storage.deleteAll();
        this.db?.free();
        this.db = undefined;
        this.expiryKnown = false;
      }
      return reply;
    });
  }
}
