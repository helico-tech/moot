// Local workerd only. Keep the release entry and both probe methods.
import { Server as AppServer, Workspace as AppWorkspace } from './worker.mjs';
export { default } from './worker.mjs';

function advance(ms) {
  const at = Date.now() + ms;
  Date.now = () => at;
}

// Only the test host calls these objects directly. No control is routed by the entry.
async function control(object, request) {
  const { storage } = object.ctx;
  const sql = storage.sql;
  switch (new URL(request.url).pathname) {
    case '/watch':
      // Remove setup's cleanup alarm. A probe must not schedule another wake.
      await storage.deleteAlarm();
      sql.exec(`CREATE TABLE writes (n INTEGER); INSERT INTO writes VALUES (0);
        CREATE TRIGGER count_write AFTER UPDATE OF version ON moot_schema BEGIN
          UPDATE writes SET n = n + 1;
        END;`);
      break;
    case '/state':
      return Response.json({ ...sql.exec('SELECT kind, version, n FROM moot_schema, writes').one(),
        alarm: await storage.getAlarm(), order: storage.kv.get('handoffOrder'),
        actions: sql.exec('SELECT count(*) n FROM actions').one().n,
        events: object instanceof Workspace && sql.exec('SELECT count(*) n FROM events').one().n });
    case '/refuse':
      sql.exec(`CREATE TRIGGER refuse BEFORE UPDATE OF version ON moot_schema BEGIN
        SELECT RAISE(ABORT, 'private storage fault'); END;`);
      break;
    case '/allow': sql.exec('DROP TRIGGER refuse'); break;
    case '/replace': sql.exec('UPDATE workspace SET generation = generation + 1'); break;
    case '/closed': sql.exec('UPDATE workspaces SET deleted_at = 1 WHERE id = 2'); break;
    case '/retained':
      sql.exec(`WITH RECURSIVE n(i) AS (VALUES(3) UNION ALL SELECT i+1 FROM n WHERE i < 40)
        INSERT INTO workspaces(id, address, name, created_at, deleted_at, incarnation, ready)
        SELECT i, 'old-'||i, 'Closed', 1, ?, 'old', 1 FROM n`, Date.now());
      break;
    case '/opening': sql.exec('UPDATE workspaces SET opening = 1 WHERE id = 1'); break;
    case '/wrong-kind': sql.exec("UPDATE moot_schema SET kind = 'server'"); break;
    case '/restore': sql.exec("UPDATE moot_schema SET kind = 'workspace'"); break;
    case '/near': advance(55_000); break;
    case '/back': advance(-15_000); break;
    case '/advance': advance(60_000); break;
    case '/skew': object.healthSkew = 60_000; break;
    case '/reverse': {
      // The second reply is still after the start, but earlier than the first reply.
      const handoff = object.handoff;
      object.handoff = async (...args) => {
        const reply = await handoff(...args);
        const first = args[0] === '1';
        advance(first ? 600 : -300);
        if (!first) object.handoff = handoff;
        return reply;
      };
      break;
    }
    case '/pause': {
      // Each reply fits the budget on its own. The third must never start.
      const handoff = object.handoff;
      advance(0);
      object.handoff = async (...args) => {
        const reply = await handoff(...args);
        await new Promise(resolve => setTimeout(resolve, 1200));
        return reply;
      };
      break;
    }
    default: return new Response(null, { status: 404 });
  }
  return Response.json(null);
}

export class Server extends AppServer {
  fetch(request) { return control(this, request); }
  // The local entry and Server can share a JS clock. Shift their relative deadline instead.
  health(deadline) { return super.health(deadline - (this.healthSkew ?? 0)); }
}
export class Workspace extends AppWorkspace {
  fetch(request) { return control(this, request); }
}
