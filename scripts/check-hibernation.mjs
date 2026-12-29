// Local transport check only. The Worker tests can reuse the client without running the probe.
import assert from 'node:assert/strict';
import { Miniflare } from 'miniflare';

async function within(promise, ms) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(`WebSocket check timed out after ${ms} ms`)), ms);
  });
  try { return await Promise.race([promise, timeout]); }
  finally { clearTimeout(timer); }
}

export async function openSocket(mf, url, headers = {}) {
  const response = await mf.dispatchFetch(url, { headers: { ...headers, upgrade: 'websocket' } });
  assert.equal(response.status, 101);
  const socket = response.webSocket;
  // accept() can deliver queued frames immediately. Keep messages and close in wire order.
  const reader = new ReadableStream({
    start(stream) {
      socket.addEventListener('message', ({ data }) => stream.enqueue({ data }));
      socket.addEventListener('close', ({ code, reason }) => {
        stream.enqueue({ code, reason });
        stream.close();
      });
      socket.addEventListener('error', event => stream.enqueue({ error: event.error }));
      socket.accept();
    },
  }).getReader();
  // A silence check must not consume the next frame after the timeout.
  let pending;
  async function next(ms = 5000) {
    pending ??= reader.read();
    const { done, value } = await within(pending, ms);
    pending = undefined;
    assert.ok(!done, 'WebSocket already closed');
    if ('error' in value) throw value.error ?? new Error('WebSocket error');
    return value;
  }
  return { socket, next };
}

export function hibernateServer(mf, className) {
  return mf.unsafeEvictDurableObject('check', className, { name: 'server', webSockets: 'hibernate' });
}

const worker = `
  import { DurableObject } from 'cloudflare:workers';
  export default {
    fetch(request, env) { return env.SERVER.getByName('server').fetch(request); }
  };
  export class Probe extends DurableObject {
    instance = crypto.randomUUID();

    fetch(request) {
      const [client, socket] = Object.values(new WebSocketPair());
      const version = new URL(request.url).pathname === '/old' ? 0 : 1;
      this.ctx.acceptWebSocket(socket, ['probe', 'sample']);
      socket.serializeAttachment({ version, cursor: 7 });
      if (version === 1) socket.send(this.instance);
      return new Response(null, { status: 101, webSocket: client });
    }

    wake() {
      for (const socket of this.ctx.getWebSockets('probe')) {
        const attachment = socket.deserializeAttachment();
        if (attachment?.version !== 1) {
          socket.close(1001, 'restarting');
          continue;
        }
        socket.send(JSON.stringify({ instance: this.instance, attachment, tags: this.ctx.getTags(socket) }));
        socket.close(4401, 'signed out');
      }
    }
  }
`;

async function checkHibernation(mf) {
  const valid = await openSocket(mf, 'https://moot.example/');
  const old = await openSocket(mf, 'https://moot.example/old');
  const before = await valid.next();
  assert.ok(before.data);
  await assert.rejects(valid.next(20), /WebSocket check timed out/);
  await hibernateServer(mf, 'Probe');
  const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
  await server.wake();
  const after = JSON.parse((await valid.next()).data);
  assert.ok(after.instance);
  assert.notEqual(after.instance, before.data);
  assert.deepEqual(after.attachment, { version: 1, cursor: 7 });
  assert.deepEqual(after.tags.sort(), ['probe', 'sample']);
  // Miniflare can take 30 seconds to report a peer close to the client.
  const closes = await Promise.all([valid.next(40_000), old.next(40_000)]);
  assert.deepEqual(closes, [{ code: 4401, reason: 'signed out' }, { code: 1001, reason: 'restarting' }]);
  console.log('PASS: new instance sent on the original socket with restored attachment and tags; 4401 and 1001, no frame for the old version');
}

if (import.meta.filename === process.argv[1]) {
  const config = {
    name: 'check', compatibilityDate: '2026-12-17',
    manifest: { mainModule: 'probe.mjs', modules: { 'probe.mjs': { type: 'esm', contents: worker } } },
    exports: { Probe: { type: 'durable-object', storage: 'sqlite' } },
    env: { SERVER: { type: 'durable-object', worker: 'check', exportName: 'Probe' } },
  };
  const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false, workers: [{ config }] });
  try { await within(checkHibernation(mf), 50_000); }
  finally { await mf.dispose(); }
}
