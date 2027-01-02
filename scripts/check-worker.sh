#!/bin/sh
# Build the real workspace crate. No Wrangler, account or deployment.
# Without a word it does everything. GitHub gives each part its own machine: lint, 1 or 2.
set -eu
part=${1:-all}
case $part in all|lint|1|2) ;; *) echo 'Usage: check-worker.sh [lint|1|2]' >&2; exit 2 ;; esac
runs() { [ "$part" = all ] || [ "$part" = "$1" ]; }
cd "$(dirname "$0")/.."
export PATH="$PWD/target/tools/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target"
target=wasm32-unknown-unknown
out=target/check-worker
mkdir -p "$out"

cargo tree --locked -p moot -e normal --prefix none > "$out/native.txt"
cargo tree --locked -p moot-cloudflare --target "$target" -e normal --prefix none > "$out/worker.txt"
if runs lint; then
  if grep -E '^(moot-cloudflare|worker|worker-sys|wasm-bindgen|js-sys|web-sys) ' "$out/native.txt" ||
     grep -E '^(axum|tokio|rmcp|reqwest|rusqlite|object_store|moot-web|tokio-postgres) ' "$out/worker.txt"; then
    echo 'A host dependency crossed the runtime boundary.' >&2
    exit 1
  fi
  node scripts/check-worker-source.mjs
  cargo clippy --locked -p moot-server -p moot-cloudflare --target "$target" --lib -- -D warnings
  cargo clippy --locked -p moot-server -p moot-cloudflare --features worker-checks --target "$target" --lib -- -D warnings
  cargo clippy --locked -p moot-server -p moot-cloudflare --features browser-checks --target "$target" --lib -- -D warnings
  # Compile the shared store fixtures and portable unit tests. Workerd below runs the host checks.
  cargo test --locked -p moot-server --features worker-checks --target "$target" --lib --no-run
fi
[ "$part" != lint ] || exit 0
version=$(awk '$1 == "wasm-bindgen" {print substr($2, 2); exit}' "$out/worker.txt")
if [ -z "$version" ] || [ "$(wasm-bindgen --version 2>/dev/null || true)" != "wasm-bindgen $version" ]; then
  echo "Run: cargo install --locked --root target/tools wasm-bindgen-cli --version $version" >&2
  exit 1
fi
if runs 1; then
  rm -f "$out/mcp.json" "$out/mcp-wire.json"
  cargo build --locked -p moot --bin moot
  cargo test --locked -p moot-server --test it -- --ignored --exact mcp::worker::tools mcp::wire::responses
fi
. scripts/quick.sh   # check-worker-delivery.sh has the build that ships
# Keep test-only exports away from distribution builds, and target_features for wasm-bindgen.
CARGO_PROFILE_RELEASE_STRIP=none cargo build --locked --release --target-dir "$out/wasm" \
  --target "$target" -p moot-cloudflare --features worker-checks
wasm-bindgen --target web --no-typescript --out-dir "$out" "$out/wasm/$target/release/moot_cloudflare.wasm"
if grep -q browser_fixture "$out/moot_cloudflare.js"; then echo 'Browser fixture in storage checks.' >&2; exit 1; fi
cp scripts/check-authenticator.mjs scripts/check-outbound.mjs scripts/check-large.mjs scripts/check-r2.mjs scripts/check-access-expiry.mjs scripts/check-login.mjs scripts/check-provider.mjs scripts/check-provider-browser.mjs \
  scripts/check-worker.mjs scripts/check-cli-login.mjs scripts/check-incoming.mjs scripts/check-mcp.mjs scripts/check-mcp-wire.mjs scripts/check-webhook-alarms.mjs scripts/check-routing.mjs \
  scripts/check-push-queue.mjs scripts/check-push-refresh.mjs \
  crates/moot-cloudflare/push.mjs \
  scripts/check-log.mjs scripts/check-http-problems.mjs scripts/check-server-check.mjs scripts/check-timings.mjs scripts/check-producers.mjs scripts/check-report.mjs scripts/check-temporary-log.mjs \
  scripts/check-hibernation.mjs scripts/check-faults.mjs scripts/check-streams.mjs scripts/check-reconnect.mjs \
  crates/moot-cloudflare/presence.mjs crates/moot-cloudflare/streams.mjs \
  crates/moot-cloudflare/memory.mjs crates/moot-cloudflare/storage.mjs crates/moot-cloudflare/r2.mjs crates/moot-cloudflare/worker.mjs \
  crates/moot-server/src/store/check-storage.mjs crates/moot-server/src/store/check-routing-objects.mjs "$out/"
cd "$out"
unset MINIFLARE_WORKERD_PATH
if [ "$part" = all ]; then node check-worker.mjs; else node check-worker.mjs "$part"; fi
if runs 1; then node check-r2.mjs; fi
