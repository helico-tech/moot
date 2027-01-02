// Shared by the release build and the deployment repository. Never import code from an upgrade.
import assert from 'node:assert/strict';
import { isDeepStrictEqual as same } from 'node:util';
import { gunzipSync } from 'node:zlib';

export const modules = ['worker.mjs', 'push.mjs', 'memory.mjs', 'storage.mjs', 'r2.mjs', 'streams.mjs',
  'presence.mjs', 'moot_cloudflare.js', 'moot_cloudflare_bg.wasm'];
const packageName = 'moot-cloudflare';
export const wrangler = '4.177.0';
// Miniflare pins an older patch. Remove the override when Wrangler ships the fix.
const ws = '8.23.4';
export const npmFiles = ['package.json', 'package-lock.json'];
export const npmCi = ['ci', '--ignore-scripts', '--include=dev', '--no-audit', '--no-fund'];
export const releaseVersion = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;

export function metadata(version) {
  assert.ok(typeof version === 'string' && releaseVersion.test(version), 'Expected a release version');
  return { name: packageName, version, private: true, type: 'module', license: 'MIT OR Apache-2.0',
    scripts: { deploy: 'node tools/deploy.mjs' }, devDependencies: { wrangler }, overrides: { ws } };
}

const installedName = name => typeof name === 'string' && /^[a-z0-9][a-z0-9-]*$/.test(name);

// The button also gives the package the name that was chosen for the Worker.
export function checkMetadata(bytes, { installation = false, releasePins = false } = {}) {
  let pkg;
  try { pkg = JSON.parse(bytes); } catch { throw Error('Invalid Worker package JSON'); }
  const expected = metadata(pkg?.version);
  if (installation && installedName(pkg.name)) expected.name = pkg.name;
  if (releasePins) {
    const exact = value => typeof value === 'string' && releaseVersion.test(value);
    const pin = pkg.devDependencies?.wrangler;
    assert.ok(exact(pin), 'Expected an exact Wrangler version in Worker package');
    expected.devDependencies = { wrangler: pin };
    if (pkg.overrides === undefined) delete expected.overrides;
    else {
      assert.ok(pkg.overrides && typeof pkg.overrides === 'object' && !Array.isArray(pkg.overrides) &&
        Object.entries(pkg.overrides).every(([name, version]) => /^(?:@[a-z0-9][a-z0-9._-]*\/)?[a-z0-9][a-z0-9._-]*$/.test(name) && exact(version)),
        'Expected exact override versions in Worker package');
      expected.overrides = pkg.overrides;
    }
  }
  assert.ok(same(pkg, expected), 'Unsupported Worker package');
  return pkg;
}

export function checkLock(bytes, { version, license, devDependencies, overrides = {} }) {
  assert.ok(bytes, 'Missing Worker package lock');
  let lock;
  try { lock = JSON.parse(bytes); } catch { throw Error('Invalid Worker package lock'); }
  const name = packageName; // The deployment button may rename the manifest, not the lock.
  const mismatch = 'Worker package lock does not match package.json';
  assert.ok(lock?.lockfileVersion === 3 && lock.name === name && lock.version === version &&
    same(lock.packages?.[''], { name, version, license, devDependencies }) &&
    lock.packages['node_modules/wrangler']?.version === devDependencies.wrangler, mismatch);
  const missing = new Set(Object.keys(overrides));
  for (const [path, entry] of Object.entries(lock.packages)) {
    if (path === '') continue;
    assert.ok(typeof entry?.resolved === 'string' &&
      /^https:\/\/registry\.npmjs\.org\/[-\w@./]+\.tgz$/.test(entry.resolved), 'Expected the public npm registry');
    assert.ok(typeof entry.integrity === 'string' && /^sha512-[A-Za-z0-9+/]{86}==$/.test(entry.integrity),
      'Missing or invalid npm integrity hash');
    const dependency = path.match(/(?:^|\/)node_modules\/((?:@[^/]+\/)?[^/]+)$/)?.[1];
    if (dependency && Object.hasOwn(overrides, dependency)) {
      assert.ok(entry.version === overrides[dependency], mismatch);
      missing.delete(dependency);
    }
  }
  assert.equal(missing.size, 0, mismatch);
  return lock;
}

// The button sets the name of the Worker and of the bucket, and the same bucket for previews, which are off.
// Everything else must match the release template.
export function checkConfig(bytes, installation = false) {
  let config;
  try { config = JSON.parse(bytes); } catch { throw Error('Invalid Wrangler JSON'); }
  const bucket = { binding: 'FILES' };
  let name = 'moot';
  if (installation) {
    name = config.name;
    assert.ok(installedName(name), 'Invalid Worker name');
    const { bucket_name: actual, preview_bucket_name: preview } = config.r2_buckets?.[0] ?? {};
    if (actual !== undefined) {
      assert.ok(typeof actual === 'string' && /^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$/.test(actual), 'Invalid bucket name');
      bucket.bucket_name = actual;
      if (preview !== undefined) bucket.preview_bucket_name = actual;
    }
  }
  const { compatibility_flags, observability, durable_objects, migrations, r2_buckets, version_metadata, assets, ...entry } = config;
  assert.ok(same(compatibility_flags, ['global_fetch_strictly_public']), 'Require public Fetch only');
  assert.ok(same(observability, {
    enabled: true, logs: { enabled: true, invocation_logs: false, persist: true },
    traces: { enabled: false }, redact_query_string: true,
  }), 'Unsafe Worker logging');
  assert.ok(same(durable_objects, { bindings: [
    { name: 'SERVER', class_name: 'Server' }, { name: 'WORKSPACES', class_name: 'Workspace' },
  ] }) && same(migrations, [{ tag: 'v1', new_sqlite_classes: ['Server', 'Workspace'] }]) &&
    same(r2_buckets, [bucket]) && same(version_metadata, { binding: 'VERSION' }) &&
    same(assets, { directory: './assets', binding: 'ASSETS', run_worker_first: true,
      html_handling: 'none', not_found_handling: 'none' }), 'Wrong Worker bindings');
  assert.ok(same(entry, { name, main: 'worker.mjs', compatibility_date: '2026-12-17',
    preview_urls: false, keep_vars: true }), 'Unexpected Worker settings');
  return config;
}

const wasm = 'moot_cloudflare_bg.wasm';
export function workerExports(bytes) {
  assert.ok(bytes, 'Missing Worker Wasm');
  return WebAssembly.Module.exports(new WebAssembly.Module(bytes)).map(item => item.name);
}

export function checkExports(names) {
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
      assert.ok(compressed && gunzipSync(compressed, { maxOutputLength: bytes.length }).equals(bytes), 'Missing or stale asset encoding');
    } else if (path.endsWith('.gz')) {
      assert.ok(/\.(css|js)\.gz$/.test(path) && files.has(path.slice(0, -3)), 'Unexpected asset encoding');
    }
  }
}

export function checkRelease(files, expectedVersion) {
  const pkg = checkMetadata(files.get('package.json'), { releasePins: expectedVersion !== undefined });
  const { version } = pkg;
  assert.ok(expectedVersion === undefined || version === expectedVersion, 'Expected a matching release');
  checkLock(files.get('package-lock.json'), pkg);
  assert.ok(files.get('release.txt')?.toString() === `bundled ${version}\n`, 'Expected bundled release pin');
  checkConfig(files.get('wrangler.json'));
  checkExports(workerExports(files.get(wasm)));
  assert.ok(modules.every(path => files.get(path)?.length), 'Missing Worker module');
  for (const path of files.keys()) {
    if (/^[^/]+\.(?:m?js|wasm)$/.test(path)) assert.ok(modules.includes(path), 'Unsupported Worker module');
  }
  checkAssets(files);
  return pkg;
}
