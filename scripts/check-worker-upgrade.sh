#!/bin/sh
# Offline. Reuse check-worker.sh's pinned tools, packages and release dependency cache.
set -eu
cd "$(dirname "$0")/.."
export CARGO_NET_OFFLINE=true npm_config_offline=true CARGO_PROFILE_RELEASE_STRIP=none
unset MINIFLARE_WORKERD_PATH
out=target/check-worker/upgrade
mkdir -p "$out"
src=$(mktemp -d "$out/source.XXXXXX")
trap 'rm -rf "$src"' EXIT

# No older Worker release exists. Give just the temporary workspace a test prerelease version.
node --input-type=module - "$src" <<'JS'
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, lstatSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
const root = process.argv[2];
const paths = execFileSync('git', ['ls-files', '-z', '--', 'crates/*/Cargo.toml', 'crates/*/src/*.rs',
  'crates/moot-api/src/start.md', 'crates/moot-cloudflare/build.rs', 'crates/moot-web/assets.rs',
  'crates/moot-server/migrations/*.sql', 'third_party/worker/**/Cargo.toml', 'third_party/worker/**/src/*.rs'],
  { encoding: 'utf8' });
for (const path of paths.split('\0').filter(Boolean)) {
  if (!lstatSync(path).isFile()) throw Error('Expected regular build inputs');
  mkdirSync(join(root, dirname(path)), { recursive: true });
  copyFileSync(path, join(root, path));
}
// build.rs reads public asset names, not contents. Use the same UI build, if present.
const dist = 'crates/moot-web/ui/dist';
if (existsSync(dist)) {
  mkdirSync(join(root, dirname(dist)), { recursive: true });
  symlinkSync(resolve(dist), join(root, dist));
}
const manifest = readFileSync('Cargo.toml', 'utf8');
const version = manifest.match(/^version = "([^"]+)"$/m)[1];
const test = version + '-upgrade-test';
writeFileSync(join(root, 'Cargo.toml'), manifest.replace(`version = "${version}"`, `version = "${test}"`));
const lock = readFileSync('Cargo.lock', 'utf8').replace(/^(name = "moot(?:-[a-z]+)?"\nversion = ")([^"]+)"$/gm,
  (line, prefix, current) => current === version ? `${prefix}${test}"` : line);
writeFileSync(join(root, 'Cargo.lock'), lock);
JS

build() {
  target=wasm32-unknown-unknown
  cargo build --offline --locked --release --target-dir target/check-worker/build --target "$target" \
    --manifest-path "$1/Cargo.toml" -p moot-cloudflare
  target/tools/bin/wasm-bindgen --target web --no-typescript --out-dir "$out/$2" \
    "target/check-worker/build/$target/release/moot_cloudflare.wasm"
}
. scripts/quick.sh
build "$src" a
build . b
cp scripts/check-authenticator.mjs scripts/check-worker-upgrade.mjs "$out/"
node "$out/check-worker-upgrade.mjs"
