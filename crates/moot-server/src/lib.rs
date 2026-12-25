//! The moot server: the store, the operations, the event stream and the router.

pub mod auth;
mod clock;
pub mod demo;
pub mod events;
pub mod http;
mod limits;
mod mcp;
mod mentions;
mod ops;
pub mod store;
mod text;

use std::fmt::Display;
use std::io::Write;
use std::sync::Arc;

use tokio::sync::{Semaphore, watch};

pub use clock::Clock;

/// Of the server, and so of every surface.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What every request needs.
#[derive(Clone)]
pub struct App {
    pub store: Arc<store::Store>,
    pub clock: Clock,
    /// `MOOT_URL`: the address people open, without a slash at the end.
    pub url: Option<String>,
    /// Whether rate limits count. Only a test switches them off.
    pub limits: bool,
    pub buckets: Arc<limits::Limits>,
    pub times: events::Times,
    /// One permit for each password that may be hashed at the same time.
    pub hashers: Arc<Semaphore>,
    pub streams: Arc<events::Streams>,
    /// True once the server stops: every stream then closes.
    pub stopping: watch::Sender<bool>,
}

impl App {
    pub fn new(store: Arc<store::Store>, clock: Clock) -> Self {
        Self {
            store,
            clock,
            url: None,
            limits: true,
            buckets: Default::default(),
            times: Default::default(),
            hashers: Arc::new(Semaphore::new(auth::HASHERS)),
            streams: Default::default(),
            stopping: watch::Sender::new(false),
        }
    }

    /// Waits until the server stops.
    async fn stopped(&self) {
        let _ = self.stopping.subscribe().wait_for(|stopping| *stopping).await;
    }
}

/// The server's log is stderr. It never has a token, a cookie, a password, message text or the path of `/hooks/`.
pub fn log(line: impl Display) {
    // Not `eprintln!`, which panics when nobody reads the log any more.
    let _ = writeln!(std::io::stderr(), "{line}");
}
