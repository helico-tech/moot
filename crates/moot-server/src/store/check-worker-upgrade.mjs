// Local inspection deployment only. No fetch handler. Use the same namespace as the stopped app.
import { Server as AppServer, Workspace as AppWorkspace } from './worker.mjs';
import { Fixture } from './check-storage.mjs';

class Inspection extends Fixture {
  future(kind) {
    return this.ctx.storage.sql.exec('UPDATE moot_schema SET version = version + 1 WHERE kind = ? RETURNING version', kind).one().version;
  }

  async arm(at) {
    if (this instanceof Workspace) this.ctx.storage.kv.put('deadlines', { expiry: at, membership: at + 30_000 });
    await this.ctx.storage.setAlarm(at);
  }
  deadlines() { return this.ctx.storage.kv.get('deadlines'); }
  async erase() { await this.ctx.storage.deleteAll(); }

  // Run a fresh application instance against this storage, without a public test route.
  async cold(at, fault) {
    const storage = this.ctx.storage;
    const transaction = storage.transactionSync.bind(storage);
    let opened = false;
    if (fault) storage.transactionSync = work => transaction(() => {
      if (fault === 'before') throw Error('Interrupted before stamp check');
      if (fault === 'cleanup' && opened) throw Error('Interrupted during cleanup');
      const ok = work();
      if (fault === 'commit') throw Error('Interrupted after stamp check');
      opened = true;
      return ok;
    });
    try {
      const App = this instanceof Workspace ? AppWorkspace : AppServer;
      const instance = new App(this.ctx, this.env);
      if (at) instance.now = () => at;
      await instance.alarm();
      return 'ok';
    } catch { return 'refused'; }
    finally { if (fault) storage.transactionSync = transaction; }
  }

  // Observe one real workerd delivery without causing platform retries or writing a receipt to KV.
  async fire() {
    this.delivery = null;
    await this.ctx.storage.setAlarm(Date.now());
  }
  async alarm() { this.delivery = await this.cold(); }
  delivered() { return this.delivery; }

  // Compare application DDL, rows (including blobs) and private key-value data. No rows leave the object.
  async fingerprint() {
    const sql = this.ctx.storage.sql;
    const schema = sql.exec(`SELECT type, name, sql FROM sqlite_schema
      WHERE name NOT GLOB '_cf_*' ORDER BY type, name`).toArray();
    const rows = schema.filter(item => item.type === 'table').map(({ name }) => {
      if (!/^[a-z0-9_]+$/.test(name)) throw Error('Unexpected table');
      return Array.from(sql.exec(`SELECT * FROM "${name}"`).raw());
    });
    const data = JSON.stringify([schema, rows, [...this.ctx.storage.kv.list()]], (_, value) =>
      value instanceof ArrayBuffer ? Array.from(new Uint8Array(value)) : value);
    const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(data));
    return JSON.stringify({ data: Array.from(new Uint8Array(digest)).join('.'), alarm: await this.ctx.storage.getAlarm() });
  }
}

export class Server extends Inspection {}
export class Workspace extends Inspection {}
