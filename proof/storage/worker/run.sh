#!/bin/sh
set -eu

here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
unset MINIFLARE_WORKERD_PATH
npm install --prefix . --offline --ignore-scripts --no-save --no-package-lock --no-audit --no-fund \
  miniflare@5.20261217.1 workerd@1.20261217.1
./node_modules/.bin/workerd --version
cp "$here/check.mjs" .
node check.mjs "$here"
