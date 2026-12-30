//! The only SQL. A file per kind of thing; the functions take the transaction they run in. Those of `accounts` and
//! `workspaces` are for the server's database, the others for that of one workspace.

mod account_tokens;
mod accounts;
mod actions;
mod backend;
mod bind;
mod cause;
mod channels;
#[cfg(test)]
mod checks;
mod events;
mod files;
mod instance;
mod invites;
mod messages;
mod migrations;
mod passkeys;
mod people;
mod postgres;
pub(crate) use instance::Instance;
pub use postgres::{Database, Lock};
pub(crate) mod probe;
mod push;
mod reactions;
mod row;
mod schema;
mod tokens;
mod transaction;
pub(crate) mod uploads;
mod webhooks;
mod workspaces;

use std::fmt;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

use backend::Backend;
use moot_api::{ApiError, DID_NOT_WORK, DISK_FULL, ErrorCode, EventBody, Time};
use people::id_in;
pub(crate) use people::{bot_rename, find_user, forget_rename, no_user, remember_rename};
use row::Row;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Result as QueryResult, TransactionBehavior};
use tokio::sync::broadcast;
use tokio::task::JoinError;
pub use transaction::Transaction;

use crate::Clock;
use crate::log::{self, Cause, HeldBy, Own, Turn, event};
pub use account_tokens::{
    NewAccountToken, account_of_token, account_token, account_tokens, add_account_token, forget_account_manage,
    remove_account_token, remove_account_tokens, use_account_token,
};
pub use accounts::{
    Account, Handles, NewAccount, SESSIONS, Uid, account, account_at, account_with, add_account, add_session,
    add_setup_link, add_sign_in_link, all_accounts, change_handle, connect_to_provider, connected_to,
    disconnect_from_provider, end_old_sessions, end_other_sessions, end_session, handle_is_free, handles, has_accounts,
    is_last_server_admin, is_server_admin, is_setup_link, old_handles, remove_setup_link, remove_sign_in_links,
    remove_sign_in_links_of, renew_session, session, session_hash, sessions, set_name, set_server_admin,
    set_verified_at, still_signed_in, use_session, use_sign_in_link,
};
pub use actions::Actor;
pub(crate) use actions::{actions, links_made, log_links};
pub use channels::{
    Door, add_channel, add_dm, add_member, archive, can_read, channel, channel_for, channels, channels_of, dm, dm_key,
    door, is_channel, mark_read, member, members, membership, name_workspace, notified, posts_by_webhook, readable,
    remove_member, rename_workspace, set_notify, set_place, update_channel, workspace, workspace_name,
};
pub use events::{Frame, Live, Out, Page, Sent, events_after, list_events, newest_seq, start_over};
pub(crate) use files::MAX_LOOSE_BYTES;
pub use files::{
    NewFile, add_file, all_named, attach, avatar_of, file_for, is_avatar, is_named, is_upload_of, loose_file,
    remove_file, set_avatar,
};
pub use invites::{
    add_invite, count_use, find_invite, invite, invite_behind, open_invites, revoke_invite, revoke_open_invites,
};
pub use messages::{
    Part, Search, add_message, channel_of_message, delete_message, edit_message, fts_query, message, message_count,
    message_for, message_with_nonce, messages, newest_message, root_of, search, set_mentions, thread_of, thread_with,
};
pub use passkeys::{
    Known, add_passkey, credential_ids, known_passkey, passkey_hosts, passkeys, remove_passkey, rename_passkey,
    use_passkey,
};
pub use people::{
    NewUser, add_user, deactivate, demo_people, handle_changes, is_deactivated, is_handle_of_bot, is_handle_taken,
    is_last_owner, known_here, me, people, reactivate, set_handles, set_profile, set_role, uid_of, user,
    user_of_account, users,
};
pub(crate) use push::push_message;
pub use push::{
    Subscription, add_subscription, end_subscription, end_subscriptions, push_key, remove_subscription,
    remove_subscriptions_of, set_push_key, subscribed_sessions, subscriptions_of, turn_pushes_off,
};
pub use reactions::{add_reaction, remove_reaction};
pub(crate) use tokens::undo_new_token;
pub use tokens::{
    NewToken, View, add_token, forget_manage, no_token, remove_token, remove_tokens, remove_tokens_for_bots, rights,
    still_has_token, token, token_caller, tokens_of, use_token,
};
pub(crate) use webhooks::webhook_queues;
pub use webhooks::{
    Delivery, Due, Hook, Way, add_webhook, delivered, is_bot_of_webhook, leave_channels, next_for, outgoing,
    passed_over, remove_webhook, waiting_for, webhook, webhook_behind, webhook_failed, webhooks,
};
pub use workspaces::{
    Place, add_membership, add_workspace, all_workspaces, call_workspace, delete_workspace, deleted_workspaces,
    deleted_workspaces_of, make_ready, open_workspaces, remove_deleted, remove_unready, restore_workspace,
    set_membership, set_memberships, workspace_at, workspaces, workspaces_in, workspaces_of, workspaces_of_session,
};

pub use migrations::Kind;

const READERS: usize = 4;
/// How far a stream may fall behind before it is cut off.
const BEHIND: usize = 1024;

#[derive(Debug)]
pub enum Error {
    /// What the caller is told, word for word.
    Api(ApiError),
    Sql(rusqlite::Error),
    /// The data is from an older moot than this program, which leaves it so.
    Older,
    /// A sentence for whoever starts moot, or runs a command beside it. It has paths in it, so it never goes into a line of the log.
    Start(String),
    /// Nothing new can be written.
    Full(Cause),
    Other(Cause),
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<ApiError> for Error {
    fn from(e: ApiError) -> Self {
        Self::Api(e)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        if let rusqlite::Error::ToSqlConversionFailure(reason) = &e
            && let Some(pg) = reason.downcast_ref::<transaction::PostgresFailure>()
        {
            let cause = Cause::from(&e);
            if pg.0 == "Postgres disk full" {
                log::disk::full();
                return Self::Full(cause);
            }
            return Self::Other(cause);
        }
        if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) {
            log::disk::full();
        }
        Self::Sql(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::Other((&e).into())
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        let cause = Cause::from(&e);
        match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
                log::disk::full();
                Self::Full(cause)
            }
            _ => Self::Other(cause),
        }
    }
}

/// A thread or a task that did not come to its end.
impl From<JoinError> for Error {
    fn from(e: JoinError) -> Self {
        Self::Other((&e).into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api(e) => f.write_str(&e.message),
            // The words of rusqlite have the whole statement in them.
            Self::Sql(e) => Cause::from(e).fmt(f),
            Self::Older => f.write_str("This data is from an older moot. Start the server with this version first."),
            Self::Start(text) => f.write_str(text),
            Self::Full(cause) | Self::Other(cause) => cause.fmt(f),
        }
    }
}

impl Error {
    pub(crate) fn is_full(&self) -> bool {
        matches!(self, Self::Full(_))
            || matches!(self, Self::Sql(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull))
    }

    /// The sentence for the caller, and no line in the log: for who has written one that says more.
    pub fn answer(self) -> ApiError {
        let code = match self {
            Self::Api(e) => return e,
            Self::Full(_) => Some(rusqlite::ErrorCode::DiskFull),
            Self::Sql(sql) => sql.sqlite_error_code(),
            Self::Older | Self::Start(_) | Self::Other(_) => None,
        };
        let (code, text) = match code {
            Some(rusqlite::ErrorCode::DiskFull) => (ErrorCode::Unavailable, DISK_FULL),
            Some(rusqlite::ErrorCode::DatabaseBusy) => (ErrorCode::Unavailable, DID_NOT_WORK),
            _ => (ErrorCode::Internal, DID_NOT_WORK),
        };
        ApiError::new(code, text)
    }
}

/// Why it failed goes to the log; the caller gets a sentence.
impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        if let Error::Api(e) = e {
            return e;
        }
        let cause = Cause::from(&e);
        let answer = e.answer();
        log::failed(answer.code, cause);
        answer
    }
}

/// A connection, and which operation had it last: whoever waits for it can then say for whom.
struct Held {
    conn: Backend,
    by: HeldBy,
}

pub struct Store {
    readers: Vec<Mutex<Held>>,
    // After the readers, so it closes last: only a connection that can write puts the `-wal` back into the database.
    writer: Mutex<Held>,
    next: AtomicUsize,
    // shortcut: one process holds the open streams, upgrade when someone needs two nodes
    live: broadcast::Sender<Arc<Live>>,
    clock: Clock,
}

impl Store {
    /// Opens the database, or makes it, and brings it to this version. A file from a newer moot is left as it is.
    pub fn open(path: &Path, kind: Kind, clock: Clock) -> Result<Arc<Self>> {
        Self::open_to(path, kind, kind.migrations(), clock)
    }

    /// `files`: those that bring it to this version.
    fn open_to(path: &Path, kind: Kind, files: &[&str], clock: Clock) -> Result<Arc<Self>> {
        let began = Instant::now();
        refuse_newer(path, kind)?;
        let older = copy_older(path, kind, files.len())?;
        make_private(path)?;
        let store = Self::connect(path, files, OpenFlags::empty(), clock)?;
        if let Some((from, copy)) = older {
            // Its folder has the number of the workspace.
            let workspace = path
                .parent()
                .filter(|_| kind == Kind::Workspace)
                .and_then(|folder| id_in(folder.file_name()?.to_str()?));
            let (from, to, ms) = (from as i64, files.len() as i64, log::ms(began));
            event::server::upgraded { workspace, from, to, ms, copy: Own::folder(&copy) }.log();
        }
        Ok(store)
    }

    /// Opens the database of a server that may be running, and that this program leaves in its version.
    pub fn beside(path: &Path, kind: Kind, clock: Clock) -> Result<Arc<Self>> {
        if refuse_newer(path, kind)? != kind.migrations().len() {
            return Err(Error::Older);
        }
        Self::connect(path, kind.migrations(), OpenFlags::empty(), clock)
    }

    /// A database of its own that is gone with the store.
    pub fn in_memory(kind: Kind, clock: Clock) -> Result<Arc<Self>> {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        // SQLite's `memdb` shares one database between the connections that name it. The name starts with a slash,
        // else each connection gets its own.
        let name = format!("file:/moot-{}?vfs=memdb", MADE.fetch_add(1, Ordering::Relaxed));
        Self::connect(Path::new(&name), kind.migrations(), OpenFlags::SQLITE_OPEN_URI, clock)
    }

    fn connect(path: &Path, files: &[&str], uri: OpenFlags, clock: Clock) -> Result<Arc<Self>> {
        let mut writer = connect(path, uri | OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
        migrate(&mut writer, files)?;
        let held = |conn| Mutex::new(Held { conn: Backend::Sqlite(conn), by: None });
        let readers = (0..READERS)
            .map(|_| connect(path, uri | OpenFlags::SQLITE_OPEN_READ_ONLY).map(held))
            .collect::<Result<_>>()?;
        let live = broadcast::Sender::new(BEHIND);
        Ok(Arc::new(Self { readers, writer: held(writer), next: AtomicUsize::new(0), live, clock }))
    }

    fn postgres(pool: Arc<backend::Pool>, schema: schema::Schema, clock: Clock) -> Arc<Self> {
        let held = || Mutex::new(Held { conn: Backend::Postgres(pool.clone(), schema), by: None });
        let readers = (0..READERS).map(|_| held()).collect();
        let live = broadcast::Sender::new(BEHIND);
        Arc::new(Self { readers, writer: held(), next: AtomicUsize::new(0), live, clock })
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
        self.commit("FULL", false, f).await
    }

    /// The workspace schema and its first complete state appear at the same commit.
    pub(crate) async fn initialize<T: Send + 'static>(
        self: &Arc<Self>,
        f: impl FnOnce(&Transaction, &mut Out) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.commit("FULL", true, f).await
    }

    /// The same, for what may be gone after a power cut: it does not wait for the disk, which is nearly all that a write
    /// takes. It is on the disk with the next one that does.
    pub async fn note<T: Send + 'static>(
        self: &Arc<Self>,
        f: impl FnOnce(&Transaction, &mut Out) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.commit("NORMAL", false, f).await
    }

    async fn commit<T: Send + 'static>(
        self: &Arc<Self>,
        synchronous: &'static str,
        create: bool,
        f: impl FnOnce(&Transaction, &mut Out) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (store, mut turn) = (self.clone(), Turn::asks());
        blocking(move || {
            let mut held = lock(&store.writer);
            turn.gets(held.by);
            let done = store.transaction(&mut held.conn, &mut turn, synchronous, create, f);
            held.by = turn.ends(log::Access::Write);
            done
        })
        .await
    }

    fn transaction<T>(
        &self,
        conn: &mut Backend,
        turn: &mut Turn,
        synchronous: &'static str,
        create: bool,
        f: impl FnOnce(&Transaction, &mut Out) -> Result<T>,
    ) -> Result<T> {
        let mut out = Out::default();
        let (value, frames) = conn.run(Some(synchronous), create, |tx| {
            turn.begins();
            // Refund only a definite rollback, never an ambiguous failure of COMMIT.
            f(tx, &mut out).and_then(|value| Ok((value, out.save(tx, self.clock.now())?))).inspect_err(|_| {
                if let Some(maker) = out.maker.take() {
                    maker.refund();
                }
            })
        })?;
        if let Some(action) = out.action {
            action.committed();
        }
        turn.wrote(frames.last().and_then(|frame| frame.seq));
        for (workspace, webhook, events) in out.lost {
            event::hook::lost { workspace, webhook, events }.log();
        }
        // Before the writer is free again: otherwise two writes can send in the wrong order, and a stream
        // that skips what it has seen would drop one.
        let checks = out.check.into_iter().map(Live::Check);
        for live in frames.into_iter().map(Live::Event).chain(checks) {
            let _ = self.live.send(Arc::new(live));
        }
        Ok(value)
    }

    /// Tells these people, or everyone, what is over in a moment. It is stored nowhere, and has no place among the events.
    pub fn pass(&self, body: EventBody, to: Option<Vec<i64>>) -> Result<()> {
        let _ = self.live.send(Arc::new(Live::Event(Frame::passing(self.clock.now(), body, to)?)));
        Ok(())
    }

    /// One read transaction: everything in it sees the same moment.
    pub async fn read<T: Send + 'static>(
        self: &Arc<Self>,
        f: impl FnOnce(&Transaction) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (store, mut turn) = (self.clone(), Turn::asks());
        blocking(move || {
            let i = store.next.fetch_add(1, Ordering::Relaxed) % READERS;
            let mut held = lock(&store.readers[i]);
            turn.gets(held.by);
            turn.begins();
            let done = held.conn.run(None, false, f);
            held.by = turn.ends(log::Access::Read);
            done
        })
        .await
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    log::on_a_thread(f).await?
}

/// Goes on after a panic: the open transaction was rolled back when it was dropped.
fn lock(conn: &Mutex<Held>) -> MutexGuard<'_, Held> {
    conn.lock().unwrap_or_else(PoisonError::into_inner)
}

fn connect(path: &Path, mode: OpenFlags) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    // Answers with the mode it got, which is another one on some network shares.
    let journal: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    // In memory it is `memory`.
    if journal != "wal" && !mode.contains(OpenFlags::SQLITE_OPEN_URI) {
        return Err(Error::Start(format!("SQLite cannot use WAL here (it chose {journal}). Use a local disk.")));
    }
    conn.pragma_update(None, "synchronous", "FULL")?;
    // macOS: `fsync` alone leaves the data in the disk's own cache. Does nothing elsewhere.
    conn.pragma_update(None, "fullfsync", true)?;
    conn.pragma_update(None, "foreign_keys", true)?;
    // Else the bytes of a deleted message stay in the file until something else needs the place.
    conn.pragma_update(None, "secure_delete", true)?;
    Ok(conn)
}

/// Removes what has had its time in a workspace: contract.md, section 2, "Clean-up". Gives the sha256 of the files among it.
pub fn clean_up(tx: &Transaction, out: &mut Out, now: Time) -> Result<(i64, Vec<String>)> {
    actions::remove_old_actions(tx, now)?;
    let events = events::remove_old_events(tx, out, now)?;
    invites::remove_old_invites(tx, now)?;
    tokens::remove_old_tokens(tx, now)?;
    Ok((events, files::remove_loose_files(tx, now)?))
}

/// The same in the server's database.
pub fn clean_up_accounts(tx: &Transaction, now: Time) -> Result<i64> {
    actions::remove_old_actions(tx, now)?;
    let sessions = accounts::remove_old_sessions(tx, now)?;
    accounts::remove_old_handles(tx, now)?;
    account_tokens::remove_old_account_tokens(tx, now)?;
    accounts::remove_old_links(tx, now)?;
    Ok(sessions)
}

fn version(conn: &Connection) -> Result<usize> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    Ok(usize::try_from(version).unwrap_or(0))
}

/// A connection that can only read, to a file that must stay as it is. SQLite makes a `-wal` and a `-shm` beside it for a reader
/// too, and leaves them there. Without a `-wal` the file is all there is, and SQLite needs neither when it is told that nobody
/// changes it.
fn look_into(path: &Path) -> Result<Connection> {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    Ok(match path.to_str() {
        Some(name) if !Path::new(&wal).exists() => {
            let name = name.replace('%', "%25").replace('?', "%3f").replace('#', "%23");
            let mode = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
            Connection::open_with_flags(format!("file:{name}?immutable=1"), mode)?
        }
        _ => Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?,
    })
}

/// Looks through a connection that can only read, before there is another one: setting the journal mode writes to the
/// file, and so does closing a connection that could write. Gives the version; 0 when there is no database.
pub fn refuse_newer(path: &Path, kind: Kind) -> Result<usize> {
    if !path.exists() {
        return Ok(0);
    }
    let have = version(&look_into(path)?)?;
    let known = kind.migrations().len();
    if have > known {
        return Err(Error::Start(format!(
            "This data is from a newer moot (database version {have}, this moot knows {known}). \
             Install the newer version, or restore a backup."
        )));
    }
    Ok(have)
}

/// Makes a missing database readable by its owner alone, before SQLite makes it readable by all: the folder may be open
/// to others. SQLite gives the `-wal` and the `-shm` beside it the same mode.
fn make_private(path: &Path) -> Result<()> {
    // Never opens one that is there: closing it again would drop the locks SQLite holds on it in this process.
    match File::options().write(true).create_new(true).mode(0o600).open(path) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
            Err(Error::Start(format!("Cannot make {}: {e}", path.display())))
        }
        _ => Ok(()),
    }
}

/// Before a database gets a new version: the one beside it that ends with `.v<number>` is the one from before, to go back to.
/// When it cannot be made nothing changes. Gives the version of before, and the copy.
fn copy_older(path: &Path, kind: Kind, new: usize) -> Result<Option<(usize, PathBuf)>> {
    if !path.exists() {
        return Ok(None);
    }
    // Can only read, so that a copy that fails leaves the file as it is.
    let old = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    old.busy_timeout(Duration::from_secs(5))?;
    let have = version(&old)?;
    let has_tables: bool = old.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_schema)", [], |r| r.get(0))?;
    if have >= new || !has_tables {
        return Ok(None);
    }
    let beside = |ending: String| {
        let mut name = path.as_os_str().to_owned();
        name.push(ending);
        PathBuf::from(name)
    };
    let (part, copy) = (beside(format!(".v{have}.part")), beside(format!(".v{have}")));
    let made = write_copy(&old, &part, kind).and_then(|()| Ok(fs::rename(&part, &copy)?)).and_then(|()| {
        // The new name is on disk too before the first change.
        Ok(File::open(path.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or(Path::new(".")))?.sync_all()?)
    });
    if let Err(e) = made {
        let _ = fs::remove_file(&part);
        return Err(Error::Start(format!("Cannot copy the database before the upgrade, so nothing was changed: {e}")));
    }
    Ok(Some((have, copy)))
}

/// A whole database at one moment. Its events start over, so that a tab that is open meanwhile never takes a place in one
/// for a place in the other: it gets a `reset`.
fn write_copy(from: &Connection, to: &Path, kind: Kind) -> Result<()> {
    match fs::remove_file(to) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
        _ => {} // what a crash left
    }
    make_private(to)?;
    let name = to.to_str().ok_or_else(|| Error::Start("the folder’s name is not UTF-8".into()))?;
    from.execute("VACUUM INTO ?1", [name])?;
    if kind == Kind::Workspace {
        let mut copy = Connection::open_with_flags(to, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let tx = copy.transaction()?;
        events::start_over(&Transaction::Sqlite(&tx))?;
        tx.commit()?;
        copy.close().map_err(|(_, e)| e)?;
    }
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
    use std::os::unix::fs::PermissionsExt;
    use std::pin::pin;
    use std::task::{Context, Wake};

    use super::*;

    #[test]
    fn every_connection_has_the_pragmas() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("moot.db"), Kind::Workspace, Clock::default()).unwrap();
        assert_eq!(store.readers.len(), 4);
        for (i, conn) in std::iter::once(&store.writer).chain(&store.readers).enumerate() {
            let held = lock(conn);
            let conn = held.conn.sqlite();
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

    #[tokio::test]
    async fn only_a_note_does_not_wait_for_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("moot.db"), Kind::Workspace, Clock::default()).unwrap();
        let level = |tx: &Transaction, _: &mut Out| Ok(tx.query_row("PRAGMA synchronous", [], |r| r.get::<_, i64>(0))?);
        assert_eq!((store.note(level).await.unwrap(), store.write(level).await.unwrap()), (1, 2)); // NORMAL, FULL
    }

    /// The files of the next version: this one's, and one more.
    fn next(kind: Kind) -> Vec<&'static str> {
        [kind.migrations(), &["CREATE TABLE more (id INTEGER PRIMARY KEY)"]].concat()
    }

    /// The `user_version` in the header of the file: nobody has to open it, which could change it.
    fn version_in(db: &Path) -> usize {
        u32::from_be_bytes(fs::read(db).unwrap()[60..64].try_into().unwrap()) as usize
    }

    #[tokio::test]
    async fn an_older_database_is_copied_first_and_one_can_go_back_to_it() {
        for (kind, name) in [(Kind::Workspace, "moot.db"), (Kind::Server, "server.db")] {
            let have = kind.migrations().len();
            let dir = tempfile::tempdir().unwrap();
            let (file, copy) = (dir.path().join(name), dir.path().join(format!("{name}.v{have}")));
            let tell = |tx: &Transaction, out: &mut Out| {
                tx.execute_batch("UPDATE workspace SET name = 'Kept'")?;
                tx.execute_batch("CREATE TABLE kept (id INTEGER); INSERT INTO kept VALUES (5)")?;
                let workspace = moot_api::Workspace {
                    id: 1,
                    address: "kept".into(),
                    name: "Kept".into(),
                    general_channel_id: 1,
                    created_at: Time(0),
                };
                out.events.push(Sent::to_everyone(EventBody::WorkspaceUpdated { workspace }));
                Ok(())
            };
            let quiet = |tx: &Transaction, _: &mut Out| {
                Ok(tx.execute_batch("CREATE TABLE kept (id INTEGER); INSERT INTO kept VALUES (5)")?)
            };
            let store = Store::open(&file, kind, Clock::default()).unwrap();
            if kind == Kind::Workspace { store.write(tell).await } else { store.write(quiet).await }.unwrap();
            drop(store);

            let store = Store::open_to(&file, kind, &next(kind), Clock::default()).unwrap();
            assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(version_in(&copy), have);
            store.write(|tx, _| Ok(tx.execute_batch("INSERT INTO more VALUES (1)")?)).await.unwrap();
            drop(store);
            assert_eq!(version_in(&file), have + 1);
            let made = fs::read_dir(dir.path()).unwrap().count();
            assert_eq!(made, 2, "something else is left");

            // Going back: the copy is a whole database of the old version.
            let store = Store::open(&copy, kind, Clock::default()).unwrap();
            let kept = store.read(|tx| Ok(tx.query_row("SELECT id FROM kept", [], |r| r.get::<_, i64>(0))?)).await;
            assert_eq!(kept.unwrap(), 5);
            if kind == Kind::Workspace {
                // Its events have places far above any that a tab knows, so whoever comes with one gets a `reset`.
                let events = store.read(|tx| {
                    let sql =
                        "SELECT group_concat(seq || ' ' || type || ' ' || json_extract(payload, '$.workspace.name'))
                               FROM events";
                    Ok((tx.query_row(sql, [], |r| r.get::<_, String>(0))?, newest_seq(tx)?))
                });
                assert_eq!(events.await.unwrap(), ("1000001 workspace.updated Kept".to_string(), 1_000_001));
            }
        }
    }

    /// The copy is for a moot of that version, which knows the workspace by the names of then.
    #[test]
    fn a_copy_speaks_as_its_version() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| dir.path().join(name);
        let kind = Kind::Workspace;
        drop(Store::open_to(&file("moot.db"), kind, &kind.migrations()[..4], Clock::default()).unwrap());
        drop(Store::open(&file("moot.db"), kind, Clock::default()).unwrap());
        let copy = Connection::open(file("moot.db.v4")).unwrap();
        let payload = copy.query_row("SELECT payload FROM events", [], |r| r.get::<_, String>(0)).unwrap();
        let payload: serde_json::Value = serde_json::from_str(&payload).unwrap();
        let fields: Vec<_> = payload["workspace"].as_object().unwrap().keys().collect();
        assert_eq!(fields, ["name", "general_id", "created_at"]);
    }

    /// The copy is that of the last time, and what a crash left in the middle of one is no trouble.
    #[test]
    fn an_earlier_copy_gives_way() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| dir.path().join(name);
        let kind = Kind::Workspace;
        let have = kind.migrations().len();
        drop(Store::open(&file("moot.db"), kind, Clock::default()).unwrap());
        for name in [format!("moot.db.v{have}"), format!("moot.db.v{have}.part")] {
            fs::write(file(&name), "from another time").unwrap();
        }
        drop(Store::open_to(&file("moot.db"), kind, &next(kind), Clock::default()).unwrap());
        assert_eq!(version_in(&file(&format!("moot.db.v{have}"))), have);
        assert!(!file(&format!("moot.db.v{have}.part")).exists());

        // Neither a new database nor one of this version is copied.
        fs::remove_file(file(&format!("moot.db.v{have}"))).unwrap();
        for _ in 0..2 {
            drop(Store::open(&file("new.db"), kind, Clock::default()).unwrap());
        }
        let made = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
        assert_eq!(made.filter(|name| name.contains(".v")).count(), 0);
    }

    #[test]
    fn without_a_copy_nothing_changes() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("moot.db");
        let kind = Kind::Workspace;
        let copy = format!("moot.db.v{}", kind.migrations().len());
        drop(Store::open(&db, kind, Clock::default()).unwrap());
        let before = fs::read(&db).unwrap();
        // Nothing can take the place of a folder with something in it.
        fs::create_dir_all(dir.path().join(&copy).join("x")).unwrap();
        let open = || Store::open_to(&db, kind, &next(kind), Clock::default());
        let Err(e) = open() else { panic!("it was opened") };
        let start = "Cannot copy the database before the upgrade, so nothing was changed: ";
        assert!(e.to_string().starts_with(start), "{e}");
        assert!(fs::read(&db).unwrap() == before, "the file changed");
        assert!(!dir.path().join(format!("{copy}.part")).exists());

        fs::remove_dir_all(dir.path().join(&copy)).unwrap();
        drop(open().unwrap());
        assert_eq!(version_in(&db), kind.migrations().len() + 1);
    }

    /// Else a write that reads first does not wait for a write of another process, but fails at once with "busy".
    #[tokio::test]
    async fn a_write_has_the_database_from_its_start() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("moot.db");
        let store = Store::open(&path, Kind::Workspace, Clock::default()).unwrap();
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
                let seq = self.1.lock().unwrap().query_row("SELECT max(seq) FROM events", [], |r| r.get(0)).unwrap();
                self.2.lock().unwrap().push((taken, seq));
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("moot.db");
        let store = Store::open(&path, Kind::Workspace, Clock::default()).unwrap();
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

    /// Words are found in what was written before there was a search, and the index follows every change.
    #[test]
    fn the_index_of_words_has_the_older_messages_too() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = Connection::open(dir.path().join("moot.db")).unwrap();
        let files = Kind::Workspace.migrations();
        migrate(&mut conn, &files[..1]).unwrap();
        let old = "INSERT INTO users (id, kind, handle, name, role, created_at) VALUES (1, 'bot', 'ada', 'Ada', 'member', 0);
                   INSERT INTO channels (id, kind, name, created_by, created_at) VALUES (1, 'public', 'general', 1, 0);
                   INSERT INTO messages (id, channel_id, user_id, text, created_at) VALUES (1, 1, 1, 'The Café opens', 0)";
        conn.execute_batch(old).unwrap();
        migrate(&mut conn, files).unwrap();
        let found = |conn: &Connection, word: &str| -> i64 {
            let sql = "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH ?1";
            conn.query_row(sql, [word], |r| r.get(0)).unwrap()
        };
        assert_eq!((found(&conn, "cafe"), found(&conn, "bakery")), (1, 0));
        conn.execute_batch("UPDATE messages SET text = 'The bakery opens'").unwrap();
        assert_eq!((found(&conn, "cafe"), found(&conn, "bakery")), (0, 1));
        conn.execute_batch("DELETE FROM messages").unwrap();
        assert_eq!(found(&conn, "bakery"), 0);
        conn.execute_batch("INSERT INTO messages_fts (messages_fts, rank) VALUES ('integrity-check', 1)").unwrap();
    }

    #[test]
    fn invite_ids_continue_above_retained_invites_and_actions_after_upgrade() {
        let files = Kind::Workspace.migrations();
        for (old, recorded, next) in [(Some(8), 3, 9), (Some(8), 15, 16), (None, 15, 16)] {
            let mut conn = Connection::open_in_memory().unwrap();
            conn.pragma_update(None, "foreign_keys", true).unwrap();
            migrate(&mut conn, &files[..13]).unwrap();
            conn.execute_batch(
                "INSERT INTO users (id, account, kind, handle, name, created_at)
                 VALUES (1, zeroblob(16), 'human', 'ada', 'Ada', 0);
                 INSERT INTO actions (time, key, op, \"on\", target_id) VALUES (0, 'session', 'token.revoke', 'token', 99);",
            ).unwrap();
            conn.execute(
                "INSERT INTO actions (time, key, op, \"on\", target_id) VALUES (0, 'session', 'invite.revoke', 'invite', ?1)",
                [recorded],
            ).unwrap();
            if let Some(id) = old {
                conn.execute(
                    "INSERT INTO invites (id, hash, created_by, created_at, expires_at, max_uses, uses, revoked_at)
                     VALUES (?1, x'01', 1, 2, 8, 4, 3, 6)",
                    [id],
                )
                .unwrap();
            }
            migrate(&mut conn, files).unwrap();
            if old.is_some() {
                let sql = "SELECT id FROM invites WHERE hash = x'01' AND created_by = 1 AND created_at = 2
                           AND expires_at = 8 AND max_uses = 4 AND uses = 3 AND revoked_at = 6";
                assert_eq!(conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap(), 8);
                assert!(conn.execute("UPDATE invites SET uses = 5", []).is_err());
                assert!(conn.execute("UPDATE invites SET created_by = 2", []).is_err());
                assert!(conn.execute("UPDATE invites SET hash = 'text'", []).is_err());
            }
            let insert =
                "INSERT INTO invites (hash, created_by, created_at, expires_at) VALUES (x'02', 1, 4, 8) RETURNING id";
            assert_eq!(conn.query_row(insert, [], |r| r.get::<_, i64>(0)).unwrap(), next);
            assert!(conn.query_row(insert, [], |r| r.get::<_, i64>(0)).is_err());
        }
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
