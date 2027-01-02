//! Once a minute. Only the live writers can say whether they still work. Sizes need no file contents.

use std::ffi::CStr;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::OwnedFd;
use std::path::Path;

use moot_api::{DiskCheck, WorkspaceCheck};
use rustix::fs::{self, AtFlags, Dir, FileType, Mode, OFlags};
use rustix::path::Arg;

use crate::folder::{SERVER_DB, WORKSPACE_DB};
use crate::log::disk;
use crate::{Server, store};

pub(super) struct Sample {
    pub(super) disk: DiskCheck,
    pub(super) workspaces: Vec<WorkspaceCheck>,
    pub(super) low: bool,
    pub(super) full: bool,
    pub(super) writable: bool,
}

impl Sample {
    fn empty() -> Self {
        Self {
            disk: DiskCheck { free: None, server: 0, log: 0, copies: 0, before: 0, backups: 0 },
            workspaces: Vec::new(),
            low: false,
            full: false,
            writable: true,
        }
    }

    fn check(&mut self, write: store::Result<()>) {
        if let Err(e) = write {
            self.full |= e.is_full();
            self.writable = false;
        }
    }
}

fn workspace(id: i64) -> WorkspaceCheck {
    WorkspaceCheck { id, database: 0, wal: 0, files: 0, slowest_op: None, slowest_ms: 0, longest_wait_ms: 0 }
}

pub(super) async fn sample(server: &Server) -> Sample {
    let before = disk::failures();
    let mut sample = Sample::empty();
    sample.check(store::probe::write(&server.accounts).await);
    for app in server.workspaces() {
        sample.check(store::probe::write(&app.store).await);
        sample.workspaces.push(workspace(app.id));
    }
    if let Some(data) = server.folder.as_deref().and_then(Path::parent) {
        let open = sample.workspaces.len();
        // A deletion between the two looks must not count the same folder twice.
        for id in server.accounts.read(store::probe::deleted).await.unwrap_or_default() {
            if !sample.workspaces[..open].iter().any(|one| one.id == id) {
                sample.workspaces.push(workspace(id));
            }
        }
        let (data, log) = (data.to_owned(), server.log_path.clone());
        let sizes = tokio::task::spawn_blocking(move || {
            sample.measure(&data, log.as_deref(), open);
            sample
        });
        sample = match sizes.await {
            Ok(sample) => sample,
            Err(_) => {
                crate::log::event::server::restarted { what: "disk", workspace: None }.log();
                return Sample { full: disk::failed(), writable: false, ..Sample::empty() };
            }
        };
        if sample.writable {
            disk::recovered(before);
        }
        sample.full |= disk::failed();
    }
    sample.workspaces.sort_by_key(|one| one.id);
    sample
}

impl Sample {
    fn measure(&mut self, data: &Path, log: Option<&Path>, open: usize) {
        self.disk.log = log.map_or(0, log_bytes);
        // The configured data root itself may be a symlink. Do not follow links inside it.
        let Some(root) = data.canonicalize().ok().and_then(|path| Folder::open(fs::CWD, path)) else {
            self.writable = false;
            return;
        };
        if let Some((free, low)) = disk::check(data) {
            self.disk.free = Some(free);
            self.low = low;
        }
        // A WAL may still have room to overwrite on a full disk. Try a new page there too before declaring recovery.
        if self.disk.free == Some(0) || disk::failed() {
            self.check(root.write_page().map_err(Into::into));
        }
        let server = root.file(SERVER_DB);
        self.writable &= server > 0;
        self.disk.server = server.saturating_add(root.file("server.db-wal"));
        let all = root.child("workspaces");
        // shortcut: stop after a million entries per sample, keep running totals instead if uploads reach that many.
        let mut left = 1_000_000;
        for (index, one) in self.workspaces.iter_mut().enumerate() {
            if let Some(folder) = all.as_ref().and_then(|all| all.child(one.id.to_string())) {
                one.database = folder.file(WORKSPACE_DB);
                one.wal = folder.file("moot.db-wal");
                one.files = folder.child("files").map_or(0, |files| files.bytes(1, &mut left));
                folder.copies("moot.db.v", &mut self.disk.copies, &mut left);
            }
            if index < open {
                self.writable &= one.database > 0;
            }
        }
        root.copies("server.db.v", &mut self.disk.copies, &mut left);
        root.each(&mut left, |name, kind, _, left| {
            if !kind.is_dir() || name == c"workspaces" {
                return;
            }
            let Some(folder) = root.child(name) else { return };
            let name = name.to_str().unwrap_or_default();
            if name == "before-0.4.0" || numbered(name, "before-0.4.0-") {
                self.disk.before = self.disk.before.saturating_add(folder.bytes(3, left));
            } else if !name.ends_with(".part")
                && folder.file(SERVER_DB) > 0
                && (name == "backup" || name.starts_with("backup-") || folder.child("workspaces").is_some())
            {
                self.disk.backups = self.disk.backups.saturating_add(folder.bytes(5, left));
            } else if name == "backups" {
                folder.each(left, |name, kind, _, left| {
                    if kind.is_dir()
                        && !name.to_bytes().ends_with(b".part")
                        && let Some(backup) = folder.child(name)
                        && backup.file(SERVER_DB) > 0
                    {
                        self.disk.backups = self.disk.backups.saturating_add(backup.bytes(5, left));
                    }
                });
            }
        });
    }
}

fn numbered(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

fn log_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    for suffix in ["", ".1", ".2", ".3", ".4"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        if let Ok(file) = std::fs::symlink_metadata(name)
            && file.is_file()
        {
            total = total.saturating_add(file.len());
        }
    }
    total
}

/// Work relative to the open folder. Even replacing an entry while we look cannot send us down a link.
struct Folder(OwnedFd);

impl Folder {
    fn open(at: impl std::os::fd::AsFd, name: impl Arg) -> Option<Self> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        fs::openat(at, name, flags, Mode::empty()).ok().map(Self)
    }

    fn child(&self, name: impl Arg) -> Option<Self> {
        Self::open(&self.0, name)
    }

    fn about(&self, name: impl Arg) -> Option<(FileType, u64)> {
        let info = fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW).ok()?;
        Some((FileType::from_raw_mode(info.st_mode), u64::try_from(info.st_size).ok()?))
    }

    fn file(&self, name: impl Arg) -> u64 {
        self.about(name).filter(|(kind, _)| kind.is_file()).map_or(0, |(_, bytes)| bytes)
    }

    fn each(&self, left: &mut usize, mut visit: impl FnMut(&CStr, FileType, u64, &mut usize)) {
        let Ok(entries) = Dir::read_from(&self.0) else { return };
        for entry in entries.map_while(Result::ok) {
            if *left == 0 {
                break;
            }
            let name = entry.file_name();
            if name == c"." || name == c".." {
                continue;
            }
            *left -= 1;
            if let Some((kind, size)) = self.about(name) {
                visit(name, kind, size, left);
            }
        }
    }

    fn copies(&self, prefix: &str, total: &mut u64, left: &mut usize) {
        self.each(left, |name, kind, size, _| {
            if kind.is_file() && name.to_str().is_ok_and(|name| numbered(name, prefix)) {
                *total = total.saturating_add(size);
            }
        });
    }

    fn bytes(&self, depth: u8, left: &mut usize) -> u64 {
        let mut total = 0u64;
        self.each(left, |name, kind, size, left| {
            if kind.is_file() {
                total = total.saturating_add(size);
            } else if kind.is_dir()
                && depth > 0
                && let Some(folder) = self.child(name)
            {
                total = total.saturating_add(folder.bytes(depth - 1, left));
            }
        });
        total
    }

    fn write_page(&self) -> io::Result<()> {
        let name = format!(".moot-probe-{}", getrandom::u64().map_err(io::Error::other)?);
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
        let mut file = File::from(fs::openat(&self.0, &name, flags, Mode::RUSR | Mode::WUSR)?);
        fs::unlinkat(&self.0, &name, AtFlags::empty())?;
        file.write_all(&[0; 4096])?;
        file.sync_data()
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, metadata, write};
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::{Clock, Settings};
    use moot_api::Time;
    use store::{Kind, Store};

    #[tokio::test]
    async fn counts_what_is_there_without_opening_a_deleted_workspace_or_following_links() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name| dir.path().join(name);
        let settings = Settings { log_path: Some(path("moot.log")), ..Default::default() };
        let server = Server::open(dir.path(), settings).await.unwrap();
        server
            .accounts
            .write(|tx, out| {
                let admin = store::NewAccount { uid: [1; 16], handle: "test", name: "Test", server_admin: true };
                let by = store::add_account(tx, &admin, Time(0))?;
                let id = store::add_workspace(tx, 0, "closed", "Closed", Time(0), None)?;
                store::make_ready(tx, out, id)?;
                store::delete_workspace(tx, id, by, Time(1))
            })
            .await
            .unwrap();
        create_dir_all(path("workspaces/2/files/ab")).unwrap();
        let store = Store::open(&path("workspaces/2/moot.db"), Kind::Workspace, Clock::default()).unwrap();
        server.add(server.app(2, "open", store));
        for (name, bytes) in [
            ("workspaces/1/moot.db", 3),
            ("workspaces/1/files/ab/old", 5),
            ("workspaces/2/files/ab/new", 7),
            ("workspaces/3/moot.db", 100),
            ("server.db.v1", 11),
            ("workspaces/1/moot.db.v2", 13),
            ("workspaces/2/moot.db.v10", 17),
            ("server.db.v1.part", 100),
            ("server.db.v", 100),
            ("before-0.4.0/moot.db", 19),
            ("before-0.4.0-2/files/ab/old", 23),
            ("before-0.4.0-other/note", 100),
            ("backup-2026/server.db", 29),
            ("backups/weekly/server.db", 31),
            ("custom/server.db", 37),
            ("custom/workspaces/1/files/ab/old", 41),
            ("other/server.db", 100),
            ("backups/notes", 100),
            ("backup-2026.part/server.db", 100),
            ("moot.log", 43),
            ("moot.log.4", 47),
            ("moot.log.5", 100),
        ] {
            create_dir_all(path(name).parent().unwrap()).unwrap();
            write(path(name), vec![0; bytes]).unwrap();
        }
        symlink(path("other"), path("workspaces/2/files/cd")).unwrap();
        symlink(path("other/server.db"), path("server.db.v3")).unwrap();
        symlink(path("other/server.db"), path("moot.log.1")).unwrap();
        symlink(dir.path(), path("backups/loop")).unwrap();
        let sample = sample(&server).await;
        assert!(sample.writable && sample.disk.free.is_some());
        let size = |name| metadata(path(name)).unwrap().len();
        assert_eq!(sample.disk.server, size("server.db") + size("server.db-wal"));
        assert_eq!(sample.disk.copies, 11 + 13 + 17);
        assert_eq!(sample.disk.before, 19 + 23);
        assert_eq!(sample.disk.backups, 29 + 31 + 37 + 41);
        assert_eq!(sample.disk.log, 43 + 47);
        assert_eq!(
            sample.workspaces,
            [
                WorkspaceCheck { database: 3, files: 5, ..workspace(1) },
                WorkspaceCheck {
                    database: size("workspaces/2/moot.db"),
                    wal: size("workspaces/2/moot.db-wal"),
                    files: 7,
                    ..workspace(2)
                },
            ]
        );
        assert!(!path("workspaces/1/moot.db-wal").exists());
    }

    #[tokio::test]
    async fn no_disk_in_memory_and_no_workspaces_before_setup() {
        let _turn = disk::TURN.lock().await;
        let demo = Server::demo(Settings::default()).unwrap();
        demo.add(demo.app(1, "test", Store::in_memory(Kind::Workspace, Clock::default()).unwrap()));
        let seen = sample(&demo).await;
        assert!(seen.writable && !seen.low && !seen.full);
        assert_eq!(seen.disk, Sample::empty().disk);
        assert_eq!(seen.workspaces, [workspace(1)]);
        let dir = tempfile::tempdir().unwrap();
        let server = Server::open(dir.path(), Settings::default()).await.unwrap();
        let seen = sample(&server).await;
        assert!(seen.writable && seen.workspaces.is_empty());
        assert!(!dir.path().join("workspaces").exists());
    }

    #[test]
    fn a_configured_symlink_to_the_data_folder_works() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        let link = home.path().join("link");
        std::fs::create_dir(&data).unwrap();
        std::fs::write(data.join("server.db"), b"db").unwrap();
        symlink(data, &link).unwrap();
        let mut sample = Sample::empty();
        sample.measure(&link, None, 0);
        assert!(sample.writable);
        assert_eq!(sample.disk.server, 2);
    }

    #[test]
    fn bounds_the_walk_and_does_not_create_missing_data() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::open(fs::CWD, dir.path()).unwrap();
        folder.write_page().unwrap();
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        for name in ["a", "b", "c"] {
            write(dir.path().join(name), [1]).unwrap();
        }
        assert_eq!(folder.bytes(2, &mut 2), 2);
        let mut sample = Sample::empty();
        sample.measure(&dir.path().join("missing"), None, 0);
        assert!(!sample.writable && sample.disk.free.is_none());
    }
}
