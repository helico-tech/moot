#!/bin/sh
# Build the web app and install the pinned local tools before this recipe (see justfile).
set -eu
cd "$(dirname "$0")/.."
unset MINIFLARE_WORKERD_PATH NODE_USE_ENV_PROXY HTTP_PROXY HTTPS_PROXY ALL_PROXY http_proxy https_proxy all_proxy
unset DEBUG PWDEBUG PLAYWRIGHT_HTML_OUTPUT_DIR PLAYWRIGHT_JSON_OUTPUT_FILE
# Playwright can connect to a remote browser and append reporters independently of its config.
unset PW_TEST_CONNECT_WS_ENDPOINT PW_TEST_CONNECT_HEADERS PW_TEST_CONNECT_EXPOSE_NETWORK PW_TEST_REUSE_CONTEXT
unset PW_TEST_REPORTER PW_TEST_DEBUG_REPORTERS PW_TEST_HTML_REPORT_OPEN PW_TEST_SOURCE_TRANSFORM PW_TEST_SOURCE_TRANSFORM_SCOPE
case ${1:-} in serve|test) command=$1; shift ;; *) echo 'Usage: browser-worker.sh serve | test [Playwright filters]' >&2; exit 2 ;; esac
# Do not let a filter turn on Playwright diagnostics or substitute a configuration/reporter.
for arg in "$@"; do
  case $arg in
    --workers=*|--shard=*|--grep|--grep=*|--grep-invert|--grep-invert=*|-g|--list|--repeat-each=*) ;;
    -*) echo 'Use a file, --grep, --grep-invert, --workers=N, --shard=N/M, --repeat-each=N or --list.' >&2; exit 2 ;;
  esac
done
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
# Do not use worker-checks: the storage suite has a different webhook policy for its fixtures.
cargo clippy --locked -p moot-server -p moot-cloudflare --features browser-checks --target "$target" --lib -- -D warnings
build browser --features browser-checks
MOOT_E2E_PIN=$(node "$out/browser-worker.mjs" pin)
export MOOT_E2E_PIN
cd crates/moot-web/ui
export MOOT_E2E_WORKER=1 PLAYWRIGHT_NO_COPY_PROMPT=1
exec ./node_modules/.bin/playwright test --project=chromium --project=webkit "$@" --trace=off
