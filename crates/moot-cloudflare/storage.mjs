// Only the object that owns the database can supply these functions. Never pass them over RPC.
import { Database } from './moot_cloudflare.js';

const execute = storage => (statement, values) => Array.from(storage.sql.exec(statement, ...values).raw());
export const empty = storage => Database.empty(execute(storage));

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
  return new Database(kind, run, execute(storage));
}
