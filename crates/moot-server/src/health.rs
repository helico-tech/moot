//! What the host can see without making the server walk the disk on each request.

mod disk;

use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use moot_api::{
    ApiError, ErrorCode, ProviderCheck, ServerCheck, ServerSettings, SettingSource, Time, WorkspaceCheck, Wrong,
};

use crate::{Server, VERSION, deliveries, log, ops, state};

/// One high-water mark per minute of the last hour, regardless of traffic.
pub(crate) struct Timings(Mutex<[Minute; 60]>);

impl Default for Timings {
    fn default() -> Self {
        Self(Mutex::new([Minute::default(); 60]))
    }
}

#[derive(Clone, Copy, Default)]
struct Minute {
    at: i64,
    slowest: Option<(&'static str, Duration)>,
    wait: Duration,
}

impl Timings {
    pub(crate) fn add(&self, now: Time, op: &'static str, took: Duration, wait: Duration) {
        let at = now.0.div_euclid(60_000);
        let mut hour = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let minute = &mut hour[at.rem_euclid(60) as usize];
        if minute.at != at {
            *minute = Minute { at, ..Default::default() };
        }
        if minute.slowest.is_none_or(|(_, old)| took > old) {
            minute.slowest = Some((op, took));
        }
        minute.wait = minute.wait.max(wait);
    }

    fn fill(&self, now: Time, row: &mut WorkspaceCheck) {
        let minute = now.0.div_euclid(60_000);
        let hour = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let recent = hour.iter().filter(|one| (0..60).contains(&(minute - one.at)));
        if let Some((op, took)) = recent.clone().filter_map(|one| one.slowest).max_by_key(|(_, took)| *took) {
            row.slowest_op = Some(op.into());
            row.slowest_ms = took.as_millis() as u64;
        }
        row.longest_wait_ms = recent.map(|one| one.wait.as_millis() as u64).max().unwrap_or(0);
    }
}

struct Sample {
    disk: disk::Sample,
    deliveries: deliveries::Snapshot,
}

#[derive(Default)]
pub(crate) struct Gauges {
    pub wrong: Vec<Wrong>,
    pub databases: u64,
    pub files: u64,
    pub copies: u64,
    pub log: u64,
    pub free: u64,
    pub oldest_seconds: u64,
}

pub(crate) struct Health {
    started: Time,
    pub(crate) external: OnceLock<bool>,
    last: RwLock<Option<Arc<Sample>>>,
    sampling: tokio::sync::Mutex<()>,
}

impl Health {
    pub(crate) fn new(started: Time) -> Self {
        Self { started, external: OnceLock::new(), last: Default::default(), sampling: Default::default() }
    }

    fn last(&self) -> Option<Arc<Sample>> {
        self.last.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// A scrape never opens a database or walks the data folder.
    pub(crate) fn gauges(&self, server: &Server) -> Gauges {
        let Some(sample) = self.last() else { return Gauges::default() };
        let disk = &sample.disk.disk;
        let mut gauges = Gauges {
            wrong: sample.wrong(server),
            databases: disk.server,
            files: 0,
            copies: disk.copies.saturating_add(disk.backups).saturating_add(disk.before),
            log: disk.log,
            free: disk.free.unwrap_or_default(),
            oldest_seconds: sample.deliveries.oldest_waiting_seconds,
        };
        for workspace in &sample.disk.workspaces {
            gauges.databases = gauges.databases.saturating_add(workspace.database).saturating_add(workspace.wal);
            gauges.files = gauges.files.saturating_add(workspace.files);
        }
        gauges
    }

    pub(crate) fn writable(&self) -> bool {
        !log::disk::failed() && self.last().is_some_and(|s| s.disk.writable && !s.disk.full)
    }

    pub(crate) fn wrong(&self, server: &Server) -> bool {
        self.last().is_some_and(|s| !s.wrong(server).is_empty())
    }
}

impl Sample {
    fn wrong(&self, server: &Server) -> Vec<Wrong> {
        let mut wrong = Vec::new();
        let mut note = |when: bool, what: &str, message: &str| {
            if when {
                wrong.push(Wrong { what: what.into(), message: message.into() });
            }
        };
        let full = self.disk.full || log::disk::failed();
        note(full, "disk_full", "The disk is full. Make room now. People can still read.");
        note(self.disk.low && !full, "disk_low", "The disk is nearly full. Make room before writes fail.");
        note(
            !self.disk.writable && !full,
            "not_writable",
            "The data folder or a database cannot be written. Check permissions and the disk.",
        );
        let external = server.health.external.get().copied().unwrap_or(false);
        note(
            crate::passkeys::needs_https(server.url.as_deref(), external),
            "no_https",
            "Use HTTPS in front of moot and set url to the address people open.",
        );
        note(
            self.deliveries.push_fails,
            "push_fails",
            "Pushes are not getting through. Look for push.failed in the log.",
        );
        note(
            self.deliveries.webhook_fails,
            "webhook_fails",
            "A webhook failed. Check the receiver and look for hook.failed in the log.",
        );
        note(
            self.deliveries.webhook_busy,
            "webhook_busy",
            "A webhook is very busy. Check whether two bots are answering each other.",
        );
        note(
            server.provider.as_ref().is_some_and(|p| p.sign_ins().provider_fails()),
            "provider_fails",
            "Sign-ins are failing. Look for auth.provider_failed in the log.",
        );
        note(
            log::not_written(),
            "log_not_written",
            "The log file cannot be written. Check free space and permissions.",
        );
        note(
            server.last_stop_unclean,
            "last_stop_unclean",
            "The last run ended unexpectedly. Check the last lines before the restart.",
        );
        wrong
    }

    fn check(&self, server: &Server) -> ServerCheck {
        let now = server.clock.now();
        let mut workspaces = self.disk.workspaces.clone();
        let mut connected = 0;
        for app in server.workspaces() {
            connected += app.streams.count() as u64;
            if let Some(row) = workspaces.iter_mut().find(|row| row.id == app.id) {
                app.timings.fill(now, row);
            }
        }
        let provider = server.provider.as_ref().map(|one| {
            let p = one.sign_ins();
            ProviderCheck {
                begun: p.begun as u64,
                returned: p.returned as u64,
                done: p.done as u64,
                failed: p.failed as u64,
                last_done_at: p.last_success,
            }
        });
        let settings = server
            .sources
            .iter()
            .map(|(name, source)| SettingSource { name: name.clone(), source: source.clone() })
            .collect();
        let mut check = ServerCheck {
            version: VERSION.into(),
            started_at: server.health.started,
            connected,
            disk: self.disk.disk.clone(),
            workspaces,
            pushes: self.deliveries.pushes.clone(),
            webhooks: self.deliveries.webhooks.clone(),
            provider,
            settings: ServerSettings { file: server.config_file.clone(), settings },
            wrong: self.wrong(server),
            log: log::effective(),
            report: String::new(),
        };
        check.report = crate::health_report::text(&check);
        check
    }
}

/// A failed read must not turn a failing service into a healthy one.
async fn sample(server: &Server) -> Arc<Sample> {
    let _turn = server.health.sampling.lock().await;
    let disk = disk::sample(server).await;
    let deliveries = match deliveries::snapshot(server).await {
        Ok(snapshot) => snapshot,
        Err(e) => {
            drop(ApiError::from(e));
            server.health.last().map(|s| s.deliveries.clone()).unwrap_or_default()
        }
    };
    let sample = Arc::new(Sample { disk, deliveries });
    *server.health.last.write().unwrap_or_else(PoisonError::into_inner) = Some(sample.clone());
    sample
}

pub(crate) async fn check(server: &Server) -> Result<ServerCheck, ApiError> {
    // A test advances its clock without waiting a real minute.
    let current = if server.clock.is_stopped() { Some(sample(server).await) } else { server.health.last() };
    let current = current
        .ok_or_else(|| ApiError::new(ErrorCode::Unavailable, "The first check is still running. Try again shortly."))?;
    Ok(current.check(server))
}

impl Server {
    /// Before announcing readiness, leave a report even if the server is killed immediately.
    pub async fn check_health(&self) {
        log::within(log::Request::behind("health", None), refresh(self)).await;
    }
}

pub(crate) async fn watch(server: &Server) {
    if server.health.last().is_none() {
        server.check_health().await;
    }
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        server.check_health().await;
    }
}

#[tokio::test]
async fn health_and_startup_agree_when_no_url_is_set() {
    for (at, external) in [("127.0.0.1:0", false), ("0.0.0.0:0", true)] {
        let dir = tempfile::tempdir().unwrap();
        let server = crate::Server::open(dir.path(), crate::Settings::default()).await.unwrap();
        let warnings = server.warnings(at.parse().unwrap()).await.unwrap();
        assert_eq!(!warnings.is_empty(), external);
        server.check_health().await;
        let report = check(&server).await.unwrap();
        assert_eq!(report.wrong.iter().any(|one| one.what == "no_https"), external);
    }
}

async fn refresh(server: &Server) {
    let current = sample(server).await;
    let Some(data) = server.folder.as_deref().and_then(std::path::Path::parent) else { return };
    let data = data.to_owned();
    let report = current.check(server).report;
    let problems = ops::diagnostics::recent();
    match tokio::task::spawn_blocking(move || state::write(&data, &report, &problems)).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => drop(ApiError::from(crate::store::Error::from(e))),
        Err(_) => log::failed(ErrorCode::Internal, "writing server.state".into()),
    }
}
