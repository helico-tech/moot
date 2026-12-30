// Only this module receives public requests. The two object classes have no fetch method.
import { Pushes } from './push.mjs';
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

// A rejected turn must not reset the object and cancel unrelated requests. No Workspace turn
// calls back into Server. The lock spans the remote handoff, never a SQLite transaction.
export async function turn(ctx, work) {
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
    this.pushes = new Pushes(this, turn);
    // An upgrade can discover subscriptions in an object with no previous alarm.
    const expiry = this.pushes.expiry(this.pushNow());
    if (expiry !== Infinity) ctx.blockConcurrencyWhile(() => this.pushes.arm(expiry));
  }

  pushNow = () => Date.now();
  trackPushes = attempts => {
    for (const attempt of attempts) this.ctx.waitUntil(attempt);
  };

  send = (id, message) => this.env.WORKSPACES.getByName(id).receive(message);

  webhookActive(key) { return this.db.webhook_active(key); }

  async arm() {
    const storage = this.ctx.storage;
    const next = this.pushNow() + minute;
    storage.kv.put('repair-alarm', Math.min(next, storage.kv.get('repair-alarm') ?? Infinity));
    if ((await storage.getAlarm() ?? Infinity) > next) await storage.setAlarm(next);
  }

  request(message) {
    return turn(this.ctx, async () => {
      // Set a durable wakeup *before* reserving, deleting or asking another object to commit.
      const directory = this.db.needs_repair_alarm(message);
      if (directory) await this.arm();
      try { return await this.db.request(message, this.send); }
      finally {
        this.pushes.cancelStale();
        if (directory) {
          // A restore may have made a scan due. Keep the guard if replanning fails.
          try { await this.pushes.arm(this.pushes.expiry(this.pushNow())); } catch { /* prearmed */ }
        }
      }
    });
  }

  async alarm() {
    const batch = await turn(this.ctx, () => this.pushes.plan());
    return this.trackPushes(batch.map(attempt => this.pushes.attempt(attempt)));
  }
}

const hooks = 'webhooks';
const counts = 'webhook-counts';

// One alarm per object. Keep an earlier wake and restore a later one when our work finishes.
async function wake(storage, state, at, now) {
  const current = await storage.getAlarm();
  if (current !== null && current !== state.at) state.other = current;
  if (current === null && state.other <= now) state.other = null;
  state.at = at;
  const next = at === null ? state.other ?? null : Math.min(at, state.other ?? Infinity);
  if (current !== next) {
    if (next === null) await storage.deleteAlarm();
    else await storage.setAlarm(next);
  }
  storage.kv.put(hooks, state);
}

// Arm before the write. A lost reply or an interrupted alarm cannot strand a committed event.
async function guard(workspace, consuming) {
  const storage = workspace.ctx.storage;
  const state = storage.kv.get(hooks) ?? {};
  const now = workspace.webhookNow();
  // Only an alarm can consume an overdue deadline. An ordinary write must leave it due.
  const at = consuming && state.at <= now ? null : state.at;
  await wake(storage, state, Math.min(at ?? Infinity, now + minute), now);
}

function owns(workspace, id) {
  return workspace.ctx.id.toString() === workspace.env.WORKSPACES.idFromName(String(id)).toString();
}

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

async function schedule(workspace, claim, rejected) {
  const storage = workspace.ctx.storage;
  const state = storage.kv.get(hooks) ?? {};
  const now = workspace.webhookNow();
  let next = eventWake(workspace, claim, now);
  // Both expiry and the delivery scan can move cursors. Check ownership before either write.
  if (next === undefined) {
    delete state.schedule;
    await wake(storage, state, null, now);
    return [];
  }
  let claims = [];
  // While another prefix is due, do not claim a delivery from it or search through
  // the rest of the expired backlog for a public event.
  const catchingUp = claim && next !== null && next <= now;
  if (workspace.sendWebhook && !catchingUp) {
    const active = JSON.stringify([...workspace.sending.keys()]);
    const plan = JSON.parse(workspace.db.webhook_plan(state.schedule ?? '', BigInt(now), claim, active, rejected));
    for (const id of plan.cancel) workspace.sending.get(id)?.abort();
    state.schedule = JSON.stringify(plan.schedule);
    if (plan.wake !== null) next = Math.min(next ?? Infinity, plan.wake);
    if (plan.more) next = Math.min(next ?? Infinity, state.at ?? Infinity, now + 100);
    claims = plan.claims;
  }
  // Pace a backlog, but never postpone an earlier wake with each new commit.
  if (next !== null && next <= now) next = Math.min(state.at ?? Infinity, now + 100);
  await wake(storage, state, next, now);
  // No attempt leaves before the cursor, lease and recovery alarm are durable.
  await storage.sync();
  return claims;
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
      const prepared = db.prepare_webhook(saved, JSON.stringify(claim), site, BigInt(workspace.webhookNow()));
      if (prepared && !controller.signal.aborted) {
        const [tag, post] = JSON.parse(prepared);
        const answer = await sendPost(workspace, post, controller);
        const received = workspace.webhookNow();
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
      const now = BigInt(workspace.webhookNow());
      state.schedule = db.finish_webhook(state.schedule, outcome, workspace.env.MOOT_URL, now, workspace.webhookCounts);
      storage.kv.put(hooks, state);
    }
    const rejected = active === false && handoff === workspace.handoff ? JSON.stringify(claim) : undefined;
    await schedule(workspace, false, rejected);
  });
}

export class Workspace extends DurableObject {
  webhookNow = () => Date.now();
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

  async alarm() {
    const claims = await turn(this.ctx, async () => {
      if (!this.db && isEmpty(this.ctx.storage)) return [];
      this.db ??= open(this.ctx.storage, 'workspace');
      await guard(this, true);
      const batch = await schedule(this, true);
      for (const claim of batch) this.sending.set(claim.id, new AbortController());
      return batch;
    });
    // Let the next alarm run while a slow receiver is still waiting. Each outcome rearms
    // independently, and an interrupted attempt still has its durable recovery deadline.
    return this.trackAttempts(claims.map(claim => attempt(this, this.db, claim)));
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
      let armed = false;
      const arm = async () => {
        await guard(this, false);
        armed = true;
      };
      // For a Call or Join only Rust knows when admission succeeded.
      if (key.id > 0 && (creating || command.Push?.Message ||
          ['Advance', 'Reconcile'].some(op => Object.hasOwn(command, op)))) await arm();
      const deleted = id => this.sending.get(Number(id))?.abort();
      const reply = await this.db.receive(message, this.webhookCounts, BigInt(this.webhookNow()), arm, deleted);
      const ok = Object.hasOwn(JSON.parse(reply), 'Ok');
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
      if (armed) {
        // Recovery is already armed. A failed replan must not invite a second mutation.
        try { await schedule(this, false); } catch { /* the alarm replans from committed rows */ }
      }
      if (!ok) return reply;
      // The first upgrade/restore page also discovers existing event history.
      // Do not acknowledge this read until the deadline is durable: a lost or
      // failed reply leaves Server's scan cursor in place for a bounded retry.
      if (bootstrap) await schedule(this, false);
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
