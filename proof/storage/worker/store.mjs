import { DurableObject } from "cloudflare:workers";

// Fixture RPCs are called by the local test, not exposed by the Worker router.
export class Server extends DurableObject {
  sql = this.ctx.storage.sql;

  setup() {
    this.ctx.storage.transactionSync(() => {
      this.sql.exec(this.env.SERVER_SCHEMA);
      this.sql.exec(`INSERT INTO accounts (uid, handle, name, server_admin, created_at)
                     VALUES (randomblob(16), 'owner', 'Owner', 1, ?),
                            (randomblob(16), 'peer', 'Peer', 0, ?)`, Date.now(), Date.now());
    });
  }

  async create(address, fault) {
    const owner = this.sql.exec("SELECT id, uid FROM accounts WHERE handle = 'owner'").one();
    const row = this.sql.exec(`INSERT INTO workspaces (address, name, making_by, created_at)
                               VALUES (?, ?, ?, ?) RETURNING id, address, making_by`,
      address, address, owner.id, Date.now()).one();
    if (fault === "before") {
      await this.ctx.storage.sync();
      throw new Error("interrupted before initialization");
    }
    const workspace = this.env.WORKSPACES.getByName(String(row.id));
    await workspace.initialize(row, owner.uid, fault);
    this.#publish(row);
    return row.id;
  }

  #publish({ id, making_by }) {
    this.ctx.storage.transactionSync(() => {
      this.sql.exec(`UPDATE workspaces SET ready = 1, making_by = NULL
                     WHERE id = ? AND ready = 0 RETURNING id`, id).one();
      this.sql.exec("INSERT INTO memberships (account_id, workspace_id) VALUES (?, ?)", making_by, id);
      this.sql.exec(`INSERT INTO actions (time, by_id, key, op, "on", target_id)
                     VALUES (?, ?, 'session', 'workspace.create', 'workspace', ?)`, Date.now(), making_by, id);
    });
  }

  async repair(failProbe = false) {
    const pending = this.sql.exec("SELECT id, address, making_by FROM workspaces WHERE ready = 0").toArray();
    for (const row of pending) {
      const workspace = this.env.WORKSPACES.getByName(String(row.id));
      // A failed probe is not evidence that initialization never committed.
      if (await workspace.initialized(row, failProbe)) this.#publish(row);
      else this.sql.exec("DELETE FROM workspaces WHERE id = ? AND ready = 0", row.id);
    }
  }

  state() {
    return {
      rows: this.sql.exec("SELECT id, address, ready, making_by FROM workspaces ORDER BY id").toArray(),
      memberships: this.sql.exec("SELECT account_id, workspace_id FROM memberships").toArray(),
      actions: this.sql.exec("SELECT by_id, op, target_id FROM actions").toArray(),
    };
  }

  resolve(address, handle) {
    return this.sql.exec(`SELECT w.id, a.uid FROM workspaces w, accounts a
                          WHERE w.address = ? AND w.ready = 1 AND w.deleted_at IS NULL AND a.handle = ?`,
      address, handle).toArray()[0];
  }
}

const missing = () => new Response(null, { status: 404 });

export class Workspace extends DurableObject {
  sql = this.ctx.storage.sql;

  async initialize({ id, address }, uid, fault) {
    this.ctx.storage.transactionSync(() => {
      this.sql.exec(this.env.WORKSPACE_SCHEMA);
      this.sql.exec(`INSERT INTO users (account, kind, handle, name, role, created_at)
                     VALUES (?, 'human', 'owner', 'Owner', 'owner', ?)`, uid, Date.now());
      this.sql.exec(`INSERT INTO channels (kind, name, created_by, created_at)
                     VALUES ('public', 'general', 1, ?)`, Date.now());
      this.sql.exec("INSERT INTO members (user_id, channel_id, joined_at) VALUES (1, 1, ?)", Date.now());
      this.sql.exec("UPDATE workspace SET server_id = ?, address = ?, name = ?, general_id = 1", id, address, address);
    });
    if (fault === "lost") {
      await this.ctx.storage.sync();
      throw new Error("reply lost after initialization");
    }
  }

  initialized({ id, address }, failProbe) {
    if (failProbe) throw new Error("probe unavailable");
    if (!this.sql.exec("SELECT 1 FROM sqlite_master WHERE name = 'workspace'").toArray().length) return false;
    // The marker, owner and general were committed in the same transaction.
    this.sql.exec(`SELECT 1 FROM workspace w JOIN channels c ON c.id = w.general_id
                   JOIN members m ON m.channel_id = c.id JOIN users u ON u.id = m.user_id
                   WHERE w.server_id = ? AND w.address = ? AND c.name = 'general' AND u.role = 'owner'`,
      id, address).one();
    return true;
  }

  // Both users are in general. Only the owner joins the private channel.
  addPrivateChannelAndPeer(peerUid) {
    this.ctx.storage.transactionSync(() => {
      this.sql.exec(`INSERT INTO users (account, kind, handle, name, created_at)
                     VALUES (?, 'human', 'peer', 'Peer', ?)`, peerUid, Date.now());
      this.sql.exec(`INSERT INTO channels (kind, name, created_by, created_at)
                     VALUES ('private', 'plans', 1, ?)`, Date.now());
      this.sql.exec(`INSERT INTO members (user_id, channel_id, joined_at)
                     VALUES (2, 1, ?), (1, 2, ?)`, Date.now(), Date.now());
      // A stream cursor counts all events, not just messages.
      this.sql.exec(`INSERT INTO events (at, type, channel_id, payload)
                     VALUES (?, 'channel.created', 2, '{}')`, Date.now());
    });
  }

  admitPeerToPlans() {
    this.sql.exec("INSERT INTO members (user_id, channel_id, joined_at) VALUES (2, 2, ?)", Date.now());
  }

  send(text, fileId, failLate) {
    return this.ctx.storage.transactionSync(() => {
      const { id } = this.sql.exec(`INSERT INTO messages (channel_id, user_id, text, created_at)
                                    VALUES (2, 1, ?, ?) RETURNING id`, text, Date.now()).one();
      if (fileId != null) {
        this.sql.exec(`UPDATE files SET message_id = ? WHERE id = ? AND user_id = 1
                       AND message_id IS NULL RETURNING id`, id, fileId).one();
      }
      const payload = JSON.stringify({ message: { id, text } });
      const { seq } = this.sql.exec(`INSERT INTO events (at, type, channel_id, message_id, payload)
                                     VALUES (?, 'message.created', 2, ?, ?) RETURNING seq`,
        Date.now(), id, payload).one();
      if (failLate) throw new Error("rollback after event");
      return seq;
    });
  }

  #key(hash) {
    const { server_id } = this.sql.exec("SELECT server_id FROM workspace").one();
    return `${server_id}/files/${hash.slice(0, 2)}/${hash}`;
  }

  async serve(uid, request) {
    const [user] = this.sql.exec("SELECT id FROM users WHERE account = ? AND deactivated_at IS NULL", uid).toArray();
    if (!user) return missing();
    const url = new URL(request.url);
    const path = url.pathname.replace(/^\/[^/]+/, "");
    if (request.method === "GET" && path === "/") {
      const since = Number(url.searchParams.get("since"));
      return Response.json({
        messages: this.sql.exec(`SELECT id, text FROM messages JOIN members USING (channel_id)
                                 WHERE members.user_id = ? ORDER BY id`, user.id).toArray(),
        events: this.sql.exec(`SELECT seq, type, message_id, json_extract(payload, '$.message.text') AS text
                               FROM events JOIN members USING (channel_id)
                               WHERE members.user_id = ? AND seq > ? ORDER BY seq`, user.id, since).toArray(),
      });
    }
    if (request.method === "POST" && path === "/api/v1/files") {
      const bytes = await request.arrayBuffer();
      const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)).toHex();
      await this.env.FILES.put(this.#key(hash), bytes);
      const { id } = this.sql.exec(`INSERT INTO files (user_id, name, type, size, sha256, created_at)
                                    VALUES (?, 'note.bin', 'application/octet-stream', ?, ?, ?) RETURNING id`,
        user.id, bytes.byteLength, hash, Date.now()).one();
      return Response.json({ id, url: `/${url.pathname.split("/")[1]}/files/${id}/note.bin` });
    }
    const match = /^\/files\/(\d+)\/[^/]+$/.exec(path);
    if (request.method !== "GET" || !match) return missing();
    return this.#download(user.id, Number(match[1]), request.headers.get("Range"));
  }

  async #download(userId, fileId, requestedRange) {
    const [file] = this.sql.exec(`SELECT f.sha256, f.size FROM files f JOIN messages m ON m.id = f.message_id
                                 JOIN members c ON c.channel_id = m.channel_id
                                 WHERE f.id = ? AND c.user_id = ?`, fileId, userId).toArray();
    if (!file) return missing();

    const headers = { "Accept-Ranges": "bytes", "Cache-Control": "private, no-cache" };
    let range;
    if (requestedRange !== null) {
      const parts = /^bytes=(\d+)-(\d+)$/.exec(requestedRange);
      const start = Number(parts?.[1]);
      const end = Math.min(Number(parts?.[2]), file.size - 1);
      if (!(start <= end)) return new Response(null, { status: 416 });
      range = { offset: start, length: end - start + 1 };
      headers["Content-Range"] = `bytes ${start}-${end}/${file.size}`;
    }
    const object = await this.env.FILES.get(this.#key(file.sha256), { range });
    if (!object) throw new Error("published bytes missing");
    return new Response(object.body, { status: range ? 206 : 200, headers });
  }
}

export default {
  async fetch(request, env) {
    const address = new URL(request.url).pathname.split("/")[1];
    const server = env.SERVER.getByName("server");
    const route = await server.resolve(address, request.headers.get("X-Proof-User"));
    if (!route) return missing();
    return env.WORKSPACES.getByName(String(route.id)).serve(route.uid, request);
  },
};
