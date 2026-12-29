// Local fixture only. No public router, external requests or storage bindings.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { Miniflare } from 'miniflare';

const worker = `
  import { initSync, openapi, scope } from './moot_cloudflare.js';
  import wasm from './moot_cloudflare_bg.wasm';
  initSync({ module: wasm });
  export default {
    async fetch(request) {
      const ids = await request.json();
      return Response.json({ document: openapi(), scopes: ids.map(id => scope(id)) });
    }
  };
`;
const config = {
  name: 'check', compatibilityDate: '2026-12-17',
  manifest: {
    mainModule: 'check.mjs',
    modules: {
      'check.mjs': { type: 'esm', contents: worker },
      'moot_cloudflare.js': { type: 'esm', contents: readFileSync('moot_cloudflare.js', 'utf8') },
      'moot_cloudflare_bg.wasm': { type: 'wasm', contents: readFileSync('moot_cloudflare_bg.wasm') },
    },
  },
};
const expected = readFileSync('../../docs/openapi.json', 'utf8');
const rows = Object.entries(JSON.parse(expected).paths)
  .filter(([path, item]) => item.post && path.endsWith('/api/v1/' + item.post.operationId));
const ids = rows.map(([, item]) => item.post.operationId);
assert.ok(ids.includes('auth.start') && ids.includes('message.send'));
const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false, workers: [{ config }] });
try {
  const response = await mf.dispatchFetch('http://127.0.0.1/', {
    method: 'POST', body: JSON.stringify([...ids, 'unknown.operation']),
  });
  assert.equal(response.status, 200);
  const { document, scopes } = await response.json();
  assert.equal(document, expected, 'Worker and native OpenAPI documents differ');
  assert.deepEqual(scopes, [...rows.map(([path]) => path.startsWith('/{workspace}/') ? 'workspace' : 'server'), null]);
  console.log(`PASS: workerd generated the native OpenAPI document and resolved ${rows.length} operations and steps`);
} finally {
  await mf.dispose();
}
