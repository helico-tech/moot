// Only this module receives public requests. The two object classes have no fetch method.
import { DurableObject } from 'cloudflare:workers';
import { MemoryLease } from './memory.mjs';
import {
  StageRefused, discardFresh, downloadInline, downloadStream, present, purgePage, removeUploads, shareable,
  stageInline, upload, withUploadBuffers,
} from './r2.mjs';
import { empty as isEmpty, open } from './storage.mjs';
import { download_refusal, initSync, missing_download, nothing_here, page_policy, upload_refusal } from './moot_cloudflare.js';
import wasm from './moot_cloudflare_bg.wasm';
initSync({ module: wasm });

const minute = 60_000;
const limit = 256 * 1024;
const removesFiles = op => op === 'file.delete' || op === 'message.delete';
function answer(status, body) {
  const headers = { 'cache-control': 'no-store' };
  if (status >= 400 && body?.error?.retry_after != null) headers['retry-after'] = String(body.error.retry_after);
  return Response.json(body, { status, headers });
}
const failure = (status, code, message) => answer(status, { error: { code, message } });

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
  const root = env.MOOT_URL + '/';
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

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (url.protocol !== 'https:' || url.origin !== env.MOOT_URL) return new Response(null, { status: 404 });
    const match = /^\/(?:([^/]+)\/)?api\/v1\/([^/]+)$/.exec(url.pathname);
    const get = name => request.headers.get(name);
    try {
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
        const message = JSON.stringify({ site: env.MOOT_URL, workspace: file[1], op: 'file.download', bytes,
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
        const message = JSON.stringify({ site: env.MOOT_URL, workspace: match[1], op: 'file.upload', raw,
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
      const message = JSON.stringify({ site: env.MOOT_URL, workspace: match[1], op: match[2],
        ...(body === null ? { oversized: true } : { body }),
        authorization: get('authorization'), cookie: get('cookie'), origin: get('origin'),
        fetch_site: get('sec-fetch-site'), content_type: get('content-type') });
      const send = () => env.SERVER.getByName('server').request(message);
      if (!fileCall) return answer(...JSON.parse(await send()));
      // The public isolate can differ from Server's. Charge both strings as UTF-16 while
      // awaiting RPC.
      const pending = withUploadBuffers(2 * ((body?.length ?? 0) + message.length), send);
      return answer(...JSON.parse(await finish(ctx, pending)));
    } catch {
      return failure(503, 'unavailable', 'That didn’t work. Try again.');
    }
  },
};

// A rejected turn must not reset the object and cancel unrelated requests. No workspace calls
// back into Server. The lock spans the remote handoff, never a SQLite transaction.
async function turn(ctx, work) {
  const result = await ctx.blockConcurrencyWhile(async () => {
    try { return { value: await work() }; } catch { return {}; }
  });
  if (!('value' in result)) throw new Error('Object unavailable');
  return result.value;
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

  constructor(ctx, env) {
    super(ctx, env);
    this.db = open(ctx.storage, 'server');
  }

  send = (id, message) => this.env.WORKSPACES.getByName(id).receive(message);

  async #remember(result) {
    try { return await result; }
    finally { this.memory.holdUntil(this.db.memory_until()); }
  }

  async arm() {
    const storage = this.ctx.storage;
    const next = Date.now() + minute;
    const previous = await storage.getAlarm();
    if ((previous ?? Infinity) > next) await storage.setAlarm(next);
    return previous;
  }

  async request(message, body) {
    try { return await this.#request(message, body); }
    finally { if (body && !body.locked) body.cancel().catch(() => {}); }
  }

  async #request(message, body) {
    const first = await turn(this.ctx, async () => {
      // Set a durable wakeup *before* reserving, deleting or asking another object to commit.
      if (this.db.needs_repair_alarm(message)) await this.arm();
      return this.#remember(this.db.request(message, this.send));
    });
    if (typeof first === 'string') return first;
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
        const result = await turn(this.ctx, () => this.db.request(message, this.send, staged));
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
      const { Ok: intent, Err: refusal } = JSON.parse(await this.send(String(key.id), message));
      // Only the workspace gate returns not_found. A missing or lost reply is not a refusal.
      if (refusal?.code === 'not_found') throw new StageRefused();
      if (!Number.isSafeInteger(intent) || intent < 1) throw new Error('Upload unavailable');
      return intent;
    };
  }

  async #discard(key, { name, intent }) {
    if (!await discardFresh(this.env.FILES, key, name)) return;
    const message = JSON.stringify([key, { Discarded: { name, intent } }]);
    try { await this.send(String(key.id), message); } catch { /* The alarm can repeat this removal. */ }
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
      const result = await turn(this.ctx, () => incoming.inspect(metadata));
      if (typeof result === 'string') return result;
      const [checked] = result;
      const shared = checked !== null && await shareable(bucket, key, checked, file);
      // Once publication starts we can lose its reply. The fresh name is safe to remove
      // only if we published a different object or got a definite refusal.
      discard = shared;
      const published = await turn(this.ctx, () => incoming.publish(shared));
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
    const confirm = bytes => turn(this.ctx, () => this.#remember(this.db.request(message, this.send, checked, bytes)));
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
    const { purges } = await this.repair();
    // Do not keep another alarm (including the heartbeat) waiting for R2.
    for (const work of purges) this.ctx.waitUntil(work);
  }

  repair = async () => {
    const plan = await turn(this.ctx, async () => {
      const storage = this.ctx.storage;
      const previous = await this.arm();
      const plan = JSON.parse(await this.db.repair(this.send));
      if (plan.delay !== null) {
        const next = Math.min(previous ?? Infinity, plan.delay ? Date.now() + plan.delay : Infinity);
        if (next === Infinity) await storage.deleteAlarm();
        else await storage.setAlarm(next);
      }
      await storage.sync();
      return plan;
    });
    return { failed: plan.failed, purges: plan.sealed.map(key => this.#purge(key)) };
  };

  async #purge(key) {
    if (this.#purging.has(key.id)) return false;
    this.#purging.add(key.id);
    try {
      if (!await purgePage(this.env.FILES, key)) return false;
      // Leave the retry in place: a new earlier alarm may also have arrived during I/O.
      await turn(this.ctx, () => this.db.files_removed(this.send, JSON.stringify(key)));
      return true;
    } catch { return false; } // The next alarm resumes from the last durable step.
    finally { this.#purging.delete(key.id); }
  }
}

async function pushKey() {
  const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const { d } = await crypto.subtle.exportKey('jwk', pair.privateKey);
  return Uint8Array.from(atob(d.replaceAll('-', '+').replaceAll('_', '/')), c => c.charCodeAt(0));
}

// One physical alarm. Keep the upload deadline separate so another task can wake sooner
// or recover its later wake when the last upload goes away. Only an alarm consumes a wake.
async function wake(storage, now, deadline, consuming = false) {
  const current = await storage.getAlarm();
  const state = storage.kv.get('deadlines') ?? {};
  if (current !== null && current !== state.uploads) state.other = current;
  if (consuming && state.other <= now) delete state.other;
  state.uploads = deadline(state.uploads);
  const next = Math.min(state.uploads ?? Infinity, state.other ?? Infinity);
  if (next !== (current ?? Infinity)) {
    if (next === Infinity) await storage.deleteAlarm();
    else await storage.setAlarm(next);
  }
  storage.kv.put('deadlines', state);
}

async function guardUploads(workspace, consuming) {
  const now = workspace.uploadNow();
  await wake(workspace.ctx.storage, now, at => Math.min(
    consuming && at <= now ? Infinity : at ?? Infinity, now + minute,
  ), consuming);
}

async function scheduleUploads(workspace, claim) {
  const now = workspace.uploadNow();
  const plan = take => JSON.parse(workspace.db.upload_plan(BigInt(now), take));
  let batch = plan(false);
  if (batch && (!Number.isSafeInteger(batch.key.id) || batch.key.id <= 0 ||
      workspace.ctx.id.toString() !== workspace.env.WORKSPACES.idFromName(String(batch.key.id)).toString())) {
    throw new Error('Wrong object');
  }
  if (claim && batch?.wake != null && batch.wake <= now) batch = plan(true);
  const at = batch?.wake ?? null;
  await wake(workspace.ctx.storage, now, prior => {
    if (at === null || at > now) return at;
    // Pace a backlog, but never postpone a due batch on a new upload.
    return Math.min(prior ?? Infinity, now + 100);
  });
  await workspace.ctx.storage.sync();
  return batch;
}

export class Workspace extends DurableObject {
  #uploadsPlanned = false;
  uploadNow = () => Date.now();

  async alarm() {
    const batch = await turn(this.ctx, async () => {
      if (!this.db && isEmpty(this.ctx.storage)) return;
      await guardUploads(this, true);
      this.db ??= open(this.ctx.storage, 'workspace');
      return scheduleUploads(this, true);
    });
    if (!batch?.removals.length) return;
    const db = this.db;
    try { await removeUploads(this.env.FILES, batch.key, batch.removals); }
    catch { return; } // The claim already armed its retry.
    await turn(this.ctx, async () => {
      if (db !== this.db) return;
      db.uploads_removed(JSON.stringify(batch.key), JSON.stringify(batch.removals), BigInt(this.uploadNow()));
      await scheduleUploads(this, false);
    });
  }

  receive(message) {
    return turn(this.ctx, async () => {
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
      // Only an admitted private write can remove or replace a file. An unauthenticated Call must never
      // write an alarm or learn whether another workspace could arm one.
      const changing = command.Stage || command.Discarded || command.Advance || command.Call?.staged ||
        removesFiles(command.Commit?.op) || command.Directory?.pending.changes_avatar;
      if (changing) await guardUploads(this, false);
      this.db ??= open(storage, 'workspace');
      const reply = this.db.receive(message, creating ? await pushKey() : undefined);
      const result = JSON.parse(reply);
      // A cold open may backfill old uploads. Wait for an admitted lookup, and keep
      // retrying on later turns if both the plan and the fallback wake fail.
      const cold = !this.#uploadsPlanned && key.id !== 0 && !forgetting &&
        Object.hasOwn(result, 'Ok') && result.Ok?.Ok !== 'NoMembership';
      if (changing || cold) {
        try {
          await scheduleUploads(this, false);
          this.#uploadsPlanned = true;
        } catch {
          this.#uploadsPlanned = false;
          // Never turn a committed result into a retry. Writes already armed recovery.
          if (!changing) {
            try { await guardUploads(this, false); } catch { /* Retry after the next admission. */ }
          }
        }
      }
      if (!Object.hasOwn(result, 'Ok')) return reply;
      if (forgetting) {
        await storage.deleteAlarm();
        await storage.deleteAll();
        this.db?.free();
        this.db = undefined;
        this.#uploadsPlanned = false;
      }
      return reply;
    });
  }
}
