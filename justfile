# moot. `just` alone lists the recipes.

[private]
default:
    @just --list --unsorted

# What must pass before a commit
ci: rust

# Format, clippy and all Rust tests; the contract checks are among the tests
rust:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo test --workspace --locked
