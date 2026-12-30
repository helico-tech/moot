// Only this module receives public requests. Server accepts WebSocket upgrades through its private binding.
import { DurableObject } from 'cloudflare:workers';
import { empty as isEmpty, open } from './storage.mjs';
import { Streams } from './streams.mjs';
import { initSync } from './moot_cloudflare.js';
import wasm from './moot_cloudflare_bg.wasm';
initSync({ module: wasm });

const minute = 60_000;
const limit = 256 * 1024;
function answer(status, body) {
  const headers = { 'cache-control': 'no-store', 'content-type': 'application/json' };
  const retry = status >= 400 ? JSON.parse(body).error?.retry_after : null;
  if (retry != null) headers['retry-after'] = String(retry);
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
    if (match?.[1] && match[2] === 'events' && request.method === 'GET') {
      if (request.headers.get('upgrade')?.toLowerCase() !== 'websocket') {
        return failure(400, 'invalid', 'Open this address as a WebSocket.');
      }
      const get = name => request.headers.get(name);
      if (!/^bearer(?: |$)/i.test(get('authorization') ?? '') && get('cookie') &&
          (get('origin') !== env.MOOT_URL || (get('sec-fetch-site') && get('sec-fetch-site') !== 'same-origin'))) {
        return failure(403, 'forbidden', 'This request came from another site.');
      }
      // Do not forward identity, lookup or routing headers supplied by the caller.
      const headers = new Headers({ upgrade: 'websocket' });
      for (const key of ['authorization', 'cookie', 'origin', 'sec-fetch-site']) {
        if (get(key) !== null) headers.set(key, get(key));
      }
      return env.SERVER.getByName('server').fetch(url.href, { headers });
    }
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

// Share the budget across all handoffs in one repair turn. Start each timer under
// the current gate. Only the raw remote call may outlive that gate, never its caller.
const repairBudget = 2000;
async function repairReply(deadline, call) {
  const left = deadline - Date.now();
  if (left <= 0 || left > repairBudget) throw new Error('Repair interrupted');
  let timer;
  try {
    const timeout = new Promise((_, reject) => { timer = setTimeout(reject, left); });
    const reply = await Promise.race([call(), timeout]);
    if (Date.now() >= deadline) throw new Error('Repair interrupted');
    return reply;
  } finally { clearTimeout(timer); }
}

export class Server extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.db = open(ctx.storage, 'server');
    this.streams = new Streams(ctx, this.db, this.send);
    // Only one deactivation or token revocation can be in flight under Server's gate. On a cold start,
    // resolve it before any reader, push check or new declaration can restore a word.
    this.departure = ctx.storage.kv.get('departure');
    if (this.departure) ctx.blockConcurrencyWhile(() => this.recoverDeparture());
  }

  async recoverDeparture() {
    const source = this.departure;
    const phase = await this.db.probe_departure(source, this.send);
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

  handoff = (id, message) => this.env.WORKSPACES.getByName(id).receive(message);

  send = async (id, message, deadline) => {
    try {
      const result = deadline === undefined ? await this.handoff(id, message) :
        await repairReply(deadline, () => this.handoff(id, message));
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
    if (!match || url.origin !== this.env.MOOT_URL || request.headers.get('upgrade')?.toLowerCase() !== 'websocket') {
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

  async arm() {
    const storage = this.ctx.storage;
    const next = Date.now() + minute;
    if ((await storage.get('repairAt') ?? Infinity) > next) await storage.put('repairAt', next);
    await this.streams.wakeAt(next);
  }

  request(message) {
    return turn(this.ctx, async () => {
      // Set a durable wakeup *before* reserving, deleting or asking another object to commit.
      if (this.db.needs_repair_alarm(message)) await this.arm();
      const active = room => {
        const snapshot = this.streams.presence.snapshot(this.streams.readers(), null, Date.now(), true);
        return JSON.stringify(snapshot.active(JSON.parse(room)));
      };
      if (this.departure) await this.recoverDeparture();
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
      try { return await this.db.request(message, this.send, active, withdraw); }
      finally {
        if (this.departure) await this.recoverDeparture();
        await this.streams.flush();
      }
    });
  }

  repair = () => {
    const deadline = Date.now() + repairBudget;
    return this.db.repair((id, message) => this.send(id, message, deadline), deadline);
  };

  alarm() {
    return turn(this.ctx, async () => {
      const storage = this.ctx.storage;
      const now = Date.now();
      const scheduled = await storage.getAlarm();
      const earlier = scheduled > now ? scheduled : Infinity;
      // Even if interrupted mid-batch, a hibernated reader gets another turn. Keep this
      // fallback until *both* schedules are known. A null repair deadline means idle.
      await storage.setAlarm(Math.min(earlier, now + 5000));
      let repair = await storage.get('repairAt');
      // No repairAt on a pre-socket installation: preserve its scheduled repair.
      if (repair === undefined || (repair !== null && repair <= now)) {
        // A missing object or another page of R2 cleanup must not starve healthy sockets.
        // Record the retry first in case this object is interrupted during the remote call.
        repair = now + minute;
        await storage.put('repairAt', repair);
        const delay = await this.repair().catch(() => minute);
        const next = delay ? now + delay : null;
        if (next !== repair) await storage.put('repairAt', next);
        repair = next;
      }
      const next = Math.min(earlier, repair ?? Infinity, await this.streams.flush(true));
      if (next === Infinity) await storage.deleteAlarm();
      else await storage.setAlarm(next);
    });
  }
}

async function pushKey() {
  const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const { d } = await crypto.subtle.exportKey('jwk', pair.privateKey);
  return Uint8Array.from(atob(d.replaceAll('-', '+').replaceAll('_', '/')), c => c.charCodeAt(0));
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

// Keep an earlier wake and give a displaced later one back. Only an alarm can consume a deadline.
function wake(storage, now, deadline, consuming = false) {
  // The replacement alarm and the deadline it displaced must survive or roll back together.
  return storage.transaction(async tx => {
    const current = await tx.getAlarm();
    const saved = await tx.get('deadlines');
    const state = { ...saved };
    if (current !== null && current !== state.membership) state.other = current;
    if (consuming && state.other <= now) delete state.other;
    const previous = consuming && state.membership <= now ? null : state.membership;
    state.membership = deadline(previous);
    const next = Math.min(state.membership ?? Infinity, state.other ?? Infinity);
    if (next !== (current ?? Infinity)) {
      if (next === Infinity) await tx.deleteAlarm();
      else await tx.setAlarm(next);
    }
    if (state.membership == null && state.other == null) {
      if (saved) await tx.delete('deadlines');
    } else if (saved?.membership !== state.membership || saved?.other !== state.other) {
      await tx.put('deadlines', state);
    }
  });
}

function guardMembership(storage, now, consuming = false) {
  return wake(storage, now, prior => Math.min(prior ?? Infinity, now + minute), consuming);
}

async function scheduleMembership(workspace, cleanup) {
  const now = workspace.membershipNow();
  const at = membershipExpiry(workspace, now, cleanup);
  await wake(workspace.ctx.storage, now, prior => {
    if (at === null || at > now) return at;
    // Pace the backlog, without postponing a due batch on a new write.
    return Math.min(prior ?? Infinity, now + 1000);
  });
  workspace.membershipPlanned = true;
}

export class Workspace extends DurableObject {
  membershipNow = () => Date.now();

  alarm() {
    return turn(this.ctx, async () => {
      const storage = this.ctx.storage;
      if (!this.db && isEmpty(storage)) return;
      await guardMembership(storage, this.membershipNow(), true);
      this.db ??= open(storage, 'workspace');
      await scheduleMembership(this, true);
    });
  }

  tokenCalls = (user, value) => {
    const kv = this.ctx.storage.kv;
    const key = `token-calls:${user}`;
    if (value === undefined) return kv.get(key);
    if (value === '') kv.delete(key);
    else kv.put(key, value);
  };

  receive(message) {
    return turn(this.ctx, async () => {
      const [key, command] = JSON.parse(message);
      if (!owns(this, key.id)) throw new Error('Wrong object');
      const storage = this.ctx.storage;
      const creating = Object.hasOwn(command, 'Initialize');
      const forgetting = command === 'Forget';
      // A lookup, restore or purge must not create a missing database.
      const empty = !this.db && isEmpty(storage);
      if (empty && !creating && key.id !== 0) {
        // Forget is issued only after the directory recorded successful removal of all files.
        if (forgetting) return { reply: JSON.stringify({ Ok: null }) };
        if (command === 'Probe') return { reply: JSON.stringify({ Ok: false }) };
        throw new Error('Missing workspace');
      }
      // Only a private, confirmed write can bring a deadline forward, never a public Call.
      const member = command.Directory?.pending.change.Member;
      const changing = key.id !== 0 && (command.Advance || command.Commit?.op === 'token.revoke' ||
        command.Commit?.op === 'invite.revoke' || (member?.active && !member.returning && member.account));
      if (changing) await guardMembership(storage, this.membershipNow());
      this.db ??= open(storage, 'workspace');
      let reply, signal, count, check;
      try { [reply, signal] = this.db.receive(message, creating ? await pushKey() : undefined, this.tokenCalls); }
      finally { [count, check] = this.db.take_changes(); }
      const recheck = check || Object.hasOwn(command, 'Advance');
      const result = JSON.parse(reply);
      const ok = Object.hasOwn(result, 'Ok');
      // A successful lookup can still refuse every reader in a Listen batch.
      const admitted = ok && (!command.Listen || result.Ok.some(answer => answer?.Admitted));
      // A pre-upgrade workspace may have rows but no alarm. A failed discovery must
      // neither change the answer nor suppress another attempt on the cached database.
      if (changing || (!this.membershipPlanned && admitted && key.id !== 0 && !forgetting)) {
        try { await scheduleMembership(this, false); }
        catch {
          this.membershipPlanned = false;
          if (!changing) {
            try { await guardMembership(storage, this.membershipNow()); }
            catch { /* Retry discovery on the next admitted turn. */ }
          }
        }
      }
      if (!ok) return { reply, recheck, count, key };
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
        this.membershipPlanned = false;
      }
      return { reply, recheck, count, key: count || signal ? key : undefined, signal };
    });
  }
}
