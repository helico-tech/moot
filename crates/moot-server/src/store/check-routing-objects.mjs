// Local subclasses only. Neither fixture accounts nor failure switches exist in worker.mjs.
import { Server, Workspace } from './worker.mjs';

const hash = text => crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
const day = 86_400_000;

export class CheckServer extends Server {
  constructor(ctx, env) {
    super(ctx, env);
    const send = this.send;
    this.send = async (id, message) => {
      const [, command] = JSON.parse(message);
      const op = typeof command === 'string' ? command : Object.keys(command)[0];
      this.lookup = `${id}:${op}`;
      if (this.fault === `before ${op}`) throw new Error('Interrupted');
      const reply = await send(id, message);
      if (this.fault === `after ${op}`) throw new Error('Lost reply');
      return reply;
    };
  }
  async seed() {
    const sql = this.ctx.storage.sql;
    const now = Date.now();
    for (const [id, name, admin] of [[11, 'ana', 1], [12, 'ben', 0], [13, 'cal', 1]]) {
      sql.exec('INSERT INTO accounts (id, uid, handle, name, server_admin, created_at) VALUES (?, ?, ?, ?, ?, ?)',
        id, new Uint8Array(16).fill(id).buffer, name, name, admin, now);
      sql.exec('INSERT INTO sessions (account_id, hash, created_at, verified_at, last_used_at) VALUES (?, ?, ?, ?, ?)',
        id, await hash(`not-a-real-session-${name}`), now, now, now);
    }
    sql.exec(`INSERT INTO tokens (account_id, hash, name, may, created_at) VALUES (11, ?, 'check', 'read', ?)`,
      await hash('moot_server_not-a-real-token'), now);
  }
  // A workspace stub held by the Node test prevents workerd from evicting it. Use one per turn.
  async seedReplay() { await this.env.WORKSPACES.getByName('1').seedReplay(); }
  async changeReplayAccess() { await this.env.WORKSPACES.getByName('1').changeReplayAccess(); }
  async trimEvents() { await this.env.WORKSPACES.getByName('1').trimEvents(); }
  async revokeToken() { await this.env.WORKSPACES.getByName('1').revokeToken(); }
  faultAt(fault) { this.fault = fault; }
  lastLookup() { return this.lookup; }
  info(address) {
    const sql = this.ctx.storage.sql;
    const [row] = sql.exec(`SELECT id, ready, dirty, purging, incarnation, generation,
      (SELECT count(*) FROM actions WHERE op = 'workspace.create' AND target_id = w.id) AS actions,
      (SELECT count(*) FROM memberships WHERE workspace_id = w.id) AS memberships
      FROM workspaces w WHERE address = ?`, address).toArray();
    return row;
  }
  async remove(address) {
    return this.ctx.blockConcurrencyWhile(async () => {
      await this.arm();
      const site = this.env.MOOT_URL;
      const message = { site, origin: site, op: 'workspace.delete', cookie: '__Host-moot_session=not-a-real-session-ana',
        content_type: 'application/json', body: JSON.stringify({ address }) };
      const [status, body] = JSON.parse(await this.db.approved_delete(JSON.stringify(message), this.send));
      return [status, JSON.parse(body)];
    });
  }
  age(address, days, jumped) {
    const sql = this.ctx.storage.sql, now = Date.now();
    sql.exec('UPDATE workspaces SET deleted_at = ? WHERE address = ?', now - days * day, address);
    sql.exec('UPDATE cleanup_clock SET soonest = ?, seen = ?', now - day, jumped ? now - 2 * day : now);
  }
  async runRepair() {
    return this.ctx.blockConcurrencyWhile(async () => {
      try { await this.db.repair(this.send); return true; } catch { return false; }
    });
  }
  async armNow() { await this.ctx.storage.setAlarm(Date.now()); }
  async armed() { return await this.ctx.storage.getAlarm() !== null; }
  forget(id) { this.ctx.storage.sql.exec('DELETE FROM sessions WHERE account_id = ?', id); }
}

export class CheckWorkspace extends Workspace {
  async seed() {
    const sql = this.ctx.storage.sql;
    const now = Date.now();
    sql.exec(`INSERT INTO channels (kind, name, created_by, created_at) VALUES ('private', 'plans', 1, ?)`, now);
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (1, 2, ?)', now);
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (1, ?, 'check', 'read', 1, ?)`,
      await hash('moot_not-a-real-token'), now);
    sql.exec('INSERT INTO invites (hash, created_by, created_at, expires_at) VALUES (?, 1, ?, ?)',
      await hash('not-a-real-invite'), now, now + day);
  }
  async seedReplay() {
    const sql = this.ctx.storage.sql;
    const now = Date.now();
    sql.exec("UPDATE users SET role = 'admin' WHERE id = 2");
    sql.exec("INSERT INTO users (kind, handle, name, created_at) VALUES ('bot', 'helper', 'Helper', ?)", now);
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (3, ?, 'bot', 'read', 2, ?)`,
      await hash('moot_not-a-real-bot-token'), now);
    // After the five creation and three join events. An old public event between two private ones.
    sql.exec(`INSERT INTO events (seq, at, type, channel_id, payload) VALUES
      (9,  91, 'message.created', 2, '{"message":{"text":"Private plan"}}'),
      (10, 92, 'huddle.started', NULL, '{"huddle":{"old":null,"id":9007199254740993}}'),
      (11, 93, 'message.created', 2, '{"message":{"text":"Another private plan"}}')`);
  }
  changeReplayAccess() {
    const sql = this.ctx.storage.sql;
    sql.exec("UPDATE users SET role = 'member' WHERE id = 2");
    sql.exec('DELETE FROM members WHERE user_id = 1 AND channel_id = 2');
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (2, 2, ?)', Date.now());
    sql.exec(`INSERT INTO events (seq, at, type, channel_id, user_id, payload) VALUES
      (12, 94, 'member.left', 2, 1, '{"channel":{"id":2},"user_id":1,"by_user_id":1}')`);
  }
  trimEvents() { this.ctx.storage.sql.exec('DELETE FROM events WHERE seq < 9'); }
  revokeToken() { this.ctx.storage.sql.exec('DELETE FROM tokens WHERE user_id = 1'); }
  state() {
    const sql = this.ctx.storage.sql;
    if (!sql.exec("SELECT name FROM sqlite_schema WHERE name = 'workspace'").toArray().length) return null;
    return JSON.stringify(sql.exec(`SELECT length(push_key) AS bytes, (SELECT count(*) FROM users) AS users,
      (SELECT count(*) FROM members WHERE channel_id = 1) AS members, (SELECT count(*) FROM events) AS events,
      (SELECT sum(uses) FROM invites) AS used FROM workspace`).one());
  }
  async erase() {
    await this.ctx.storage.deleteAll();
    this.db?.free();
    this.db = undefined;
  }
  deactivate() { this.ctx.storage.sql.exec('UPDATE users SET deactivated_at = ? WHERE id = 2', Date.now()); }
  replaceStamp(stamp) { this.ctx.storage.sql.exec('UPDATE workspace SET incarnation = ?', stamp); }
}
