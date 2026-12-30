// Keep only the last word per person, not a presence table or history. During hibernation
// the word lives with the stream. Without any open sockets a restart forgets presence.
const activeFor = 10 * 60_000;
const lookingFor = 2 * 60_000;
const leaveAfter = 10_000;
const room = key => `${key.id}:${key.stamp}:${key.generation}:${key.address}`;

export class Presence {
  constructor(db) {
    this.db = db;
    this.rooms = new Map();
  }

  say({ key, user, session, token, active }, at, left) {
    const id = room(key);
    let users = this.rooms.get(id);
    if (!active) { users?.delete(user); return; }
    if (!users) this.rooms.set(id, users = new Map());
    users.set(user, { at, session, token, left: left === undefined ? users.get(user)?.left : left });
  }

  ended({ key, user, login }, reason) {
    const users = this.rooms.get(room(key));
    const word = users?.get(user);
    if (!word) return false;
    if (reason === 'deactivated' || (reason === 'signed out' &&
        (word.token === login.Token || word.session === login.Session?.id))) return users.delete(user);
    return false;
  }

  restore({ next: { key, user }, said, spare }) {
    // An active client can speak before connecting, or reconnect while its dot stays on.
    // Carry those words on other live streams of the same workspace only.
    if (spare) {
      for (const [user, at, session, token, left] of JSON.parse(spare)) {
        this.say({ key, user, session, token, active: true }, at, left || undefined);
      }
    }
    // A direct word had an open socket. If it is retiring on this wake, start grace now.
    if (said) this.say({ key, user, ...said, active: true }, said.at, null);
  }

  // A push is suppressed by the last word, even if its client has no stream. This is
  // shorter than the presence dot and independent of the reconnect grace period.
  looking(key, now, only) {
    const users = this.rooms.get(room(key));
    if (!users) return [];
    const candidates = only == null ? users : [[only, users.get(only)]];
    const recent = new Map();
    for (const [user, word] of candidates) {
      if (word && now >= word.at && now - word.at < lookingFor) recent.set(user, word);
    }
    const sessions = this.sessions([recent]);
    const looking = [];
    for (const [user, word] of recent) {
      if (!word.session || sessions.has(word.session)) looking.push(user);
    }
    return looking;
  }

  sessions(rooms = this.rooms.values()) {
    const ids = new Set();
    for (const users of rooms) {
      for (const { session } of users.values()) if (session) ids.add(session);
    }
    return new Set(ids.size ? JSON.parse(this.db.here(JSON.stringify([...ids]))) : []);
  }

  // Compare each reader's last list, not the last one broadcast. A reader may still be
  // replaying when the others hear a change. Only the marker has to fit in its attachment.
  snapshot(readers, change, now, check) {
    const open = new Map();
    for (const { state } of readers) {
      const id = room(state.next.key);
      if (!open.has(id)) open.set(id, new Set());
      open.get(id).add(state.next.user);
      if (!this.started) this.restore(state);
    }
    // Restore every copy first, then remove only the token that last spoke, before
    // computing the new lists or writing any attachment (including spare words).
    if (change?.revoked != null) {
      const users = this.rooms.get(room(change.key));
      if (users?.get(change.user)?.token === change.revoked) users.delete(change.user);
    } else if (change) this.say(change, now);
    const sessions = !this.started || check ? this.sessions() : null;
    const lists = new Map(), waiting = new Map();
    let wake = Infinity;
    for (const [id, users] of this.rooms) {
      const active = [], spare = [];
      for (const [user, word] of users) {
        if (now < word.at || now - word.at >= activeFor ||
            (word.session && sessions && !sessions.has(word.session))) {
          users.delete(user);
          continue;
        }
        wake = Math.min(wake, word.at + activeFor);
        if (open.get(id)?.has(user)) {
          word.left = null;
          active.push(user);
        } else {
          if (word.left === null) word.left = now;
          if (word.left != null && now < word.left + leaveAfter) {
            active.push(user);
            wake = Math.min(wake, word.left + leaveAfter);
          }
          spare.push([user, word.at, word.session, word.token, word.left ?? 0]);
        }
      }
      if (users.size === 0) this.rooms.delete(id);
      if (active.length) lists.set(id, this.list(active.sort((a, b) => a - b)));
      if (spare.length) {
        // A visible dot in its reconnect grace comes before even a newer word from
        // somebody who has not connected. Within a group keep the latest first.
        const visible = word => Number(word[4] > now - leaveAfter);
        spare.sort((a, b) => visible(b) - visible(a) || b[1] - a[1]);
        waiting.set(id, spare);
      }
    }
    this.started = true;
    const empty = this.list([]);
    for (const reader of readers) {
      const { state } = reader, { key, user } = state.next;
      const id = room(key), words = waiting.get(id);
      const word = this.rooms.get(id)?.get(user);
      // Leave room for credentials' ids and cursor in the 2 KiB attachment. Never write
      // presence to disk, even when there are more disconnected people than slots.
      const spare = words?.length ? JSON.stringify(words.splice(0, 12)) : undefined;
      reader.list = lists.get(id) ?? empty;
      if (state.spare !== spare || state.said?.at !== word?.at || state.said?.session !== word?.session ||
          state.said?.token !== word?.token) {
        state.said = word;
        state.spare = spare;
        if (reader.socket) reader.socket.serializeAttachment(state);
      }
    }
    return { wake, active: key => lists.get(room(key))?.users ?? [] };
  }

  list(users) {
    const [tag, frame] = this.db.presence(JSON.stringify(users));
    return { tag: String(tag), frame, users };
  }
}
