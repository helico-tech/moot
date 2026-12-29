// Only this module receives public requests. The two object classes have no fetch method.
import { DurableObject } from 'cloudflare:workers';
import { discardInline, stageInline } from './r2.mjs';
import { empty as isEmpty, open } from './storage.mjs';
import { initSync } from './moot_cloudflare.js';
import wasm from './moot_cloudflare_bg.wasm';
initSync({ module: wasm });

const minute = 60_000;
const limit = 256 * 1024;
const answer = (status, body) => Response.json(body, { status, headers: { 'cache-control': 'no-store' } });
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
  const buffer = await new Blob(bytes).arrayBuffer();
  try { return new TextDecoder('utf-8', { fatal: true }).decode(buffer); }
  catch {
    // A lone NUL is never valid JSON. Report the input error only after checking admission.
    return '\0';
  }
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.protocol !== 'https:' || url.origin !== env.MOOT_URL) return new Response(null, { status: 404 });
    const match = /^\/(?:([^/]+)\/)?api\/v1\/([^/]+)$/.exec(url.pathname);
    if (!match || request.method !== 'POST') return new Response(null, { status: 404 });
    try {
      const body = await text(request);
      if (body === null) return failure(413, 'too_large', 'The request is too large.');
      const get = name => request.headers.get(name);
      const message = JSON.stringify({ site: env.MOOT_URL, workspace: match[1], op: match[2], body,
        authorization: get('authorization'), cookie: get('cookie'), origin: get('origin'),
        fetch_site: get('sec-fetch-site'), content_type: get('content-type') });
      const result = await env.SERVER.getByName('server').request(message);
      return answer(...JSON.parse(result));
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

export class Server extends DurableObject {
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

    // Only the first admission can supply this plan. No R2 wait inside either object's turn.
    const [plan, content] = JSON.parse(first[1]);
    const bytes = Uint8Array.fromBase64(content);
    const name = await stageInline(this.env.FILES, plan.key, plan.checked, bytes, plan.digest);
    const staged = JSON.stringify({ plan, name });
    // Re-run the unchanged request, including auth, routing, membership and token rights.
    const result = await turn(this.ctx, () => this.db.request(message, this.send, staged));
    if (typeof result === 'string') return result;
    if (result[0] !== 'discard') throw new Error('Invalid publication reply');
    if (name !== plan.checked) await discardInline(this.env.FILES, plan.key, name);
    return result[1];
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
