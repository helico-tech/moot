// Run from target/check-worker. No deployment, network fallback, or persistent profile.
import { randomBytes, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { connect, setDefaultCACertificates } from 'node:tls';
import { Miniflare } from 'miniflare';
import { isolated } from './check-outbound.mjs';

const root = resolve(import.meta.dirname, '../..');
const text = value => ({ type: 'text', value });
const object = exportName => ({ type: 'durable-object', worker: 'moot', exportName });
const esm = contents => ({ type: 'esm', contents });
const source = path => readFileSync(join(root, path), 'utf8');

function manifest(unlimited, now) {
  const dir = join(import.meta.dirname, unlimited ? 'browser' : 'default');
  const modules = Object.fromEntries(['worker', 'push', 'memory', 'storage', 'r2', 'streams', 'presence'].map(name =>
    [`${name}.mjs`, esm(source(`crates/moot-cloudflare/${name}.mjs`))]));
  modules['moot_cloudflare.js'] = esm(readFileSync(join(dir, 'moot_cloudflare.js'), 'utf8'));
  modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: readFileSync(join(dir, 'moot_cloudflare_bg.wasm')) };
  if (!unlimited && !now) return { mainModule: 'worker.mjs', modules };
  // Private isolate configuration only. No test route, caller-supplied time or replacement dispatch.
  modules['browser.mjs'] = esm(`export { default, Server, Workspace } from './worker.mjs';
    ${unlimited ? "import { browser_fixture } from './moot_cloudflare.js'; browser_fixture();" : ''}
    ${now ? `Date.now = () => ${Number(now)};` : ''}`);
  return { mainModule: 'browser.mjs', modules };
}

// Trust only this loopback workerd's certificate in the Playwright worker process, not all self-signed servers.
async function trustLocal(port) {
  const socket = connect({ host: '127.0.0.1', port, rejectUnauthorized: false });
  try {
    await once(socket, 'secureConnect', { signal: AbortSignal.timeout(5000) });
    setDefaultCACertificates([socket.getPeerX509Certificate().toString()]);
  } finally { socket.destroy(); }
}

export class BrowserWorker {
  #dir;
  #mf;
  #port = 0;
  #key = randomBytes(32).toString('base64url');
  #version = randomUUID();
  constructor(dir) { this.#dir = dir; }
  get url() { return `https://localhost:${this.#port}`; }
  get setupLink() { return `${this.url}/setup#${this.#key}`; }
  async start(settings, log) {
    if (this.#mf) throw Error('Worker already running');
    const bundle = manifest(settings.MOOT_TEST_LIMITS === 'off', settings.MOOT_TEST_NOW);
    const options = () => {
      const config = { name: 'moot', compatibilityDate: '2026-12-17', compatibilityFlags: ['global_fetch_strictly_public'],
        manifest: bundle, assets: { directory: join(root, 'crates/moot-web/ui/dist'), hasUserWorker: true, runWorkerFirst: true, htmlHandling: 'none' },
        exports: { Server: { type: 'durable-object', storage: 'sqlite' }, Workspace: { type: 'durable-object', storage: 'sqlite' } },
        env: { SERVER: object('Server'), WORKSPACES: object('Workspace'), FILES: { type: 'r2' }, ASSETS: { type: 'assets' },
          VERSION: { type: 'json', value: { id: this.#version } }, MOOT_SETUP_KEY: text(this.#key), MOOT_URL: text(this.url),
          ...(settings.MOOT_MAX_UPLOAD && { MOOT_MAX_UPLOAD: text(settings.MOOT_MAX_UPLOAD) }) } };
      return { host: '127.0.0.1', https: true, port: this.#port, cf: false, enableDevRegistry: false,
        resourcePersistencePath: this.#dir, handleStructuredLogs: line => log(line.message), workers: [isolated({ config })] };
    };
    try {
      this.#mf = new Miniflare(options());
      const { port } = await this.#mf.ready;
      // Set the trusted address from our actual listener, never from an incoming request.
      if (!this.#port) {
        this.#port = Number(port);
        await this.#mf.setOptions(options());
      }
      await trustLocal(this.#port);
    } catch (error) {
      await this.stop();
      throw error;
    }
  }
  async stop() { await this.#mf?.dispose(); this.#mf = undefined; }
}

if (import.meta.main) {
  const dir = mkdtempSync(join(tmpdir(), 'moot-worker-'));
  const worker = new BrowserWorker(dir);
  try {
    await worker.start({}, () => {});
    const path = join(dir, 'setup-key');
    writeFileSync(path, new URL(worker.setupLink).hash.slice(1), { mode: 0o600 });
    console.log(`Open ${worker.url}/setup (local test certificate). Choose “Use a setup key”.\nKey file: ${path}\nTemporary data. Press Ctrl+C to stop.`);
    await new Promise(done => { process.once('SIGINT', done); process.once('SIGTERM', done); });
  } catch { console.error('Could not run the local Worker.'); process.exitCode = 1; }
  finally { await worker.stop(); rmSync(dir, { recursive: true, force: true }); }
}
