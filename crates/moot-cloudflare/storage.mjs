// Only the object that owns the database can supply these functions. Never pass them over RPC.
import { Database } from './moot_cloudflare.js';

export function open(storage, kind) {
  const run = (work, readOnly) => {
    // Like native SQLite, a read never commits, even if a statement changed the schema.
    const read = {};
    try {
      return storage.transactionSync(() => {
        if (work() !== true) throw new Error('Transaction refused');
        if (readOnly) throw read;
        return true;
      });
    } catch (error) {
      if (error === read) return true;
      throw error;
    }
  };
  const exec = (statement, values) => Array.from(storage.sql.exec(statement, ...values).raw());
  return new Database(kind, run, exec);
}
