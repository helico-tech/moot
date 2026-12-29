// Disposable M5.9-01 transport only. No local.mjs, fault controls, arbitrary RPCs or public registration.
import { Server as Accounts, Workspace as Room } from './worker.mjs';
import server from './server.txt';
import workspace from './workspace.txt';

// Instance markers show whether both objects were reconstructed across the second deployment.
export class Server extends Accounts {
  #instance = crypto.randomUUID();
  constructor(ctx, env) {
    super(ctx, { ORIGIN: env.ORIGIN, SERVER_SCHEMA: server, WORKSPACES: env.WORKSPACES });
  }
  async call(origin, op, input, cookie) {
    if (op === 'setup.start') input.token = this.seed();
    const result = JSON.parse(await super.call(origin, op, input, cookie));
    return { ...result, server: this.#instance };
  }
}

export class Workspace extends Room {
  #instance = crypto.randomUUID();
  constructor(ctx, env) {
    super(ctx, { ORIGIN: env.ORIGIN, WORKSPACE_SCHEMA: workspace });
  }
  call(op, input, member) {
    const result = JSON.parse(super.call(op, input, member));
    return JSON.stringify({ ...result, workspace: this.#instance });
  }
}

function allowed(key, expected) {
  if (typeof key !== 'string' || typeof expected !== 'string' || expected.length !== 64) return false;
  const encoder = new TextEncoder();
  const bytes = encoder.encode(key);
  return bytes.length === 64 && crypto.subtle.timingSafeEqual(bytes, encoder.encode(expected));
}

const operations = ['setup.start', 'setup.finish', 'auth.start', 'auth.finish', 'auth.logout',
  'message.send', 'message.show', 'event.list'];
const missing = () => new Response(null, { status: 404 });
export default {
  async fetch(request, env) {
    if (request.url !== `${env.ORIGIN}/`) return missing();
    const headers = { 'cache-control': 'no-store', 'content-security-policy': "default-src 'none'; connect-src 'self'; frame-ancestors 'none'" };
    if (request.method === 'GET') {
      return new Response('<title>moot proof</title>', { headers: { ...headers, 'content-type': 'text/html', 'x-run': env.RUN } });
    }
    if (request.method !== 'POST' || request.headers.get('content-type') !== 'application/json' ||
        !/^[1-9]\d{0,4}$/.test(request.headers.get('content-length')) || Number(request.headers.get('content-length')) > 24000) return missing();
    if (request.headers.get('origin') !== env.ORIGIN) return new Response(null, { status: 403 });
    try {
      const { key, op, input } = await request.json();
      if (!allowed(key, env.PROOF_KEY) || !operations.includes(op)) return missing();
      const object = env.SERVER.getByName('server');
      const answer = await object.call(env.ORIGIN, op, input, request.headers.get('cookie') ?? undefined);
      return Response.json({ data: answer.data, server: answer.server, workspace: answer.workspace },
        { headers: { ...headers, ...answer.headers } });
    } catch (e) {
      // Classify only the denials the test checks. No request or exception text in the response or log.
      const reason = ['Unauthorized:', 'Forbidden:', 'NotFound:', 'Conflict:', 'another_address', 'took too long']
        .find(label => e.message?.includes(label));
      return Response.json({ reason: reason ?? 'failed' }, { headers, status: reason ? 400 : 500 });
    }
  },
};
