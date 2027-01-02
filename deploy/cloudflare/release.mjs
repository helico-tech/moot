// Read only the flat-name ustar subset produced by the release build. Never run an archive's tools.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { checkConfig, checkLock, checkMetadata, checkRelease, modules, npmFiles, releaseVersion } from './package.mjs';

const MiB = 1024 * 1024;
function read(root, name, limit) {
  const path = join(root, name);
  const stat = lstatSync(path);
  assert.ok(stat.isFile() && stat.size <= limit, `Expected a regular file within the size limit: ${name}`);
  return readFileSync(path);
}

function octal(bytes) {
  const field = bytes.toString('latin1');
  assert.ok(/^[0-7]+[\0 ]+$/.test(field), 'Invalid tar number');
  return parseInt(field, 8);
}

function unpack(archive, root) {
  const tar = gunzipSync(archive, { maxOutputLength: 48 * MiB });
  const files = new Map();
  const seen = new Set();
  const block = 512;
  let offset = 0;
  while (offset + block <= tar.length && tar[offset]) {
    const header = tar.subarray(offset, offset + block);
    const sum = header.reduce((n, b, i) => n + (i >= 148 && i < 156 ? 32 : b), 0);
    assert.ok(octal(header.subarray(148, 156)) === sum && header.toString('latin1', 257, 263) === 'ustar\0' &&
      header.toString('latin1', 263, 265) === '00' && !header.subarray(345).some(Boolean), 'Invalid or unsupported tar header');
    const type = header.toString('latin1', 156, 157);
    const directory = type === '5';
    assert.ok((directory || type === '0') && !header.subarray(157, 257).some(Boolean), 'Unexpected tar entry type');
    const name = header.toString('latin1', 0, 100).replace(/\0+$/, '');
    const path = directory ? name.slice(0, -1) : name;
    assert.ok(name.endsWith('/') === directory && name.startsWith(root + '/') &&
      path.split('/').every(part => /^[\w.-]+$/.test(part) && part !== '.' && part !== '..'), 'Unsafe tar path');
    assert.ok(!seen.has(path) && seen.size < 1024, 'Duplicate or excessive tar entries');
    seen.add(path);
    const size = octal(header.subarray(124, 136));
    offset += block;
    assert.ok((directory ? size === 0 : size > 0) && offset + size <= tar.length, 'Invalid tar entry size');
    if (!directory) files.set(path.slice(root.length + 1), tar.subarray(offset, offset + size));
    offset += Math.ceil(size / block) * block;
  }
  assert.ok(tar.length % block === 0 && offset + 2 * block <= tar.length && !tar.subarray(offset).some(Boolean),
    'Invalid end of tar archive');
  return files;
}

// Compare components numerically, without rounding.
function newer(version, bundled) {
  const base = bundled.split('.').map(BigInt);
  for (const [i, value] of version.split('.').map(BigInt).entries()) {
    if (value !== base[i]) return value > base[i];
  }
  return false;
}

// Only the checked-in command can deploy. A failed check or deploy never selects the old payload.
export function withRelease(root, deploy) {
  const pin = read(root, 'release.txt', 256).toString('latin1').replace(/\r?\n$/, '');
  // When staging an archive, the root manifest only supplies the original release version.
  const bundled = checkMetadata(read(root, 'package.json', 4096), {
    installation: true, releasePins: !pin.startsWith('bundled '),
  });
  const config = checkConfig(read(root, 'wrangler.json', 16384), true);
  if (pin === `bundled ${bundled.version}`) {
    assert.ok(!readdirSync(root).some(name => name.endsWith('.tar.gz')), 'Set release.txt for the uploaded archive');
    checkLock(read(root, 'package-lock.json', MiB), bundled);
    return deploy(root, bundled.devDependencies.wrangler);
  }
  const match = /^([a-f0-9]{64})  (moot-([\d.]+)-cloudflare)\.tar\.gz$/.exec(pin);
  assert.ok(match && releaseVersion.test(match[3]), 'Expected exactly one Cloudflare line from SHA256SUMS in release.txt');
  const [, digest, name, version] = match;
  assert.ok(newer(version, bundled.version), 'Expected a newer release');
  assert.ok(config.r2_buckets[0].bucket_name, 'Confirm the existing FILES bucket before upgrading');
  const bytes = read(root, `${name}.tar.gz`, 24 * MiB);
  assert.ok(createHash('sha256').update(bytes).digest('hex') === digest, 'Worker archive checksum mismatch');
  const files = unpack(bytes, name);
  const pkg = checkRelease(files, version);

  const stage = mkdtempSync(join(root, '.moot-'));
  try {
    writeFileSync(join(stage, 'wrangler.json'), JSON.stringify(config), { flag: 'wx' });
    for (const [path, data] of files) {
      if (!modules.includes(path) && !npmFiles.includes(path) && !path.startsWith('assets/')) continue;
      const target = join(stage, path);
      mkdirSync(dirname(target), { recursive: true });
      writeFileSync(target, data, { flag: 'wx' });
    }
    return deploy(stage, pkg.devDependencies.wrangler);
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}
