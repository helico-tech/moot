//! All tests of the server in one binary, so that they link once.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // clippy.toml covers `#[test]` functions, not their helpers

mod access;
mod asking;
mod contract;
mod demo;
mod events;
mod files;
mod hooks;
mod hostile;
mod http;
mod limits;
mod mcp;
mod ops;
mod passkey;
mod provider;
mod samples;
mod second;
mod server;
mod sessions;
mod signing_in;
mod stays;
mod upgrades;
mod workspaces;
