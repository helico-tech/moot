# moot. `just` alone lists the recipes.

ui := "crates/moot-web/ui"

[private]
default:
    @just --list --unsorted

# The server on :8585 with demo data and Vite on :5173, both reloading
dev: _npm
    node scripts/dev.mjs

# What must pass before a commit
ci: rust web

# Format, clippy and all Rust tests; the contract checks are among the tests
rust:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo test --workspace --locked

# Generated types are current, tsc, the UI build, Vitest
web: _npm
    cd {{ui}} && npm run gen -- --check
    cd {{ui}} && npm run build
    cd {{ui}} && npm test

# Rewrite docs/openapi.json and schema.gen.ts
gen: _npm
    UPDATE_OPENAPI=1 cargo test --quiet -p moot-server --test it openapi_is_current
    cd {{ui}} && npm run gen

# npm ci, only when the lockfile is newer than what is installed
_npm:
    cd {{ui}} && { [ node_modules/.package-lock.json -nt package-lock.json ] || npm ci; }
