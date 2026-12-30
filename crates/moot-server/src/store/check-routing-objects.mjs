// Local subclasses only. Neither fixture accounts nor failure switches exist in worker.mjs.
import { Server, Workspace } from './worker.mjs';
import { read, withUploadBuffers } from './r2.mjs';

const hash = text => crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
const day = 86_400_000;

export class CheckServer extends Server {
  born = Date.now();
  fileMemory() { return { born: this.born, until: this.memory.until }; }

  constructor(ctx, env) {
    const bucket = env.FILES;
    const files = {
      head: (...args) => bucket.head(...args),
      createMultipartUpload: async key => {
        const upload = await bucket.createMultipartUpload(key);
        return {
          uploadPart: async (...args) => {
            if (this.fault === 'hold part') await this.hold();
            return upload.uploadPart(...args);
          },
          complete: async parts => {
            const object = await upload.complete(parts);
            if (this.fault === 'lost complete') throw new Error('Private lost reply');
            return object;
          },
          abort: () => upload.abort(),
        };
      },
      list: async options => {
        if (this.fault === 'hold list') await this.hold();
        if (this.fault === 'before list') throw new Error('Storage unavailable');
        const page = await bucket.list(options);
        if (this.fault === 'after list') throw new Error('Lost list reply');
        return page;
      },
      delete: async keys => {
        if (this.fault === 'hold delete' && keys[0].endsWith('/held')) await this.hold();
        if (this.fault === 'before delete') throw new Error('Storage unavailable');
        await bucket.delete(keys);
        if (this.fault === 'after delete') throw new Error('Lost delete reply');
      },
      get: async (...args) => {
        if (this.holdGets > 0) {
          this.holdGets--;
          await this.hold();
        } else if (this.fault === 'hold get') await this.hold();
        if (this.fault === 'get') throw new Error('private storage failure');
        if (this.fault === 'missing reply') return undefined;
        const object = await bucket.get(...args);
        if (this.holdBodies > 0) {
          this.holdBodies--;
          const bytes = new Uint8Array(await object.arrayBuffer());
          const body = new ReadableStream({ start: async controller => {
            await this.hold();
            controller.enqueue(bytes);
            controller.close();
          } });
          return { size: object.size, range: object.range, checksums: object.checksums, body };
        }
        return object;
      },
      put: async (...args) => {
        if (this.fault === 'put') throw new Error('private storage failure');
        const object = await bucket.put(...args);
        if (this.fault === 'hold put') await this.hold();
        if (this.fault === 'lost put') throw new Error('private lost reply');
        return object;
      },
    };
    super(ctx, { ...env, FILES: files });
    const storage = ctx.storage;
    const transaction = storage.transactionSync.bind(storage);
    storage.transactionSync = work => {
      if (this.failRead) {
        this.failRead = false;
        throw new Error('Private Server read failure');
      }
      return transaction(work);
    };
    const send = this.send;
    this.send = async (id, message) => {
      const [, command] = JSON.parse(message);
      const op = typeof command === 'string' ? command : Object.keys(command)[0];
      this.lookup = `${id}:${op}`;
      if (command.Call?.op === 'file.upload') {
        const { stream, initial, staged, oversized, body } = command.Call;
        if (oversized && body !== null) throw new Error('Retained oversized body');
        if (initial !== (!staged && (!stream || 'Start' in stream))) throw new Error('Repeated admission');
      }
      if (this.fault === 'before inspection' && command.Call?.stream?.Inspect) throw new Error('Interrupted');
      if (this.fault === `before ${op}`) throw new Error('Interrupted');
      const reply = await send(id, message);
      if (['file.delete', 'message.delete', 'user.update'].includes(command.Call?.op)) {
        if (this.fault === 'renew session') await this.renewTemporary();
        if (this.fault === 'change route') this.changeGeneration('harbour', 1);
      }
      if (this.fault === 'name copy' && command.Directory) this.failRead = true;
      if (this.fault === 'handle check' && command.Call?.op === 'user.update') this.failRead = true;
      // The next Server read after inspection belongs to final admission, before publication RPC.
      if (this.fault === 'final admission' && command.Call?.stream?.Inspect) this.failRead = true;
      if (this.fault === `after ${op}` || (this.fault === 'after publication' && command.Call?.staged)) {
        throw new Error('Lost reply');
      }
      return reply;
    };
  }
  // Advance only the test Server, for one request at a time.
  at(now) { this.now = now; }
  async request(message, body) {
    if (!this.now) return super.request(message, body);
    const original = Date.now;
    Date.now = () => this.now;
    try { return await super.request(message, body); }
    finally { Date.now = original; }
  }
  keepHandle(handle, until) {
    this.ctx.storage.sql.exec('INSERT INTO old_handles (handle, account_id, until) VALUES (?, 13, ?)', handle, until);
  }
  async temporarySession() {
    const now = Date.now();
    this.ctx.storage.sql.exec('INSERT INTO sessions (account_id, hash, created_at, verified_at, last_used_at) VALUES (11, ?, ?, ?, ?)',
      await hash('not-a-real-session-temporary'), now, now, now);
  }
  async renewTemporary() {
    this.ctx.storage.sql.exec('UPDATE sessions SET hash = ? WHERE hash = ?',
      await hash('not-a-real-session-renewed'), await hash('not-a-real-session-temporary'));
  }
  async closeTemporary() {
    this.ctx.storage.sql.exec('DELETE FROM sessions WHERE hash = ?', await hash('not-a-real-session-renewed'));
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
  faultAt(fault) { this.fault = fault; }
  held = [];
  stallBodies(count) { this.holdBodies = count; }
  stallGets(count) { this.holdGets = count; }
  hold() {
    this.fault = null;
    const gate = Promise.withResolvers();
    this.held.push(gate);
    return gate.promise;
  }
  isHeld() { return this.held.length; }
  release(fail = false) {
    for (const gate of this.held.splice(0)) {
      if (fail) gate.reject(new Error('interrupted'));
      else gate.resolve();
    }
  }
  holdBuffers(size) { return withUploadBuffers(size, () => this.hold()); }
  async fits(size) {
    try { return await withUploadBuffers(size, () => true); } catch { return false; }
  }
  lastLookup() { return this.lookup; }
  info(address) {
    const sql = this.ctx.storage.sql;
    const [row] = sql.exec(`SELECT id, ready, dirty, purging, files_gone, incarnation, generation,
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
      return JSON.parse(await this.db.approved_delete(JSON.stringify(message), this.send));
    });
  }
  age(address, days, jumped) {
    const sql = this.ctx.storage.sql, now = Date.now();
    sql.exec('UPDATE workspaces SET deleted_at = ? WHERE address = ?', now - days * day, address);
    sql.exec('UPDATE cleanup_clock SET soonest = ?, seen = ?', now - day, jumped ? now - 2 * day : now);
  }
  async runRepair() {
    try {
      const { failed, purges } = await this.repair();
      return (await Promise.all(purges)).every(Boolean) && !failed;
    } catch { return false; }
  }
  changeGeneration(address, step) {
    this.ctx.storage.sql.exec('UPDATE workspaces SET generation = generation + ? WHERE address = ?', step, address);
  }
  // Manual repair steps keep the production planner and durable alarms, but only the
  // dedicated alarm checks deliver a turn. Default back to manual even across a restart.
  async alarm() {
    if (!this.ctx.storage.kv.get('deliver-repair')) return;
    this.ctx.storage.kv.delete('deliver-repair');
    await super.alarm();
  }
  async armNow() {
    this.ctx.storage.kv.put('deliver-repair', true);
    await this.ctx.storage.setAlarm(Date.now());
  }
  async armAt(at) { await this.ctx.storage.setAlarm(at); }
  async alarmTime() { return this.ctx.storage.getAlarm(); }
  async armed() { return await this.ctx.storage.getAlarm() !== null; }
  forget(id) { this.ctx.storage.sql.exec('DELETE FROM sessions WHERE account_id = ?', id); }
}

export class CheckWorkspace extends Workspace {
  alarmWrites = 0;
  constructor(ctx, env) {
    const bucket = env.FILES;
    super(ctx, { ...env, FILES: {
      get: (...args) => bucket.get(...args), list: (...args) => bucket.list(...args),
      delete: async keys => {
        if (this.fault === 'hold delete') {
          this.fault = null;
          this.waiting = Promise.withResolvers();
          await this.waiting.promise;
        }
        if (this.fault === 'delete') throw new Error('Storage unavailable');
        await bucket.delete(keys);
        if (this.fault === 'lost delete') throw new Error('Lost reply');
      },
    } });
    this.uploadNow = () => this.now ?? Date.now();
    const storage = ctx.storage;
    const transaction = storage.transactionSync.bind(storage);
    const setAlarm = storage.setAlarm.bind(storage);
    storage.setAlarm = async at => {
      this.alarmWrites++;
      if (this.fault === 'alarm' || (this.fault === 'replan' && this.alarmWrites > 1)) throw new Error('Alarm unavailable');
      await setAlarm(at);
    };
    storage.transactionSync = work => transaction(() => {
      const changes = () => storage.sql.exec("SELECT count(*) AS n FROM actions WHERE op = 'user.update'").one().n;
      const before = this.fault === 'rollback profile' && changes();
      const result = work();
      if (this.fault === 'rollback profile' && changes() !== before) throw new Error('Interrupted after profile action');
      if (this.fault === 'rollback action' && storage.sql.exec("SELECT 1 FROM actions WHERE op IN ('file.delete','message.delete')").toArray().length) {
        throw new Error('Interrupted after action insert');
      }
      return result;
    });
  }
  faultAt(fault) { this.fault = fault; this.alarmWrites = 0; }
  alarmAttempts() { return this.alarmWrites; }
  async forgetWake() {
    await this.ctx.storage.deleteAlarm();
    this.ctx.storage.kv.delete('deadlines');
  }
  isHeld() { return !!this.waiting; }
  release() { this.waiting.resolve(); this.waiting = null; }
  at(now) { this.now = now; }
  async sweep(now) {
    this.now = now;
    try { await this.alarm(); } finally { this.now = null; }
  }
  interruptPlan(command = 'Stage') {
    // Lose the turn after the SQL commit, before the normal replan can set a wake.
    const receive = this.db.receive.bind(this.db);
    this.db.receive = (...args) => {
      const result = receive(...args);
      if (JSON.parse(args[0])[1][command]) {
        this.db.receive = receive;
        throw new Error('Interrupted after commit');
      }
      return result;
    };
  }
  async wakeAt(at) { await this.ctx.storage.setAlarm(at); }
  async wake() { return this.ctx.storage.getAlarm(); }
  retired(name) {
    this.ctx.storage.sql.exec("INSERT INTO upload_cleanup(object_key, state, due) VALUES (?, 'retired', 0)", name);
  }
  cleanup() {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT (SELECT count(*) FROM files) AS files,
      (SELECT count(*) FROM loose_uploads) AS loose, (SELECT count(*) FROM upload_objects) AS live,
      (SELECT count(*) FROM upload_cleanup WHERE state = 'staging') AS staged,
      (SELECT count(*) FROM upload_cleanup WHERE state != 'staging') AS pending`).one());
  }
  // Synthetic sizes only. No unbounded body or actual gigabyte of test data.
  fillBatch(at) {
    const sql = this.ctx.storage.sql;
    for (let i = 0; i < 51; i++) {
      const name = i.toString(16).padStart(64, '0');
      sql.exec('INSERT INTO upload_objects VALUES (?, ?)', name, name);
      sql.exec(`INSERT INTO files (user_id, name, type, size, sha256, created_at)
        VALUES (1, 'batch', 'text/plain', ?, ?, ?)`, i ? 1 : 999999950, name, at);
    }
  }
  async dueNow() {
    const now = Date.now();
    this.ctx.storage.sql.exec('UPDATE files SET created_at = ?', now - day);
    this.ctx.storage.sql.exec('UPDATE loose_uploads SET created_at = ?', now - day);
    await this.ctx.storage.setAlarm(now);
  }

  attachFiles(author, files, text = '', thread = null, channel = 1) {
    const original = Date.now;
    if (this.admission) Date.now = () => this.admission;
    try { return this.db.attach_files(channel, author, text, thread, Uint32Array.from(files)); }
    finally { Date.now = original; }
  }
  notesToSelf() {
    const sql = this.ctx.storage.sql;
    const { id } = sql.exec(`INSERT INTO channels (kind, dm_key, created_by, created_at)
      VALUES ('dm', '2', 2, ?) RETURNING id`, Date.now()).one();
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (2, ?, ?)', id, Date.now());
    return id;
  }
  reactTo(id) {
    this.ctx.storage.sql.exec("INSERT INTO reactions VALUES (?, 1, '🙂', ?)", id, Date.now());
  }
  messageState(id, word) {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT text, deleted_at, reply_count, last_reply_at,
      (SELECT count(*) FROM mentions WHERE message_id = ?1) AS mentions,
      (SELECT count(*) FROM reactions WHERE message_id = ?1) AS reactions,
      (SELECT count(*) FROM messages_fts WHERE messages_fts MATCH ?2 AND rowid = ?1) AS matches
      FROM messages WHERE id = ?1`, id, word).one());
  }
  #history(user) {
    const frames = [];
    let since = 0;
    for (;;) {
      const [seq, more, page] = this.db.replay(since, user);
      frames.push(...page.map(text => JSON.parse(text)));
      if (!more) break;
      since = seq;
    }
    return frames;
  }
  receipts() { return this.ctx.storage.sql.exec('SELECT count(*) AS n FROM bot_renames').one().n; }
  profileHistory(user) {
    const frames = this.#history(user).filter(event => ['user.updated', 'notify.updated'].includes(event.type));
    const actions = this.ctx.storage.sql.exec(`SELECT by_id, key, token_id, target_id, owner_id FROM actions
      WHERE op = 'user.update' AND "on" = 'user' ORDER BY seq`).toArray();
    return JSON.stringify({ frames, actions });
  }
  deletionHistory(what) {
    const frames = this.#history(1).filter(event => event.type.startsWith('message.'));
    const actions = this.ctx.storage.sql.exec(`SELECT by_id, key, token_id, target_id, owner_id, channel_id
      FROM actions WHERE op = ? AND "on" = ? ORDER BY seq`, `${what}.delete`, what).toArray();
    return JSON.stringify({ frames, actions });
  }
  async seedBot(handle) {
    const sql = this.ctx.storage.sql;
    const { id } = sql.exec(`INSERT INTO users (kind, handle, name, created_at)
      VALUES ('bot', ?, 'Build bot', ?) RETURNING id`, handle, Date.now()).one();
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (?, ?, ?, 'write', 1, ?)`,
      id, await hash(`moot_not-a-real-bot-${handle}`), handle, Date.now());
    return id;
  }
  account(id) { this.ctx.storage.sql.exec('UPDATE users SET account = ? WHERE id = 1', new Uint8Array(16).fill(id).buffer); }
  owner(enabled) { this.ctx.storage.sql.exec('UPDATE users SET role = ? WHERE id = 1', enabled ? 'owner' : 'member'); }
  avatar(id) { this.ctx.storage.sql.exec('UPDATE users SET avatar_file_id = ? WHERE id = 1', id); }
  archiveGeneral(archived) { this.ctx.storage.sql.exec('UPDATE channels SET archived_at = ? WHERE id = 1', archived ? Date.now() : null); }
  manageWriter() {
    return this.ctx.storage.sql.exec("UPDATE tokens SET may = 'manage' WHERE name = 'writer' RETURNING id").one().id;
  }
  expireUploads() { this.ctx.storage.sql.exec("DELETE FROM rate_buckets WHERE kind = 'uploads'"); }
  freezeAdmission(at) { this.admission = at; }

  // Read only what the real HTTP call could see. No fixture-supplied caller, file id or path.
  async receive(message) {
    if (this.fault) {
      const { Commit: commit, Directory: directory } = JSON.parse(message)[1];
      if (directory) {
        const { target, update } = directory.pending;
        const sql = this.ctx.storage.sql;
        if (this.fault === 'change notify') sql.exec("UPDATE users SET notify = 'all' WHERE id = ?", target.id);
        if (this.fault === 'reuse old handle') sql.exec("UPDATE users SET handle = ? WHERE handle = 'other'", update.user);
        if (this.fault === 'swap handle') {
          sql.exec("UPDATE users SET handle = 'renamed' WHERE id = ?", target.id);
          sql.exec("UPDATE users SET handle = ? WHERE handle = 'other'", target.handle);
        }
        if (this.fault === 'bot returns') {
          sql.exec('UPDATE users SET deactivated_at = 1 WHERE id = ?', target.id);
          sql.exec('UPDATE users SET deactivated_at = NULL WHERE id = ?', target.id);
        }
        if (this.fault === 'change uid') this.account(13);
        if (this.fault === 'lose admin') this.owner(false);
        if (this.fault === 'attach') this.attachFiles(1, [update.avatar_id]);
        if (this.fault === 'hold profile') {
          this.fault = null;
          this.waiting = Promise.withResolvers();
          await this.waiting.promise;
        }
      }
      if (commit?.op === 'message.delete') {
        if (this.fault === 'new year') this.admission++;
        if (this.fault === 'edit') this.ctx.storage.sql.exec(
          "UPDATE messages SET text = text || ' edited', edited_at = ? WHERE id = ?", Date.now(), commit.checked.input.message_id);
      }
      if (commit?.op === 'file.delete') {
        const id = commit.checked.input.file_id;
        if (this.fault === 'attach') this.attachFiles(1, [id]);
        if (this.fault === 'avatar') this.avatar(id);
      }
      if (commit || directory) {
        if (this.fault === 'downgrade') this.restrictWriter();
        if (this.fault === 'lose access') this.privateMember(false);
        if (this.fault === 'return') { this.deactivate(); this.reactivate(); }
      }
    }
    if (this.admission) {
      const original = Date.now;
      Date.now = () => this.admission;
      try { return await super.receive(message); }
      finally { Date.now = original; }
    }
    const reply = await super.receive(message);
    const [key, command] = JSON.parse(message);
    if (command.Call?.op === 'file.show') {
      this.inspected = null;
      const file = JSON.parse(reply).Ok?.Ok?.Answer;
      if (file && this.inspect) {
        const sql = this.ctx.storage.sql;
        const { object_key } = sql.exec(`SELECT object_key FROM files JOIN upload_objects USING (sha256)
          WHERE id = ?`, file.id).one();
        const body = await read(this.env.FILES, key, object_key, file.size);
        if (body) this.inspected = (await new Response(body).bytes()).toHex();
      }
    }
    return reply;
  }
  async lateOpen() {
    const key = this.ctx.storage.sql.exec(`SELECT server_id AS id, address, incarnation AS stamp,
      generation + 1 AS generation FROM workspace`).one();
    const result = await super.receive(JSON.stringify([key, { Advance: { closed: false } }]));
    return Object.hasOwn(JSON.parse(result), 'Ok');
  }
  sealed() {
    return this.ctx.storage.sql.exec('SELECT closed AND purging AS sealed FROM workspace').one().sealed === 1;
  }
  inspectShows(enabled) { this.inspect = enabled; }
  inspectedBytes() { return this.inspected; }
  fileCounts() {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT count(*) AS files, (SELECT count(*) FROM upload_objects) AS objects
      FROM files`).one());
  }
  resetTokenUsage() { this.ctx.storage.sql.exec("UPDATE tokens SET last_used_at = NULL WHERE name = 'check'"); }
  tokenUsage() { return this.ctx.storage.sql.exec("SELECT last_used_at FROM tokens WHERE name = 'check'").one().last_used_at; }
  resetWriterUsage() { this.ctx.storage.sql.exec("UPDATE tokens SET last_used_at = NULL WHERE name = 'writer'"); }
  writerUsage() { return this.ctx.storage.sql.exec("SELECT last_used_at FROM tokens WHERE name = 'writer'").one().last_used_at; }
  restrictWriter() { this.ctx.storage.sql.exec("UPDATE tokens SET may = 'read' WHERE name = 'writer'"); }
  revokeWriter() { this.ctx.storage.sql.exec("DELETE FROM tokens WHERE name = 'writer'"); }
  async seedWriter(name = 'writer') {
    const sql = this.ctx.storage.sql;
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (1, ?, ?, 'write', 1, ?)`,
      await hash(`moot_not-a-real-${name}`), name, Date.now());
  }
  changeObject(id, name) {
    this.ctx.storage.sql.exec('UPDATE upload_objects SET object_key = ? WHERE sha256 = (SELECT sha256 FROM files WHERE id = ?)', name, id);
  }
  changeSize(id, size) {
    this.ctx.storage.sql.exec('UPDATE files SET size = CAST(? AS INTEGER) WHERE id = ?', size, id);
  }
  privateMember(allowed) {
    const sql = this.ctx.storage.sql;
    if (allowed) sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (1, 2, ?)', Date.now());
    else sql.exec('DELETE FROM members WHERE user_id = 1 AND channel_id = 2');
  }
  shareFixtures(privateFile, avatar) {
    const sql = this.ctx.storage.sql;
    const { id } = sql.exec(`INSERT INTO messages (channel_id, user_id, text, created_at) VALUES (2, 1, '', ?) RETURNING id`,
      Date.now()).one();
    sql.exec('UPDATE files SET message_id = ? WHERE id = ?', id, privateFile);
    sql.exec('UPDATE users SET avatar_file_id = ? WHERE id = 1', avatar);
  }
  removeAllowanceFixture() { this.ctx.storage.sql.exec("DELETE FROM files WHERE user_id = 2 AND sha256 = 'synthetic'"); }
  fillAllowance(size = 1000000000) {
    this.ctx.storage.sql.exec(`INSERT INTO files (user_id, name, type, size, sha256, created_at)
      VALUES (2, 'large', 'text/plain', ?, 'synthetic', ?)`, size, Date.now());
  }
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
  reactivate() { this.ctx.storage.sql.exec('UPDATE users SET deactivated_at = NULL WHERE id = 2'); }
  replaceStamp(stamp) { this.ctx.storage.sql.exec('UPDATE workspace SET incarnation = ?', stamp); }
}
