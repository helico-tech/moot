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
        return result;
      },
    }, 'workspace');
  }

  values() { return this.workspace().values(); }
  limits(resumed) { return this.workspace().limits(resumed); }
  ordered() { return this.workspace().ordered(); }
  searchPages() { return this.workspace().search_pages(); }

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

  seedDebt(kind) {
    const sql = this.ctx.storage.sql;
    this.ctx.storage.transactionSync(() => {
      this.stamp(kind, kind === 'server' ? this.env.BEFORE_SERVER : this.env.BEFORE_WORKSPACE);
      for (const key of kind === 'server' ? ['session', 'token', 'creator'] : ['token']) {
        sql.exec(`INSERT INTO rate_buckets (kind, owner, full_at, charged_at) VALUES
          (?, 1, 15100, 100), (?, 2, 15100, NULL)`, key, key);
      }
    });
    return this.debt();
  }

  debt() {
    // INDEXED BY fails if the migration lost the expiry index.
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT kind, owner, full_at, charged_at
      FROM rate_buckets INDEXED BY rate_buckets_full ORDER BY kind, owner`).toArray());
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
        const wake = kind === 'server' ? await db.repair(() => { throw Error('Unexpected handoff'); })
          : db.workspace_expiry(true);
        const groups = sql.exec(`SELECT charged_at, full_at, count(*) FROM rate_buckets
          INDEXED BY rate_buckets_charged GROUP BY charged_at, full_at ORDER BY charged_at`).raw();
        passes.push([wake ?? null, ...groups]);
      }
      return JSON.stringify(passes);
    } finally { Date.now = original; db.free(); }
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
          if (fault === 'sql' && statement.includes('CREATE TABLE push')) {
            return storage.sql.exec('CREATE TABLE partial(id INTEGER); invalid_private_sql');
          }
          return storage.sql.exec(statement, ...values);
        } },
      }, kind);
      try { return db.version; } finally { db.free(); }
    } catch (e) { return e.message; }
  }

  state() {
    const sql = this.ctx.storage.sql;
    const tables = sql.exec("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name").toArray().map(r => r.name);
    const version = tables.includes('moot_schema') ? sql.exec('SELECT version FROM moot_schema').toArray()[0]?.version : null;
    return JSON.stringify({ tables, version });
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
