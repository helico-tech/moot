#!/bin/sh
# Run the default entry in workerd without worker-checks. Only health fault injection uses subclasses.
set -eu
cd "$(dirname "$0")/.."
export PATH="$PWD/target/tools/bin:$PATH" CARGO_TARGET_DIR="$PWD/target"
out=target/check-worker
target=wasm32-unknown-unknown
mkdir -p "$out/default"
cargo test --locked -p moot-server --test it -- --ignored --exact mcp::worker::tools mcp::wire::responses
CARGO_PROFILE_RELEASE_STRIP=none cargo build --locked --release --target-dir "$out/wasm" \
  --target "$target" -p moot-cloudflare
wasm-bindgen --target web --no-typescript --out-dir "$out/default" "$out/wasm/$target/release/moot_cloudflare.wasm"
if grep -q browser_fixture "$out/default/moot_cloudflare.js"; then echo 'Test export in default Worker.' >&2; exit 1; fi
cp scripts/check-authenticator.mjs scripts/check-worker-delivery.mjs scripts/check-mcp-wire.mjs \
  scripts/check-worker-assets.mjs scripts/check-worker-health.mjs scripts/check-outbound.mjs scripts/check-large.mjs "$out/"
cd "$out"
unset MINIFLARE_WORKERD_PATH
node check-worker-assets.mjs
node check-worker-health.mjs
node check-worker-delivery.mjs
