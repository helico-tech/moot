// M5.9-01 only. Compile a slice of today's server without linking native drivers or editing the checkout.
import { execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '../..');
const out = `${root}/target/cloudflare-proof`;
const stock = process.argv.includes('--stock');
const read = file => readFileSync(file, 'utf8');
const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked',
  '--filter-platform', 'wasm32-unknown-unknown'], { cwd: root, maxBuffer: 8 << 20 }));
function dependency(name) {
  const found = metadata.packages.filter(p => p.name === name);
  if (found.length !== 1) throw Error(`Check the locked version of ${name}`);
  return found[0];
}
const version = name => JSON.stringify(`=${dependency(name).version}`);
mkdirSync(out, { recursive: true });
cpSync(`${root}/Cargo.lock`, `${out}/Cargo.lock`);
const server = dependency('moot-server');
const shared = ['serde', 'serde_json', 'webauthn-rs', 'webauthn-rs-proto', 'getrandom'].map(name => {
  const dep = server.dependencies.find(d => d.name === name && !d.kind);
  const features = [...dep.features];
  if (name === 'getrandom') features.push('wasm_js');
  return `${name} = { version = ${JSON.stringify(dep.req)}, default-features = ${dep.uses_default_features}, features = ${JSON.stringify(features)} }`;
});
writeFileSync(`${out}/Cargo.toml`, `[workspace]
[package]
name = "moot-proof"
version = "0.0.0"
edition = "${server.edition}"
publish = false
[lib]
crate-type = ["cdylib"]
path = "lib.rs"
[lints.rust]
unsafe_code = "forbid"
[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
[dependencies]
moot-api = { path = ${JSON.stringify(dirname(dependency('moot-api').manifest_path))} }
${shared.join('\n')}
uuid = { version = ${version('uuid')}, features = ["js"] }
wasm-bindgen = ${version('wasm-bindgen')}
${stock ? '' : '[patch.crates-io]\nwebauthn-rs-core = { path = "core" }'}
`);

if (!stock) {
  const core = dependency('webauthn-rs-core');
  if (core.version !== '0.6.3') throw Error('Recheck upstream clock support');
  const copy = `${out}/core`;
  cpSync(dirname(core.manifest_path), copy, { recursive: true });
  writeFileSync(`${copy}/Cargo.toml`, `${read(core.manifest_path)}\n[dependencies.js-sys]\nversion = ${version('js-sys')}\n`);
  const file = `${copy}/src/core.rs`;
  const code = read(file);
  const clock = 'let current_time = SystemTime::now();';
  if (code.split(clock).length !== 2) throw Error('Registration clock changed');
  writeFileSync(file, code.replace(clock,
    'let current_time = SystemTime::UNIX_EPOCH + Duration::from_millis(js_sys::Date::now() as u64);'));
}

// Keep the exact Rust functions, not a second implementation. Fail on missing or ambiguous boundaries.
const source = read(`${root}/crates/moot-server/src/passkeys.rs`);
function section(start, end) {
  const a = source.indexOf(start), b = source.indexOf(end, a + 1);
  if (a < 0 || a !== source.lastIndexOf(start) || b <= a) throw Error(`Check passkeys.rs at ${start}`);
  return source.slice(a, b);
}
writeFileSync(`${out}/passkeys.rs`, [
  section('use serde::de::DeserializeOwned;', 'use crate::log::'),
  section('const MAX_CREDENTIAL:', 'pub(crate) fn needs_https'),
  section('fn against(', '/// For one that is not known'),
].join('\n'));
for (const file of ['lib.rs', 'check.mjs', 'worker.mjs']) cpSync(`${import.meta.dirname}/${file}`, `${out}/${file}`);
console.log(dependency('wasm-bindgen').version);
