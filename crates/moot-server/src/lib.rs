//! The moot server. The Worker builds the same application modules without the native process.
#![cfg_attr(test, allow(clippy::disallowed_macros))]

#[cfg(not(target_arch = "wasm32"))]
#[path = "native.rs"]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[path = "ops/access.rs"]
pub mod access;
#[path = "ops/actions.rs"]
mod actions;
pub use actions::ActionPage;
mod bucket;
#[path = "ops/directory.rs"]
pub mod directory;
#[cfg(any(not(target_arch = "wasm32"), feature = "worker-checks"))]
#[path = "health/report.rs"]
mod health_report;
#[cfg(all(target_arch = "wasm32", feature = "worker-checks"))]
pub use health_report::text as check_text;
pub mod identity;
#[path = "ops/log_change.rs"]
mod log_change;
#[cfg(any(not(target_arch = "wasm32"), feature = "worker-checks"))]
#[path = "health/timings.rs"]
mod timings;
pub use log_change::LogChange;
#[path = "ops/membership.rs"]
pub mod membership;
#[cfg(target_arch = "wasm32")]
pub use identity as auth;
#[path = "ops/input.rs"]
pub mod input;
pub mod mentions;
#[path = "ops/problems.rs"]
mod problems;
pub use problems::ProblemPage;
#[path = "ops/report.rs"]
pub mod report;
#[path = "ops/row.rs"]
pub mod row;
pub mod secrets;
pub mod text;
pub mod time;
pub use text::{OURS, unseen};

#[cfg(target_arch = "wasm32")]
#[path = "log/worker.rs"]
pub mod log;
#[cfg(target_arch = "wasm32")]
#[path = "settings/worker.rs"]
pub mod settings;
#[cfg(target_arch = "wasm32")]
#[path = "store/worker.rs"]
pub mod store;
#[cfg(target_arch = "wasm32")]
mod wasm;
#[cfg(target_arch = "wasm32")]
pub use wasm::*;

pub fn openapi() -> &'static str {
    static DOCUMENT: std::sync::LazyLock<String> = std::sync::LazyLock::new(moot_api::openapi);
    DOCUMENT.as_str()
}

/// Of the server, and so of every surface.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
