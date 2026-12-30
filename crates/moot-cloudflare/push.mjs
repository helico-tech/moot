// Server is the only coordinator. Workspace owns subscriptions and the once-only decision.
import { QuietAddresses, push_destination } from './moot_cloudflare.js';

const paced = (at, now) => at <= now ? now + 100 : at;

export class Pushes {
  running = new Map();
  scans = new Map();
  constructor(server, turn) {
    this.server = server;
    this.turn = work => turn(server.ctx, work);
  }

  // Fixtures start without a sender and may install a synthetic receiver.
  get enabled() { return !!(this.server.sendPush && this.server.looking); }
  now() { return this.server.pushNow(); }

  async call(key, push) {
    const reply = JSON.parse(await this.server.sequence()(String(key.id), JSON.stringify([key, { Push: push }])));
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
    // A temporary access or repair guard may be released in this same turn.
    const pending = await storage.get('pushAt') ?? Infinity;
    if (at < pending) await this.server.streams.wakeAt(Infinity, { push: at });
    return pending;
  }

  expiry(now) {
    const due = Number(this.server.db.push_expiry() ?? Infinity);
    return paced(due, now);
  }

  // Only release our own prearm. A pending delivery or directory wake wins.
  async finishExpiry(pending) {
    try {
      await this.server.streams.wakeAt(Infinity, { push: Math.min(pending, this.expiry(this.now())) });
    } catch { /* leave the guard and preserve the operation's reply */ }
  }

  async guard(now) {
    const expiry = Number(this.server.db.push_expiry() ?? Infinity);
    const delivery = this.enabled ? Number(this.server.db.push_wake() ?? Infinity) : Infinity;
    await this.arm(paced(Math.min(expiry, delivery), now));
    return expiry <= now;
  }

  async plan(expire) {
    const { db } = this.server;
    const now = this.now();
    // Session cleanup has no transport dependency. A failed visit retains its own
    // recovery deadline; it must not prevent a different Workspace from sending.
    if (expire) await db.expire_pushes(this.server.sequence(), BigInt(now)).catch(() => {});
    if (!this.enabled) return [];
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
    return batch;
  }

  async schedule(now) {
    const due = this.enabled ? Number(this.server.db.push_wake() ?? Infinity) : Infinity;
    return Math.min(this.expiry(now), paced(due, now));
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
    let status, observation, result;
    try {
      const post = await this.turn(async () => {
        try {
          const workspaces = this.session(attempt) ?? null;
          const looking = server.looking(key, this.now(), target.user).includes(target.user);
          return await this.call(key, { Take: { target, workspaces, looking, site: server.site } });
        } catch {
          const now = this.now();
          server.db.push_recover(JSON.stringify(key), BigInt(now));
          await server.streams.wakeAt(Infinity, { push: await this.schedule(now) });
          return null;
        }
      });
      // No await from the last check until the start of transport. No input gate spans it.
      if (!post || controller.signal.aborted || this.session(attempt) == null ||
          server.looking(key, this.now(), target.user).includes(target.user)) return;
      const url = new URL(post.url);
      this.quiet ??= new QuietAddresses();
      if (!push_destination(url.href)) return;
      try {
        const bindings = server.diagnosticBindings();
        if (bindings) observation = server.db.push_receipt(url.href, bindings.env, bindings.sink);
      } catch { /* No diagnostic can refuse a delivery. */ }
      if (this.quiet.rests(url.href, BigInt(this.now()))) {
        result = 'resting';
        return;
      }
      const request = new Request(url, { method: 'POST', headers: post.headers, body: new Uint8Array(post.body),
        redirect: 'manual', signal: controller.signal });
      status = await deliver(server, request, controller);
      if (!controller.signal.aborted || status === null) {
        const silent = this.quiet.note(url.href, status !== null, BigInt(this.now()));
        if (status === null) result = silent ? 'silent' : 'timeout';
        else result = status >= 200 && status <= 299 ? 'sent' : 'failed';
      }
    } catch { /* lost replies never retry a consumed notification */ }
    finally {
      await this.turn(async () => {
        this.running.delete(attempt);
        if (!controller.signal.aborted && (status === 404 || status === 410)) {
          try {
            this.session(attempt); // A newer Server generation can precede Workspace's acknowledgement.
            result = await this.call(key, { Gone: target.browser }) ? 'gone' : undefined;
          } catch { /* stale generation or lost reply */ }
        }
        if (observation) {
          try {
            if (result) {
              if (['failed', 'silent', 'timeout'].includes(result)) await server.armCleanup();
              const kv = server.ctx.storage.kv;
              const totals = observation.finish(server.db, JSON.stringify(key), result, status, kv.get('push-totals'), BigInt(this.now()));
              if (totals) kv.put('push-totals', totals);
            }
          } catch { /* A lost observation never repeats a post. */ }
          finally { observation.free(); }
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
