//! The log thread owns the files. A line is already formatted and has its newline when it gets here.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rustix::fs::OFlags;

use super::{Log, Own, civil, event, is_line};
use crate::folder::make_folder;

const FILES: u64 = 5;
const KEEP: Duration = Duration::from_secs(60 * 86400);

/// The base name and the budget for all five files, in bytes.
pub struct LogFile {
    pub path: PathBuf,
    pub size: u64,
}

fn month(at: SystemTime) -> (i64, i64) {
    let (year, month, _) = civil((at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / 86400) as i64);
    (year, month)
}

/// `moot logs` can read older logs too. A file in a project may have come from somebody else.
pub fn read_file(path: &Path) -> io::Result<File> {
    regular(path, false)
}

fn regular(path: &Path, append: bool) -> io::Result<File> {
    let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32;
    let file = OpenOptions::new().read(true).append(append).custom_flags(flags).open(path)?;
    let m = file.metadata()?;
    if !m.is_file() || m.nlink() != 1 {
        return Err(io::Error::other("The log must be a regular file, not a link."));
    }
    Ok(file)
}

// A typo in log_file must not turn a database, its backup or a settings file into a log.
// Check the open file itself, before changing permissions, trimming or replacing it.
fn existing(path: &Path, active: bool) -> io::Result<Option<File>> {
    let file = match regular(path, active) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    if file.metadata()?.len() > 0 {
        let mut head = [0; 512];
        let n = file.read_at(&mut head, 0)?;
        let text = String::from_utf8_lossy(&head[..n]);
        let first = text.lines().next().unwrap_or_default();
        let old = first.starts_with("moot ") && first.contains(", process ") && first.contains(", data in ");
        if !old && !is_line(first) {
            return Err(io::Error::other("This is not a moot log."));
        }
    }
    Ok(Some(file))
}

/// The byte after the last complete line, even after a crash in the middle of a write.
fn complete(file: &File, mut end: u64) -> io::Result<u64> {
    let mut block = [0; 8192];
    while end > 0 {
        let start = end.saturating_sub(block.len() as u64);
        let bytes = &mut block[..(end - start) as usize];
        file.read_exact_at(bytes, start)?;
        if let Some(i) = bytes.iter().rposition(|b| *b == b'\n') {
            return Ok(start + i as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

/// When the budget shrinks, keep the newest complete lines. Leave the original alone if the copy fails.
fn smaller(path: &Path, file: &mut File, limit: u64, end: u64) -> io::Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".tmp-{}", std::process::id()));
    let mut next = OpenOptions::new().create_new(true).write(true).mode(0o600).open(&name)?;
    let mut copy = || {
        let mut start = end.saturating_sub(limit + 1);
        if end > limit {
            file.seek(SeekFrom::Start(start))?;
            start += io::BufRead::skip_until(&mut io::BufReader::new(file.take(end - start)), b'\n')? as u64;
        }
        file.seek(SeekFrom::Start(start))?;
        io::copy(&mut file.take(end - start), &mut next)?;
        next.set_modified(file.metadata()?.modified()?)?;
        fs::rename(&name, path)
    };
    let result = copy();
    if result.is_err() {
        let _ = fs::remove_file(name);
    }
    result
}

struct Open {
    file: File,
    len: u64,
    month: (i64, i64),
}

impl LogFile {
    fn name(&self, n: u64) -> PathBuf {
        let mut path = self.path.clone();
        if n > 0 {
            path.as_mut_os_string().push(format!(".{n}"));
        }
        path
    }

    // Reopen even on a quiet server: the old file may have been removed to free space.
    fn open(&self, now: SystemTime) -> io::Result<Open> {
        if let Some(parent) = self.path.parent() {
            make_folder(parent)?;
        }
        let limit = self.size / FILES;
        for n in 0..FILES {
            let path = self.name(n);
            let Some(mut file) = existing(&path, n == 0)? else { continue };
            let m = file.metadata()?;
            if now.duration_since(m.modified()?).is_ok_and(|age| age >= KEEP) {
                fs::remove_file(path)?;
                continue;
            }
            if m.mode() & 0o777 != 0o600 {
                file.set_permissions(Permissions::from_mode(0o600))?;
            }
            if m.len() > limit {
                let end = complete(&file, m.len())?;
                smaller(&path, &mut file, limit, end)?;
            }
        }
        let file = match existing(&self.path, true)? {
            Some(file) => file,
            None => OpenOptions::new().read(true).append(true).create_new(true).mode(0o600).open(&self.path)?,
        };
        let m = file.metadata()?;
        let len = complete(&file, m.len())?;
        if len != m.len() {
            file.set_len(len)?;
        }
        Ok(Open { file, len, month: month(m.modified()?) })
    }

    fn turn(&self, now: SystemTime) -> io::Result<Open> {
        // Check all destinations before the first rename. A sibling may have appeared since the last check.
        let mut names = Vec::new();
        for n in (0..FILES).rev() {
            let path = self.name(n);
            if existing(&path, false)?.is_some() && n < FILES - 1 {
                names.push((path, self.name(n + 1)));
            }
        }
        for (from, to) in names {
            fs::rename(from, to)?;
        }
        self.open(now)
    }

    fn append(&self, open: &mut Open, now: SystemTime, line: &str) -> io::Result<()> {
        let len = line.len() as u64;
        let limit = self.size / FILES;
        if len > limit {
            return Err(io::Error::other("The line is too long for the log."));
        }
        if open.len > 0 && (open.len + len > limit || open.month != month(now)) {
            *open = self.turn(now)?;
        }
        if let Err(e) = open.file.write_all(line.as_bytes()) {
            // A full disk can leave the beginning of a line behind.
            open.file.set_len(open.len)?;
            return Err(e);
        }
        open.len += len;
        open.month = month(now);
        Ok(())
    }
}

pub(super) struct Output {
    stderr: Box<dyn Write + Send>,
    both: bool,
    file: Option<LogFile>,
    open: Option<Open>,
    since: Option<SystemTime>,
    reported: bool,
    kept: VecDeque<String>,
}

impl Output {
    pub(super) fn new(stderr: Box<dyn Write + Send>, file: Option<LogFile>, both: bool) -> Self {
        Self { stderr, both, file, open: None, since: None, reported: false, kept: VecDeque::new() }
    }

    fn away(&mut self, log: &Log, now: SystemTime) {
        self.open = None;
        if self.since.is_none() {
            log.not_written.store(true, Relaxed);
            self.since = Some(now);
            self.reported = false;
            let _ = writeln!(self.stderr, "Cannot write the log file. moot will try again in a minute.");
        }
    }

    /// At the start and once a minute, whether or not a line came in.
    pub(super) fn check(&mut self, log: &Log, now: SystemTime) {
        let Some(file) = &self.file else { return };
        self.open = None;
        let Ok(mut open) = file.open(now) else { return self.away(log, now) };
        if let Some(since) = self.since {
            if !self.reported {
                let (row, fields) = event::server::log_away { since: Own::time(since) }.parts();
                let note = log.whole(row, &log.all(&fields, log.json));
                if file.append(&mut open, now, &note).is_err() {
                    return;
                }
                log.lines[row.level as usize].fetch_add(1, super::Relaxed);
                log.held().note(row, row.event, now, &fields, None);
                self.reported = true;
            }
            while let Some(line) = self.kept.front() {
                if file.append(&mut open, now, line).is_err() {
                    return;
                }
                self.kept.pop_front();
            }
            self.since = None;
            log.not_written.store(false, Relaxed);
        }
        self.open = Some(open);
    }

    pub(super) fn put(&mut self, log: &Log, line: &str) {
        if let (Some(file), Some(open)) = (&self.file, &mut self.open) {
            let now = SystemTime::now();
            if file.append(open, now, line).is_err() {
                self.away(log, now);
            }
        }
        if self.open.is_none() || self.both {
            let _ = self.stderr.write_all(line.as_bytes());
        }
        if self.since.is_some() {
            if self.kept.len() == 200 {
                self.kept.pop_front();
            }
            self.kept.push_back(line.into());
        }
    }

    pub(super) fn has_file(&self) -> bool {
        self.file.is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    const LINE: &str = "2026-01-01 00:00:00.000Z INFO  server.stopping  moot stops. reason=told\n";

    #[test]
    fn the_newest_whole_lines_survive_a_smaller_budget() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("logs/moot.log");
        let log = LogFile { path: path.clone(), size: 5_000_000 };
        let now = SystemTime::now();
        let old = log.open(now).unwrap().file;
        assert_eq!(path.parent().unwrap().metadata().unwrap().mode() & 0o777, 0o700);
        old.set_permissions(Permissions::from_mode(0o644)).unwrap();
        (&old).write_all(LINE.as_bytes()).unwrap();
        old.set_len(200_000_000).unwrap();
        writeln!(&old).unwrap();
        write!(&old, "{LINE}{}", "unfinished".repeat(900)).unwrap();
        drop(old);
        let mut current = log.open(now).unwrap();
        assert_eq!(current.file.metadata().unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::read_to_string(&path).unwrap(), LINE);
        write!(&current.file, "unfinished").unwrap();
        drop(current);
        current = log.open(now).unwrap();
        log.append(&mut current, now, LINE).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), LINE.repeat(2));
    }

    #[test]
    fn a_new_month_and_sixty_days() {
        let home = tempfile::tempdir().unwrap();
        let log = LogFile { path: home.path().join("moot.log"), size: 5_000_000 };
        let now = SystemTime::now();
        let next = now + Duration::from_secs(32 * 86400);
        let mut current = log.open(now).unwrap();
        log.append(&mut current, now, LINE).unwrap();
        current.file.set_modified(now).unwrap();
        log.append(&mut current, next, LINE).unwrap();
        current.file.set_modified(next).unwrap();
        assert_eq!(fs::read_to_string(log.name(1)).unwrap(), LINE);
        drop(current);
        let current = log.open(now + KEEP).unwrap();
        assert_eq!(current.len, LINE.len() as u64);
        assert!(!log.name(1).exists());
    }

    #[test]
    fn a_log_does_not_claim_somebody_elses_files() {
        let home = tempfile::tempdir().unwrap();
        let log = LogFile { path: home.path().join("moot.log"), size: 5 * LINE.len() as u64 };
        let now = SystemTime::now();
        let mut current = log.open(now).unwrap();
        log.append(&mut current, now, LINE).unwrap();
        let other = log.name(1);
        fs::write(&other, "somebody else's data").unwrap();
        assert!(log.append(&mut current, now, LINE).is_err());
        assert_eq!(fs::read_to_string(&other).unwrap(), "somebody else's data");
        fs::remove_file(&log.path).unwrap();
        symlink(&other, &log.path).unwrap();
        assert!(log.open(now).is_err());
        fs::remove_file(&log.path).unwrap();
        fs::hard_link(&other, &log.path).unwrap();
        assert!(log.open(now).is_err());
        fs::remove_file(&other).unwrap();
        File::open(&log.path).unwrap().set_modified(now - KEEP).unwrap();
        assert!(log.open(now).is_err());
        assert_eq!(fs::read_to_string(&log.path).unwrap(), "somebody else's data");
        let unrelated = r#"{"time":"today","event":"sale"}"#;
        fs::write(&log.path, unrelated).unwrap();
        assert!(log.open(now).is_err());
        assert_eq!(fs::read_to_string(&log.path).unwrap(), unrelated);
    }
}
