//! All tests of the server in one binary, so that they link once.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // clippy.toml covers `#[test]` functions, not their helpers
#![allow(clippy::disallowed_macros)] // What a test prints is shown when it fails. No server writes it.

mod access;
mod asking;
mod contract;
mod demo;
mod diagnostics;
mod events;
mod files;
mod health;
mod hooks;
mod hostile;
mod http;
mod limits;
mod mcp;
mod metrics;
mod numbers;
mod ops;
mod passkey;
mod provider;
mod samples;
mod second;
mod server;
mod sessions;
mod signing_in;
mod small;
mod stays;
mod upgrades;
mod workspaces;
