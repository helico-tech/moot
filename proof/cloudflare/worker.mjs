// Local RPC only. Never expose the test setup, session bridge or fault controls over HTTP.
import { DurableObject } from 'cloudflare:workers';
import wasm from './moot_proof_bg.wasm';
import { initSync, Proof } from './moot_proof.js';

initSync({ module: wasm });

function checked(value) {
  if (typeof value === 'number' && !Number.isSafeInteger(value)) throw Error('Inexact SQLite integer');
  return value;
}

// Only the types used in this experiment. Byte arrays are blobs, JSON columns are strings.
function bridge(sql) {
  return (statement, values, changes) => {
    const args = JSON.parse(values).map(v => Array.isArray(v) ? Uint8Array.from(v).buffer :
      typeof v === 'boolean' ? Number(v) : checked(v));
    const rows = Array.from(sql.exec(statement, ...args).raw(), row => row.map(v =>
      v instanceof ArrayBuffer ? Array.from(new Uint8Array(v)) : checked(v)));
    return JSON.stringify(changes ? sql.exec('SELECT changes() AS n').one().n : rows);
  };
}

export class Server extends DurableObject {
  proof = new Proof(this.env.ORIGIN);

  #run(op, input, cookie) {
    const storage = this.ctx.storage;
    return storage.transactionSync(() => {
      if (op === 'seed') storage.sql.exec(this.env.SERVER_SCHEMA);
      return JSON.parse(this.proof.server(bridge(storage.sql), op, JSON.stringify(input), cookie));
    });
  }

  seed() {
    return this.#run('seed', {}).data;
  }

  async call(origin, op, input, cookie) {
    if (origin !== this.env.ORIGIN) throw Error('Wrong request origin');
    const workspace = this.env.WORKSPACES.getByName('1');
    if (['message.send', 'message.show', 'event.list'].includes(op)) {
      const { data } = this.#run('member', {}, cookie);
      return workspace.call(op, input, JSON.stringify(data));
    }
    if (!['setup.start', 'setup.finish', 'auth.start', 'auth.finish', 'auth.logout'].includes(op)) throw Error('Unknown');
    const result = this.#run(op, input, cookie);
    if (op === 'setup.finish') {
      const workspaceInfo = await workspace.create(result.data);
      result.data = { account: result.data.account, workspace: workspaceInfo };
    }
    return JSON.stringify(result);
  }
}

export class Workspace extends DurableObject {
  proof = new Proof(this.env.ORIGIN);
  #fail = false;

  create(owner) {
    const storage = this.ctx.storage;
    return storage.transactionSync(() => {
      storage.sql.exec(this.env.WORKSPACE_SCHEMA);
      return JSON.parse(this.proof.workspace(bridge(storage.sql), 'create', JSON.stringify(owner), ''));
    });
  }

  leavePrivate() {
    this.ctx.storage.sql.exec("DELETE FROM members WHERE channel_id = (SELECT id FROM channels WHERE name = 'private')");
  }

  deactivate() {
    this.ctx.storage.sql.exec('UPDATE users SET deactivated_at = ?', Date.now());
  }

  failNextSend() {
    this.#fail = true;
  }

  counts() {
    return this.ctx.storage.sql.exec(`SELECT (SELECT count(*) FROM messages) AS messages,
      (SELECT count(*) FROM events) AS events`).one();
  }

  call(op, input, member) {
    if (op === 'create') throw Error('Not a workspace operation');
    const storage = this.ctx.storage;
    const data = storage.transactionSync(() => {
      const result = JSON.parse(this.proof.workspace(bridge(storage.sql), op, JSON.stringify(input), member));
      if (this.#fail && op === 'message.send') {
        this.#fail = false;
        storage.sql.exec(`SELECT m.id FROM messages m JOIN events e ON e.message_id = m.id
          WHERE m.id = ? AND e.type = 'message.created'`, result.id).one();
        throw Error('Failure after event insertion');
      }
      return result;
    });
    return JSON.stringify({ data });
  }
}

export default { fetch: () => new Response(null, { status: 404 }) };
