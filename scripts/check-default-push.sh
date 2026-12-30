#!/bin/sh
# Release Wasm, the production entry, and the cached tools from check-worker.sh.
set -eu
cd "$(dirname "$0")/.."
export CARGO_NET_OFFLINE=true npm_config_offline=true CARGO_PROFILE_RELEASE_STRIP=none
unset MINIFLARE_WORKERD_PATH
out=target/check-worker
target=wasm32-unknown-unknown
cargo build --locked --release --target-dir "$out/build" --target "$target" -p moot-cloudflare
target/tools/bin/wasm-bindgen --target web --no-typescript --out-dir "$out/default-push" "$out/build/$target/release/moot_cloudflare.wasm"
cp scripts/check-default-push.mjs scripts/check-authenticator.mjs "$out/default-push/"
cd "$out"
node default-push/check-default-push.mjs
