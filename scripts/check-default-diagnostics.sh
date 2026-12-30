#!/bin/sh
# Local release Wasm, cached tools and packages from check-worker.sh. Build the UI first.
set -eu
cd "$(dirname "$0")/.."
export CARGO_NET_OFFLINE=true npm_config_offline=true CARGO_PROFILE_RELEASE_STRIP=none RUST_TEST_THREADS=8
unset MINIFLARE_WORKERD_PATH
out=target/check-worker
target=wasm32-unknown-unknown
cargo build --locked --release --target-dir "$out/build" --target "$target" -p moot-cloudflare
target/tools/bin/wasm-bindgen --target web --no-typescript --out-dir "$out/default-diagnostics" "$out/build/$target/release/moot_cloudflare.wasm"
cp scripts/check-default-diagnostics.mjs "$out/default-diagnostics/"
cd "$out"
node default-diagnostics/check-default-diagnostics.mjs
