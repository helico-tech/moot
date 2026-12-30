// Local inspection deployment only. No fetch handler. Use the same namespace as the stopped app.
import './worker.mjs'; // Initialize the default Wasm used by Fixture.migrate.
import { Fixture } from './check-storage.mjs';

class Inspection extends Fixture {
  future(kind) {
    return this.ctx.storage.sql.exec('UPDATE moot_schema SET version = version + 1 WHERE kind = ? RETURNING version', kind).one().version;
  }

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
    return Array.from(new Uint8Array(digest)).join('.');
  }
}

export class Server extends Inspection {}
export class Workspace extends Inspection {}
