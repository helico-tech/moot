// Server is the only coordinator. Workspace owns subscriptions and the once-only decision.
import { QuietAddresses, push_destination } from './moot_cloudflare.js';

const minute = 60_000;
const paced = (at, now) => at <= now ? now + 100 : at;

export class Pushes {
  running = new Map();
  scans = new Map();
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
    const pending = await storage.getAlarm() ?? Infinity;
    if (at < pending) await storage.setAlarm(at);
    return pending;
  }

  expiry(now) {
    const due = Number(this.server.db.push_expiry() ?? Infinity);
    return paced(due, now);
  }

  // Only release our own prearm. A pending delivery or directory wake wins.
  async finishExpiry(pending) {
    const storage = this.server.ctx.storage;
    try {
      const at = Math.min(pending, this.expiry(this.now()));
      if (at === Infinity) await storage.deleteAlarm();
      else await storage.setAlarm(at);
    } catch { /* leave the guard and preserve the operation's reply */ }
  }

  async plan() {
    const { db, ctx, send } = this.server, storage = ctx.storage;
    const now = this.now();
    const repair = storage.kv.get('repair-alarm');
    // Guard even a failed SQL lookup. Before a remote call, keep the other jobs' earlier deadlines.
    const future = at => at > now ? at : Infinity;
    const guard = Math.min(now + minute, future(repair));
    await storage.setAlarm(guard);
    const expiry = Number(db.push_expiry() ?? Infinity);
    const delivery = this.enabled ? Number(db.push_wake() ?? Infinity) : Infinity;
    // A turn handles only one cleanup workspace. Until schedule confirms the
    // remaining work, keep a short wake even for deadlines already due. SQL
    // still fences a failed workspace behind its own minute-long retry.
    const earlier = Math.min(paced(expiry, now), paced(delivery, now));
    if (earlier < guard) await storage.setAlarm(earlier);
    if (repair == null || repair <= now) {
      // A failed directory repair must not stall unrelated push queues.
      const delay = await db.repair(send).catch(() => minute);
      storage.kv.put('repair-alarm', delay ? now + delay : Infinity);
    }
    // Session cleanup has no transport dependency. A failed visit retains its own
    // recovery deadline; it must not prevent a different Workspace from sending.
    if (expiry <= now) await db.expire_pushes(send, BigInt(now)).catch(() => {});
    if (!this.enabled) {
      await this.schedule(now);
      return [];
    }
    // After eviction there are no live reservations to justify a blocked prefix.
    if (!this.running.size) db.push_released(BigInt(now));
    const visit = db.push_visit(BigInt(now));
    const next = JSON.parse(visit);
    let batch = [];
    if (next) {
      const [key, after] = next;
      if (!after) this.scans.delete(key.id);
      try {
        const page = await this.call(key, { Page: after });
        const running = [...this.running.keys()];
        const selection = JSON.parse(db.push_select(visit, JSON.stringify(page), JSON.stringify(running), BigInt(now)));
        batch = selection.batch;
        // Accumulate dependencies across skipped pages, not across unrelated sends or generations.
        if (selection.blockers.length) {
          const scan = this.scans.get(key.id) ?? { key, blockers: new Map() };
          for (const index of selection.blockers) {
            const out = running[index];
            if (!scan.blockers.has(out)) scan.blockers.set(out, after);
          }
          this.scans.set(key.id, scan);
        }
      } catch { /* visit already set a recovery deadline for this object */ }
    }
    await this.schedule(now);
    await storage.sync();
    for (const attempt of batch) this.running.set(attempt, new AbortController());
    return batch;
  }

  async schedule(now) {
    const { db, ctx } = this.server, storage = ctx.storage;
    const due = this.enabled ? Number(db.push_wake() ?? Infinity) : Infinity;
    const at = Math.min(storage.kv.get('repair-alarm') ?? Infinity, this.expiry(now), paced(due, now));
    if (at === Infinity) await storage.deleteAlarm();
    else await storage.setAlarm(at);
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
        try {
          const workspaces = this.session(attempt) ?? null;
          const looking = server.looking(key, this.now(), target.user).includes(target.user);
          return await this.call(key, { Take: { target, workspaces, looking, site: server.env.MOOT_URL } });
        } catch {
          const now = this.now();
          server.db.push_recover(JSON.stringify(key), BigInt(now));
          await this.schedule(now);
          return null;
        }
      });
      // No await from the last check until the start of transport. No input gate spans it.
      if (!post || controller.signal.aborted || this.session(attempt) == null ||
          server.looking(key, this.now(), target.user).includes(target.user)) return;
      const url = new URL(post.url);
      this.quiet ??= new QuietAddresses();
      if (!push_destination(url.href) || this.quiet.rests(url.href, BigInt(this.now()))) return;
      const request = new Request(url, { method: 'POST', headers: post.headers, body: new Uint8Array(post.body),
        redirect: 'manual', signal: controller.signal });
      status = await deliver(server, request, controller);
      if (!controller.signal.aborted || status === null) this.quiet.note(url.href, status !== null, BigInt(this.now()));
    } catch { /* lost replies never retry a consumed notification */ }
    finally {
      await this.turn(async () => {
        this.running.delete(attempt);
        if (!controller.signal.aborted && (status === 404 || status === 410)) {
          try {
            this.session(attempt); // A newer Server generation can precede Workspace's acknowledgement.
            await this.call(key, { Gone: target.browser });
          } catch { /* stale generation or lost reply */ }
        }
        for (const [id, scan] of this.scans) {
          const after = scan.blockers.get(attempt);
          if (after == null) continue;
          // Revisit the first page this place blocked, not an earlier, unrelated prefix.
          server.db.push_released(BigInt(this.now()), JSON.stringify([scan.key, after]));
          for (const [out, start] of scan.blockers) if (start >= after) scan.blockers.delete(out);
          if (!scan.blockers.size) this.scans.delete(id);
        }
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
