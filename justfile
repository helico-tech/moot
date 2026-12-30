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

# Build the Worker bindings and check them in local workerd. No Cloudflare account.
test-cloudflare: _npm
    cd {{ui}} && npm run build
    sh scripts/check-worker.sh

# Disposable Postgres 17 clusters. Put its bin directory on PATH first. No network listener.
postgres:
    scripts/test-postgres.sh cargo test --locked -p moot-server --lib -- --ignored store::schema:: store::instance:: store::backend:: store::postgres:: store::uploads::tests::postgres_
    scripts/test-postgres.sh cargo test --locked -p moot --test postgres -- --ignored
    scripts/test-postgres.sh cargo test --locked -p moot --test cli -- --ignored --exact storage::postgres_local
    scripts/test-postgres.sh cargo test --locked -p moot-server --test it -- --ignored postgres
    scripts/test-postgres.sh env MOOT_TEST_POSTGRES=1 cargo test --locked -p moot-server --test it -- ops:: access:: files::unsent_uploads

# That nothing private is in the log of a release build either: section 6 of docs/design/log.md
private:
    cargo test --release --locked -p moot --test cli private::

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

# The speed budgets, on a release binary
speed: _npm _browser
    cd {{ui}} && npm run build
    cargo build --release --locked -p moot
    MOOT_BIN={{quote(justfile_directory() / "target/release/moot")}} node scripts/speed.mjs

# Regenerate API documents and types, settings, example TOML and command reference
gen: _npm
    UPDATE_OPENAPI=1 cargo test --quiet -p moot-server --test it openapi_is_current
    UPDATE_SETTINGS=1 cargo test --quiet -p moot-server --lib the_page_is_current
    UPDATE_EXAMPLES=1 cargo test --quiet -p moot --bin moot every_example_works
    UPDATE_REFERENCE=1 cargo test --quiet -p moot --bin moot configuration_reference_is_current
    cd {{ui}} && npm run gen

# The program to download, for the kind of machine this runs on, into target/programs/
program: _npm
    cd {{ui}} && npm run build
    scripts/program.sh

# Release a version from main, for example `just release 0.2.0`
release version:
    scripts/release.sh {{version}}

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
    cd {{ui}} && npx playwright install chromium {{ if os() == "macos" { "" } else { "webkit" } }}
