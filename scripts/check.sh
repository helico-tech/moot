#!/usr/bin/env bash
# `just check [base]`: only what the changes since base can break, in a few minutes. The same changes give the same checks.
set -euo pipefail
trap '[ $? = 0 ] || printf "\ncheck: FAILED. Do not push this.\n"' EXIT
cd "$(dirname "$0")/.."
# One at a time on this machine, for all worktrees: two at once make each other's tests fail.
if [ -z "${MOOT_CHECKING:-}" ]; then
  trap - EXIT
  export MOOT_CHECKING=1
  lock="$(git rev-parse --path-format=absolute --git-common-dir)/check.lock"
  echo 'check: waits here while another check runs'
  if command -v lockf > /dev/null; then exec lockf -k "$lock" bash scripts/check.sh "$@"; else exec flock "$lock" bash scripts/check.sh "$@"; fi
fi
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
# The files of browser tests that changed. What a change in src/ or in a helper breaks elsewhere, GitHub finds.
specs=$(grep -E "^$ui/e2e/[^/]*\.spec\.ts$" <<< "$changed" | while read -r file; do [ -f "$file" ] && echo "${file#"$ui/"}"; done || true)
if [ -n "$specs" ]; then
  step cargo build --locked -p moot
  # shellcheck disable=SC2086   # one word for each file
  (cd $ui && step npx playwright test --project=chromium $specs)
fi

while read -r file; do
  [ -f "$file" ] || continue
  case $file in
    *.mjs) node --check "$file" ;;
    *.sh) "$(head -n 1 "$file" | grep -q bash && echo bash || echo sh)" -n "$file" ;;
  esac
done <<< "$changed"
if touched '^scripts/(progress|speed)'; then step node --test scripts/progress.test.mjs scripts/speed.test.mjs; fi

printf '\ncheck: good. Push it: GitHub runs all Rust tests and all browser tests in Chromium.\n'
# Never by itself: who made the change knows whether it can break there.
if touched '^(crates/moot-cloudflare/|deploy/cloudflare/|third_party/worker/|scripts/(browser-worker|check-(worker|default|routing)))'; then echo 'It touches the Worker: also `just full cloudflare`, after the push.'; fi
if touched '^(deploy/(docker|compose|helm|systemd)/|scripts/(program|storage/))'; then echo 'It touches how moot is installed: also `just full install`, after the push.'; fi
