// Run from target/check-worker. No deployment, network fallback, or persistent profile.
import { createHash, randomBytes, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { request as https } from 'node:https';
import { connect as dial, createServer as tcp } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { connect, setDefaultCACertificates } from 'node:tls';
import { stripVTControlCharacters } from 'node:util';
import { Miniflare } from 'miniflare';
import { isolated } from './check-outbound.mjs';

const root = resolve(import.meta.dirname, '../..');
const text = value => ({ type: 'text', value });
const object = exportName => ({ type: 'durable-object', worker: 'moot', exportName });
const esm = contents => ({ type: 'esm', contents });
const source = path => readFileSync(join(root, path), 'utf8');

function manifest(unlimited, now) {
  // One build for the tests. It has the limits that ship until `browser_fixture` is called.
  const dir = join(import.meta.dirname, process.env.MOOT_E2E_WORKER ? 'browser' : 'default');
  const modules = Object.fromEntries(['worker', 'push', 'memory', 'storage', 'r2', 'streams', 'presence'].map(name =>
    [`${name}.mjs`, esm(source(`crates/moot-cloudflare/${name}.mjs`))]));
  modules['moot_cloudflare.js'] = esm(readFileSync(join(dir, 'moot_cloudflare.js'), 'utf8'));
  modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: readFileSync(join(dir, 'moot_cloudflare_bg.wasm')) };
  if (!unlimited && !now) return { mainModule: 'worker.mjs', modules };
  // Private isolate configuration only. No test route, caller-supplied time or replacement dispatch.
  modules['browser.mjs'] = esm(`export { default, Server } from './worker.mjs';
    ${unlimited ? "import { browser_fixture } from './moot_cloudflare.js'; browser_fixture();" : ''}
    ${now ? `Date.now = () => ${Number(now)};
      import { Workspace as Base } from './worker.mjs';
      export class Workspace extends Base {
        async cleanUp() {
          // One alarm removes at most 128 events. Let the store decide when none are due.
          do { await this.alarm(); }
          while ((JSON.parse(this.db?.event_expiry() ?? '[]')[1] ?? Infinity) <= Date.now());
        }
      }` : "export { Workspace } from './worker.mjs';"}`);
  return { mainModule: 'browser.mjs', modules };
}

// Trust only this loopback workerd's certificate in the Playwright worker process, not all self-signed servers.
async function trustLocal(port) {
  const socket = connect({ host: '127.0.0.1', port, rejectUnauthorized: false });
  try {
    await once(socket, 'secureConnect', { signal: AbortSignal.timeout(5000) });
    const cert = socket.getPeerX509Certificate();
    const pin = createHash('sha256').update(cert.publicKey.export({ type: 'spki', format: 'der' })).digest('base64');
    if (process.env.MOOT_E2E_PIN && pin !== process.env.MOOT_E2E_PIN) throw Error('Unexpected local certificate');
    setDefaultCACertificates([cert.toString()]);
    return pin;
  } finally { socket.destroy(); }
}

// Chromium follows redirects outside page.route. Give the fixture's single HTML page a
// genuine second HTTPS origin for provider redirects and same-site cookie checks.
export async function httpsPage(port, path, host) {
  if (!Number.isInteger(port) || port < 1024 || port > 65535 || !['localhost', '127.0.0.1'].includes(host) ||
      !['/', '/authorize'].includes(path)) throw Error('Invalid loopback fixture');
  const config = { name: 'page', compatibilityDate: '2026-12-17', compatibilityFlags: ['global_fetch_strictly_public'],
    manifest: { mainModule: 'page.mjs', modules: { 'page.mjs': esm('export default { fetch: request => fetch(request) }') } } };
  const handler = async request => {
    const url = new URL(request.url);
    if (request.method !== 'GET' || url.pathname !== path) return new Response(null, { status: 404 });
    const answer = await fetch(`http://127.0.0.1:${port}${path}${url.search}`, { redirect: 'manual' });
    return new Response(answer.body, { status: answer.status, headers: { 'content-type': 'text/html' } });
  };
  const site = new Miniflare({ host: '127.0.0.1', https: true, port: 0, cf: false, enableDevRegistry: false,
    handleStructuredLogs: () => {}, workers: [isolated({ config, dev: { outboundService: { type: 'fetcher', handler } } })] });
  try {
    return { url: `https://${host}:${(await site.ready).port}${path}`, close: () => site.dispose() };
  } catch (error) { await site.dispose(); throw error; }
}

export class BrowserWorker {
  #dir;
  #relay;
  #sockets = new Set();
  cliUrl;

  // The unmodified CLI does not trust a development certificate. Use a private HTTP
  // listener, with exactly one pinned HTTPS upstream for both calls and watch.
  async cli() {
    if (this.cliUrl && (!this.#mf || this.#relay?.listening)) return this.cliUrl;
    const forward = (input, response, socket) => {
      const stream = socket && input.method === 'GET' && /^\/test\/api\/v1\/events\?since=\d+$/.test(input.url);
      const op = response && input.method === 'POST' && /^\/(?:[\w-]+\/)?api\/v1\/[\w.]+$/.test(input.url);
      if (!op && !stream) return input.destroy();
      const call = https({ host: '127.0.0.1', port: this.#port, path: input.url, method: input.method,
        headers: { ...input.headers, host: new URL(this.url).host }, agent: false }, answer => {
        if (!response) return socket.destroy();
        response.writeHead(answer.statusCode, answer.headers);
        answer.pipe(response);
      });
      call.on('error', () => input.destroy());
      call.on('upgrade', (answer, upstream, head) => {
        socket.write('HTTP/1.1 101 Switching Protocols\r\n');
        for (const [name, value] of Object.entries(answer.headers)) socket.write(`${name}: ${value}\r\n`);
        socket.write('\r\n');
        socket.write(head);
        for (const [from, to] of [[upstream, socket], [socket, upstream]]) {
          from.on('error', () => to.destroy()).on('close', () => to.destroy()).pipe(to);
        }
      });
      input.pipe(call);
    };
    this.#relay = createServer(forward).on('upgrade', (input, socket) => forward(input, null, socket));
    this.#relay.on('connection', socket => {
      this.#sockets.add(socket);
      socket.on('close', () => this.#sockets.delete(socket));
    });
    this.#relay.listen(0, '127.0.0.1');
    await once(this.#relay, 'listening');
    this.cliUrl = `http://127.0.0.1:${this.#relay.address().port}`;
    return this.cliUrl;
  }
  // Keep the advertised port across restarts. Relay opaque TLS bytes so tests can hold
  // a connection open without answering, or cut it in the middle of an upload.
  #listener;
  #ends = new Set();
  #paused = false;
  pause() {
    this.#paused = true;
    for (const end of this.#ends) end.pause();
  }
  resume() {
    this.#paused = false;
    for (const end of this.#ends) end.resume();
  }
  async #listen() {
    this.#listener = tcp(near => {
      if (!this.#upstream) return near.destroy();
      const far = dial(this.#upstream, '127.0.0.1');
      for (const [from, to] of [[near, far], [far, near]]) {
        this.#ends.add(from);
        from.on('error', () => to.destroy()).on('close', () => { this.#ends.delete(from); to.destroy(); });
        from.pipe(to);
        if (this.#paused) from.pause();
      }
    });
    this.#listener.listen(this.#port, '127.0.0.1');
    await once(this.#listener, 'listening');
    this.#port = this.#listener.address().port;
  }
  // A second person's API call must still reach the real Worker while the browser is cut off.
  post(url, init) {
    if (new URL(url).origin !== this.url) throw Error('Not this Worker');
    return this.#paused ? this.#mf.dispatchFetch(url, init) : fetch(url, init);
  }
  #upstream;
  #mf;
  #port = 0;
  #key = randomBytes(32).toString('base64url');
  #version = randomUUID();
  webhookPort;
  providerPort;

  // Send only to the loopback fixtures selected by the test. No destination or redirect
  // supplied by the Worker is ever used to choose the next host or port.
  async outbound(request) {
    const hook = request.url === 'https://hooks.example/receive' && request.method === 'POST';
    const id = /^https:\/\/id\.example(\/token|\/keys|\/\.well-known\/openid-configuration)$/.exec(request.url);
    const port = hook ? this.webhookPort : id ? this.providerPort : undefined;
    if (!Number.isInteger(port) || port < 1024 || port > 65535) return new Response(null, { status: 403 });
    const headers = new Headers();
    const fields = hook ? ['webhook-signature', 'webhook-id', 'webhook-timestamp'] : ['authorization'];
    for (const name of [...fields, 'content-type']) if (request.headers.has(name)) headers.set(name, request.headers.get(name));
    try {
      const answer = await fetch(`http://127.0.0.1:${port}${hook ? '/moot' : id[1]}`, { method: request.method, headers,
        body: request.body && await request.arrayBuffer(), redirect: 'manual', signal: AbortSignal.timeout(5000) });
      return new Response(answer.body, { status: answer.status, headers: { 'content-type': answer.headers.get('content-type') ?? '' } });
    } catch { return new Response(null, { status: 503 }); }
  }
  constructor(dir) { this.#dir = dir; }
  get url() { return `https://localhost:${this.#port}`; }
  get setupKey() { return this.#key; }
  async start(settings, log) {
    if (this.#mf) throw Error('Worker already running');
    const provider = settings.MOOT_OIDC_ISSUER;
    this.providerPort = provider && Number(new URL(provider).port);
    const login = provider ? { MOOT_OIDC_ISSUER: text('https://id.example'), MOOT_OIDC_NAME: text(settings.MOOT_OIDC_NAME),
      MOOT_OIDC_CLIENT_ID: text(settings.MOOT_OIDC_CLIENT_ID), MOOT_OIDC_CLIENT_SECRET: text(settings.MOOT_OIDC_CLIENT_SECRET) } : {};
    const bundle = manifest(!provider && settings.MOOT_TEST_LIMITS === 'off', settings.MOOT_TEST_NOW);
    const options = () => {
      const config = { name: 'moot', compatibilityDate: '2026-12-17', compatibilityFlags: ['global_fetch_strictly_public'],
        manifest: bundle, assets: { directory: join(root, 'crates/moot-web/ui/dist'), hasUserWorker: true, runWorkerFirst: true, htmlHandling: 'none' },
        exports: { Server: { type: 'durable-object', storage: 'sqlite' }, Workspace: { type: 'durable-object', storage: 'sqlite' } },
        env: { ...login, SERVER: object('Server'), WORKSPACES: object('Workspace'), FILES: { type: 'r2' }, ASSETS: { type: 'assets' },
          VERSION: { type: 'json', value: { id: this.#version } }, MOOT_SETUP_KEY: text(this.#key), MOOT_URL: text(this.url),
          ...(settings.MOOT_MAX_UPLOAD && { MOOT_MAX_UPLOAD: text(settings.MOOT_MAX_UPLOAD) }) } };
      return { host: '127.0.0.1', https: true, port: 0, cf: false, enableDevRegistry: false,
        resourcePersistencePath: this.#dir, handleStructuredLogs: line => log(stripVTControlCharacters(line.message)), workers: [isolated({ config,
          dev: { outboundService: { type: 'fetcher', handler: request => this.outbound(request) } } })] };
    };
    try {
      // The Worker has to know its address, so the first start takes a port before it. Later ones open that port only when
      // the Worker is there, like the native server: until then a page finds it refused, not open and then cut.
      if (!this.#port) await this.#listen();
      this.#mf = new Miniflare(options());
      this.#upstream = Number((await this.#mf.ready).port);
      // Like the native test clock, finish cleanup before a tab can reconnect. workerd's timer uses wall time.
      if (settings.MOOT_TEST_NOW) {
        const teams = await this.#mf.getDurableObjectNamespace('WORKSPACES');
        for (const id of await this.#mf.listDurableObjectIds('Workspace')) await teams.get(teams.idFromString(id)).cleanUp();
      }
      if (!this.#listener.listening) await this.#listen();
      return await trustLocal(this.#port);
    } catch (error) {
      await this.stop();
      throw error;
    }
  }
  async stop() {
    this.#listener?.close();
    for (const end of this.#ends) end.destroy();
    this.#upstream = undefined;
    this.#paused = false;
    this.#relay?.close();
    for (const socket of this.#sockets) socket.destroy();
    await this.#mf?.dispose();
    this.#mf = undefined;
  }
}

if (import.meta.main) {
  const dir = mkdtempSync(join(tmpdir(), 'moot-worker-'));
  // Miniflare handles SIGINT and SIGTERM with process.exit(). In that path an async
  // finally block never gets a turn, so remove the setup key and storage synchronously.
  const cleanup = () => rmSync(dir, { recursive: true, force: true });
  process.once('exit', cleanup);
  const worker = new BrowserWorker(dir);
  try {
    const pin = await worker.start({}, () => {});
    if (process.argv[2] === 'pin') console.log(pin);
    else {
      const path = join(dir, 'setup-key');
      writeFileSync(path, worker.setupKey, { mode: 0o600 });
      console.log(`Open ${worker.url}/setup (local test certificate). Choose “Use a setup key”.\nKey file: ${path}\nTemporary data. Press Ctrl+C to stop.`);
      await new Promise(done => { process.once('SIGINT', done); process.once('SIGTERM', done); });
    }
  } catch (error) {
    console.error('Could not run the local Worker:', error?.code ?? error?.name); // never its message: it can hold a key
    process.exitCode = 1;
  } finally { await worker.stop(); cleanup(); process.off('exit', cleanup); }
}
