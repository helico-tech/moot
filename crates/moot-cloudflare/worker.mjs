// Only this module receives public requests. The two object classes have no fetch method.
import { DurableObject } from 'cloudflare:workers';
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

  request(message) {
    return turn(this.ctx, async () => {
      // Set a durable wakeup *before* reserving, deleting or asking another object to commit.
      if (this.db.needs_repair_alarm(message)) await this.arm();
      return this.db.request(message, this.send);
    });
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

const hooks = 'webhooks';

// One alarm per object. Keep an earlier wake and restore a later one when our work finishes.
async function wake(storage, state, at, now) {
  const current = await storage.getAlarm();
  if (current !== null && current !== state.at) state.other = current;
  if (current === null && state.other <= now) state.other = null;
  state.at = at;
  const next = at === null ? state.other ?? null : Math.min(at, state.other ?? Infinity);
  storage.kv.put(hooks, state);
  if (current !== next) {
    if (next === null) await storage.deleteAlarm();
    else await storage.setAlarm(next);
  }
}

// Arm before the write. A lost reply or an interrupted alarm cannot strand a committed event.
async function guard(workspace) {
  const storage = workspace.ctx.storage;
  const state = storage.kv.get(hooks) ?? {};
  const now = workspace.webhookNow();
  await wake(storage, state, Math.min(state.at > now ? state.at : Infinity, now + minute), now);
}

async function schedule(workspace, claim) {
  const storage = workspace.ctx.storage;
  const state = storage.kv.get(hooks) ?? {};
  const now = workspace.webhookNow();
  const plan = JSON.parse(workspace.db.webhook_plan(state.schedule ?? '', BigInt(now), claim));
  if (plan.workspace !== null && workspace.ctx.id.toString() !==
      workspace.env.WORKSPACES.idFromName(String(plan.workspace)).toString()) {
    await wake(storage, state, null, now);
    return [];
  }
  state.schedule = JSON.stringify(plan.schedule);
  // Pace a backlog, but never postpone an earlier wake with each new commit.
  const next = plan.wake === now ? Math.min(state.at ?? Infinity, now + 100) : plan.wake;
  await wake(storage, state, next, now);
  // No attempt leaves before the cursor, lease and recovery alarm are durable.
  await storage.sync();
  return plan.claims;
}

// The trusted binding receives only one post and a cancellation signal. Only the status comes back.
async function sendPost(workspace, post) {
  if (!post) return 'broken_key';
  const controller = new AbortController();
  workspace.sending.add(controller);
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
    workspace.sending.delete(controller);
  }
}

async function attempt(workspace, db, claim) {
  const storage = workspace.ctx.storage;
  const saved = storage.kv.get(hooks)?.schedule;
  if (!saved || db !== workspace.db) return;
  const prepared = db.prepare_webhook(saved, JSON.stringify(claim), workspace.env.MOOT_URL, BigInt(workspace.webhookNow()));
  if (!prepared) return; // stopped, reset or superseded
  const [tag, post] = JSON.parse(prepared);
  // No object input gate or transaction spans this await. A slow receiver cannot block chat.
  const answer = await sendPost(workspace, post);
  const now = BigInt(workspace.webhookNow());
  await turn(workspace.ctx, async () => {
    const state = storage.kv.get(hooks);
    if (!state?.schedule || db !== workspace.db) return;
    state.schedule = db.finish_webhook(state.schedule, JSON.stringify({ claim, tag, answer }), workspace.env.MOOT_URL, now);
    storage.kv.put(hooks, state);
  });
}

export class Workspace extends DurableObject {
  webhookNow = () => Date.now();
  sending = new Set();

  async alarm() {
    // No production transport until destination and redirect checks are in place.
    if (!this.sendWebhook) {
      const storage = this.ctx.storage;
      const state = storage.kv.get(hooks);
      if (state?.at != null) await wake(storage, state, null, this.webhookNow());
      return;
    }
    const claims = await turn(this.ctx, async () => {
      if (!this.db && isEmpty(this.ctx.storage)) return [];
      this.db ??= open(this.ctx.storage, 'workspace');
      await guard(this);
      return schedule(this, true);
    });
    if (!claims.length) return;
    const db = this.db;
    const results = await Promise.allSettled(claims.map(claim => attempt(this, db, claim)));
    // Leave the prearmed recovery wake intact if an outcome could not be committed.
    if (results.some(result => result.status === 'rejected')) throw new Error('Webhook turn failed');
    await turn(this.ctx, async () => {
      if (db && db === this.db) await schedule(this, false);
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
      this.db ??= open(storage, 'workspace');
      const watch = this.sendWebhook && key.id > 0 && ['Advance', 'Join', 'Reconcile'].some(op => Object.hasOwn(command, op));
      if (watch) await guard(this);
      const reply = this.db.receive(message, creating ? await pushKey() : undefined);
      const ok = Object.hasOwn(JSON.parse(reply), 'Ok');
      if (ok && command.Advance?.closed) {
        for (const controller of this.sending) controller.abort();
      }
      if (watch) await schedule(this, false);
      if (!ok) return reply;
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
