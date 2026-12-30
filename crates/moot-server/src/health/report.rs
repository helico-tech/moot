//! The CLI, the copy button and the offline snapshot all use these same words.

use moot_api::{ServerCheck, Time};

use crate::time;

/// `50 MB`
pub fn size(bytes: u64) -> String {
    let (count, unit) = match bytes {
        1_000_000.. => (bytes as f64 / 1e6, "MB"),
        1_000.. => (bytes as f64 / 1e3, "KB"),
        _ => (bytes as f64, "bytes"),
    };
    format!("{} {unit}", (count * 10.0).round() / 10.0)
}

fn last(at: Option<Time>) -> String {
    at.map_or_else(|| "never".into(), |at| time::show(at.0))
}

pub fn text(check: &ServerCheck) -> String {
    let mut lines = vec![format!(
        "moot {}, started {}. Connected: {}.",
        check.version,
        time::show(check.started_at.0),
        check.connected
    )];
    if check.wrong.is_empty() {
        lines.push("All is well.".into());
    }
    for wrong in &check.wrong {
        lines.push(format!("{}: {}", wrong.what, wrong.message));
    }
    let disk = &check.disk;
    if let Some(free) = disk.free {
        lines.push(format!("Free space: {}.", size(free)));
    }
    lines.push(format!("Server database: {}. Log: {}.", size(disk.server), size(disk.log)));
    for (name, bytes) in [("Upgrade copies", disk.copies), ("Before 0.4.0", disk.before), ("Backups", disk.backups)] {
        if bytes > 0 {
            lines.push(format!("{name}: {}. Old copies you no longer need can be removed.", size(bytes)));
        }
    }
    for row in &check.workspaces {
        let mut line = format!(
            "Workspace {}: database {}, write-ahead log {}, files {}.",
            row.id,
            size(row.database),
            size(row.wal),
            size(row.files)
        );
        if let Some(op) = &row.slowest_op {
            line.push_str(&format!(
                " Last hour: slowest {op} {} ms, longest database wait {} ms.",
                row.slowest_ms, row.longest_wait_ms
            ));
        }
        lines.push(line);
    }
    for push in &check.pushes {
        lines.push(format!(
            "Pushes ({}): {} browsers, {} sent, {} failed. Last sent: {}.",
            push.service,
            push.browsers,
            push.sent,
            push.failed,
            last(push.last_sent_at)
        ));
        for skipped in &push.skipped {
            lines.push(format!("  Skipped ({}): {}.", skipped.reason, skipped.count));
        }
    }
    for hook in &check.webhooks {
        lines.push(format!(
            "Workspace {}, webhook {}: {} sent, {} failed, {} waiting.",
            hook.workspace_id, hook.id, hook.sent, hook.failed, hook.waiting
        ));
    }
    if let Some(p) = &check.provider {
        lines.push(format!(
            "Login provider: {} begun, {} returned, {} signed in, {} failed. Last sign-in: {}.",
            p.begun,
            p.returned,
            p.done,
            p.failed,
            last(p.last_done_at)
        ));
    }
    let log = &check.log;
    lines.push(format!("Log: {}. Slow requests: {}.", log.log, log.slow));
    if let (Some(by), Some(until)) = (log.by_id, log.expires_at) {
        lines.push(format!("Changed by account {by} until {}.", time::show(until.0)));
    }
    lines.push(format!("Settings file: {}.", check.settings.file.as_deref().unwrap_or("none")));
    for setting in &check.settings.settings {
        lines.push(format!("  {}: {}", setting.name, setting.source));
    }
    lines.join("\n")
}
