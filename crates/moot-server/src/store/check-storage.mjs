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
  ordered() { return this.workspace().ordered(); }
  searchPages() { return this.workspace().search_pages(); }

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
      INSERT INTO channels (id, kind, name, created_by, created_at) VALUES (1, 'public', 'general', 1, 0);
      INSERT INTO messages (id, channel_id, user_id, text, created_at) VALUES (1, 1, 1, 'The Café opens', 0)`);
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
