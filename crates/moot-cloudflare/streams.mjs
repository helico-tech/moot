// Server's input gate serializes admission, delivery and revocation. Never accept a subscription
// from a client message. The only persisted position is the one the server has sent on this socket.
import { Presence } from './presence.mjs';

const heartbeat = 15_000;
const version = 2; // each subscription carries the membership it opened with
const maxReaders = 64;
const maxLag = 1024;
const lowWater = 64 * 1024;
const writeTimeout = 10_000;

function sameKey(a, b) {
  return a.id === b.id && a.address === b.address && a.stamp === b.stamp && a.generation === b.generation;
}

// Allow one bounded page above the low-water mark. Never stop partway through it:
// the attachment records a whole page, and workerd drains only after we yield.
function pressure(socket, state, now) {
  const prior = state.drain;
  const bytes = socket.bufferedAmount;
  if (bytes <= lowWater) {
    delete state.drain;
    return;
  }
  if (prior && now >= prior.since && now < prior.retry) return;
  const progress = !prior || now < prior.since || bytes < prior.bytes;
  const since = progress ? now : prior.since;
  const delay = progress ? 100 : Math.min(1000, prior.delay * 2);
  state.drain = { bytes, since, delay, retry: Math.min(now + delay, since + writeTimeout),
    check: prior?.check ?? (state.ready ? state.due : now + heartbeat) };
}

function nextWake(state) {
  if (state.drain && !state.check) return Math.min(state.drain.retry, state.drain.check);
  return state.pending ?? state.due;
}

function restart(socket) {
  try { socket.close(1001, 'restarting'); } catch { /* already closed */ }
}

function attached(socket) {
  try {
    const state = socket.deserializeAttachment();
    if (state?.version === version && state.next && Number.isSafeInteger(state.due)) return state;
  } catch { /* an old attachment is not authority */ }
  restart(socket);
}

export class Streams {
  constructor(ctx, db, sequence) {
    this.ctx = ctx;
    this.db = db;
    this.sequence = sequence;
    this.changed = new Set();
    this.publications = new Map();
    this.presence = new Presence(db);
  }

  now() { return Date.now(); }

  // Count only broadcasts actually reported by this incarnation of Workspace. A lost
  // reply can undercount; neither a wakeup nor the distance to the log tip is evidence.
  publish(key, count) {
    const previous = this.publications.get(key.id);
    if (previous && sameKey(previous.key, key)) previous.count += count;
    else this.publications.set(key.id, { key, count });
  }

  // One alarm for access expiry, directory repair, push work and all readers. Only a completed alarm turn can
  // remove the fallback. Preserve an earlier wake even on a manual or interrupted turn.
  wakeAt(at, { arm, armAccess, access, alarm, force, finish, push, cleanup, cleaned } = {}) {
    return this.ctx.storage.transaction(async tx => {
      const current = await tx.getAlarm();
      const saved = await tx.get('repairAt');
      const pushed = await tx.get('pushAt');
      const previousCleanup = await tx.get('cleanupAt');
      const previous = await tx.get('accessAt');
      // Preserve an untracked wake, not a second copy of a tracked deadline as a
      // heartbeat. An early alarm can run while cleanup is still in the future.
      const tracked = [saved, pushed, previousCleanup, previous].includes(current);
      const earlier = current != null && !tracked && (alarm === undefined || current > alarm) ? current : Infinity;
      const savedLive = await tx.get('liveAt');
      let live = savedLive ?? Infinity;
      if (alarm !== undefined && live <= alarm) live = Infinity;
      if (cleanup === undefined && alarm === undefined && arm === undefined && armAccess === undefined && (access === undefined || finish !== undefined)) {
        live = Math.min(live, at);
      }
      if (live !== (savedLive ?? Infinity)) {
        if (live === Infinity) await tx.delete('liveAt');
        else await tx.put('liveAt', live);
      }
      let pending = push ?? pushed ?? Infinity;
      if (alarm !== undefined && pending <= alarm) pending = Infinity;
      if (pending !== (pushed ?? Infinity)) {
        if (pending === Infinity) await tx.delete('pushAt');
        else await tx.put('pushAt', pending);
      }
      let local = previousCleanup ?? null;
      if (cleanup !== undefined) local = Math.min(local ?? Infinity, cleanup);
      const accessDue = alarm !== undefined && (force || previous === undefined || (previous !== null && previous <= alarm));
      let expiry = previous;
      if (armAccess !== undefined) expiry = Math.min(armAccess, expiry ?? Infinity);
      if (accessDue) expiry = alarm + 60_000;
      if (access !== undefined) expiry = access;
      // Before sockets were added an existing alarm had no separate directory marker.
      const due = alarm !== undefined && (force || saved === undefined || (saved !== null && saved <= alarm));
      // Capture the pre-stream alarm before a new arm or heartbeat can displace it.
      // A fresh object with no such alarm records null, not its first heartbeat.
      let repair = saved === undefined ? current : saved;
      if (arm !== undefined) repair = Math.min(arm, repair ?? Infinity);
      if (due) repair = alarm + 60_000;
      const clean = alarm !== undefined && (due || (local !== null && local <= alarm));
      if (clean) local = alarm + 60_000;
      if (cleaned !== undefined) local = cleaned;
      if (finish !== undefined) repair = finish;
      const next = Math.min(at, live, pending, local ?? Infinity, repair ?? Infinity, expiry ?? Infinity,
        finish === undefined && access === undefined ? earlier : Infinity);
      if (next !== (current ?? Infinity)) {
        if (next === Infinity) await tx.deleteAlarm();
        else await tx.setAlarm(next);
      }
      if (repair !== saved) await tx.put('repairAt', repair);
      if (local !== (previousCleanup ?? null)) await tx.put('cleanupAt', local);
      if (expiry !== previous) await tx.put('accessAt', expiry);
      return { earlier, repair, due, clean, cleanup: local, previous, accessDue, access: expiry };
    });
  }

  // Only the underlying handoff can time out. Rust always finishes inside this turn.
  async read(input, since, send) {
    return JSON.parse(await this.db.stream(send, JSON.stringify(input), JSON.stringify(since)));
  }

  async open(request, site, workspace, since) {
    const get = name => request.headers.get(name);
    const message = { site, workspace, op: 'events', address: get('x-moot-address'), authorization: get('authorization'),
      cookie: get('cookie'), origin: get('origin'), fetch_site: get('sec-fetch-site') };
    // Refuse a foreign site or a spent address allowance before accepting a socket.
    const send = this.sequence();
    const first = await this.read(message, since, send).catch(() => [{ close: [1001, 'restarting'], frames: [] }]);
    if (!Array.isArray(first)) return first;
    let [page] = first;
    const readers = this.readers();
    // The entry closes what is refused. A socket that never sleeps ends its connection with the close.
    if (!page.next) return { close: page.close };
    if (this.full(readers, page.next)) return { close: [4429, 'too many streams'] };
    const [client, socket] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(socket);
    try {
      await this.wakeAt(this.now() + heartbeat);
      const { next } = page;
      if (page.more) [page] = await this.read([next], undefined, send);
      const opening = { state: { next: page.next ?? next } };
      if (page.next) this.presence.snapshot([...readers, opening], null, this.now(), false);
      const sent = this.deliver(socket, page, opening);
      if (sent && (page.more || sent.drain)) await this.wakeAt(nextWake(sent));
      if (page.next && readers.some(r => r.state.ready && r.list.tag !== r.state.told)) {
        await this.wakeAt(await this.flush(true));
      }
    } catch { restart(socket); }
    return new Response(null, { status: 101, webSocket: client });
  }

  async leave(socket) {
    // The last tab may have closed while its object slept. Recover its word too, for the
    // ten seconds in which a reconnect should not make everyone see it leave.
    const state = attached(socket);
    if (!this.presence.started && (state?.said || state?.spare)) {
      this.presence.snapshot([...this.readers(socket), { state }], null, this.now(), false);
    }
    const { wake } = this.presence.snapshot(this.readers(socket), null, this.now(), false);
    if (wake !== Infinity) await this.wakeAt(wake);
  }

  readers(except) {
    const readers = [];
    for (const socket of this.ctx.getWebSockets()) {
      if (socket === except || socket.readyState !== WebSocket.OPEN) continue;
      const state = attached(socket);
      if (state) readers.push({ socket, state });
    }
    return readers;
  }

  // workerd sends the close frame at once, but keeps the connection under a hibernating socket until it
  // collects the closed one. A browser waits for that end before it tells the page: 2 s in Chromium, longer in
  // WebKit on Linux. So a page hears `reset` first. Its client.boot then says at once what has ended.
  end(socket, next, ...close) {
    if (close[0] === 4401 && next.login.Session) socket.send(this.db.reset());
    socket.close(...close);
  }

  // Scrub every copy before clearing the durable interruption marker. Do not rely on a
  // delivery batch: the user may have no socket, or a socket still waiting to resume.
  withdraw(key, { user, token, epoch }, ended) {
    this.changed.add(String(key.id));
    const readers = [], closing = [];
    for (const socket of this.ctx.getWebSockets()) {
      const state = attached(socket);
      if (!state) continue;
      const { next } = state;
      const here = sameKey(next.key, key);
      const own = here && next.user === user;
      if (socket.readyState !== WebSocket.OPEN) {
        // A pending close event can restore a word during the reconnect grace period.
        if (!here) continue;
        const said = own && (token == null || state.said?.token === token) ? undefined : state.said;
        const spare = state.spare && JSON.parse(state.spare).filter(word => word[0] !== user ||
          (token != null && word[3] !== token));
        const saved = spare?.length ? JSON.stringify(spare) : undefined;
        if (state.said !== said || state.spare !== saved) socket.serializeAttachment({ ...state, said, spare: saved });
      } else if (ended && own && (token != null ? next.login.Token === token :
          epoch == null || next.membership.epoch <= epoch)) {
        // Rescue other people's spare words before retiring this reader. It must not
        // count towards a later membership's presence, stream limit or storage.
        if (!this.presence.started) this.presence.restore(state);
        closing.push({ socket, state });
      } else readers.push({ socket, state });
    }
    this.presence.snapshot(readers, { key, user, active: false, revoked: token }, this.now(), false);
    for (const { socket, state } of closing) {
      socket.serializeAttachment({ ...state, said: undefined, spare: undefined });
      this.end(socket, state.next, 4401, token == null ? 'deactivated' : 'signed out');
    }
  }

  full(readers, next) {
    let count = 0;
    for (const { state: { next: other } } of readers) {
      if (other.user === next.user && sameKey(other.key, next.key) && ++count >= 20) return true;
    }
    return false;
  }

  deliver(socket, { next, close, frames, more }, { state, list }, typing) {
    // No await between the final check and enqueuing the page. A close never grants the right to read.
    for (const frame of frames) socket.send(frame);
    if (close) { this.end(socket, state.next, ...close); return; }
    const now = this.now();
    let ready = state.ready ?? false, due = state.due ?? now, told = state.told;
    if (!more && told !== list.tag) {
      socket.send(list.frame);
      told = list.tag;
    }
    if (!more && (!ready || due <= now || due > now + heartbeat)) {
      socket.send(this.db.ping(BigInt(next.seq)));
      ready = true;
      due = now + heartbeat;
    }
    if (!more && typing) socket.send(typing);
    // Every non-final page advances. Conservatively forget lag on progress, even if
    // some of the publications were beyond this page. Never accumulate it over a replay.
    const sent = { version, next, ready, due, told, said: state.said, spare: state.spare, pending: more ? now : null };
    if (more && state.observed) sent.observed = state.observed;
    pressure(socket, sent, now);
    socket.serializeAttachment(sent);
    return sent;
  }

  // A stalled socket keeps its cursor and its place, not a page or typing frame.
  // Recheck access immediately on invalidation, periodically and before any slow close.
  pending(reader, now, all, typing, to) {
    const { socket, state, list } = reader, { key } = state.next;
    const publication = this.publications.get(key.id);
    const count = publication && sameKey(key, publication.key) ? publication.count : 0;
    const typed = typing && sameKey(key, typing.key);
    reader.hears = typed && state.ready && to.has(state.next.user);
    const check = all || this.changed.has(String(key.id));
    const due = state.due <= now || state.due > now + heartbeat;
    const idle = state.pending == null;
    if (idle && (reader.hears || check || count || list.tag !== state.told || due)) {
      state.pending = Math.min(now, state.due);
    }
    if (state.pending == null && !state.drain) return false;
    pressure(socket, state, now);
    const drain = state.drain;
    // Typing for others counts while blocked but leaves no page to clear it. On drain,
    // retire it before counting any new work, never while an older page is still pending.
    if (idle && !drain) delete state.lag;
    // Suppress repeated observations of the same undelivered presence list.
    const presence = state.ready && (state.observed ?? state.told) !== list.tag;
    if (presence) state.observed = list.tag;
    const added = count + (typed ? 1 : 0) + (presence ? 1 : 0);
    if (added && (drain || state.pending != null)) state.lag = Math.min(maxLag + 1, (state.lag ?? 0) + added);
    reader.lagged = state.lag > maxLag;
    reader.timedOut = drain && now - drain.since >= writeTimeout;
    if (reader.lagged || reader.timedOut || (drain && (check || drain.check <= now))) {
      state.check = true;
      state.pending ??= now;
    }
    socket.serializeAttachment(state);
    return state.check || (state.pending != null && !drain);
  }

  // A commit wakes readers, but sends no payload directly. Ask Workspace for only what remains
  // visible since the last page. A lost commit reply is covered by the same check at heartbeat.
  async flush(alarm = false) {
    const [, all] = this.db.take_changes();
    const typing = this.typing, said = this.said;
    this.typing = this.said = undefined;
    if (!all && !alarm && !this.changed.size && !this.publications.size && !typing && !said) return;
    const to = new Set(typing?.users);
    const waiting = [], now = this.now();
    const readers = this.readers();
    let { wake: earliest } = this.presence.snapshot(readers, said, now, all);
    for (const reader of readers) {
      if (this.pending(reader, now, all, typing, to)) waiting.push(reader);
      else earliest = Math.min(earliest, nextWake(reader.state));
    }
    this.changed.clear();
    this.publications.clear();
    if (waiting.length) {
      // A deferred reader keeps its old priority across eviction. A reader with another page
      // goes to the back, so neither a hot room nor a long replay can starve the next one.
      waiting.sort((a, b) => a.state.pending - b.state.pending);
      const first = waiting[0].state.next.key;
      const group = waiting.filter(item => sameKey(item.state.next.key, first)).slice(0, maxReaders);
      if (group.length < waiting.length) earliest = now;
      const requests = group.map(({ state }) => state.check ? { ...state.next, check: true } : state.next);
      const pages = await this.read(requests, undefined, this.sequence()).catch(() => null);
      let withdrew = false;
      for (const [i, { state }] of group.entries()) {
        const close = pages?.[i]?.close;
        if (close && !pages[i].superseded && this.presence.ended(state.next, close[1])) withdrew = true;
      }
      if (withdrew) {
        this.presence.snapshot(readers, null, now, false);
        earliest = now; // tell readers outside this batch too
      }
      for (const [i, reader] of group.entries()) {
        const { socket, state } = reader;
        try {
          const page = pages?.[i];
          if (!pages) restart(socket);
          else if (page) {
            if (page.close || !state.check) this.deliver(socket, page, reader, reader.hears && typing.frame);
            else if (reader.lagged) socket.close(4408, 'too slow');
            // No abrupt abort on a hibernating WebSocket. Use the existing retryable interruption.
            else if (reader.timedOut) restart(socket);
            else {
              delete state.check;
              if (state.drain) state.drain.check = now + heartbeat;
              socket.serializeAttachment(state);
            }
          }
          if (socket.readyState !== WebSocket.OPEN) continue;
          const after = attached(socket);
          if (after) earliest = Math.min(earliest, nextWake(after));
        } catch { restart(socket); }
      }
    }
    if (!alarm && earliest !== Infinity) await this.wakeAt(earliest);
    return earliest;
  }
}
