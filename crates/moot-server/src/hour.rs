//! One line for the whole process, independent of which individual lines the host wants to see.

use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::Server;
use crate::log::{self, event};

#[derive(Default)]
struct Hour {
    requests: i64,
    failed: i64,
    refused: i64,
    slowest_ms: f64,
    slowest_op: &'static str,
    longest_wait_ms: f64,
    pushes: i64,
    pushes_failed: i64,
    webhooks: i64,
    webhooks_failed: i64,
}

fn current() -> MutexGuard<'static, Hour> {
    static HOUR: LazyLock<Mutex<Hour>> = LazyLock::new(Mutex::default);
    HOUR.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hour {
    fn request(&mut self, op: &'static str, ms: f64, waited: f64, failed: bool, refused: bool) {
        self.requests += 1;
        self.failed += i64::from(failed);
        self.refused += i64::from(refused && !failed);
        if self.requests == 1 || ms > self.slowest_ms {
            self.slowest_op = op;
            self.slowest_ms = ms;
        }
        self.longest_wait_ms = self.longest_wait_ms.max(waited);
    }

    fn report(self, quiet: &mut u8) -> Option<event::server::hour> {
        *quiet += 1;
        if self.requests == 0 && self.pushes == 0 && self.webhooks == 0 && *quiet < 24 {
            return None;
        }
        *quiet = 0;
        Some(event::server::hour {
            requests: self.requests,
            failed: self.failed,
            refused: self.refused,
            slowest_ms: self.slowest_ms,
            slowest_op: if self.requests == 0 { "none" } else { self.slowest_op },
            longest_wait_ms: self.longest_wait_ms,
            pushes: self.pushes,
            pushes_failed: self.pushes_failed,
            webhooks: self.webhooks,
            webhooks_failed: self.webhooks_failed,
            webhooks_waiting: 0,
            open: 0,
            free: log::disk::free(),
            memory: None,
        })
    }
}

pub(crate) fn request(op: &'static str, ms: f64, waited: f64, failed: bool, refused: bool) {
    current().request(op, ms, waited, failed, refused);
}

pub(crate) fn push(success: bool) {
    let mut hour = current();
    hour.pushes += 1;
    hour.pushes_failed += i64::from(!success);
}

pub(crate) fn webhook(success: bool) {
    let mut hour = current();
    hour.webhooks += 1;
    hour.webhooks_failed += i64::from(!success);
}

/// Linux reports the resident set in KiB. No estimate on systems without it.
pub(crate) fn resident(status: &str) -> Option<i64> {
    let value = status.lines().find_map(|line| line.strip_prefix("VmRSS:"))?;
    value.trim().strip_suffix(" kB")?.parse::<i64>().ok()?.checked_mul(1024)
}

pub(crate) async fn run(server: &Server) {
    let mut quiet = 0;
    loop {
        tokio::time::sleep(Duration::from_secs(3600)).await;
        let hour = std::mem::take(&mut *current());
        if let Some(mut line) = hour.report(&mut quiet) {
            for app in server.workspaces() {
                line.open += app.streams.count() as i64;
                let work = log::Request::behind("hour", Some(app.id));
                log::within(work, async {
                    match crate::hooks::waiting(&app).await {
                        Ok(waiting) => line.webhooks_waiting += waiting,
                        Err(e) => drop(moot_api::ApiError::from(e)),
                    }
                })
                .await;
            }
            if cfg!(target_os = "linux") {
                line.memory = std::fs::read_to_string("/proc/self/status").ok().and_then(|text| resident(&text));
            }
            line.log();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_failed_task_restarts_but_a_finished_one_does_not() {
        let mut runs = 0;
        crate::supervise("hour", || {
            runs += 1;
            let first = runs == 1;
            async move { assert!(!first, "the first run fails") }
        })
        .await;
        assert_eq!(runs, 2);
    }

    #[test]
    fn resident_bytes_only_when_known() {
        assert_eq!(resident("VmSize:\t987 kB\nVmRSS:\t 123 kB\n"), Some(123 * 1024));
        assert_eq!(resident("VmSize:\t987 kB\n"), None);
    }

    #[test]
    fn once_a_day_even_when_quiet() {
        let mut quiet = 0;
        for _ in 1..24 {
            assert!(Hour::default().report(&mut quiet).is_none());
        }
        assert_eq!(Hour::default().report(&mut quiet).unwrap().slowest_op, "none");
        assert!(Hour::default().report(&mut quiet).is_none());
        let mut hour = Hour::default();
        hour.request("message.send", 10.0, 3.0, false, false);
        hour.request("message.list", 8.0, 5.0, true, true);
        hour.request("token.list", 2.0, 1.0, false, true);
        let line = hour.report(&mut quiet).unwrap();
        assert_eq!((line.requests, line.failed, line.refused), (3, 1, 1));
        assert_eq!((line.slowest_op, line.slowest_ms, line.longest_wait_ms), ("message.send", 10.0, 5.0));
        assert_eq!(quiet, 0);
    }
}
