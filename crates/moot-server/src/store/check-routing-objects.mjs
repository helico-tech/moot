// Local subclasses only. Neither fixture accounts nor failure switches exist in worker.mjs.
import { Server, Workspace, turn } from './worker.mjs';
import { open } from './storage.mjs';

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
      if (command.Push?.Expire) {
        this.checked = id;
        if (this.fault === `before expiry ${id}`) throw Error('Interrupted');
      }
      if (command.Push?.Take) this.takes++;
      if (command.Push?.Take && this.fault === 'before take') throw Error('Interrupted');
      const reply = await send(id, message);
      if (command.Incoming && this.fault === 'stale hook') await this.env.WORKSPACES.getByName(id).replaceStamp('stale');
      if (command.Incoming && this.fault === 'revoke hook') {
        await this.env.WORKSPACES.getByName(id).changeIncoming('deactivate');
      }
      if (command.McpBearer && this.fault === 'revoke after lookup') {
        await this.env.WORKSPACES.getByName(id).changeHook('revoke token');
      }
      if (command.Push?.Expire && this.fault === 'lost expiry') throw Error('Lost expiry');
      if (command.Refresh && this.fault === 'expire refresh') {
        this.ctx.storage.sql.exec('UPDATE sessions SET last_used_at = ? WHERE id = ?', Date.now() - 90 * day,
          command.Refresh.principal.Session.id);
      }
      if (command.Refresh?.commit && this.fault === 'lost refresh') throw Error('Lost refresh');
      if (command.Push?.Take && this.fault === 'after take') throw Error('Lost post');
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
  async seedMcp() {
    const now = Date.now();
    this.ctx.storage.sql.exec(`INSERT INTO tokens (account_id, hash, name, may, manage_until, created_at)
      VALUES (11, ?, 'manage', 'manage', ?, ?)`, await hash('moot_server_not-a-real-manage'), now + day, now);
  }
  async arm() {
    if (this.fault === 'repair alarm') throw Error('private storage failure');
    await super.arm();
  }
  // The trusted network group and clock are fixture inputs, never HTTP headers.
  peer = '2001:db8::1';
  setPeer(address) { this.peer = address; }
  incoming(workspace, hash, bytes) {
    if (this.fault === 'Server RPC') throw Error('private Server failure');
    return turn(this.ctx, async () => {
      const head = JSON.stringify({ workspace, hash, address: this.peer, now: this.pushNow() });
      const before = async address => {
        if (this.fault === 'push alarm') throw Error('private push failure');
        const { key, looking } = await this.pushes.before(address);
        return JSON.stringify([key, looking]);
      };
      return this.db.incoming(head, bytes, this.send, before);
    });
  }
  addresses() {
    return JSON.stringify(this.ctx.storage.sql.exec('SELECT kind, hex(address) AS digest, full_at, charged_at FROM address_buckets ORDER BY address').toArray());
  }
  mcp(head, bytes, number) {
    if (this.fault === 'Server RPC') throw Error('private Server failure');
    return turn(this.ctx, async () => {
      try { return await this.db.mcp(this.env.MOOT_URL, head, bytes, number, this.send, () => this.arm()); }
      finally { this.pushes.cancelStale(); }
    });
  }
  usedToken(name) { return this.ctx.storage.sql.exec('SELECT last_used_at FROM tokens WHERE name = ?', name).one().last_used_at; }
  // No HTTP entry. This one private binding cannot ask for or approve a question.
  refresh(workspace, input, who) {
    return turn(this.ctx, async () => {
      const site = this.env.MOOT_URL;
      const message = { site, workspace, op: 'push.keep', content_type: 'application/json',
        body: JSON.stringify(input), cookie: who.cookie, origin: who.origin, authorization: who.authorization };
      let pending;
      const arm = async () => {
        if (this.fault === 'refresh alarm') throw Error('private storage failure');
        pending = await this.pushes.arm(this.pushNow() + 60_000);
        if (this.fault === 'rotate') await this.renew(2, 'new', this.pushNow());
        if (this.fault === 'deactivate') await this.env.WORKSPACES.getByName('1').deactivate();
        if (this.fault === 'move opt-out') await this.env.WORKSPACES.getByName('1').changePush('move opt-out');
      };
      const reply = await this.db.refresh(JSON.stringify(message), this.send, arm);
      if (pending !== undefined) {
        const expiry = this.db.push_expiry.bind(this.db);
        if (this.fault === 'replan refresh') this.db.push_expiry = () => { throw Error('Interrupted'); };
        try { await this.pushes.finishExpiry(pending); } finally { this.db.push_expiry = expiry; }
      }
      return JSON.parse(reply);
    });
  }
  setClock(now) {
    this.now = now;
    this.pushNow = () => this.now;
  }
  async interruptExpiry(now) {
    this.now = now;
    const schedule = this.pushes.schedule;
    this.pushes.schedule = async () => { throw Error('Interrupted after cleanup'); };
    try { await this.alarm(); return false; } catch { return true; } finally { this.pushes.schedule = schedule; }
  }
  async expiryState() {
    const storage = this.ctx.storage;
    return JSON.stringify({ alarm: await storage.getAlarm(), checked: this.checked, next: Number(this.db.push_expiry() ?? -1n),
      work: storage.sql.exec('SELECT * FROM push_cleanup ORDER BY workspace').toArray(),
      watches: storage.sql.exec('SELECT count(*) AS n FROM push_watch').one().n });
  }
  usedSession(id) {
    return this.ctx.storage.sql.exec('SELECT last_used_at FROM sessions WHERE id = ?', id).one().last_used_at;
  }
  async renew(session, name, used) {
    this.ctx.storage.sql.exec('UPDATE sessions SET hash = ?, last_used_at = ? WHERE id = ?',
      await hash(`not-a-real-session-${name}`), used, session);
  }
  async signIn(account, name, used) {
    return this.ctx.storage.sql.exec('INSERT INTO sessions(account_id,hash,created_at,verified_at,last_used_at) VALUES (?,?,?,?,?) RETURNING id',
      account, await hash(`not-a-real-session-${name}`), used, used, used).one().id;
  }
  retire(session, rollback = false) {
    return turn(this.ctx, async () => {
      const storage = this.ctx.storage;
      const pending = await this.pushes.arm(this.pushNow() + 60_000);
      const stop = {};
      let read;
      try {
        storage.transactionSync(() => {
          read = storage.sql.exec('DELETE FROM sessions WHERE id = ?', session).rowsRead;
          if (rollback) throw stop;
        });
      } catch (error) { if (error !== stop) throw error; }
      await this.pushes.finishExpiry(pending);
      return read;
    });
  }
  // Reopen this populated fixture at the preceding migration stamp.
  async beforeWatch() {
    const storage = this.ctx.storage;
    await storage.deleteAlarm();
    storage.transactionSync(() => storage.sql.exec(`DROP TRIGGER push_retire;
      DROP TRIGGER push_restore; DROP INDEX push_open; DROP TABLE push_watch; DROP TABLE push_cleanup;
      UPDATE moot_schema SET version = version - 1;`));
  }
  largeDirectory(size) {
    this.ctx.storage.sql.exec(`WITH RECURSIVE n(i) AS (VALUES(100) UNION ALL SELECT i+1 FROM n WHERE i < ?)
      INSERT INTO workspaces(id, address, name, created_at, deleted_at, incarnation, ready)
      SELECT i, 'old-'||i, 'Closed', 1, ?, 'old', 1 FROM n`, 99 + size, Date.now());
  }
  measureExpiry() {
    const storage = this.ctx.storage;
    const exec = (...args) => {
      const cursor = storage.sql.exec(...args);
      const rows = Array.from(cursor.raw());
      this.read += cursor.rowsRead;
      return { raw: () => rows };
    };
    this.db.free();
    this.db = open({ transactionSync: work => storage.transactionSync(work), sql: { exec } }, 'server');
    this.read = 0;
  }
  expiryReads() { return this.read; }
  enablePush(now) {
    this.now = now;
    this.pushNow = () => this.now ?? Date.now();
    this.words = new Map();
    this.takes = 0;
    this.targets = [];
    this.looking = (key, at, only) => {
      if (only != null) this.targets.push(only);
      const words = only == null ? [...this.words.values()] : [this.words.get(`${key.id}:${only}`)];
      return words.filter(word => word?.id === key.id && word.generation === key.generation && word.stamp === key.stamp &&
        at >= word.at && at - word.at < 120_000).map(word => word.user);
    };
    this.sent = [];
    this.sendPush = async request => {
      const bytes = new Uint8Array(await request.arrayBuffer());
      this.sent.push({ path: new URL(request.url).pathname, redirect: request.redirect,
        ttl: request.headers.get('ttl'), encrypted: bytes.length > 100 && !new TextDecoder().decode(bytes).includes('synthetic') });
      if (this.answer === 'hold') {
        return new Promise(resolve => {
          this.release.push(resolve);
          request.signal.addEventListener('abort', () => { this.aborted = true; resolve(undefined); });
        });
      }
      if (this.answer === 'throw') throw Error('private service error');
      if (this.answer === 'timeout') return null;
      return this.answer ?? 204;
    };
    this.release = [];
    if (now != null) this.trackPushes = attempts => Promise.all(attempts);
  }
  sayPush(address, user, at) {
    const { id, generation, incarnation: stamp } = this.info(address);
    const name = `${id}:${user}`;
    if (at == null) this.words.delete(name);
    else this.words.set(name, { id, stamp, generation, user, at });
  }
  pushMessage(address, nonce) {
    return this.ctx.blockConcurrencyWhile(async () => {
      try {
        const { key, looking } = await this.pushes.before(address);
        return await this.pushes.call(key, { Message: { nonce, looking } });
      } catch { return false; }
    });
  }
  // Stop after reserving the batch. No Take or transport starts before the simulated eviction.
  async reservePush(now) {
    this.now = now;
    await this.ctx.blockConcurrencyWhile(() => this.pushes.plan());
  }
  async pushRun(now, answer) {
    this.now = now;
    this.answer = answer;
    await this.alarm();
  }
  resumePush(answer, count = this.release.length, offset = 0) {
    for (const resolve of this.release.splice(offset, count)) resolve(answer);
  }
  async pushState() {
    return JSON.stringify({ sent: this.sent, takes: this.takes, targets: this.targets,
      running: this.pushes.running.size, due: Number(this.db.push_wake() ?? 0n),
      alarm: await this.ctx.storage.getAlarm(), aborted: !!this.aborted });
  }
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
  // The standalone webhook fixtures also use real directory lookups.
  hookDirectory(id, stamp = 'test', generation = 0) {
    this.ctx.storage.sql.exec(`INSERT INTO workspaces(id, address, name, created_at, incarnation, generation, ready)
      VALUES (?, ?, 'Team', 1, ?, ?, 1) ON CONFLICT(id) DO UPDATE SET
      incarnation = excluded.incarnation, generation = excluded.generation`, id, `team-${id}`, stamp, generation);
  }
  missingDirectory(id) { this.ctx.storage.sql.exec('DELETE FROM workspaces WHERE id = ?', id); }
  opening(id, opening) { this.ctx.storage.sql.exec('UPDATE workspaces SET opening = ? WHERE id = ?', +opening, id); }
  checks = 0;
  directoryChecks() { return this.checks; }
  async webhookActive(key) {
    this.checks++;
    if (this.fault === 'failed check') throw Error('private directory failure');
    if (this.fault === 'delay check') await new Promise(resolve => { this.releaseCheck = resolve; });
    return super.webhookActive(key);
  }
  checking() { return !!this.releaseCheck; }
  resumeCheck() { this.releaseCheck(); this.releaseCheck = undefined; }
  async remove(address) {
    return this.ctx.blockConcurrencyWhile(async () => {
      await this.arm();
      const site = this.env.MOOT_URL;
      const message = { site, origin: site, op: 'workspace.delete', cookie: '__Host-moot_session=not-a-real-session-ana',
        content_type: 'application/json', body: JSON.stringify({ address }) };
      const reply = await this.db.approved_delete(JSON.stringify(message), this.send);
      this.pushes.cancelStale();
      return JSON.parse(reply);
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
  async armNow() { this.ctx.storage.kv.put('repair-alarm', 0); await this.ctx.storage.setAlarm(Date.now()); }
  async armed() { return await this.ctx.storage.getAlarm() !== null; }
  forget(id) { this.ctx.storage.sql.exec('DELETE FROM sessions WHERE account_id = ?', id); }
}

export class CheckWorkspace extends Workspace {
  receive(message) {
    const [, command] = JSON.parse(message);
    if (command.Call?.op === 'webhook.delete') this.webhookInput = command.Call.body;
    return super.receive(message);
  }
  lastWebhookInput() { return this.webhookInput; }
  usedToken(name) { return this.ctx.storage.sql.exec('SELECT last_used_at FROM tokens WHERE name = ?', name).one().last_used_at; }
  async seedMcpMember() {
    const now = Date.now();
    this.ctx.storage.sql.exec(`INSERT INTO tokens (user_id, hash, name, may, manage_until, created_by, created_at)
      VALUES (2, ?, 'member', 'manage', ?, 2, ?)`, await hash('moot_not-a-real-member'), now + day, now);
  }
  // Only this local subclass can post. The receiver never opens a connection.
  posts = [];
  webhookNow = () => this.now ?? Date.now();
  sendWebhook = async (post, signal) => {
    this.posts.push(post);
    if (this.answer === 'hold all' || (this.answer === 'hold' && this.posts.length === 1)) {
      signal.addEventListener('abort', () => { this.aborted = true; });
      return this.held ??= new Promise(resolve => { this.release = resolve; });
    }
    if (this.answer === 'throw') throw Error('private receiver details');
    return typeof this.answer === 'number' ? this.answer : 204;
  };
  async seedHooks(id, now, count = 1, latest = now) {
    const storage = this.ctx.storage;
    this.db ??= open(storage, 'workspace');
    if (!this.db.webhook_step('create')) throw Error('Fixture failed');
    const sql = storage.sql;
    sql.exec("UPDATE workspace SET incarnation = 'test', server_id = ?, address = ?", id, `team-${id}`);
    // A private tail must not keep an otherwise caught-up object awake.
    sql.exec(`INSERT INTO events (seq, at, type, user_id, payload)
              SELECT 7, at, type, user_id, payload FROM events WHERE seq = 2`);
    sql.exec('UPDATE events SET at = CASE WHEN seq < 6 THEN ? ELSE ? END', now, latest);
    for (let n = 1; n < count; n++) {
      sql.exec(`INSERT INTO webhooks (kind, name, url, secret, cursor_seq, created_by, created_at)
                SELECT kind, name, url, secret, cursor_seq, created_by, created_at FROM webhooks WHERE id = 2`);
    }
    await this.env.SERVER.getByName('server').hookDirectory(id);
  }
  lost = [];
  eventsLost = rows => this.lost.push(...rows);
  async eventState() {
    const storage = this.ctx.storage;
    const { first, last, count } = storage.sql.exec('SELECT min(seq) AS first, max(seq) AS last, count(*) AS count FROM events').one();
    return { first, last, count, lost: this.lost, alarm: await storage.getAlarm(), read: this.read };
  }
  expiryCase(change, at, size = 300, publicAt = null) {
    const storage = this.ctx.storage, sql = storage.sql;
    switch (change) {
      case 'private tail':
        // 128 expired private events followed by a retained stream in the same private channel.
        sql.exec(`WITH RECURSIVE n(i) AS (VALUES(8) UNION ALL SELECT i+1 FROM n WHERE i < ?)
          INSERT INTO events (seq, at, type, channel_id, payload)
          SELECT i, CASE WHEN i <= 128 THEN e.at ELSE ? END, e.type, e.channel_id, e.payload
          FROM n JOIN events e ON e.seq = CASE WHEN i = ? THEN 6 ELSE 3 END`, size, at, publicAt);
        sql.exec(`UPDATE events SET (type, channel_id, user_id, payload) =
          (SELECT type, channel_id, user_id, payload FROM events WHERE seq = 3) WHERE seq <= 7`);
        sql.exec("DELETE FROM webhooks WHERE kind = 'incoming'");
        sql.exec('UPDATE webhooks SET cursor_seq = 0');
        break;
      case 'later retry': return void sql.exec(`UPDATE webhooks SET missed = 1, tries = 1, retry_stage = 1,
        retry_seq = 513, failed_at = ? WHERE id = 2`, at);
      case 'earlier retry': return void sql.exec(`UPDATE webhooks SET cursor_seq = 512, tries = 1, retry_stage = 1,
        retry_seq = 513, failed_at = ? WHERE id = 3`, at);
      case 'hole': return void sql.exec('DELETE FROM events WHERE seq = ?', at);
      case 'interrupt scan': {
        const plan = this.db.webhook_plan.bind(this.db);
        this.db.webhook_plan = (...args) => {
          this.db.webhook_plan = plan;
          plan(...args);
          throw Error('interrupted after scanning');
        };
        break;
      }
      case 'backlog':
        // Every fourth event is public. The others are private, direct or for one user.
        sql.exec(`WITH RECURSIVE n(i) AS (VALUES(8) UNION ALL SELECT i+1 FROM n WHERE i < ?)
          INSERT INTO events (seq, at, type, channel_id, user_id, payload)
          SELECT i, e.at, e.type, e.channel_id, e.user_id, e.payload FROM n JOIN events e ON e.seq = 5 - i % 4`, size);
        sql.exec(`UPDATE webhooks SET cursor_seq = CASE id WHEN 2 THEN 1 WHEN 3 THEN 5 WHEN 4 THEN 128 ELSE 299 END
          WHERE kind = 'outgoing'`);
        sql.exec(`UPDATE webhooks SET tries = 2, retry_stage = 2, retry_seq = CASE id WHEN 2 THEN 5 ELSE 132 END,
          failed_at = ? WHERE id IN (2,4)`, at);
        break;
      case 'measure': {
        this.db?.free();
        const exec = (...args) => {
          const cursor = sql.exec(...args);
          const rows = Array.from(cursor.raw());
          this.read += cursor.rowsRead;
          return { raw: () => rows };
        };
        this.db = open({ transactionSync: work => storage.transactionSync(work), sql: { exec } }, 'workspace');
        this.read = 0;
        break;
      }
      case 'younger': return void sql.exec('UPDATE events SET at = ? WHERE seq = 5', at);
      case 'gap': return void sql.exec('DELETE FROM events WHERE seq < 5');
      case 'no hooks': return void sql.exec('DELETE FROM webhooks');
      case 'rollback': return void sql.exec(`CREATE TRIGGER refuse BEFORE DELETE ON events
        WHEN OLD.seq = 4 BEGIN SELECT RAISE(ABORT, 'interrupted expiry'); END`);
      case 'interrupt': {
        const expiry = this.db.event_expiry.bind(this.db);
        this.db.event_expiry = () => {
          if (at-- > 0) return expiry();
          this.db.event_expiry = expiry;
          throw Error('interrupted scheduling');
        };
        break;
      }
      case 'old key': {
        const key = { id: at, address: `team-${at}`, generation: 0, stamp: 'test' };
        try { this.db.expire_events(JSON.stringify(key), BigInt(this.now)); } catch { return false; }
        return true;
      }
      case 'reset': {
        try { this.db.replay(at); } catch (error) { return error.message === 'Reset'; }
        return false;
      }
    }
  }
  browsers({ users, count, host, p256dh, auth }) {
    const sql = this.ctx.storage.sql;
    const workspace = sql.exec('SELECT server_id FROM workspace').one().server_id;
    for (let user = 2; user <= users + 1; user++) {
      sql.exec(`INSERT OR IGNORE INTO users (id, kind, account, handle, name, created_at)
                VALUES (?, 'human', ?, ?, 'Reader', 1)`, user, new Uint8Array(16).fill(10 + user).buffer, `reader${user}`);
      sql.exec('INSERT OR IGNORE INTO members (user_id, channel_id, joined_at) VALUES (?, 1, 1)', user);
      for (let browser = 1; browser <= count; browser++) {
        sql.exec(`INSERT INTO push_subscriptions(user_id, session_id, endpoint, p256dh, auth, created_at)
                  VALUES (?, ?, ?, ?, ?, 1)`, user, user, `https://${host}/${workspace}/${user}/${browser}`, p256dh, auth);
      }
    }
  }
  // Measure only the SQL values passed to Wasm, not the contents of any browser's row.
  measurePushReads() {
    const storage = this.ctx.storage;
    const exec = (...args) => {
      const rows = Array.from(storage.sql.exec(...args).raw());
      this.maxRows = Math.max(this.maxRows, rows.length);
      for (const row of rows) for (const value of row) {
        if (typeof value === 'string') this.maxText = Math.max(this.maxText, value.length);
      }
      return { raw: () => rows };
    };
    this.db?.free();
    this.db = open({ transactionSync: work => storage.transactionSync(work), sql: { exec } }, 'workspace');
    this.maxRows = this.maxText = 0;
  }
  pushReadSizes() { return [this.maxRows, this.maxText]; }
  pushRows() {
    const sql = this.ctx.storage.sql;
    const rows = sql.exec('SELECT * FROM push_queue ORDER BY id').toArray();
    return JSON.stringify({ rows, messages: sql.exec('SELECT count(*) AS n FROM messages').one().n,
      events: sql.exec("SELECT count(*) AS n FROM events WHERE type = 'message.created'").one().n,
      browsers: sql.exec('SELECT count(*) AS n FROM push_subscriptions').one().n });
  }
  // Reopen a populated Workspace at the original identity stamp, without any alarm hints.
  async beforeExpiry(at) {
    const storage = this.ctx.storage;
    await storage.deleteAlarm();
    storage.kv.delete('webhooks');
    storage.transactionSync(() => {
      storage.sql.exec('UPDATE events SET at = ?', at);
      storage.sql.exec(`DROP TABLE rate_buckets;
        DROP TRIGGER push_insert; DROP TRIGGER push_change; DROP TRIGGER push_remove; DROP TRIGGER push_cancel;
        DROP TABLE push_queue; DROP TABLE push_browsers; DROP TRIGGER webhook_retry_reset;
        ALTER TABLE webhooks DROP COLUMN retry_seq; ALTER TABLE webhooks DROP COLUMN retry_stage;
        UPDATE moot_schema SET version = version - 5;`);
    });
  }
  oldSubscriptions(size) {
    this.ctx.storage.sql.exec(`INSERT INTO users (id,kind,account,handle,name,created_at) VALUES (2,'human',zeroblob(16),'reader','Reader',1)`);
    this.ctx.storage.sql.exec(`WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < ?)
      INSERT INTO push_subscriptions(user_id, session_id, endpoint, p256dh, auth, created_at, off)
      SELECT 2, CASE WHEN i <= 65 THEN 100 ELSE i + 100 END, 'https://fcm.googleapis.com/'||i,
             'not-a-key', 'not-an-auth-secret', 1, i % 2 FROM n`, size);
  }
  subscriptions() {
    return Array.from(this.ctx.storage.sql.exec('SELECT user_id, session_id, off, endpoint FROM push_subscriptions ORDER BY id').raw());
  }
  changePush(what) {
    const sql = this.ctx.storage.sql;
    switch (what) {
      case 'move opt-out': return void sql.exec(`UPDATE push_subscriptions SET session_id =
        (SELECT session_id FROM push_subscriptions WHERE NOT off LIMIT 1) WHERE off`);
      case 'rollback refresh': return void sql.exec(`CREATE TRIGGER refuse AFTER INSERT ON push_subscriptions
        BEGIN SELECT RAISE(ABORT, 'after subscription insert'); END`);
      case 'rollback expiry': return void sql.exec(`CREATE TRIGGER refuse AFTER DELETE ON push_subscriptions
        BEGIN SELECT RAISE(ABORT, 'after subscription delete'); END`);
      case 'rollback': return void sql.exec(`CREATE TRIGGER refuse BEFORE INSERT ON events
        BEGIN SELECT RAISE(ABORT, 'after notification insert'); END`);
      case 'allow': return void sql.exec('DROP TRIGGER refuse');
      case 'mute': return void sql.exec("UPDATE members SET notify = 'none' WHERE user_id = 2");
      case 'unmute': return void sql.exec('UPDATE members SET notify = NULL WHERE user_id = 2');
      case 'replace': return void sql.exec("UPDATE push_subscriptions SET endpoint = endpoint || '/fresh'");
      case 'renew': return void sql.exec('UPDATE push_subscriptions SET off = FALSE');
      case 'other session': return void sql.exec('UPDATE push_subscriptions SET session_id = 1');
      case 'delete': return void sql.exec("UPDATE messages SET deleted_at = 1, text = ''");
      case 'broken': return void sql.exec("UPDATE push_subscriptions SET auth = 'broken'");
    }
  }
  async seedPushes() {
    const sql = this.ctx.storage.sql;
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (1, ?, 'push', 'write', 1, ?)`,
      await hash('moot_not-a-real-writer'), Date.now());
    for (const [user, device] of [[1, 'phone'], [1, 'desk'], [2, 'tablet'], [2, 'laptop']]) {
      sql.exec(`INSERT INTO push_subscriptions (user_id, session_id, endpoint, p256dh, auth, created_at)
                VALUES (?, ?, ?, 'not-a-key', 'not-an-auth-secret', ?)`, user, user, `https://push.example/${device}`, Date.now());
    }
  }
  pushes() {
    return Array.from(this.ctx.storage.sql.exec('SELECT id, user_id, off FROM push_subscriptions ORDER BY id').raw());
  }
  breakPushKey() { this.ctx.storage.sql.exec('UPDATE workspace SET push_key = zeroblob(32)'); }

  // Use an initialized Workspace with an owner, a member and the owner's private channel.
  async seedWebhookOperations(now) {
    this.now = now;
    const sql = this.ctx.storage.sql;
    const at = Date.now();
    for (const name of ['temporary', 'manage', 'unused']) {
      sql.exec(`INSERT INTO tokens (user_id, hash, name, may, manage_until, created_by, created_at)
                VALUES (1, ?, ?, 'manage', ?, 1, ?)`, await hash(`moot_not-a-real-${name}`), name, at + day, at);
    }
    sql.exec(`INSERT INTO users (kind, handle, name, created_at) VALUES ('bot', 'alerts', 'Alerts', ?)`, at);
    sql.exec(`INSERT INTO channels (kind, dm_key, created_by, created_at) VALUES ('dm', '1-3', 1, ?)`, at);
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (3, 2, ?), (3, 3, ?), (1, 3, ?)', at, at, at);
    sql.exec(`INSERT INTO messages (channel_id, user_id, text, created_at) VALUES (2, 3, 'Earlier post', ?)`, at);
    sql.exec(`INSERT INTO webhooks (kind, name, channel_id, user_id, hash, created_by, created_at)
              VALUES ('incoming', 'Alerts', 2, 3, ?, 1, ?)`, await hash('not-a-real-incoming-secret'), at);
    // The last two events are the public join and a private read update.
    this.seedReader(1, sql.exec('SELECT max(seq) - 2 AS cursor FROM events').one().cursor);
  }
  async seedIncoming(now) {
    await this.seed();
    await this.seedWebhookOperations(now);
    const sql = this.ctx.storage.sql;
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (3, 1, ?)', now);
    sql.exec('UPDATE webhooks SET channel_id = 1 WHERE id = 1');
    sql.exec('UPDATE webhooks SET cursor_seq = (SELECT max(seq) FROM events) WHERE id = 2');
    sql.exec("INSERT INTO users (kind, handle, name, created_at) VALUES ('bot', 'builder', 'Builder', ?)", now);
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (4, 2, ?)', now);
    sql.exec(`INSERT INTO webhooks (kind, name, channel_id, user_id, hash, created_by, created_at)
              VALUES ('incoming', 'Builder', 2, 4, ?, 1, ?)`, await hash('not-a-real-second-secret'), now);
  }
  incomingState() {
    const sql = this.ctx.storage.sql;
    const rows = statement => sql.exec(statement).toArray();
    return JSON.stringify({
      hooks: rows("SELECT id, arrived_at, failed_at, reason, tries FROM webhooks WHERE kind = 'incoming' ORDER BY id"),
      charges: rows('SELECT kind, owner, full_at, charged_at FROM rate_buckets ORDER BY kind, owner'),
      messages: rows('SELECT id, user_id, channel_id, text, nonce FROM messages WHERE id > 1 ORDER BY id'),
      mentions: rows('SELECT * FROM mentions ORDER BY user_id, message_id'),
      events: rows("SELECT channel_id, message_id, payload FROM events WHERE type = 'message.created' ORDER BY seq"),
      queued: rows('SELECT * FROM push_queue ORDER BY id'),
    });
  }
  changeIncoming(change) {
    const sql = this.ctx.storage.sql;
    switch (change) {
      case 'deactivate': return void sql.exec('UPDATE users SET deactivated_at = 1 WHERE id = 3');
      case 'owner out': return void sql.exec('UPDATE users SET deactivated_at = 1 WHERE id = 1');
      case 'restore': return void sql.exec("UPDATE users SET deactivated_at = NULL, role = CASE id WHEN 1 THEN 'owner' ELSE role END");
      case 'archive': return void sql.exec('UPDATE channels SET archived_at = 1 WHERE id = 2');
      case 'leave': return void sql.exec('DELETE FROM members WHERE user_id = 4 AND channel_id = 2');
      case 'delete': return void sql.exec('DELETE FROM webhooks WHERE id = 3');
      case 'refuse note': return void sql.exec(`CREATE TRIGGER refuse BEFORE UPDATE OF arrived_at ON webhooks
        BEGIN SELECT RAISE(ABORT, 'private statistics failure'); END`);
      case 'replan': {
        const plan = this.db.webhook_plan.bind(this.db);
        this.db.webhook_plan = () => { this.db.webhook_plan = plan; throw Error('private replan failure'); };
        break;
      }
    }
  }
  seedReader(creator, cursor = 0) {
    this.ctx.storage.sql.exec(`INSERT INTO webhooks (kind, name, url, secret, cursor_seq, created_by, created_at)
      VALUES ('outgoing', 'Reader', 'https://hooks.example:8443/not-a-real-path?key=not-a-real-query',
        'whsec_not/a/real/key/not/a/real/key/not/a/real/00=', ?, ?, ?)`, cursor, creator, Date.now());
  }
  savedCounts() { return this.ctx.storage.kv.get('webhook-counts'); }
  staleCounts(preserve = false) {
    // Missed removals filled the allotted space. None belongs to the current reader.
    const { owner, hooks } = JSON.parse(this.savedCounts());
    const [old] = Object.values(hooks);
    const stale = preserve ? hooks : {};
    for (let i = Object.keys(stale).length; i < 50; i++) stale[100 + i] = old;
    this.webhookCounts(JSON.stringify({ owner, hooks: stale }));
  }
  webhookEffects() {
    const sql = this.ctx.storage.sql;
    const actions = sql.exec(`SELECT by_id, key, token_id, asked_by, "on", target_id, channel_id
      FROM actions WHERE op = 'webhook.delete' ORDER BY seq`).toArray();
    const events = sql.exec(`SELECT channel_id, user_id, payload FROM events WHERE type = 'user.deactivated'`).toArray();
    const bot = sql.exec(`SELECT deactivated_at, (SELECT count(*) FROM messages WHERE user_id = 3 AND deleted_at IS NULL) AS posts
      FROM users WHERE id = 3`).one();
    const channels = sql.exec('SELECT channel_id FROM members WHERE user_id = 3 ORDER BY channel_id').toArray();
    return JSON.stringify({ actions, events, bot, channels });
  }
  async runHooks(now, answer, interrupt) {
    this.now = now;
    this.answer = answer;
    this.held = undefined;
    this.posts = [];
    const counts = this.webhookCounts;
    if (interrupt === 'counts') {
      this.webhookCounts = value => {
        if (value !== undefined) throw Error('private counters failure');
        return counts();
      };
    } else if (interrupt) {
      const finish = this.db.finish_webhook.bind(this.db);
      this.db.finish_webhook = (...args) => {
        if (interrupt === 'after') finish(...args);
        throw Error('lost outcome');
      };
    }
    // Manual clock turns wait for their own batch. Real alarms use the production follow-up path.
    this.trackAttempts = attempts => Promise.all(attempts);
    try { await this.alarm(); } catch { return false; } finally { this.webhookCounts = counts; }
    return this.posts;
  }
  async hookState() {
    const storage = this.ctx.storage;
    const hooks = storage.sql.exec(`SELECT id, cursor_seq, tries, failed_at, arrived_at, reason, missed, retry_seq, retry_stage
      FROM webhooks WHERE kind = 'outgoing' ORDER BY id`).toArray();
    const { expiry } = storage.sql.exec(`SELECT (SELECT at FROM events WHERE seq < (SELECT max(seq) FROM events)
      ORDER BY seq LIMIT 1) + ? AS expiry`, 30 * day).one();
    return { hooks, expiry, alarm: await storage.getAlarm(), hints: storage.kv.get('webhooks'),
      posted: this.posts.length, aborted: this.aborted };
  }
  changeHook(change) {
    const sql = this.ctx.storage.sql;
    switch (change) {
      case 'url': return void sql.exec("UPDATE webhooks SET url = 'https://other.example/' WHERE id = 2");
      case 'key': return void sql.exec("UPDATE webhooks SET secret = 'broken' WHERE id = 2");
      case 'delete': return void sql.exec('DELETE FROM webhooks WHERE id = 2');
      case 'cursor': return void sql.exec('UPDATE webhooks SET cursor_seq = 5, missed = 1 WHERE id = 2');
      case 'one event': return void sql.exec(`DELETE FROM events WHERE seq <> 6;
        UPDATE webhooks SET cursor_seq = 5 WHERE kind = 'outgoing'`);
      case 'reset': return void sql.exec('UPDATE webhooks SET cursor_seq = 99 WHERE id = 2');
      case 'append': return void sql.exec(`INSERT INTO events(seq, at, type, payload)
        SELECT 8, at, type, payload FROM events WHERE seq = 6`);
      case 'demote': return void sql.exec("UPDATE users SET role = 'member' WHERE id = 1");
      case 'purge': return void sql.exec('UPDATE workspace SET purging = 1');
      case 'promote member': return void sql.exec("UPDATE users SET role = 'admin' WHERE id = 2");
      case 'demote member': return void sql.exec("UPDATE users SET role = 'member' WHERE id = 2");
      case 'expire token': return void sql.exec("UPDATE tokens SET manage_until = 0 WHERE name = 'temporary'");
      case 'revoke token': return void sql.exec("DELETE FROM tokens WHERE name = 'temporary'");
      case 'refuse action':
        return void sql.exec(`CREATE TRIGGER refuse BEFORE INSERT ON actions
          BEGIN SELECT RAISE(ABORT, 'private action failure'); END`);
      case 'allow write': return void sql.exec('DROP TRIGGER refuse');
      case 'refuse pass-over':
        return void sql.exec(`CREATE TRIGGER refuse BEFORE UPDATE OF cursor_seq ON webhooks
          BEGIN SELECT RAISE(ABORT, 'interrupted pass-over'); END`);
      case 'forget hints': return this.ctx.storage.kv.delete('webhooks');
      case 'disable': this.sendWebhook = undefined; break;
    }
  }
  alarmFault(change) {
    const storage = this.ctx.storage;
    if (!this.setAlarm) this.setAlarm = storage.setAlarm.bind(storage);
    this.alarmWrites = 0;
    if (!change) {
      storage.setAlarm = this.setAlarm;
      return;
    }
    storage.setAlarm = async at => {
      this.alarmWrites++;
      if (change === 'fail') throw Error('private alarm failure');
      await this.setAlarm(at);
      if (change === 'stale hook') this.generation(100);
      if (change === 'end hook') this.changeIncoming('deactivate');
      if (change === 'end invite') storage.sql.exec('UPDATE invites SET expires_at = 1');
      if (change === 'expire') this.changeHook('expire token');
      if (change === 'unused') storage.sql.exec("UPDATE tokens SET created_at = 1 WHERE name = 'unused'");
    };
  }
  renewInvite() { this.ctx.storage.sql.exec('UPDATE invites SET expires_at = ?', Date.now() + day); }
  alarmWriteCount() { return this.alarmWrites; }
  heldHooks() { return Array.from(this.sending, ([id, controller]) => [id, controller.signal.aborted]); }
  holdFirst() { this.answer = 'hold'; }
  setNow(now) { this.now = now; }
  repeatAlarm() { return this.alarm(); }
  resumeHook(now, answer) { this.now = now; this.release(answer); }
  armHooks(at) { return this.ctx.storage.setAlarm(at ?? Date.now()); }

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
  generation(value) { this.ctx.storage.sql.exec('UPDATE workspace SET generation = ?', value); }
  failGate(nth) {
    const storage = this.ctx.storage;
    const exec = (statement, ...args) => {
      if (/\bFROM workspace\b/.test(statement) && --nth === 0) {
        return storage.sql.exec('SELECT missing_column FROM workspace');
      }
      return storage.sql.exec(statement, ...args);
    };
    this.db?.free();
    this.db = open({ transactionSync: work => storage.transactionSync(work), sql: { exec } }, 'workspace');
  }
  replaceStamp(stamp) { this.ctx.storage.sql.exec('UPDATE workspace SET incarnation = ?', stamp); }
}
