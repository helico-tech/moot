// Local RPC only. Never include these controls in a deployment.
import { Workspace as Base } from './worker.mjs';
export { Server } from './worker.mjs';

export class Workspace extends Base {
  #fail = false;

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

  beforeCommit(op, result) {
    if (!this.#fail || op !== 'message.send') return;
    this.#fail = false;
    this.ctx.storage.sql.exec(`SELECT m.id FROM messages m JOIN events e ON e.message_id = m.id
      WHERE m.id = ? AND e.type = 'message.created'`, result.id).one();
    throw Error('Failure after event insertion');
  }
}

export default { fetch: () => new Response(null, { status: 404 }) };
