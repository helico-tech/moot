// Check each copy independently of the other. Never print an unexpected value or file body.
import assert from 'node:assert/strict';
import { isDeepStrictEqual as same } from 'node:util';
import { gunzipSync } from 'node:zlib';

function checkConfig(bytes) {
  let config;
  try { config = JSON.parse(bytes); } catch { throw Error('Invalid Wrangler JSON'); }
  const { compatibility_flags, observability, durable_objects, migrations, r2_buckets, version_metadata, assets, ...entry } = config;
  assert.ok(same(compatibility_flags, ['global_fetch_strictly_public']), 'Require public Fetch only');
  assert.ok(same(observability, {
    enabled: true, logs: { enabled: true, invocation_logs: false, persist: true },
    traces: { enabled: false }, redact_query_string: true,
  }), 'Unsafe Worker logging');
  assert.ok(same(durable_objects, { bindings: [
    { name: 'SERVER', class_name: 'Server' }, { name: 'WORKSPACES', class_name: 'Workspace' },
  ] }) && same(migrations, [{ tag: 'v1', new_sqlite_classes: ['Server', 'Workspace'] }]) &&
    same(r2_buckets, [{ binding: 'FILES' }]) && same(version_metadata, { binding: 'VERSION' }) &&
    same(assets, { directory: './assets', binding: 'ASSETS', run_worker_first: true,
      html_handling: 'none', not_found_handling: 'none' }), 'Wrong Worker bindings');
  assert.ok(same(entry, { name: 'moot', main: 'worker.mjs', compatibility_date: '2026-12-17',
    preview_urls: false, keep_vars: true }), 'Unexpected Worker settings');
}

const assignment = /(?:MOOT_(?:SETUP_KEY|RESCUE_KEY|OIDC_CLIENT_SECRET)|(?:CLOUDFLARE|CF)_API_(?:TOKEN|KEY)|CLOUDFLARE_ACCESS_CLIENT_SECRET|WRANGLER_CF_AUTHORIZATION_TOKEN)['"]?\s*[:=]/i;
function checkSecrets(bytes) {
  const text = bytes.toString('latin1');
  assert.ok(!assignment.test(text) && !/-----BEGIN (?:\w+ )?PRIVATE KEY-----/.test(text), 'Possible secret in package');
}

const wasm = 'moot_cloudflare_bg.wasm';
function workerExports(bytes) {
  assert.ok(bytes, 'Missing Worker Wasm');
  return WebAssembly.Module.exports(new WebAssembly.Module(bytes)).map(item => item.name);
}

function checkExports(names) {
  const required = ['worker_settings', 'database_mcp', 'database_incoming', 'database_delivery_run', 'web_asset', 'openapi'];
  assert.ok(required.every(name => names.includes(name)), 'Missing production export in Worker Wasm');
  assert.ok(!names.some(name => /^(browser_fixture$|check_|database_(check_|end_test_|webhook_step|seed|attach_files|push_protocol)|mcp_(tools|wire|file_case))/.test(name)),
    'Test-only exports in Worker Wasm');
}

function checkAssets(files) {
  const index = files.get('assets/index.html')?.toString();
  assert.ok(index?.includes('<div id="root">') && index.includes('/assets/index-'), 'Missing built app');
  for (const [, path] of index.matchAll(/(?:src|href)="(\/[^" ]+)"/g)) {
    assert.ok(files.has(`assets${path}`), 'Missing asset from index.html');
  }
  for (const [path, bytes] of files) {
    if (!path.startsWith('assets/')) continue;
    assert.ok(/^assets\/(?:[\w-]+\.(?:png|svg|js|webmanifest|html)|assets\/[\w-]+\.(?:js|css|woff2))(?:\.gz)?$/.test(path),
      'Unexpected public asset');
    if (/\.(css|js)$/.test(path)) {
      const compressed = files.get(path + '.gz');
      assert.ok(compressed && gunzipSync(compressed).equals(bytes), 'Missing or stale asset encoding');
    } else if (path.endsWith('.gz')) {
      assert.ok(/\.(css|js)\.gz$/.test(path) && files.has(path.slice(0, -3)), 'Unexpected asset encoding');
    }
  }
}

export function verifyPackage(files, inputs) {
  checkConfig(files.get('wrangler.json'));
  checkExports(workerExports(files.get(wasm)));
  checkAssets(files);
  assert.ok(files.get('.dev.vars.example')?.toString() === 'MOOT_URL=\nMOOT_SETUP_KEY=\n', 'Expected empty deployment prompts');
  assert.ok(files.size === inputs.size, 'Unexpected package contents');
  for (const [path, bytes] of files) {
    if (path !== '.dev.vars.example') checkSecrets(bytes);
    assert.ok(bytes.length && inputs.get(path)?.equals(bytes), 'Package does not match the build');
  }
}

// Change a single property at a time. These must fail the policy, not just the comparison with the build.
export function negativeChecks(files) {
  function reject(change, reason) {
    const config = JSON.parse(files.get('wrangler.json'));
    change(config);
    assert.throws(() => checkConfig(JSON.stringify(config)), reason);
  }
  reject(c => delete c.compatibility_flags, /public Fetch/);
  reject(c => c.compatibility_flags.push('global_fetch_private_origin'), /public Fetch/);
  for (const field of ['durable_objects', 'migrations', 'r2_buckets', 'version_metadata', 'assets']) {
    reject(c => delete c[field], /bindings/);
  }
  reject(c => c.durable_objects.bindings[1].class_name = 'Server', /bindings/);
  reject(c => c.assets.run_worker_first = false, /bindings/);
  for (const change of [
    o => o.enabled = false, o => o.logs.enabled = false, o => o.logs.persist = false,
    o => o.logs.invocation_logs = true, o => o.traces.enabled = true, o => o.redact_query_string = false,
    o => delete o.logs.invocation_logs, o => delete o.traces, o => delete o.redact_query_string,
  ]) reject(c => change(c.observability), /logging/);
  const names = workerExports(files.get(wasm));
  for (const extra of ['browser_fixture', 'check_fixture']) {
    assert.throws(() => checkExports([...names, extra]), /Test-only exports/);
  }
  for (const missing of ['web_asset', 'openapi']) {
    assert.throws(() => checkExports(names.filter(name => name !== missing)), /Missing production export/);
  }
  const broken = new Map(files);
  broken.delete(wasm);
  assert.throws(() => verifyPackage(broken, files), /Missing Worker Wasm/);
  broken.set(wasm, files.get(wasm));
  broken.delete('assets/sw.js.gz');
  assert.throws(() => verifyPackage(broken, files), /asset encoding/);
  broken.set('assets/sw.js.gz', files.get('assets/sw.js.gz'));
  for (const name of ['MOOT_RESCUE_KEY', 'MOOT_OIDC_CLIENT_SECRET', 'CLOUDFLARE_API_TOKEN', 'CLOUDFLARE_API_KEY',
    'CF_API_TOKEN', 'CF_API_KEY', 'CLOUDFLARE_ACCESS_CLIENT_SECRET', 'WRANGLER_CF_AUTHORIZATION_TOKEN']) {
    broken.set('README.md', Buffer.from(`${name}=not-a-real-secret`));
    assert.throws(() => verifyPackage(broken, files), { message: 'Possible secret in package' });
  }
  broken.set('README.md', files.get('README.md'));
  broken.set('.dev.vars.example', Buffer.from('MOOT_URL=\nMOOT_SETUP_KEY=not-a-real-secret\n'));
  assert.throws(() => verifyPackage(broken, files), /empty deployment prompts/);
}
