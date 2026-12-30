// Path dependencies have no registry checksum in Cargo.lock. See third_party/worker/README.md.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const output = process.argv[2] ?? 'target/check-worker';
const native = readFileSync(resolve(output, 'native.txt'), 'utf8').split('\n');
const worker = readFileSync(resolve(output, 'worker.txt'), 'utf8').split('\n');
for (const [name, expected] of [
  ['webauthn-rs', 'ef49bda0003eb2d0217d53473ed72b8eea52f0475e59fc6ccfd36227a19c0cbf'],
  ['webauthn-rs-core', 'ac30aedd06d506426092c6e7a2c667e3f0b9d37ac78b3754e68e02096e01ce29'],
]) {
  const dir = resolve('third_party/worker', name);
  const lines = tree => [...new Set(tree.filter(line => line.startsWith(`${name} `)).map(line => line.replace(/ \(\*\)$/, '')))];
  assert.deepEqual(lines(native), [`${name} v0.6.3`]);
  assert.deepEqual(lines(worker), [`${name} v0.6.3 (${dir})`]);
  const hash = createHash('sha256');
  const files = readdirSync(dir, { recursive: true, withFileTypes: true }).filter(entry => !entry.isDirectory());
  assert.ok(files.every(entry => entry.isFile()));
  for (const file of files.map(entry => resolve(entry.parentPath, entry.name).slice(dir.length + 1)).sort()) {
    hash.update(file.replaceAll('\\', '/')).update('\0').update(readFileSync(resolve(dir, file))).update('\0');
  }
  assert.equal(hash.digest('hex'), expected, `Review changes to ${name} against the registry archive`);
}
