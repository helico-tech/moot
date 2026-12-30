// Local workerd only. The Worker package must never import this fixture.
import { DurableObject } from 'cloudflare:workers';
import { open } from './storage.mjs';

export class Fixture extends DurableObject {
  published = [];
  fault = false;

  workspace() {
    const storage = this.ctx.storage;
    return this.db ??= open({
      sql: storage.sql,
      transactionSync: work => {
        const result = storage.transactionSync(() => {
          const ok = work();
          if (this.fault) throw Error('after event insert');
          return ok;
        });
        this.committed = true;
        if (this.loseReply) throw Error('lost commit reply');
        return result;
      },
    }, 'workspace');
  }

  values() { return this.workspace().values(); }
  limits(resumed) { return this.workspace().limits(resumed); }
  ordered() { return this.workspace().ordered(); }
  searchPages() { return this.workspace().search_pages(); }
  pushProtocol() { return this.workspace().push_protocol(); }
  webhookStep(step, fault = false) {
    const db = this.workspace();
    this.fault = fault;
    try { return db.webhook_step(step); } finally { this.fault = false; }
  }
  signedPost(now) { return this.workspace().signed_post(BigInt(now)); }

  uploadMetadata(step, loseReply = false) {
    const db = this.workspace();
    this.loseReply = loseReply;
    this.committed = false;
    try {
      const status = db.upload_metadata(step);
      if (loseReply && !this.committed) throw Error('did not commit');
      return status;
    } finally { this.loseReply = false; }
  }

  rename(index, fault) {
    const db = this.workspace();
    this.fault = fault;
    this.committed = false;
    try {
      return db.rename(index, text => this.published.push(this.committed ? text : 'uncommitted'));
    } finally { this.fault = false; }
  }

  history() { return JSON.stringify(this.published); }
  nameOfTeam() { return this.ctx.storage.sql.exec('SELECT name FROM workspace').one().name; }
  replay(cursor) { return JSON.stringify(this.workspace().replay(cursor)); }

  // Only test setup uses raw SQL. Application migrations are compiled into Rust.
  seed(which) {
    const sql = this.ctx.storage.sql;
    if (which === 'unknown') return void sql.exec('CREATE TABLE other(id INTEGER)');
    sql.exec(`CREATE TABLE moot_schema(singleton INTEGER PRIMARY KEY, kind TEXT, version INTEGER);
      INSERT INTO moot_schema VALUES (1, 'workspace', 1)`);
    if (which === 'newer') return void sql.exec('UPDATE moot_schema SET version = 9999');
    if (which === 'missing') return void sql.exec('DELETE FROM moot_schema');
    sql.exec(this.env.FIRST);
    sql.exec(`INSERT INTO users (id, kind, handle, name, role, created_at) VALUES (1, 'bot', 'ada', 'Ada', 'member', 0);
      INSERT INTO users (id, account, kind, handle, name, role, created_at) VALUES (2, zeroblob(16), 'human', 'ben', 'Ben', 'owner', 0);
      INSERT INTO tokens (user_id, name, hash, created_by, created_at) VALUES
        (1, 'bot', x'01', 2, 0), (2, 'person', x'02', 2, 0);
      INSERT INTO invites (id, hash, created_by, created_at, expires_at, max_uses, uses, revoked_at)
        VALUES (17, x'03', 2, 1, 8, 5, 3, 6);
      INSERT INTO channels (id, kind, name, created_by, created_at) VALUES (1, 'public', 'general', 1, 0);
      INSERT INTO messages (id, channel_id, user_id, text, created_at) VALUES (1, 1, 1, 'The Café opens', 0)`);
  }

  stamp(kind, source) {
    const sql = this.ctx.storage.sql, files = JSON.parse(source);
    for (const file of files) sql.exec(`${file}\n;\nSELECT 1;`);
    sql.exec('CREATE TABLE moot_schema(singleton INTEGER PRIMARY KEY, kind TEXT, version INTEGER)');
    sql.exec('INSERT INTO moot_schema VALUES (1, ?, ?)', kind, files.length);
  }

  seedLogRun() {
    this.ctx.storage.transactionSync(() => {
      this.stamp('server', this.env.BEFORE_LOG_RUN);
      this.ctx.storage.sql.exec(`INSERT INTO temporary_log VALUES (1, zeroblob(32), 11, 100, 60100, 'debug', 'off')`);
    });
    return this.logRun();
  }
  logRun() {
    const { version, ...row } = this.ctx.storage.sql.exec('SELECT * FROM temporary_log').one();
    return JSON.stringify({ ...row, version: Array.from(new Uint8Array(version)) });
  }

  seedDebt(kind, files, addresses) {
    const sql = this.ctx.storage.sql;
    this.ctx.storage.transactionSync(() => {
      this.stamp(kind, files ? JSON.stringify(files) : kind === 'server' ? this.env.BEFORE_SERVER : this.env.BEFORE_WORKSPACE);
      for (const key of kind === 'server' ? ['session', 'token', 'creator'] : ['token']) {
        sql.exec(`INSERT INTO rate_buckets (kind, owner, full_at, charged_at) VALUES
          (?, 1, 15100, 100), (?, 2, 15100, NULL)`, key, key);
      }
      if (addresses) {
        for (const [i, key] of ['anonymous', 'session', 'site', 'token'].entries()) {
          sql.exec('INSERT INTO address_buckets VALUES (?, ?, ?, ?)', key, new Uint8Array(32).fill(i).buffer, 15100 + i, 100 + i);
        }
        sql.exec('INSERT INTO report_clock VALUES (1, 123, 42)');
        sql.exec(`INSERT INTO report_windows VALUES (1, '[1123]', 1123)`);
      }
    });
    return this.debt(addresses);
  }
  debt(addresses) {
    const sql = this.ctx.storage.sql;
    const rows = statement => sql.exec(statement).toArray();
    const debt = rows('SELECT * FROM rate_buckets INDEXED BY rate_buckets_full ORDER BY kind, owner');
    if (addresses) {
      for (const index of ['address_buckets_full', 'address_buckets_charged']) {
        debt.push(...rows(`SELECT kind, hex(address), full_at, charged_at FROM address_buckets INDEXED BY ${index} ORDER BY kind`));
      }
      debt.push(...rows('SELECT * FROM report_clock'), ...rows('SELECT * FROM report_windows INDEXED BY report_windows_last'));
    }
    return JSON.stringify(debt);
  }
  addressRules() {
    const sql = this.ctx.storage.sql;
    for (const values of ["'unknown', zeroblob(32), 0, 0", "'webhook', zeroblob(31), 0, 0",
      "'webhook', zeroblob(32), NULL, 0", "'webhook', zeroblob(32), 0, NULL",
      "NULL, zeroblob(32), 0, 0", "'webhook', NULL, 0, 0",
      "'webhook', zeroblob(32), 'wrong', 0", "'anonymous', zeroblob(32), 0, 0"]) {
      try { sql.exec(`INSERT INTO address_buckets VALUES (${values})`); } catch { continue; }
      return false;
    }
    return true;
  }
  hookLimits(kind, resumed) {
    const db = open(this.ctx.storage, kind);
    try { return (resumed || db.upgraded_limits()) && db.webhook_limits(resumed); } finally { db.free(); }
  }

  refill(kind) {
    const db = open(this.ctx.storage, kind);
    try { return db.upgraded_limits(); } finally { db.free(); }
  }

  async rateClock(kind) {
    const storage = this.ctx.storage, sql = storage.sql, db = open(storage, kind);
    const original = Date.now, passes = [];
    try {
      // More than two full correction batches. The partial token debt must stay exact.
      sql.exec(`WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 129)
        INSERT INTO rate_buckets SELECT 'token', i, 134999, 120000 FROM n`);
      sql.exec(`INSERT INTO rate_buckets VALUES ('token', 130, 54000, NULL)`);
      const retry = kind === 'server' ? 60_000 : 1000;
      for (const at of [100, 1100, 2100, 62100, 62100 + retry, 62100 + 2 * retry]) {
        Date.now = () => at;
        const wake = kind === 'server' ? db.server_expiry(true) : db.workspace_expiry(BigInt(at), true);
        const groups = sql.exec(`SELECT charged_at, full_at, count(*) FROM rate_buckets
          INDEXED BY rate_buckets_charged GROUP BY charged_at, full_at ORDER BY charged_at`).raw();
        passes.push([wake ?? null, ...groups]);
      }
      return JSON.stringify(passes);
    } finally { Date.now = original; db.free(); }
  }

  prefix(kind, files) {
    const { storage } = this.ctx;
    storage.transactionSync(() => {
      if (kind === 'workspace') this.seed('first');
      else storage.sql.exec('CREATE TABLE moot_schema(singleton INTEGER PRIMARY KEY, kind TEXT, version INTEGER)');
      for (const sql of files.slice(kind === 'workspace' ? 1 : 0)) storage.sql.exec(`${sql}\n;\nSELECT 1;`);
      if (kind === 'server') {
        storage.sql.exec(`INSERT INTO accounts (uid, handle, name, server_admin, created_at)
          VALUES (zeroblob(16), 'ana', 'Ana', 1, 1);
          INSERT INTO sessions (account_id, hash, created_at, verified_at, last_used_at)
          VALUES (1, zeroblob(32), 2, 3, 4)`);
        if (files.length >= 9) storage.sql.exec(`INSERT INTO rate_buckets(kind, owner, full_at, charged_at) VALUES ('session',1,500,450)`);
        if (files.length >= 11) storage.sql.exec(`INSERT INTO link_limits VALUES (zeroblob(32), 1234, 234);
          INSERT INTO access_keys VALUES (zeroblob(32), 'rescue', zeroblob(32), 1, 0, 100)`);
      }
      storage.sql.exec('INSERT OR REPLACE INTO moot_schema VALUES (1, ?, ?)', kind, files.length);
    });
  }

  serverPrefix(count) {
    const sql = this.ctx.storage.sql;
    return [sql.exec('SELECT last_used_at FROM sessions JOIN accounts ON accounts.id = sessions.account_id WHERE server_admin').one().last_used_at,
      count >= 9 && sql.exec("SELECT full_at - charged_at AS debt FROM rate_buckets WHERE kind = 'session' AND owner = 1").one().debt,
      count >= 11 && sql.exec('SELECT full_at - charged_at AS debt FROM link_limits').one().debt,
      count >= 11 && sql.exec('SELECT used_at FROM access_keys WHERE NOT active').one().used_at];
  }

  migrate(kind, fault) {
    const storage = this.ctx.storage;
    try {
      const db = open({
        transactionSync: work => storage.transactionSync(() => {
          const result = work();
          if (fault === 'commit') throw Error('private driver details');
          return result;
        }),
        sql: { exec(statement, ...values) {
          if (fault === 'backfill' && statement.includes('CREATE TABLE loose_uploads')) {
            storage.sql.exec(`INSERT INTO files(id, user_id, message_id, name, type, size, sha256, created_at) VALUES
                (1, 1, 1, 'sent', 'text/plain', 1, 'shared', 10), (2, 1, NULL, 'avatar', 'image/png', 1, 'shared', 20),
                (3, 1, NULL, 'loose', 'text/plain', 1, 'shared', 30);
              UPDATE users SET avatar_file_id = 2 WHERE id = 1;
              INSERT INTO upload_objects VALUES ('shared', 'kept'), ('unused', 'old')`);
          }
          if (fault === 'sql' && statement.includes('CREATE TABLE push')) {
            return storage.sql.exec('CREATE TABLE partial(id INTEGER); invalid_private_sql');
          }
          return storage.sql.exec(statement, ...values);
        } },
      }, kind);
      try { return db.version; } finally { db.free(); }
    } catch (e) { return e.message; }
  }

  backfill() {
    const rows = table => this.ctx.storage.sql.exec(`SELECT * FROM ${table}`).toArray();
    return JSON.stringify([rows('loose_uploads'), rows('upload_objects'), rows('upload_cleanup').map(r => r.object_key)]);
  }

  state() {
    const sql = this.ctx.storage.sql;
    const tables = sql.exec("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name").toArray().map(r => r.name);
    const version = tables.includes('moot_schema') ? sql.exec('SELECT version FROM moot_schema').toArray()[0]?.version : null;
    return JSON.stringify({ tables, version });
  }

  inviteUpgrade() {
    const { sql } = this.ctx.storage;
    const old = sql.exec(`SELECT id FROM invites WHERE hash = x'03' AND created_by = 2 AND created_at = 1
      AND expires_at = 8 AND max_uses = 5 AND uses = 3 AND revoked_at = 6`).one();
    sql.exec('DELETE FROM invites');
    const fresh = sql.exec(`INSERT INTO invites (hash, created_by, created_at, expires_at)
      VALUES (x'04', 2, 9, 10) RETURNING id`).one();
    return [old.id, fresh.id];
  }

  tokenKinds() {
    return this.ctx.storage.sql.exec('SELECT human FROM tokens ORDER BY id').toArray().map(row => row.human);
  }

  index() {
    const sql = this.ctx.storage.sql;
    const found = word => sql.exec('SELECT count(*) AS n FROM messages_fts WHERE messages_fts MATCH ?1', word).one().n;
    const counts = [found('cafe'), found('bakery')];
    sql.exec("UPDATE messages SET text='The bakery opens'");
    counts.push(found('cafe'), found('bakery'));
    sql.exec('DELETE FROM messages');
    counts.push(found('bakery'));
    sql.exec("INSERT INTO messages (channel_id, user_id, text, created_at) VALUES (1, 1, 'New arrival', 1)");
    counts.push(found('arrival'));
    return JSON.stringify(counts);
  }
}
