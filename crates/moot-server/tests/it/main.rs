//! All tests of the server in one binary, so that they link once.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // clippy.toml covers `#[test]` functions, not their helpers

mod contract;
mod events;
mod http;
mod server;
