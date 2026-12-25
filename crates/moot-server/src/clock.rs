use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use moot_api::Time;

/// The one place that reads the time of day. A test's clock stands still until it is told to move.
#[derive(Debug, Clone, Default)]
pub struct Clock(Option<Arc<AtomicI64>>);

impl Clock {
    pub fn stopped_at(now: Time) -> Self {
        Self(Some(Arc::new(AtomicI64::new(now.0))))
    }

    pub fn now(&self) -> Time {
        Time(match &self.0 {
            Some(now) => now.load(Ordering::Relaxed),
            None => millis(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()),
        })
    }

    /// Whether it is a test's.
    pub fn is_stopped(&self) -> bool {
        self.0.is_some()
    }

    /// Moves a stopped clock on; the real one takes no orders.
    pub fn advance(&self, by: Duration) {
        if let Some(now) = &self.0 {
            now.fetch_add(millis(by), Ordering::Relaxed);
        }
    }
}

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}
