#!/bin/sh
# Local only. No account, external routes or Cloudflare credentials.
set -eu
cd "$(dirname "$0")/../.."
case ${1:-} in ''|--stock) ;; *) echo 'usage: sh proof/cloudflare/run.sh [--stock]' >&2; exit 2 ;; esac
version=$(node proof/cloudflare/prepare.mjs "$@")
export PATH="$PWD/target/tools/bin:$PATH"
if [ "$(wasm-bindgen --version 2>/dev/null || true)" != "wasm-bindgen $version" ]; then
  echo "Run: cargo install --locked --root target/tools wasm-bindgen-cli --version $version" >&2
  exit 1
fi
cd target/cloudflare-proof
unset MINIFLARE_WORKERD_PATH
npm install --prefix . --offline --ignore-scripts --no-save --no-package-lock --no-audit --no-fund \
  miniflare@5.20261217.1 workerd@1.20261217.1 playwright@1.66.1
./node_modules/.bin/workerd --version
cargo build --offline --release --target-dir target --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir . target/wasm32-unknown-unknown/release/moot_proof.wasm
wc -c local.mjs worker.mjs moot_proof.js moot_proof_bg.wasm
printf 'Wasm gzip bytes: '
gzip -cn moot_proof_bg.wasm | wc -c
node check.mjs
