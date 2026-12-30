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
  ordered() { return this.workspace().ordered(); }
  searchPages() { return this.workspace().search_pages(); }
  pushProtocol() { return this.workspace().push_protocol(); }
  webhookStep(step, fault = false) {
    const db = this.workspace();
    this.fault = fault;
    try { return db.webhook_step(step); } finally { this.fault = false; }
  }
  signedPost(now) { return this.workspace().signed_post(BigInt(now)); }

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

  seedDebt(kind, files, addresses) {
    const sql = this.ctx.storage.sql;
    this.ctx.storage.transactionSync(() => {
      for (const file of files) sql.exec(`${file}\n;\nSELECT 1;`);
      sql.exec('CREATE TABLE moot_schema(singleton INTEGER PRIMARY KEY, kind TEXT, version INTEGER)');
      sql.exec('INSERT INTO moot_schema VALUES (1, ?, ?)', kind, files.length);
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
