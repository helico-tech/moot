//! Prometheus on its own port. Like the log and `server.hour`, one set of counts for the process.
//! Nothing here takes a label from a request, a database or a setting. docs/design/log.md, section 3.

mod listener;

use std::collections::BTreeMap;
use std::fmt::{Display, Write};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use moot_api::{Kind, OPS};
use rustix::process::{Resource, getrlimit};

use crate::{Clock, Server, VERSION, hour, log};

static METRICS: OnceLock<Metrics> = OnceLock::new();

pub struct Metrics {
    started: f64,
    connections: AtomicUsize,
    totals: Mutex<Totals>,
}

/// Only when the host asked for a port. Start before opening the databases.
pub fn start(began: Instant) -> &'static Metrics {
    METRICS.get_or_init(|| Metrics {
        started: Clock::default().now().0 as f64 / 1000.0 - began.elapsed().as_secs_f64(),
        connections: AtomicUsize::new(0),
        totals: Mutex::default(),
    })
}

type Word = &'static str;
type Counts = BTreeMap<(Word, Word), u64>;

#[derive(Clone, Default)]
struct Totals {
    requests: Counts,
    request_time: [Histogram; 4],
    wait: [Histogram; 2],
    sign_ins: Counts,
    wrong_keys: BTreeMap<Word, u64>,
}

const KINDS: [Word; 4] = ["query", "edit", "destructive", "other"];
const KEYS: [Word; 6] = ["token", "session", "invite", "sign_in_link", "setup_link", "webhook"];
const STEPS_MS: [u64; 8] = [5, 10, 25, 100, 250, 1000, 2500, 10_000];

#[derive(Clone, Default)]
struct Histogram {
    buckets: [u64; STEPS_MS.len() + 1],
    sum: Duration,
}

impl Histogram {
    fn add(&mut self, took: Duration) {
        let at = STEPS_MS.partition_point(|&ms| Duration::from_millis(ms) < took);
        self.buckets[at] += 1;
        self.sum += took;
    }
}

impl Totals {
    fn request(&mut self, op: Word, code: Word, took: Duration) {
        *self.requests.entry((op, code)).or_default() += 1;
        let kind = match OPS.iter().find(|row| row.id == op).map(|row| row.kind) {
            Some(Kind::Query) => 0,
            Some(Kind::Edit | Kind::Overwrite) => 1,
            Some(Kind::Destructive) => 2,
            None => 3,
        };
        self.request_time[kind].add(took);
    }
}

fn totals() -> Option<MutexGuard<'static, Totals>> {
    Some(METRICS.get()?.totals.lock().unwrap_or_else(PoisonError::into_inner))
}

pub(crate) fn request(op: Word, code: Word, took: Duration) {
    if let Some(mut all) = totals() {
        all.request(op, code, took);
    }
}

pub(crate) fn waited(access: log::Access, took: Duration) {
    if let Some(mut all) = totals() {
        all.wait[access as usize].add(took);
    }
}

pub(crate) fn sign_in(with: Word, result: Word) {
    if let Some(mut all) = totals() {
        *all.sign_ins.entry((with, result)).or_default() += 1;
    }
}

pub(crate) fn wrong_key(kind: Word) {
    if let Some(mut all) = totals() {
        *all.wrong_keys.entry(kind).or_default() += 1;
    }
}

/// A chat connection until it ends or becomes an event stream, also when the task is cancelled.
pub(crate) struct Connection(&'static AtomicUsize);

pub(crate) fn connected() -> Option<Connection> {
    let n = &METRICS.get()?.connections;
    n.fetch_add(1, Relaxed);
    Some(Connection(n))
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

pub fn max_fds() -> i64 {
    getrlimit(Resource::Nofile).current.and_then(|n| n.try_into().ok()).unwrap_or(i64::MAX)
}

pub fn open_fds() -> Option<i64> {
    let folder = if cfg!(target_os = "linux") { "/proc/self/fd" } else { "/dev/fd" };
    Some(std::fs::read_dir(folder).ok()?.count().saturating_sub(1) as i64)
}

/// /proc/self/stat: fields 14 and 15, after the name (field 2), which can have spaces and parentheses.
fn cpu(stat: &str, ticks: u64) -> Option<f64> {
    let mut fields = stat.rsplit_once(')')?.1.split_ascii_whitespace();
    let user = fields.nth(11)?.parse::<u64>().ok()?;
    let kernel = fields.next()?.parse::<u64>().ok()?;
    Some(user.checked_add(kernel)? as f64 / ticks as f64)
}

/// Prometheus text 0.0.4. Label values are fixed words (including the route patterns, never paths).
#[derive(Default)]
struct Page(String);

impl Page {
    fn family(&mut self, name: Word, kind: Word, help: Word) {
        let _ = writeln!(self.0, "# HELP {name} {help}\n# TYPE {name} {kind}");
    }

    fn single(&mut self, name: Word, kind: Word, help: Word, value: impl Display) {
        self.family(name, kind, help);
        let _ = writeln!(self.0, "{name} {value}");
    }

    fn one(&mut self, name: Word, label: Word, word: Word, value: impl Display) {
        let _ = writeln!(self.0, r#"{name}{{{label}="{word}"}} {value}"#);
    }

    fn counters(
        &mut self,
        name: Word,
        help: Word,
        labels: [Word; 2],
        counts: impl IntoIterator<Item = (Word, Word, u64)>,
    ) {
        self.family(name, "counter", help);
        let [a, b] = labels;
        for (x, y, n) in counts {
            let _ = writeln!(self.0, r#"{name}{{{a}="{x}",{b}="{y}"}} {n}"#);
        }
    }

    fn times<const N: usize>(&mut self, name: Word, help: Word, kinds: [Word; N], times: [Histogram; N]) {
        self.family(name, "histogram", help);
        for (kind, hist) in kinds.into_iter().zip(times) {
            let mut count = 0;
            for (i, n) in hist.buckets.into_iter().enumerate() {
                count += n;
                let le = STEPS_MS.get(i).map_or_else(|| "+Inf".into(), |&ms| (ms as f64 / 1000.0).to_string());
                let _ = writeln!(self.0, r#"{name}_bucket{{kind="{kind}",le="{le}"}} {count}"#);
            }
            let sum = hist.sum.as_secs_f64();
            let _ = writeln!(self.0, r#"{name}_sum{{kind="{kind}"}} {sum}"#);
            let _ = writeln!(self.0, r#"{name}_count{{kind="{kind}"}} {count}"#);
        }
    }

    fn process(&mut self, started: f64) {
        self.single("process_start_time_seconds", "gauge", "Start time of the process in Unix seconds.", started);
        if let Some(open) = open_fds() {
            self.single("process_open_fds", "gauge", "Number of open file descriptors.", open);
        }
        self.single("process_max_fds", "gauge", "Maximum number of open file descriptors.", max_fds());
        if cfg!(target_os = "linux") {
            if let Some(bytes) = std::fs::read_to_string("/proc/self/status").ok().and_then(|s| hour::resident(&s)) {
                self.single("process_resident_memory_bytes", "gauge", "Resident memory in bytes.", bytes);
            }
            if let Ok(stat) = std::fs::read_to_string("/proc/self/stat")
                && let Some(seconds) = cpu(&stat, rustix::param::clock_ticks_per_second())
            {
                self.single("process_cpu_seconds_total", "counter", "User and system CPU time in seconds.", seconds);
            }
        }
    }
}

impl Metrics {
    fn page(&self, server: &Server) -> String {
        let health = server.health.gauges(server);
        // Never hold the counters while formatting or reading from the OS.
        let all = self.totals.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut page = Page::default();
        page.family("moot_info", "gauge", "Version of moot.");
        page.one("moot_info", "version", VERSION, 1);
        page.family("moot_wrong", "gauge", "Whether server.check reports this problem.");
        for what in [
            "disk_low",
            "disk_full",
            "not_writable",
            "no_https",
            "push_fails",
            "webhook_fails",
            "webhook_busy",
            "provider_fails",
            "log_not_written",
            "last_stop_unclean",
        ] {
            page.one("moot_wrong", "what", what, u8::from(health.wrong.iter().any(|problem| problem.what == what)));
        }
        page.process(self.started);
        let requests = all.requests.into_iter().map(|((op, code), n)| (op, code, n));
        page.counters("moot_requests_total", "Requests and tool calls that ended.", ["op", "code"], requests);
        page.times("moot_request_seconds", "Time to answer requests in seconds.", KINDS, all.request_time);
        page.times(
            "moot_db_wait_seconds",
            "Time waiting for database transactions in seconds.",
            ["read", "write"],
            all.wait,
        );
        let streams: usize = server.workspaces().iter().map(|app| app.streams.count()).sum();
        page.single("moot_streams", "gauge", "Open event streams.", streams);
        page.single(
            "moot_connections",
            "gauge",
            "Open chat HTTP connections, excluding event streams.",
            self.connections.load(Relaxed),
        );
        page.family("moot_data_bytes", "gauge", "Space used by moot in bytes.");
        for (what, bytes) in
            [("databases", health.databases), ("files", health.files), ("copies", health.copies), ("log", health.log)]
        {
            page.one("moot_data_bytes", "what", what, bytes);
        }
        page.single("moot_disk_free_bytes", "gauge", "Space available on the data disk in bytes.", health.free);
        page.counters(
            "moot_push_total",
            "Pushes sent, failed or skipped.",
            ["service", "result"],
            server.deliveries.push_totals(),
        );
        page.counters(
            "moot_webhook_total",
            "Webhook deliveries by direction and result.",
            ["way", "result"],
            server.deliveries.webhook_totals(),
        );
        page.single(
            "moot_webhook_oldest_waiting_seconds",
            "gauge",
            "Age of the oldest waiting webhook event in seconds.",
            health.oldest_seconds,
        );
        let signs = all.sign_ins.into_iter().map(|((with, result), n)| (with, result, n));
        page.counters("moot_sign_in_total", "Sign-ins by method and result.", ["with", "result"], signs);
        page.family("moot_wrong_keys_total", "counter", "Wrong keys received, including those over the limit.");
        for kind in KEYS {
            page.one("moot_wrong_keys_total", "kind", kind, all.wrong_keys.get(kind).copied().unwrap_or_default());
        }
        let (lines, lost) = log::line_counts();
        page.family("moot_log_lines_total", "counter", "Log lines by level after grouping repeats.");
        for (level, n) in lines {
            page.one("moot_log_lines_total", "level", level.word(), n);
        }
        page.single("moot_log_lost_total", "counter", "Log lines lost to a full queue.", lost);
        page.0
    }
}

#[cfg(test)]
mod tests {
    use moot_api::ErrorCode;

    use super::*;

    #[test]
    fn cpu_adds_user_and_system_time() {
        assert_eq!(cpu("10 (a ) b) R 1 1 1 0 0 0 30 0 0 0 75 50 0 0", 100), Some(1.25));
        assert_eq!(cpu("10 (moot) R 1", 100), None);
    }

    #[test]
    fn cumulative_inclusive_buckets_in_seconds() {
        let mut hist = Histogram::default();
        for ms in [5, 6, 250, 10_000, 10_001] {
            hist.add(Duration::from_millis(ms));
        }
        let mut page = Page::default();
        page.times("moot_db_wait_seconds", "Wait.", ["read"], [hist]);
        assert_eq!(
            page.0,
            r#"# HELP moot_db_wait_seconds Wait.
# TYPE moot_db_wait_seconds histogram
moot_db_wait_seconds_bucket{kind="read",le="0.005"} 1
moot_db_wait_seconds_bucket{kind="read",le="0.01"} 2
moot_db_wait_seconds_bucket{kind="read",le="0.025"} 2
moot_db_wait_seconds_bucket{kind="read",le="0.1"} 2
moot_db_wait_seconds_bucket{kind="read",le="0.25"} 3
moot_db_wait_seconds_bucket{kind="read",le="1"} 3
moot_db_wait_seconds_bucket{kind="read",le="2.5"} 3
moot_db_wait_seconds_bucket{kind="read",le="10"} 4
moot_db_wait_seconds_bucket{kind="read",le="+Inf"} 5
moot_db_wait_seconds_sum{kind="read"} 20.262
moot_db_wait_seconds_count{kind="read"} 5
"#
        );
    }

    #[tokio::test]
    async fn a_scrape_uses_the_health_report_and_live_delivery_totals() {
        let dir = tempfile::tempdir().unwrap();
        let server =
            Server::open(dir.path(), crate::Settings { last_stop_unclean: true, ..Default::default() }).await.unwrap();
        server.check_health().await;
        let check = crate::health::check(&server).await.unwrap();
        assert!(check.disk.server > 0);
        assert!(check.wrong.iter().any(|problem| problem.what == "last_stop_unclean"));
        server.deliveries.push(Some("apple"), true, server.clock.now());
        server.deliveries.webhook(1, 2, "outgoing", false);
        let page = start(Instant::now()).page(&server);
        for expected in [
            format!("moot_data_bytes{{what=\"databases\"}} {}", check.disk.server),
            format!("moot_disk_free_bytes {}", check.disk.free.unwrap()),
            r#"moot_wrong{what="last_stop_unclean"} 1"#.into(),
            r#"moot_push_total{service="apple",result="sent"} 1"#.into(),
            r#"moot_webhook_total{way="outgoing",result="failed"} 1"#.into(),
        ] {
            assert!(page.lines().any(|line| line == expected), "{expected} missing from {page}");
        }
    }

    #[test]
    fn series_for_every_operation_and_every_code() {
        let mut all = Totals::default();
        for row in OPS {
            for code in ErrorCode::ALL.map(ErrorCode::word).into_iter().chain(["ok", "broke_off"]) {
                all.request(row.id, code, Duration::ZERO);
                all.request(row.id, code, Duration::ZERO);
            }
        }
        let server = Server::demo(Default::default()).unwrap();
        let metrics = Metrics { started: 0.0, connections: AtomicUsize::new(0), totals: Mutex::new(all) };
        let page = metrics.page(&server);
        let samples: Vec<_> = page.lines().filter(|line| !line.starts_with('#')).collect();
        let requests: Vec<_> = samples.iter().filter(|line| line.starts_with("moot_requests_total{")).collect();
        assert_eq!(requests.len(), OPS.len() * (ErrorCode::ALL.len() + 2));
        assert!(requests.iter().all(|line| line.ends_with(" 2")));
        // All the other series together, including both histograms, even on Linux.
        assert!(samples.len() <= requests.len() + 110, "{} series", samples.len());
    }
}
