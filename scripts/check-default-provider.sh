#!/bin/sh
# Focused local check. Use the same installed tools and cached packages as check-worker.sh.
set -eu
cd "$(dirname "$0")/.."
export CARGO_NET_OFFLINE=true npm_config_offline=true CARGO_PROFILE_RELEASE_STRIP=none
unset MINIFLARE_WORKERD_PATH
out=target/check-worker
target=wasm32-unknown-unknown
build() {
  dir="$out/provider-$1"
  shift
  cargo build --locked --release --target-dir "$out/build" --target "$target" -p moot-cloudflare "$@"
  target/tools/bin/wasm-bindgen --target web --no-typescript --out-dir "$dir" "$out/build/$target/release/moot_cloudflare.wasm"
}
build default
. scripts/quick.sh
build checks --features worker-checks
cp scripts/check-default-provider.mjs scripts/check-provider.mjs "$out/provider-checks/"
cd "$out"
node provider-checks/check-default-provider.mjs
