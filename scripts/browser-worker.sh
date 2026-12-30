#!/bin/sh
# Build the web app and install the pinned local tools before this recipe (see justfile).
set -eu
cd "$(dirname "$0")/.."
unset MINIFLARE_WORKERD_PATH
case ${1:-} in serve|test) command=$1; shift ;; *) echo 'Usage: browser-worker.sh serve | test [Playwright filters]' >&2; exit 2 ;; esac
out=target/check-worker
target=wasm32-unknown-unknown
build() {
  dir=$1; shift
  CARGO_PROFILE_RELEASE_STRIP=none cargo build --locked --release --target-dir "$out/build" --target "$target" -p moot-cloudflare "$@"
  target/tools/bin/wasm-bindgen --target web --no-typescript --out-dir "$out/$dir" "$out/build/$target/release/moot_cloudflare.wasm"
}
build default
if grep -q browser_fixture "$out/default/moot_cloudflare.js"; then echo 'Test export in default Worker.' >&2; exit 1; fi
cp scripts/browser-worker.mjs scripts/check-outbound.mjs "$out/"
if [ "$command" = serve ]; then exec node "$out/browser-worker.mjs"; fi
build browser --features worker-checks
MOOT_E2E_PIN=$(node "$out/browser-worker.mjs" pin)
export MOOT_E2E_PIN
cd crates/moot-web/ui
export MOOT_E2E_WORKER=1 PLAYWRIGHT_NO_COPY_PROMPT=1
exec ./node_modules/.bin/playwright test --project=chromium --project=webkit "$@" --trace=off
