//! The last report for `moot status`. A new file may need space just when somebody needs the report.

use std::fs::File;
use std::io;
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
use std::path::Path;
use std::time::SystemTime;

use moot_api::Problem;
use rustix::fs::{CWD, Mode, OFlags, openat};
use sha2::{Digest, Sha256};

use crate::time;

const SIZE: usize = 16 * 1024;
const HEAD: &str = "moot server.state 1\n";
const CHECKSUM: usize = 64;

fn checksum(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn invalid() -> io::Error {
    io::Error::other("This is not a complete moot report.")
}

/// Check the open file, not just its name. A project may have come with a file of somebody else's.
fn open(data: &Path, write: bool) -> io::Result<File> {
    let flags = OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let folder = openat(CWD, data, flags | OFlags::DIRECTORY | OFlags::RDONLY, Mode::empty())?;
    let access = if write { OFlags::RDWR | OFlags::CREATE } else { OFlags::RDONLY };
    let flags = flags | access | OFlags::NONBLOCK | OFlags::NOCTTY;
    let file = File::from(openat(&folder, "server.state", flags, Mode::RUSR | Mode::WUSR)?);
    let about = file.metadata()?;
    if !about.is_file() || about.nlink() != 1 || (write && about.uid() != rustix::process::geteuid().as_raw()) {
        return Err(io::Error::other("server.state must be a regular file of the server, not a link."));
    }
    if write {
        // Never overwrite an unrelated file. A short write on a full disk can be finished next time.
        if about.len() > 0 {
            let mut head = [0; HEAD.len()];
            file.read_exact_at(&mut head, 0)?;
            if head != HEAD.as_bytes() || about.len() > SIZE as u64 {
                return Err(invalid());
            }
        }
        if about.mode() & 0o7777 != 0o600 {
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
    } else if about.len() != SIZE as u64 || about.mode() & 0o077 != 0 {
        return Err(invalid());
    }
    Ok(file)
}

/// Keep both what is wrong at the top of a long report and the settings at the end.
fn bounded(text: &str, room: usize) -> String {
    const GAP: &str = "… (shortened) …";
    if text.len() <= room {
        return text.to_string();
    }
    let half = (room - GAP.len()) / 2;
    let end = text.floor_char_boundary(half);
    let start = text.ceil_char_boundary(text.len() - half);
    format!("{}{GAP}{}", &text[..end], &text[start..])
}

/// `problems` are newest first, with the same safe lines as in `server.list_problems`.
pub(crate) fn write(data: &Path, report: &str, problems: &[Problem]) -> io::Result<()> {
    let mut last = String::new();
    for problem in problems.iter().take(20) {
        let when = time::show(problem.last_at.0);
        let request = problem.requests.last().map(|n| format!(" request={n}")).unwrap_or_default();
        let line = format!("{when} {} count={}{request} {}", problem.event, problem.count, problem.line);
        last.push_str(&bounded(&line, 384));
        last.push('\n');
    }
    if !last.is_empty() {
        last.insert_str(0, "\nLast problems:\n");
    }
    let report = bounded(report.trim_end(), SIZE - HEAD.len() - 1 - last.len() - CHECKSUM);
    let mut text = format!("{HEAD}{report}\n{last}");
    // Overwrite the whole file even when the new report is shorter. A reader racing this write can detect a torn copy.
    text.extend(std::iter::repeat_n(' ', SIZE - CHECKSUM - text.len()));
    text.push_str(&checksum(text.as_bytes()));
    open(data, true)?.write_all_at(text.as_bytes(), 0)
}

/// Its age comes from the same file as the report, not from asking a running server.
pub fn read(data: &Path) -> io::Result<(SystemTime, String)> {
    let file = open(data, false)?;
    let mut bytes = [0; SIZE];
    file.read_exact_at(&mut bytes, 0)?;
    let (body, saved) = bytes.split_at(SIZE - CHECKSUM);
    if checksum(body).as_bytes() != saved {
        return Err(invalid());
    }
    let text = std::str::from_utf8(body).map_err(|_| invalid())?.strip_prefix(HEAD).ok_or_else(invalid)?;
    Ok((file.metadata()?.modified()?, text.trim_end().into()))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use moot_api::{Number, Time};

    use super::*;

    #[test]
    fn overwritten_in_place_with_the_last_twenty_problems() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path();
        let path = data.join("server.state");
        let problems = (0..21)
            .map(|id| Problem {
                event: format!("test.problem_{id}"),
                level: "warn".into(),
                first_at: Time(0),
                last_at: Time(20 - id),
                count: 7,
                line: "é".repeat(5000),
                requests: vec![Number::of(0)],
            })
            .collect::<Vec<_>>();
        write(data, &format!("{}\nSettings file: none.", "x🧭".repeat(SIZE)), &problems).unwrap();
        let before = fs::metadata(&path).unwrap();
        assert_eq!((before.len(), before.mode() & 0o777), (SIZE as u64, 0o600));
        let (_, text) = read(data).unwrap();
        assert!(text.starts_with("x🧭") && text.contains("(shortened)") && text.contains("Settings file: none."));
        assert_eq!(text.matches("count=7 request=00000000").count(), 20);
        assert!(text.contains("test.problem_19 ") && !text.contains("test.problem_20 "));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read(data).is_err());
        write(data, "All is well.", &[]).unwrap();
        let after = fs::metadata(&path).unwrap();
        assert_eq!((after.ino(), after.len(), after.mode() & 0o777), (before.ino(), SIZE as u64, 0o600));
        assert_eq!(read(data).unwrap().1, "All is well.");
        assert!(!fs::read_to_string(&path).unwrap().contains("test.problem"));
        File::options().write(true).open(&path).unwrap().write_all_at(b"torn", 32).unwrap();
        assert!(read(data).is_err());
        write(data, "Back.", &[]).unwrap();
        assert_eq!(read(data).unwrap().1, "Back.");
    }

    #[test]
    fn neither_reads_nor_writes_through_links_or_pipes() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path();
        let path = data.join("server.state");
        let other = data.join("elsewhere");
        write(data, "Untouched.", &[]).unwrap();
        let alias = data.join("alias");
        symlink(data, &alias).unwrap();
        assert!(read(&alias).is_err());
        assert!(write(&alias, "New.", &[]).is_err());
        assert_eq!(read(data).unwrap().1, "Untouched.");
        fs::rename(&path, &other).unwrap();
        let before = fs::read(&other).unwrap();
        let refuses = || {
            assert!(read(data).is_err());
            assert!(write(data, "New.", &[]).is_err());
            assert_eq!(fs::read(&other).unwrap(), before);
        };
        symlink(&other, &path).unwrap();
        refuses();
        fs::remove_file(&path).unwrap();
        fs::hard_link(&other, &path).unwrap();
        refuses();
        fs::remove_file(&path).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
        refuses();
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"not a moot file").unwrap();
        refuses();
        assert_eq!(fs::read(&path).unwrap(), b"not a moot file");
    }
}
