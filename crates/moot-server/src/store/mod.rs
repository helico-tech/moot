//! The only SQL. A file per kind of thing; the functions take the transaction they run in.

mod channels;
mod events;
mod invites;
mod messages;
mod people;
mod reactions;

use std::fmt;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use moot_api::{ApiError, ErrorCode, Time};
pub use rusqlite::Transaction;
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use tokio::sync::broadcast;

use crate::{Clock, log};
pub use channels::{
    Door, add_channel, add_dm, add_member, archive, can_read, channel, channel_for, channels, channels_of, dm, door,
    is_channel, mark_read, member, members, membership, name_workspace, notified, readable, remove_member,
    rename_workspace, set_notify, update_channel, workspace, workspace_name,
};
pub use events::{Frame, Live, Out, Page, Sent, events_after, newest_seq};
pub use invites::{
    add_invite, add_setup_link, count_use, invite_behind, is_setup_link, open_invites, remove_setup_link, revoke_invite,
};
pub use messages::{
    Part, add_message, channel_of_message, delete_message, edit_message, message, message_for, message_with_nonce,
    messages, newest_message, root_of, set_mentions, thread_of,
};
pub use people::{
    NewUser, add_session, add_token, add_user, deactivate, end_old_sessions, end_session, has_users, is_deactivated,
    is_taken, lock_of, me, session_caller, set_status, still_fits, token_caller, use_key, user, users,
};
pub use reactions::{add_reaction, remove_reaction};

/// File number N brings `PRAGMA user_version` to N.
const MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/0001_start.sql"),
    include_str!("../../migrations/0002_messages.sql"),
    include_str!("../../migrations/0003_threads.sql"),
];
const READERS: usize = 4;
/// How far a stream may fall behind before it is cut off.
const BEHIND: usize = 1024;

#[derive(Debug)]
pub enum Error {
    /// What the caller is told, word for word.
    Api(ApiError),
    Sql(rusqlite::Error),
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<ApiError> for Error {
    fn from(e: ApiError) -> Self {
        Self::Api(e)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sql(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::Other(e.to_string())
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Other(e.to_string())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api(e) => f.write_str(&e.message),
            Self::Sql(e) => e.fmt(f),
            Self::Other(e) => f.write_str(e),
        }
    }
}

/// The details go to the log; the caller gets a sentence.
impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        let code = match e {
            Error::Api(e) => return e,
            Error::Sql(ref sql) => sql.sqlite_error_code(),
            Error::Other(_) => None,
        };
        log(format_args!("Error: {e}"));
        let (code, text) = match code {
            Some(rusqlite::ErrorCode::DiskFull) => {
                (ErrorCode::Unavailable, "The server’s disk is full. Ask the person who runs it to make room.")
            }
            Some(rusqlite::ErrorCode::DatabaseBusy) => (ErrorCode::Unavailable, "That didn’t work. Try again."),
            _ => (ErrorCode::Internal, "That didn’t work. Try again."),
        };
        Self::new(code, text)
    }
}

pub struct Store {
    readers: Vec<Mutex<Connection>>,
    // After the readers, so it closes last: only a connection that can write puts moot.db-wal back into moot.db.
    writer: Mutex<Connection>,
    next: AtomicUsize,
    // shortcut: one process holds the open streams, upgrade when someone needs two nodes
    live: broadcast::Sender<Arc<Live>>,
    clock: Clock,
}

impl Store {
    /// Opens the database, or makes it, and brings it to this version. A file from a newer moot is left as it is.
    pub fn open(path: &Path, clock: Clock) -> Result<Arc<Self>> {
        refuse_newer(path)?;
        copy_older(path)?;
        make_private(path)?;
        Self::connect(path, OpenFlags::empty(), clock)
    }

    /// Opens the database of a server that may be running, and that this program leaves in its version.
    pub fn beside(path: &Path, clock: Clock) -> Result<Arc<Self>> {
        refuse_newer(path)?;
        if version(&Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?)? != MIGRATIONS.len() {
            let text = "This data is from an older moot. Start the server with this version first.";
            return Err(Error::Other(text.into()));
        }
        Self::connect(path, OpenFlags::empty(), clock)
    }

    /// A database of its own that is gone with the store.
    pub fn in_memory(clock: Clock) -> Result<Arc<Self>> {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        // SQLite's `memdb` shares one database between the connections that name it. The name starts with a slash,
        // else each connection gets its own.
        let name = format!("file:/moot-{}?vfs=memdb", MADE.fetch_add(1, Ordering::Relaxed));
        Self::connect(Path::new(&name), OpenFlags::SQLITE_OPEN_URI, clock)
    }

    fn connect(path: &Path, uri: OpenFlags, clock: Clock) -> Result<Arc<Self>> {
        let mut writer = connect(path, uri | OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
        migrate(&mut writer, MIGRATIONS)?;
        let readers = (0..READERS)
            .map(|_| connect(path, uri | OpenFlags::SQLITE_OPEN_READ_ONLY).map(Mutex::new))
            .collect::<Result<_>>()?;
        let live = broadcast::Sender::new(BEHIND);
        Ok(Arc::new(Self { readers, writer: Mutex::new(writer), next: AtomicUsize::new(0), live, clock }))
    }

    /// Everything that is sent from now on.
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Live>> {
        self.live.subscribe()
    }

    /// One transaction. The events put in `out` are stored in it, and sent after the commit.
    pub async fn write<T: Send + 'static>(
        self: &Arc<Self>,
        f: impl FnOnce(&Transaction, &mut Out) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let store = self.clone();
        blocking(move || {
            let mut conn = lock(&store.writer);
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut out = Out::default();
            let value = f(&tx, &mut out)?;
            let at = store.clock.now();
            let frames = out.events.iter().map(|sent| events::add_event(&tx, sent, at)).collect::<Result<Vec<_>>>()?;
            tx.commit()?;
            // Before the writer is free again: otherwise two writes can send in the wrong order, and a stream
            // that skips what it has seen would drop one.
            let checks = out.check.into_iter().map(|user_id| Live::Check { user_id });
            for live in frames.into_iter().map(Live::Event).chain(checks) {
                let _ = store.live.send(Arc::new(live));
            }
            Ok(value)
        })
        .await
    }

    /// One read transaction: everything in it sees the same moment.
    pub async fn read<T: Send + 'static>(
        self: &Arc<Self>,
        f: impl FnOnce(&Transaction) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let store = self.clone();
        blocking(move || {
            let i = store.next.fetch_add(1, Ordering::Relaxed) % READERS;
            let mut conn = lock(&store.readers[i]);
            f(&conn.transaction()?)
        })
        .await
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::Other(e.to_string()))?
}

/// Goes on after a panic: the open transaction was rolled back when it was dropped.
fn lock(conn: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    conn.lock().unwrap_or_else(PoisonError::into_inner)
}

fn connect(path: &Path, mode: OpenFlags) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    // Answers with the mode it got, which is another one on some network shares.
    let journal: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    // In memory it is `memory`.
    if journal != "wal" && !mode.contains(OpenFlags::SQLITE_OPEN_URI) {
        return Err(Error::Other(format!("SQLite cannot use WAL here (it chose {journal}). Use a local disk.")));
    }
    conn.pragma_update(None, "synchronous", "FULL")?;
    // macOS: `fsync` alone leaves the data in the disk's own cache. Does nothing elsewhere.
    conn.pragma_update(None, "fullfsync", true)?;
    conn.pragma_update(None, "foreign_keys", true)?;
    Ok(conn)
}

/// Removes what has had its time: contract.md, section 2, "Clean-up".
pub fn clean_up(tx: &Transaction, now: Time) -> Result<()> {
    events::remove_old_events(tx, now)?;
    people::remove_old_sessions(tx, now)?;
    invites::remove_old_invites(tx, now)
}

/// The id in a typed reference. No handle and no name of a channel is digits alone.
fn id_in(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.bytes().all(|b| b.is_ascii_digit()) { text.parse().ok() } else { None }
}

fn version(conn: &Connection) -> Result<usize> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    Ok(usize::try_from(version).unwrap_or(0))
}

/// Looks through a connection that can only read, before there is another one: setting the journal mode writes to the
/// file, and so does closing a connection that could write.
fn refuse_newer(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let have = version(&Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?)?;
    let known = MIGRATIONS.len();
    if have > known {
        return Err(Error::Other(format!(
            "This data is from a newer moot (database version {have}, this moot knows {known}). \
             Install the newer version, or restore a backup."
        )));
    }
    Ok(())
}

/// Makes a missing database readable by its owner alone, before SQLite makes it readable by all: the folder may be open
/// to others. SQLite gives moot.db-wal and moot.db-shm the mode of moot.db.
fn make_private(path: &Path) -> Result<()> {
    // Never opens one that is there: closing it again would drop the locks SQLite holds on it in this process.
    match File::options().write(true).create_new(true).mode(0o600).open(path) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
            Err(Error::Other(format!("Cannot make {}: {e}", path.display())))
        }
        _ => Ok(()),
    }
}

/// Before a database gets a new version: `moot.db.v<number>` is the one from before, to go back to. When it cannot be made
/// nothing changes.
fn copy_older(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    // Can only read, so that a copy that fails leaves the file as it is.
    let old = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    old.busy_timeout(Duration::from_secs(5))?;
    let have = version(&old)?;
    let has_tables: bool = old.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_schema)", [], |r| r.get(0))?;
    if have >= MIGRATIONS.len() || !has_tables {
        return Ok(());
    }
    let beside = |ending: String| {
        let mut name = path.as_os_str().to_owned();
        name.push(ending);
        PathBuf::from(name)
    };
    let (part, copy) = (beside(format!(".v{have}.part")), beside(format!(".v{have}")));
    let made = write_copy(&old, &part).and_then(|()| Ok(fs::rename(&part, &copy)?)).and_then(|()| {
        // The new name is on disk too before the first change.
        Ok(File::open(path.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or(Path::new(".")))?.sync_all()?)
    });
    if let Err(e) = made {
        let _ = fs::remove_file(&part);
        return Err(Error::Other(format!("Cannot copy the database before the upgrade, so nothing was changed: {e}")));
    }
    log(format_args!("The data gets a new version. As it was before: {}", copy.display()));
    Ok(())
}

/// A whole database at one moment. Its events start over, so that a tab that is open meanwhile never takes a place in one
/// for a place in the other: it gets a `reset`.
fn write_copy(from: &Connection, to: &Path) -> Result<()> {
    match fs::remove_file(to) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
        _ => {} // what a crash left
    }
    make_private(to)?;
    let name = to.to_str().ok_or_else(|| Error::Other("the folder’s name is not UTF-8".into()))?;
    from.execute("VACUUM INTO ?1", [name])?;
    let mut copy = Connection::open_with_flags(to, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let tx = copy.transaction()?;
    events::start_over(&tx)?;
    tx.commit()?;
    copy.close().map_err(|(_, e)| e)?;
    Ok(File::open(to)?.sync_all()?)
}

/// Runs the files that are new, all in one transaction.
fn migrate(conn: &mut Connection, files: &[&str]) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let have = version(&tx)?;
    if have >= files.len() {
        return Ok(());
    }
    for sql in files.iter().skip(have) {
        tx.execute_batch(sql)?;
    }
    tx.pragma_update(None, "user_version", files.len() as i64)?;
    Ok(tx.commit()?)
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::task::{Context, Wake};

    use moot_api::EventBody;

    use super::*;

    #[test]
    fn every_connection_has_the_pragmas() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("moot.db"), Clock::default()).unwrap();
        assert_eq!(store.readers.len(), 4);
        for (i, conn) in std::iter::once(&store.writer).chain(&store.readers).enumerate() {
            let conn = lock(conn);
            // Only the first one, the writer, can write: a write in `Store::read` would send no events.
            assert_eq!(conn.is_readonly("main").unwrap(), i > 0);
            let get = |name: &str| conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get::<_, i64>(0)).unwrap();
            let journal: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
            assert_eq!(journal, "wal");
            assert_eq!(get("synchronous"), 2); // FULL
            assert_eq!(get("fullfsync"), 1);
            assert_eq!(get("foreign_keys"), 1);
            assert_eq!(get("busy_timeout"), 5000);
        }
    }

    /// Else a write that reads first does not wait for a write of another process, but fails at once with "busy".
    #[tokio::test]
    async fn a_write_has_the_database_from_its_start() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("moot.db");
        let store = Store::open(&path, Clock::default()).unwrap();
        let other = Connection::open(&path).unwrap();
        other.busy_timeout(Duration::ZERO).unwrap();
        let begin =
            store.write(move |_, _| Ok(other.execute_batch("BEGIN IMMEDIATE").map_err(|e| e.sqlite_error_code())));
        assert_eq!(begin.await.unwrap(), Err(Some(rusqlite::ErrorCode::DatabaseBusy)));
    }

    /// Before the commit a stream could tell of what may never be; after the writer is free, two writes could swap.
    #[tokio::test]
    async fn events_go_out_after_the_commit_and_before_the_next_write() {
        /// Looks at the store in the moment a stream is woken: is the writer taken, and what is on disk?
        struct Look(Arc<Store>, Mutex<Connection>, Mutex<Vec<(bool, i64)>>);
        impl Wake for Look {
            fn wake(self: Arc<Self>) {
                let taken = self.0.writer.try_lock().is_err();
                let seq = lock(&self.1).query_row("SELECT max(seq) FROM events", [], |r| r.get(0)).unwrap();
                self.2.lock().unwrap().push((taken, seq));
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("moot.db");
        let store = Store::open(&path, Clock::default()).unwrap();
        let look = Arc::new(Look(store.clone(), Mutex::new(Connection::open(&path).unwrap()), Mutex::default()));
        let mut live = store.subscribe();
        let mut next = pin!(live.recv());
        assert!(next.as_mut().poll(&mut Context::from_waker(&look.clone().into())).is_pending());

        let write = store.write(|_, out| {
            out.events.push(Sent { channel_id: None, user_id: None, body: EventBody::Reset {} });
            Ok(())
        });
        write.await.unwrap();
        assert_eq!(*look.2.lock().unwrap(), [(true, 1)]);
    }

    #[test]
    fn a_broken_migration_leaves_nothing_of_any_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = Connection::open(dir.path().join("moot.db")).unwrap();
        migrate(&mut conn, &["CREATE TABLE a (id INTEGER)"]).unwrap();

        let files = ["CREATE TABLE a (id INTEGER)", "CREATE TABLE b (id INTEGER)", "CREATE TABLE c (id INTEGER); oops"];
        assert!(migrate(&mut conn, &files).is_err());

        assert_eq!(version(&conn).unwrap(), 1);
        let tables: i64 = conn.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0)).unwrap();
        assert_eq!(tables, 1);
        // The same files put right: only the new ones run.
        migrate(&mut conn, &[files[0], files[1], "CREATE TABLE c (id INTEGER)"]).unwrap();
        assert_eq!(version(&conn).unwrap(), 3);
    }
}
