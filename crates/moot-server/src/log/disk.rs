//! The disk with the data folder. Free space can warn us, but only a failed write says the disk is full.

use std::path::Path;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::event;

static FREE: AtomicI64 = AtomicI64::new(0);
static LOW: Mutex<Option<Instant>> = Mutex::new(None);
static FULL: Mutex<Option<Instant>> = Mutex::new(None);
static FAILURES: AtomicU64 = AtomicU64::new(0);
static RECOVERED: AtomicU64 = AtomicU64::new(0);

/// One signal for the whole process, and tests share a process. Who fills a disk or looks at the signal takes this first.
#[cfg(test)]
pub(crate) static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Bytes available to this user at the last look. Zero in the demo.
pub fn free() -> i64 {
    FREE.load(Relaxed)
}

/// At the start and once a minute, never in the way of a request. Gives the free bytes and whether space is low.
pub fn check(data: &Path) -> Option<(u64, bool)> {
    let disk = rustix::fs::statvfs(data).ok()?;
    let bytes = |blocks: u64| blocks.saturating_mul(disk.f_frsize);
    let (size, left) = (bytes(disk.f_blocks), bytes(disk.f_bavail));
    let free = i64::try_from(left).unwrap_or(i64::MAX);
    FREE.store(free, Relaxed);
    let low = low(size, left);
    if due(&LOW, low, Instant::now()) {
        event::server::disk_low { what: "data", free }.log();
    }
    Some((left, low))
}

fn low(size: u64, free: u64) -> bool {
    free < 500_000_000 || (free < 5_000_000_000 && free * 20 < size)
}

/// A quota or SQLite's own limit can be hit even with free space on the volume.
pub(crate) fn full() {
    #[cfg(test)]
    assert!(TURN.try_lock().is_err(), "a test that fills a disk takes log::disk::TURN first");
    FAILURES.fetch_add(1, Relaxed);
    if due(&FULL, true, Instant::now()) {
        event::server::disk_full { what: "data", free: free() }.log();
    }
}

pub(crate) fn failed() -> bool {
    RECOVERED.load(Relaxed) != failures()
}

pub(crate) fn failures() -> u64 {
    FAILURES.load(Relaxed)
}

/// Only clear failures that predate the probe. Another write may have failed while we were looking.
pub(crate) fn recovered(before: u64) {
    RECOVERED.fetch_max(before, Relaxed);
}

fn due(last: &Mutex<Option<Instant>>, wrong: bool, now: Instant) -> bool {
    let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
    if !wrong {
        *last = None;
        return false;
    }
    if last.is_some_and(|at| now.duration_since(at) < Duration::from_secs(86_400)) {
        return false;
    }
    *last = Some(now);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_low() {
        let gb = 1_000_000_000;
        for (size, threshold) in [(4000 * gb, 5 * gb), (5 * gb, gb / 2), (100 * gb, 5 * gb), (40 * gb, 2 * gb)] {
            assert!(low(size, threshold - 1));
            assert!(!low(size, threshold));
        }
        assert!(!low(4000 * gb, 199 * gb));
    }

    #[test]
    fn once_and_then_once_a_day() {
        let (last, now) = (Mutex::new(None), Instant::now());
        assert!(due(&last, true, now));
        assert!(!due(&last, true, now + Duration::from_secs(86_399)));
        let tomorrow = now + Duration::from_secs(86_400);
        assert!(due(&last, true, tomorrow));
        assert!(!due(&last, false, tomorrow));
        assert!(due(&last, true, tomorrow));
    }
}
