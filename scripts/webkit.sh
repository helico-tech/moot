#!/usr/bin/env bash
# `just webkit [files or --grep]`: the Safari tests in a Linux container. On a Mac, WebKit's own pictures crash the window server.
# `--speed`: the speed budgets of the browser there instead, on a release binary. `just speed` asks for it on a Mac.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(node -p 'require("./crates/moot-web/ui/node_modules/@playwright/test/package.json").version')
rust=$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)
worker=
profile=debug
if [[ ${1:-} == --speed ]]; then
  shift
  profile=release
fi
if [[ ${1:-} == --cloudflare ]]; then
  shift
  worker=target/check-worker-linux
  MOOT_E2E_WORKER_DIR="$worker" sh scripts/browser-worker.sh build
fi
mkdir -p target/linux
# The web app inside comes from the build on this machine; the crates are kept in two volumes.
docker run --rm -v "$PWD:/moot" -v moot-cargo:/usr/local/cargo/registry -w /moot -e CARGO_TARGET_DIR=/moot/target/linux -e RUSTUP_TOOLCHAIN="$rust" \
  "rust:$rust-bookworm" cargo build --locked -p moot $([[ $profile == debug ]] || echo --release)
browser=(docker run --rm --init --ipc=host -v "$PWD:/moot" -e MOOT_BIN=/moot/target/linux/$profile/moot)
image="mcr.microsoft.com/playwright:v$version-noble"
if [[ $worker ]]; then
  # The Wasm built above is portable; the workerd executable is not.
  "${browser[@]}" -w /moot -e "MOOT_E2E_WORKER_DIR=$worker" -e CI=1 "$image" \
    sh -c 'sh scripts/browser-worker.sh install && exec sh scripts/browser-worker.sh webkit "$@"' sh "$@"
elif [[ $profile == release ]]; then
  "${browser[@]}" -w /moot/crates/moot-web/ui "$image" npx playwright test --project=speed --output=/tmp/results "$@"
else
  "${browser[@]}" -w /moot/crates/moot-web/ui "$image" \
    npx playwright test --project=webkit --workers=6 --output=/tmp/results "$@"
fi
