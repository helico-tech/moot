// Run from target/check-worker after the default Worker build. Exercise the real entry and UI files.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { relative } from 'node:path';
import { Miniflare } from 'miniflare';
import { isolated } from './check-outbound.mjs';

const site = 'https://moot.example';
const dist = '../../crates/moot-web/ui/dist/';
const files = readdirSync(dist, { recursive: true, withFileTypes: true }).filter(file => file.isFile())
  .map(file => '/' + relative(dist, file.parentPath + '/' + file.name));
const shell = readFileSync(dist + 'index.html');
const policy = readFileSync('../../docs/design/contract.md', 'utf8').split('| `Content-Security-Policy` | `')[1].split('`')[0];
const modules = Object.fromEntries(['worker', 'push', 'memory', 'storage', 'r2', 'streams', 'presence'].map(name =>
  [`${name}.mjs`, { type: 'esm', contents: readFileSync(`../../crates/moot-cloudflare/${name}.mjs`, 'utf8') }]));
modules['moot_cloudflare.js'] = { type: 'esm', contents: readFileSync('default/moot_cloudflare.js', 'utf8') };
modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: readFileSync('default/moot_cloudflare_bg.wasm') };
const seen = [];
let clean = true, broken = false;
const assets = { type: 'fetcher', handler(request) {
  const path = new URL(request.url).pathname;
  seen.push(path);
  clean &&= request.method === 'GET' && request.url === site + path && !request.body &&
    [...request.headers.keys()].every(name => name === 'host');
  if (!files.includes(path)) return new Response(null, { status: 404 });
  const html = path === '/index.html' || broken;
  return new Response(html ? shell : readFileSync(dist + path), { headers: {
    'content-type': html ? 'text/html' : 'application/octet-stream', 'set-cookie': 'not-a-real-cookie', 'x-private': 'private',
  } });
} };
const config = { name: 'assets', compatibilityDate: '2026-12-17', compatibilityFlags: ['global_fetch_strictly_public'],
  manifest: { mainModule: 'worker.mjs', modules }, env: { MOOT_URL: { type: 'text', value: site }, ASSETS: assets } };
const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false, workers: [isolated({ config })] });
const get = (path, method = 'GET') => mf.dispatchFetch(site + path + '?key=not-a-real-key', { method, headers: {
  cookie: 'not-a-real-cookie', authorization: 'Bearer mtp_not-a-real-token', 'accept-encoding': 'gzip', range: 'bytes=1-2',
  'x-request-id': '00000000',
} }).then(response => {
  const number = response.headers.get('x-request-id');
  assert.match(number, /^[0-9abcdefghjkmnpqrstvwxyz]{8}$/, path);
  assert.notEqual(number, '00000000');
  return response;
});
try {
  const names = files.filter(path => !path.endsWith('.gz'));
  assert.ok(names.includes('/theme.js') && names.includes('/sw.js') && names.some(path => path.endsWith('.css')));
  for (const path of ['/', '/login', '/link', '/harbour/c/7', '/harbour/invite', '/server', ...names]) {
    const name = names.includes(path) ? path : '/index.html';
    const packed = /\.(css|js)$/.test(name);
    const response = await get(path);
    const body = Buffer.from(await response.arrayBuffer());
    assert.equal(response.status, 200, path);
    assert.deepEqual(seen.splice(0), [name + (packed ? '.gz' : '')]);
    assert.ok(clean);
    assert.ok(!response.headers.has('set-cookie') && !response.headers.has('x-private'));
    assert.equal(response.headers.get('content-security-policy'), policy);
    assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
    assert.equal(response.headers.get('referrer-policy'), 'same-origin');
    assert.equal(response.headers.get('cache-control'), name.startsWith('/assets/') ? 'public, max-age=31536000, immutable' : 'no-cache');
    const kind = { html: 'text/html', js: 'text/javascript', css: 'text/css', woff2: 'font/woff2', png: 'image/png',
      svg: 'image/svg+xml', webmanifest: 'application/manifest+json' }[name.split('.').at(-1)];
    assert.equal(response.headers.get('content-type').split(';')[0], kind);
    // dispatchFetch decompresses the response and moves the original header to MF-Content-Encoding.
    if (packed) assert.equal(response.headers.get('mf-content-encoding'), 'gzip', path);
    assert.ok(body.equals(readFileSync(dist + name)), path);
  }
  console.log(`PASS: default Worker deep links and ${names.length} built assets, gzip bytes, cache and page policy`);
  for (const path of ['/setup', '/theme.js']) {
    const head = await get(path, 'HEAD');
    assert.equal(head.status, 200);
    if (path === '/theme.js') assert.equal(head.headers.get('content-encoding'), 'gzip');
    assert.equal(await head.text(), '');
  }
  assert.deepEqual(seen.splice(0), ['/index.html', '/theme.js.gz']);
  // Reserved addresses never reach the shell or a Durable Object, even with no object bindings.
  for (const method of ['POST', 'GET', 'HEAD', 'OPTIONS']) {
    for (const path of ['/api/nothing', '/api', '/api/', '/files', '/files/1/a', '/harbour/api', '/harbour/api/unknown',
      '/api/v1/server.info/', '/files/mcp', '/api/hooks/not-a-real-token', '/api/api/v1/files', '/files/files/1/a']) {
      const reply = await get(path, method);
      assert.equal(reply.status, 404, path);
      assert.equal(reply.headers.get('content-type'), 'application/json', path);
      assert.equal(reply.headers.get('cache-control'), 'no-store');
      assert.equal(reply.headers.get('x-content-type-options'), 'nosniff');
      assert.equal(reply.headers.get('referrer-policy'), 'same-origin');
      if (method === 'HEAD') assert.equal(await reply.text(), '');
      else {
        const { error } = await reply.json();
        assert.deepEqual([error.code, error.message, error.request],
          ['not_found', 'There is nothing here.', reply.headers.get('x-request-id')]);
      }
    }
  }
  for (const [path, code] of [['/api/v1/nothing', 'not_found'], ['/nowhere/api/v1/openapi.json', 'not_found'],
    ['/api/v1/message.sned', 'no_operation'], ['/harbour/api/v1/message.list', 'no_operation']]) {
    const reply = await get(path);
    assert.equal(reply.status, 404);
    assert.equal((await reply.json()).error.code, code);
  }
  for (const path of ['/assets/stale.js', '/assets/missing', '/theme.js.gz', '/worker.mjs', '/moot_cloudflare_bg.wasm',
    '/harbour/hooks/not-a-real-token', '/123/mcp', '/_admit/mcp']) {
    const reply = await get(path);
    assert.equal(reply.status, 404, path);
    assert.equal(await reply.text(), '');
  }
  assert.equal((await mf.dispatchFetch('https://wrong.example/setup')).status, 404);
  const spec = await get('/api/v1/openapi.json');
  assert.equal(spec.status, 200);
  assert.ok((await spec.text()) === readFileSync('../../docs/openapi.json', 'utf8'), 'OpenAPI differs');
  assert.deepEqual(seen, []);
  broken = true;
  assert.equal((await get('/sw.js')).status, 503);
  assert.ok(clean);
  console.log('PASS: HEAD, missing assets, API and credential paths, exact OpenAPI and no HTML script fallback');
} finally { await mf.dispose(); }
