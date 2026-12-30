// M5.9-01 only. Compile a slice of today's server without linking native drivers or editing the checkout.
import { execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { select } from './sources.mjs';

const root = resolve(import.meta.dirname, '../..');
const out = `${root}/target/cloudflare-proof`;
const stock = process.argv.includes('--stock');
const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked',
  '--filter-platform', 'wasm32-unknown-unknown', '--filter-platform', 'host-tuple'], { cwd: root, maxBuffer: 8 << 20 }));
function dependency(name) {
  const found = metadata.packages.filter(p => p.name === name);
  if (found.length !== 1) throw Error(`Check the locked version of ${name}`);
  return found[0];
}
const version = name => JSON.stringify(`=${dependency(name).version}`);
mkdirSync(out, { recursive: true });
cpSync(`${root}/Cargo.lock`, `${out}/Cargo.lock`);
const server = dependency('moot-server');
const shared = ['serde', 'serde_json', 'webauthn-rs', 'webauthn-rs-proto', 'http'].map(name => {
  const dep = server.dependencies.find(d => d.name === name && !d.kind && (name !== 'webauthn-rs' || !!d.path !== stock));
  const path = dep.path ? `path = ${JSON.stringify(dep.path)}, ` : '';
  const features = [...dep.features];
  return `${name} = { ${path}version = ${JSON.stringify(dep.req)}, default-features = ${dep.uses_default_features}, features = ${JSON.stringify(features)} }`;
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
moot-server = { path = ${JSON.stringify(dirname(server.manifest_path))} }
${shared.join('\n')}
uuid = { version = ${version('uuid')}, features = ["js"] }
wasm-bindgen = ${version('wasm-bindgen')}
js-sys = ${version('js-sys')}
`);

select(`${root}/crates/moot-server/src`, out);
for (const file of ['lib.rs', 'store.rs', 'check.mjs', 'local.mjs', 'worker.mjs']) cpSync(`${import.meta.dirname}/${file}`, `${out}/${file}`);
console.log(dependency('wasm-bindgen').version);
