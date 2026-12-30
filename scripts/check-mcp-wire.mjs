import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

// Only the test assertion parses an RPC body. Use the original number token, not a rounded double.
export const exact = body => JSON.parse(body, (_, value, context) =>
  typeof value === 'number' && Number.isInteger(value) ? BigInt(context.source) : value);
export async function wire(mf, real = false) {
  const probes = JSON.parse(readFileSync('mcp-wire.json', 'utf8'));
  for (const path of ['/_admit/mcp', '/_admit/test/mcp', '/test/mcp/']) {
    const response = await mf.dispatchFetch('https://moot.example' + path, { method: 'POST', body: '{}' });
    assert.equal(response.status, 404, 'Only native MCP paths are public');
  }
  for (const { label, request: { workspace, method, headers, body }, expected } of probes) {
    const path = workspace ? 'workspace' : 'server';
    const url = real ? 'https://moot.example/' + (workspace ? 'test/' : '') + 'mcp' : 'http://127.0.0.1/_wire/' + path;
    const response = await mf.dispatchFetch(url, {
      method, headers, body: body ? new TextEncoder().encode(body) : undefined,
    });
    const get = name => response.headers.get(name);
    const actual = { status: response.status, kind: get('content-type'), allow: get('allow'), body: await response.text() };
    assert.equal(get('mcp-session-id'), null);
    if (expected.kind === 'application/json' && actual.kind === expected.kind) {
      if (real) {
        const number = get('x-request-id');
        assert.match(number, /^[0-9a-hjkmnp-tv-z]{8}$/);
        actual.body = actual.body.replaceAll(number, '00000000');
      }
      expected.body = exact(expected.body);
      actual.body = exact(actual.body);
    }
    assert.deepEqual(actual, expected, path + ': ' + label);
  }
  console.log(`PASS: ${probes.length} native MCP HTTP probes matched in workerd (${real ? 'real dispatch' : 'wire fixture'})`);
}
