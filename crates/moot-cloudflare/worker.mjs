// Only this module receives public requests. The two object classes have no fetch method.
import { DurableObject } from 'cloudflare:workers';
import { discardInline, stageInline, withUploadBuffers } from './r2.mjs';
import { empty as isEmpty, open } from './storage.mjs';
import { initSync, interrupted_request, upload_refusal } from './moot_cloudflare.js';
import wasm from './moot_cloudflare_bg.wasm';
initSync({ module: wasm });

const minute = 60_000;
const limit = 256 * 1024;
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

// One deadline for the entire JSON body, not the idle interval for streamed files.
// A fixed buffer avoids keeping an arbitrary number of tiny chunks alive.
async function timedText(request) {
  const reader = request.body?.getReader();
  if (!reader) return '';
  let timer;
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
    const deadline = new Promise((_, reject) => { timer = setTimeout(reject, 30_000); });
    return await Promise.race([read(), deadline]);
  } catch { return undefined; }
  finally {
    clearTimeout(timer);
    reader.cancel().catch(() => {});
    reader.releaseLock();
  }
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
    if (!match || request.method !== 'POST') return new Response(null, { status: 404 });
    try {
      const uploading = match[2] === 'file.upload';
      const body = uploading ? await finish(ctx, withUploadBuffers(limit, () => timedText(request))) : await text(request);
      if (body === undefined) return answer(...JSON.parse(interrupted_request()));
      if (body === null) return failure(413, 'too_large', 'The request is too large.');
      const get = name => request.headers.get(name);
      const message = JSON.stringify({ site: env.MOOT_URL, workspace: match[1], op: match[2], body,
        authorization: get('authorization'), cookie: get('cookie'), origin: get('origin'),
        fetch_site: get('sec-fetch-site'), content_type: get('content-type') });
      const send = () => env.SERVER.getByName('server').request(message);
      if (!uploading) return answer(...JSON.parse(await send()));
      // The public isolate can differ from Server's. Charge both strings as UTF-16 while
      // awaiting RPC.
      const pending = withUploadBuffers(2 * (body.length + message.length), send);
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
async function withUploadSlot(active, { key, user }, work) {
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

export class Server extends DurableObject {
  #uploads = new Map();

  constructor(ctx, env) {
    super(ctx, env);
    this.db = open(ctx.storage, 'server');
  }

  send = (id, message) => this.env.WORKSPACES.getByName(id).receive(message);

  async arm() {
    const storage = this.ctx.storage;
    const next = Date.now() + minute;
    if ((await storage.getAlarm() ?? Infinity) > next) await storage.setAlarm(next);
  }

  async request(message) {
    const first = await turn(this.ctx, async () => {
      // Set a durable wakeup *before* reserving, deleting or asking another object to commit.
      if (this.db.needs_repair_alarm(message)) await this.arm();
      return this.db.request(message, this.send);
    });
    if (typeof first === 'string') return first;
    if (first[0] !== 'stage') throw new Error('Invalid upload plan');

    // Hold the original request, serialized plan and parsed strings as UTF-16. Only
    // admission supplies the plan. No storage wait inside either object's turn.
    const transfer = withUploadBuffers(2 * (message.length + 2 * first[1].length), async () => {
      const [plan, content] = JSON.parse(first[1]);
      return withUploadSlot(this.#uploads, plan, async () => {
        const name = await stageInline(this.env.FILES, plan.key, plan.checked, content, plan.digest);
        const staged = JSON.stringify({ plan, name });
        // Re-run the unchanged request, including auth, routing, membership and token rights.
        const result = await turn(this.ctx, () => this.db.request(message, this.send, staged));
        if (typeof result === 'string') return result;
        if (result[0] !== 'discard') throw new Error('Invalid publication reply');
        if (name !== plan.checked) await discardInline(this.env.FILES, plan.key, name);
        return result[1];
      });
    });
    return finish(this.ctx, transfer);
  }

  alarm() {
    return turn(this.ctx, async () => {
      const storage = this.ctx.storage;
      await storage.setAlarm(Date.now() + minute);
      const delay = await this.db.repair(this.send);
      if (delay) await storage.setAlarm(Date.now() + delay);
      else await storage.deleteAlarm();
    });
  }
}

async function pushKey() {
  const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const { d } = await crypto.subtle.exportKey('jwk', pair.privateKey);
  return Uint8Array.from(atob(d.replaceAll('-', '+').replaceAll('_', '/')), c => c.charCodeAt(0));
}

export class Workspace extends DurableObject {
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
      this.db ??= open(storage, 'workspace');
      const reply = this.db.receive(message, creating ? await pushKey() : undefined);
      if (!Object.hasOwn(JSON.parse(reply), 'Ok')) return reply;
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
      }
      return reply;
    });
  }
}
