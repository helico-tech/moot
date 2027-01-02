// Check each copy independently of the other. Never print an unexpected value or file body.
import assert from 'node:assert/strict';
import { checkConfig, checkExports, checkRelease, workerExports } from '../deploy/cloudflare/package.mjs';

const assignment = /(?:MOOT_(?:SETUP_KEY|RESCUE_KEY|OIDC_CLIENT_SECRET)|(?:CLOUDFLARE|CF)_API_(?:TOKEN|KEY)|CLOUDFLARE_ACCESS_CLIENT_SECRET|WRANGLER_CF_AUTHORIZATION_TOKEN)['"]?\s*[:=]/i;
function checkSecrets(bytes) {
  const text = bytes.toString('latin1');
  assert.ok(!assignment.test(text) && !/-----BEGIN (?:\w+ )?PRIVATE KEY-----/.test(text), 'Possible secret in package');
}

const wasm = 'moot_cloudflare_bg.wasm';
export function verifyPackage(files, inputs) {
  checkRelease(files);
  assert.ok(files.get('.npmrc')?.toString() === 'ignore-scripts=true\ninclude=dev\n', 'Expected safe npm install settings');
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
  const manifest = JSON.parse(files.get('package.json'));
  for (const change of [pkg => pkg.devDependencies.wrangler = '99.0.0', pkg => delete pkg.overrides]) {
    const pkg = structuredClone(manifest);
    change(pkg);
    broken.set('package.json', Buffer.from(JSON.stringify(pkg)));
    assert.throws(() => verifyPackage(broken, files), /Unsupported Worker package/);
  }
  broken.set('package.json', files.get('package.json'));
  const lockFile = 'package-lock.json';
  broken.delete(lockFile);
  assert.throws(() => verifyPackage(broken, files), /Missing Worker package lock/);
  for (const [change, reason] of [
    [lock => delete lock.packages[''].version, /does not match package.json/],
    [lock => delete lock.packages[''].devDependencies.wrangler, /does not match package.json/],
    [lock => delete lock.packages['node_modules/wrangler'].version, /does not match package.json/],
    [lock => lock.packages['node_modules/ws'].version = '8.23.1', /does not match package.json/],
    [lock => delete lock.packages['node_modules/esbuild'].integrity, /npm integrity hash/],
    [lock => lock.packages['node_modules/esbuild'].resolved = 'https://registry.npmjs.org.example/esbuild.tgz', /public npm registry/],
  ]) {
    const lock = JSON.parse(files.get(lockFile));
    change(lock);
    broken.set(lockFile, Buffer.from(JSON.stringify(lock)));
    assert.throws(() => verifyPackage(broken, files), reason);
  }
  broken.set(lockFile, files.get(lockFile));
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
