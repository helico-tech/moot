# moot. `just` alone lists the recipes.

ui := "crates/moot-web/ui"

[private]
default:
    @just --list --unsorted

# The server on :8585 with demo data and Vite on :5173, both reloading
dev: _npm
    node scripts/dev.mjs

# What must pass before a commit; the browser tests are `just e2e`
ci: rust web

# Format, clippy and all Rust tests; the contract checks are among the tests
rust:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo test --workspace --locked

# Generated types are current, tsc, the UI build, Vitest
web: _npm
    cd {{ui}} && ! grep -rn waitForTimeout e2e/
    cd {{ui}} && npm run gen -- --check
    cd {{ui}} && npm run build
    cd {{ui}} && npm test

# Playwright against the real binary; arguments go to Playwright
e2e *args: _binary _browser
    cd {{ui}} && npm run e2e -- {{args}}

# Every screen into target/shots/, with the UX scan; `just shots search` takes the ids with "search"
shots filter="" *args: _no-ui _binary _browser
    cd {{ui}} && npm run shots -- --grep {{quote(filter)}} {{args}}

# Rewrite docs/openapi.json and schema.gen.ts
gen: _npm
    UPDATE_OPENAPI=1 cargo test --quiet -p moot-server --test it openapi_is_current
    cd {{ui}} && npm run gen

# npm ci, only when the lockfile is newer than what is installed
_npm:
    cd {{ui}} && { [ node_modules/.package-lock.json -nt package-lock.json ] || npm ci; }

# The debug binary with the current UI inside
_binary: _npm
    cd {{ui}} && npm run build
    cargo build --locked -p moot

# The same without the web app, for the screen no-ui/page. Before `_binary`, which puts the whole one back in its place
_no-ui:
    cargo build --locked -p moot --features moot-web/no-ui
    ln -f target/debug/moot target/debug/moot-no-ui

_browser: _npm
    cd {{ui}} && npx playwright install chromium webkit
