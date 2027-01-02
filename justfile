# moot. `just` alone lists the recipes.

ui := "crates/moot-web/ui"

[private]
default:
    @just --list --unsorted

# The product site: builds it, opens every page as Cloudflare serves it, and looks for errors and dead links
site:
    node --test site/src/api.test.js
    node site/build.mjs
    node scripts/site.mjs

# The product site on :8788, as Cloudflare serves it
site-preview:
    node site/build.mjs
    npx --yes wrangler@4.177.0 dev --config site/wrangler.jsonc --port 8788

# Puts the product site on moot.helico.app. Sign in first: npx wrangler@4.177.0 login
site-deploy:
    node site/build.mjs
    npx --yes wrangler@4.177.0 deploy --config site/wrangler.jsonc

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

# Run a temporary installation in local workerd. No Cloudflare account.
cloudflare: _worker-ui
    sh scripts/browser-worker.sh serve

# Check shared operations, storage, failures, default delivery and upgrades in workerd.
test-cloudflare: test-cloudflare-steps test-cloudflare-release

# The checks on a build with fixtures; GitHub runs `lint`, `1` and `2` each on its own machine
test-cloudflare-steps part="": _worker-ui
    sh scripts/check-worker.sh {{part}}

# The checks on the build that ships
test-cloudflare-release: _worker-ui
    cargo fetch --locked
    sh scripts/check-worker-delivery.sh
    bash -o pipefail -c 'cargo test --locked -p moot-server --test it -- --ignored --exact access::worker::both_hosts --nocapture --color never | tee target/check-worker/access.log'
    grep -q '^test result: ok\. 1 passed;' target/check-worker/access.log
    sh scripts/check-default-diagnostics.sh
    sh scripts/check-default-provider.sh
    sh scripts/check-default-push.sh
    sh scripts/check-worker-upgrade.sh

# Run the shared Playwright scenarios on the Worker and the native CLI.
[positional-arguments]
e2e-cloudflare *args: _worker-ui _browser
    cargo build --locked -p moot
    sh scripts/browser-worker.sh test "$@"

# Measure a workload on a local Worker: personal, small or busy. A hosted one needs limits; see the script.
cloudflare-bench *args: _worker-ui
    CARGO_PROFILE_RELEASE_STRIP=none cargo build --locked --release --target-dir target/check-worker/wasm --target wasm32-unknown-unknown -p moot-cloudflare
    target/tools/bin/wasm-bindgen --target web --no-typescript --out-dir target/check-worker/default target/check-worker/wasm/wasm32-unknown-unknown/release/moot_cloudflare.wasm
    node scripts/cloudflare-bench.mjs {{args}}

# Build and verify the precompiled Worker archive and deployment repository locally.
build-cloudflare: _worker-tools _npm
    node scripts/check-cloudflare-distribution.mjs
    node scripts/build-cloudflare.mjs

_worker-ui: _worker-tools _npm
    cd {{ui}} && npm run build

_worker-tools:
    sh scripts/browser-worker.sh install

# Disposable Postgres 17 clusters. Put its bin directory on PATH first. No network listener.
postgres:
    scripts/test-postgres.sh cargo test --locked -p moot-server --lib -- --ignored store::schema:: store::instance:: store::backend:: store::postgres:: store::uploads::tests::postgres_
    scripts/test-postgres.sh cargo test --locked -p moot --test postgres -- --ignored
    scripts/test-postgres.sh cargo test --locked -p moot --test cli -- --ignored --exact storage::postgres_local
    scripts/test-postgres.sh cargo test --locked -p moot-server --test it -- --ignored postgres
    scripts/test-postgres.sh env MOOT_TEST_POSTGRES=1 cargo test --locked -p moot-server --test it -- ops:: access:: files::unsent_uploads

# That nothing private is in the log of a release build either: section 6 of docs/design/log.md
private:
    . scripts/quick.sh && cargo test --release --locked -p moot --test cli private::

# Generated types are current, tsc, the UI build, Vitest
web: _npm
    cd {{ui}} && ! grep -rn waitForTimeout e2e/
    cd {{ui}} && npm run gen -- --check
    cd {{ui}} && npm run build
    cd {{ui}} && npm test

# What your changes touch, in a few minutes: run it while you work and before a push
check base="main": _npm
    bash scripts/check.sh {{quote(base)}}

# Start on GitHub what a push does not run, for a branch that is there: all, cloudflare, safari, pictures or install
full part="all":
    gh workflow run full.yml --ref "$(git branch --show-current)" -f part={{quote(part)}}

# Playwright against the real binary; arguments go to Playwright
e2e *args: _binary _browser
    cd {{ui}} && npm run e2e -- {{args}}

# The Safari tests, in a Linux container with Docker: on a Mac, WebKit crashes the window server
webkit *args: _npm
    cd {{ui}} && npm run build
    bash scripts/webkit.sh {{args}}

# The same Safari tests against local workerd in the Linux container
[positional-arguments]
webkit-cloudflare *args: _npm
    cd {{ui}} && npm run build
    bash scripts/webkit.sh --cloudflare "$@"

# Every screen into target/shots/, with the UX scan; `just shots search` takes the ids with "search"
shots filter="" *args: _no-ui _binary _browser
    cd {{ui}} && npm run shots -- --grep {{quote(filter)}} {{args}}

# After all shards of the browser tests: whether everything that moot can do was done in the web app
e2e-whole *hosts: _npm
    cd {{ui}} && node e2e/whole.mjs {{hosts}}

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

# How the development loop does: CI, tokens and stories since a date or tag. `just stats v0.10.1`
stats *args:
    @node scripts/loop-stats.mjs {{args}}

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
