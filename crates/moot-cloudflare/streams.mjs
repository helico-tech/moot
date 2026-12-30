// Server's input gate serializes admission, delivery and revocation. Never accept a subscription
// from a client message. The only persisted position is the one the server has sent on this socket.
import { Presence } from './presence.mjs';

const heartbeat = 15_000;
const version = 2; // each subscription carries the membership it opened with
const maxReaders = 64;

function sameKey(a, b) {
  return a.id === b.id && a.address === b.address && a.stamp === b.stamp && a.generation === b.generation;
}

function put(socket, frame) {
  if (socket.bufferedAmount > 1024 * 1024) {
    socket.close(4408, 'too slow');
    return false;
  }
  socket.send(frame);
  return true;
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
  constructor(ctx, db, send) {
    this.ctx = ctx;
    this.db = db;
    this.send = send;
    this.changed = new Set();
    this.presence = new Presence(db);
  }

  async wakeAt(at) {
    const storage = this.ctx.storage;
    if ((await storage.getAlarm() ?? Infinity) > at) await storage.setAlarm(at);
  }

  // One read-only handoff per batch, even for a whole room. Never leave Server's gate waiting
  // for a stalled reader lookup. A late reply cannot enqueue anything after this turn.
  async read(input, since) {
    let timer;
    try {
      const timeout = new Promise((_, reject) => { timer = setTimeout(reject, 2000); });
      const replies = this.db.stream(this.send, JSON.stringify(input), JSON.stringify(since));
      return JSON.parse(await Promise.race([replies, timeout]));
    } finally { clearTimeout(timer); }
  }

  async open(request, site, workspace, since) {
    const get = name => request.headers.get(name);
    const message = { site, workspace, op: 'events', body: '', authorization: get('authorization'),
      cookie: get('cookie'), origin: get('origin'), fetch_site: get('sec-fetch-site') };
    const [client, socket] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(socket);
    try {
      await this.wakeAt(Date.now() + heartbeat);
      let [page] = await this.read(message, since);
      const readers = this.readers(socket);
      if (page.next && this.full(readers, page.next)) socket.close(4429, 'too many streams');
      else {
        if (page.more) [page] = await this.read([page.next]);
        const opening = { state: { next: page.next } };
        if (page.next) this.presence.snapshot([...readers, opening], null, Date.now(), false);
        this.deliver(socket, page, opening);
        if (page.more) await this.wakeAt(Date.now());
        if (page.next && readers.some(r => r.state.ready && r.list.tag !== r.state.told)) {
          await this.wakeAt(await this.flush(true));
        }
      }
    } catch { restart(socket); }
    return new Response(null, { status: 101, webSocket: client });
  }

  async leave(socket) {
    // The last tab may have closed while its object slept. Recover its word too, for the
    // ten seconds in which a reconnect should not make everyone see it leave.
    const state = attached(socket);
    if (!this.presence.started && (state?.said || state?.spare)) {
      this.presence.snapshot([...this.readers(socket), { state }], null, Date.now(), false);
    }
    const { wake } = this.presence.snapshot(this.readers(socket), null, Date.now(), false);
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
    this.presence.snapshot(readers, { key, user, active: false, revoked: token }, Date.now(), false);
    for (const { socket, state } of closing) {
      socket.serializeAttachment({ ...state, said: undefined, spare: undefined });
      socket.close(4401, state.next.login.Token != null ? 'signed out' : 'deactivated');
    }
  }

  full(readers, next) {
    let count = 0;
    for (const { state: { next: other } } of readers) {
      if (other.user === next.user && sameKey(other.key, next.key) && ++count >= 20) return true;
    }
    return false;
  }

  deliver(socket, { next, close, frames, more }, { state, list }) {
    // No await between the final check and enqueuing the page. A close never grants the right to read.
    for (const frame of frames) if (!put(socket, frame)) return;
    if (close) { socket.close(...close); return; }
    const now = Date.now();
    let ready = state.ready ?? false, due = state.due ?? now, told = state.told;
    if (!more && told !== list.tag) {
      if (!put(socket, list.frame)) return;
      told = list.tag;
    }
    if (!more && (!ready || due <= now || due > now + heartbeat)) {
      if (!put(socket, this.db.ping(BigInt(next.seq)))) return;
      ready = true;
      due = now + heartbeat;
    }
    socket.serializeAttachment({ version, next, ready, due, told, said: state.said, spare: state.spare, pending: more ? now : null });
  }

  // A commit wakes readers, but sends no payload directly. Ask Workspace for only what remains
  // visible since the last page. A lost commit reply is covered by the same check at heartbeat.
  async flush(alarm = false) {
    const all = this.db.take_changes();
    const typing = this.typing, said = this.said;
    this.typing = this.said = undefined;
    if (!all && !alarm && !this.changed.size && !typing && !said) return;
    const to = new Set(typing?.users);
    const waiting = [], now = Date.now();
    const readers = this.readers();
    let { wake: earliest } = this.presence.snapshot(readers, said, now, all);
    for (const reader of readers) {
      const { socket, state, list } = reader;
      const id = String(state.next.key.id);
      // Typing is valid for this turn only. Never hold a frame for a deferred reader:
      // they may no longer be in that channel on the next turn.
      const hears = typing?.id === id && state.ready && to.has(state.next.user);
      if (state.pending == null && (hears || all || list.tag !== state.told || this.changed.has(id) ||
          state.due <= now || state.due > now + heartbeat)) {
        state.pending = Math.min(now, state.due);
        socket.serializeAttachment(state);
      }
      if (state.pending != null) {
        reader.hears = hears;
        waiting.push(reader);
      }
      else earliest = Math.min(earliest, state.due);
    }
    this.changed.clear();
    if (waiting.length) {
      // A deferred reader keeps its old priority across eviction. A reader with another page
      // goes to the back, so neither a hot room nor a long replay can starve the next one.
      waiting.sort((a, b) => a.state.pending - b.state.pending);
      const first = waiting[0].state.next.key;
      const group = waiting.filter(item => sameKey(item.state.next.key, first)).slice(0, maxReaders);
      if (group.length < waiting.length) earliest = now;
      const pages = await this.read(group.map(item => item.state.next)).catch(() => null);
      let withdrew = false;
      for (const [i, { state }] of group.entries()) {
        const close = pages?.[i]?.close;
        if (close && !pages[i].superseded && this.presence.ended(state.next, close[1])) withdrew = true;
      }
      if (withdrew) {
        this.presence.snapshot(readers, null, now, false);
        earliest = now; // tell readers outside this batch too
      }
      for (const [i, { socket, state, hears, list }] of group.entries()) {
        try {
          if (!pages) restart(socket);
          else if (pages[i]) {
            this.deliver(socket, pages[i], { state, list });
            if (hears && !pages[i].more && !pages[i].close && socket.readyState === WebSocket.OPEN) {
              put(socket, typing.frame);
            }
          }
          if (socket.readyState !== WebSocket.OPEN) continue;
          const after = attached(socket);
          if (after) earliest = Math.min(earliest, after.pending ?? after.due);
        } catch { restart(socket); }
      }
    }
    if (!alarm && earliest !== Infinity) await this.wakeAt(earliest);
    return earliest;
  }
}
