#!/usr/bin/env bash
# `just check [base]`: only what the changes since base can break, in a few minutes. GitHub runs everything on the push.
set -euo pipefail
trap '[ $? = 0 ] || printf "\ncheck: FAILED. Do not push this.\n"' EXIT
cd "$(dirname "$0")/.."
base=$(git merge-base "${1:-main}" HEAD)
changed=$({ git diff --name-only "$base"; git ls-files --others --exclude-standard; } | sort -u)
[ -n "$changed" ] || { echo "check: nothing changed since $base"; exit 0; }
touched() { grep -qE "$1" <<< "$changed"; }
step() { printf '\n== %s\n' "$*"; "$@"; }
ui=crates/moot-web/ui

# A crate is checked with the ones that use it. Tests read the pages in docs/ too.
crates=()
if touched '^(Cargo\.|rust-toolchain|crates/moot-api/|crates/moot-web/[^/]*\.(rs|toml)$)'; then crates=(--workspace)
elif touched '^(crates/moot-server/|docs/|README|deploy/)'; then crates=(-p moot-server -p moot)
elif touched '^crates/moot/'; then crates=(-p moot)
fi
if touched '\.rs$'; then step cargo fmt --all --check; fi
if [ ${#crates[@]} -gt 0 ]; then
  step cargo clippy "${crates[@]}" --all-targets --locked -- -D warnings
  step cargo test "${crates[@]}" --locked --quiet
fi
if touched '^(Cargo\.|crates/moot-(api|server|cloudflare)/)' && rustup target list --installed | grep -qx wasm32-unknown-unknown; then
  step cargo clippy --locked -p moot-server -p moot-cloudflare --target wasm32-unknown-unknown --lib -- -D warnings
fi

if touched "^($ui/|docs/openapi\.json$)"; then
  if grep -rn waitForTimeout $ui/e2e/; then echo 'check: wait for something, not for a time' >&2; exit 1; fi
  (
    cd $ui
    step npm run gen -- --check
    step npm run build
    step npx vitest run --changed "$base" --passWithNoTests
  )
fi
# Safari's tests take under a minute, all of them.
if touched "^($ui/|crates/moot-web/)" && docker info > /dev/null 2>&1; then step bash scripts/webkit.sh; fi
# The browser tests that changed, or use a helper that did. What a change in src/ breaks elsewhere, GitHub finds.
if touched "^$ui/e2e/[^/]*\.ts$"; then
  step cargo build --locked -p moot
  (cd $ui && step npx playwright test --project=chromium --only-changed="$base" --pass-with-no-tests)
fi

while read -r file; do
  [ -f "$file" ] || continue
  case $file in
    *.mjs) node --check "$file" ;;
    *.sh) "$(head -n 1 "$file" | grep -q bash && echo bash || echo sh)" -n "$file" ;;
  esac
done <<< "$changed"
if touched '^scripts/progress'; then step node --test scripts/progress.test.mjs; fi

printf '\ncheck: good. Push to a branch try/… or a pull request for the rest: all tests, the Worker and the pictures.\n'
