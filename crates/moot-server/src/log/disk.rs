//! The disk with the data folder. Free space can warn us, but only a failed write says the disk is full.

use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::event;

static FREE: AtomicI64 = AtomicI64::new(0);
static LOW: Mutex<Option<Instant>> = Mutex::new(None);
static FULL: Mutex<Option<Instant>> = Mutex::new(None);

/// Bytes available to this user at the last look. Zero in the demo.
pub fn free() -> i64 {
    FREE.load(Relaxed)
}

pub(crate) async fn watch(server: &crate::Server) {
    let Some(data) = server.folder.as_deref().and_then(Path::parent) else { return std::future::pending().await };
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let folder = data.to_owned();
        if tokio::task::spawn_blocking(move || check(&folder)).await.is_err() {
            event::server::restarted { what: "disk", workspace: None }.log();
        }
    }
}

/// At the start and once a minute, never in the way of a request.
pub fn check(data: &Path) {
    let Ok(disk) = rustix::fs::statvfs(data) else { return };
    let bytes = |blocks: u64| blocks.saturating_mul(disk.f_frsize);
    let (size, left) = (bytes(disk.f_blocks), bytes(disk.f_bavail));
    let free = i64::try_from(left).unwrap_or(i64::MAX);
    FREE.store(free, Relaxed);
    if due(&LOW, low(size, left), Instant::now()) {
        event::server::disk_low { what: "data", free }.log();
    }
}

fn low(size: u64, free: u64) -> bool {
    free < 500_000_000 || (free < 5_000_000_000 && free * 20 < size)
}

/// A quota or SQLite's own limit can be hit even with free space on the volume.
pub(crate) fn full() {
    if due(&FULL, true, Instant::now()) {
        event::server::disk_full { what: "data", free: free() }.log();
    }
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
