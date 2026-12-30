// Load only the files in the candidate. No fixture entry, saved state or outbound requests.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';

const require = createRequire(import.meta.url);
delete process.env.MINIFLARE_WORKERD_PATH;
const tools = '../target/check-worker/node_modules';
assert.equal(require(`${tools}/miniflare/package.json`).version, '5.20261217.1');
assert.equal(require(`${tools}/workerd/package.json`).version, '1.20261217.1');
const { Miniflare } = require(`${tools}/miniflare`);

export async function smokePackage(directory, files) {
  const { name, main, compatibility_date, compatibility_flags, durable_objects, migrations, r2_buckets,
    version_metadata, assets } = JSON.parse(files.get('wrangler.json'));
  const modules = {};
  for (const [file, contents] of files) {
    if (/^[^/]+\.m?js$/.test(file)) modules[file] = { type: 'esm', contents: contents.toString() };
    if (file.endsWith('.wasm')) modules[file] = { type: 'wasm', contents };
  }
  const deployment = '00000000-0000-4000-8000-000000000001';
  const site = 'https://moot.example';
  const config = {
    name, compatibilityDate: compatibility_date, compatibilityFlags: compatibility_flags, manifest: { mainModule: main, modules },
    assets: { directory: resolve(directory, assets.directory), hasUserWorker: true, runWorkerFirst: assets.run_worker_first,
      htmlHandling: assets.html_handling, notFoundHandling: assets.not_found_handling },
    exports: Object.fromEntries(migrations[0].new_sqlite_classes.map(key => [key, { type: 'durable-object', storage: 'sqlite' }])),
    env: { [version_metadata.binding]: { type: 'json', value: { id: deployment } }, [assets.binding]: { type: 'assets' },
      [r2_buckets[0].binding]: { type: 'r2' } },
  };
  for (const binding of durable_objects.bindings) {
    config.env[binding.name] = { type: 'durable-object', worker: name, exportName: binding.class_name };
  }
  let outbound = 0;
  const outboundService = { type: 'fetcher', handler() { outbound++; return new Response(null, { status: 403 }); } };
  for (const address of [undefined, `${site}/`, site]) {
    if (address) config.env.MOOT_URL = { type: 'text', value: address };
    const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
      handleStructuredLogs() {}, workers: [{ config, dev: { outboundService } }] });
    try {
      const info = origin => mf.dispatchFetch(`${origin}/api/v1/server.info`, { method: 'POST', body: '{}',
        headers: { 'content-type': 'application/json', 'x-forwarded-host': 'moot.example', origin: site } });
      const response = await info(site);
      if (address !== site) {
        assert.equal(response.status, 503, 'Missing or noncanonical MOOT_URL accepted');
        continue;
      }
      assert.equal(response.status, 200);
      assert.equal(response.headers.get('moot-deployment'), deployment);
      const server = await response.json();
      assert.ok(server.needs_setup && server.version === JSON.parse(files.get('package.json')).version);
      assert.equal((await info('https://other.example')).status, 404);

      const get = async (path, type, expected) => {
        const reply = await mf.dispatchFetch(site + path, { headers: { 'accept-encoding': 'gzip' } });
        assert.equal(reply.status, 200);
        assert.ok(reply.headers.has('x-request-id'), 'Asset bypassed the Worker');
        assert.equal(reply.headers.get('content-type')?.split(';')[0], type);
        const body = Buffer.from(await reply.arrayBuffer());
        assert.ok(body.equals(expected), 'Served bytes differ from package');
        return body;
      };
      const page = await get('/setup', 'text/html', files.get('assets/index.html'));
      const script = page.toString().match(/<script\b[^>]*\bsrc="(\/assets\/[\w-]+\.js)"/i)?.[1];
      assert.ok(script, 'Setup page has no app script');
      await get(script, 'text/javascript', files.get(`assets${script}`));
    } finally {
      await mf.dispose();
    }
  }
  assert.equal(outbound, 0);
}
