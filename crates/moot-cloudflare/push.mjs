// Server is the only coordinator. Workspace owns subscriptions and the once-only decision.
import { QuietAddresses, push_destination } from './moot_cloudflare.js';

const minute = 60_000;

export class Pushes {
  running = new Map();
  constructor(server, turn) {
    this.server = server;
    this.turn = work => turn(server.ctx, work);
  }

  // Neither binding is supplied by the deployed Worker yet.
  get enabled() { return !!(this.server.sendPush && this.server.looking); }
  now() { return this.server.pushNow(); }

  async call(key, push) {
    const reply = JSON.parse(await this.server.send(String(key.id), JSON.stringify([key, { Push: push }])));
    if (!Object.hasOwn(reply, 'Ok')) throw Error('Workspace unavailable');
    return reply.Ok;
  }

  // The message caller holds Server's gate. Capture active users before handing over the
  // write; the last read must not revive anybody skipped in the original transaction.
  async before(address) {
    if (!this.enabled) throw Error('Notifications unavailable');
    const now = this.now(), { db, ctx } = this.server;
    await this.arm(now + 100);
    const key = JSON.parse(db.push_mark(address, BigInt(now)));
    await ctx.storage.sync();
    return { key, looking: this.server.looking(key, this.now()) };
  }

  // Share one physical alarm without polling the directory for every page of pushes.
  async arm(at) {
    const storage = this.server.ctx.storage;
    if (at < (await storage.getAlarm() ?? Infinity)) await storage.setAlarm(at);
  }

  async plan() {
    const { db, ctx, send } = this.server, storage = ctx.storage;
    const now = this.now();
    const repair = storage.kv.get('repair-alarm');
    // Guard both the page RPC and any concurrent directory repair before consuming this alarm.
    await storage.setAlarm(now + minute);
    let other = repair;
    if (repair == null || repair <= now) {
      // A failed directory repair must not stall unrelated push queues.
      const delay = await db.repair(send).catch(() => minute);
      other = delay ? now + delay : Infinity;
      storage.kv.put('repair-alarm', other);
    }
    const visit = db.push_visit(BigInt(now));
    const next = JSON.parse(visit);
    let batch = [];
    if (next) {
      const [key, after] = next;
      try {
        const page = await this.call(key, { Page: after });
        batch = JSON.parse(db.push_select(visit, JSON.stringify(page), JSON.stringify([...this.running.keys()]), BigInt(now)));
      } catch { /* visit already set a recovery deadline for this object */ }
    }
    const due = Number(db.push_wake() ?? Infinity);
    const at = Math.min(other, Math.max(now + 100, due));
    if (at === Infinity) await storage.deleteAlarm();
    else await storage.setAlarm(at);
    await storage.sync();
    for (const attempt of batch) this.running.set(attempt, new AbortController());
    return batch;
  }

  session(attempt) {
    return this.server.db.push_session(JSON.stringify(attempt), BigInt(this.now()));
  }

  cancelStale() {
    for (const [attempt, controller] of this.running) {
      try { if (this.session(attempt) != null) continue; } catch { /* closed or replaced */ }
      controller.abort();
    }
  }

  async attempt(attempt) {
    const { key, target } = attempt, server = this.server;
    const controller = this.running.get(attempt);
    let status;
    try {
      const post = await this.turn(async () => {
        const workspaces = this.session(attempt) ?? null;
        const looking = server.looking(key, this.now()).includes(target.user);
        return this.call(key, { Take: { target, workspaces, looking, site: server.env.MOOT_URL } });
      });
      // No await from the last check until the start of transport. No input gate spans it.
      if (!post || controller.signal.aborted || this.session(attempt) == null ||
          server.looking(key, this.now()).includes(target.user)) return;
      const url = new URL(post.url);
      this.quiet ??= new QuietAddresses();
      if (!push_destination(url.href) || this.quiet.rests(url.href, BigInt(this.now()))) return;
      const request = new Request(url, { method: 'POST', headers: post.headers, body: new Uint8Array(post.body),
        redirect: 'manual', signal: controller.signal });
      status = await deliver(server, request, controller);
      if (!controller.signal.aborted || status === null) this.quiet.note(url.href, status !== null, BigInt(this.now()));
    } catch { /* lost replies never retry a consumed notification */ }
    finally {
      this.running.delete(attempt);
      await this.turn(async () => {
        if (!controller.signal.aborted && (status === 404 || status === 410)) {
          try {
            this.session(attempt); // A newer Server generation can precede Workspace's acknowledgement.
            await this.call(key, { Gone: target.browser });
          } catch { /* stale generation or lost reply */ }
        }
        server.db.push_released(BigInt(this.now()));
        const due = server.db.push_wake();
        if (due != null) await this.arm(Number(due));
      });
    }
  }
}

async function deliver(server, request, controller) {
  let timer;
  try {
    const expired = new Promise(resolve => {
      timer = setTimeout(() => { resolve(null); controller.abort(); }, 10_000);
    });
    return await Promise.race([server.sendPush(request), expired]);
  } catch {
    // As on native, only timeouts count as silence.
    return undefined;
  } finally { clearTimeout(timer); }
}
