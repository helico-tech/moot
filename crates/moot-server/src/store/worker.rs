//! A single Durable Object, with its own local SQL and synchronous transaction runner.
pub mod access_expiry;
pub mod access_keys;
mod account_tokens;
mod accounts;
mod actions;
mod bind;
mod channels;
#[cfg(feature = "worker-checks")]
pub mod checks;
mod diagnostics;
mod events;
mod files;
mod invites;
pub mod lifecycle;
mod messages;
mod migrations;
mod passkeys;
mod people;
mod push;
pub mod push_expiry;
pub mod push_queue;
mod reactions;
mod temporary_log;
mod timings;
mod tokens;
pub mod upload_cleanup;
pub mod uploads;
mod webhooks;
mod worker_expiry;
mod worker_limits;
mod worker_row;
mod workspaces;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::Clock;
pub use account_tokens::*;
pub use accounts::*;
pub use actions::{Actor, actions, links_made};
use bind::{Bind, params};
pub use channels::{
    Door, add_channel, add_dm, add_member, archive, can_read, channel, channel_for, channels, channels_of, dm, dm_key,
    door, is_channel, mark_read, member, members, membership, name_workspace, notified, posts_by_webhook, readable,
    remove_member, rename_workspace, set_notify, set_place, update_channel, workspace, workspace_name,
};
pub use diagnostics::{WebhookReport, problems};
pub use events::{Frame, Live, Out, Page, Sent, event_expiry, events_after, expire_events, list_events, newest_seq};
pub(crate) use files::MAX_LOOSE_BYTES;
pub use files::{
    NewFile, add_file, all_named, attach, avatar_of, check_upload_size, file_for, is_avatar, is_named, is_upload_of,
    loose_file, remove_file, remove_loose_files, set_avatar,
};
pub use invites::{
    add_invite, count_use, find_invite, invite, invite_behind, open_invites, revoke_invite, revoke_open_invites,
};
use js_sys::wasm_bindgen::{JsCast, JsValue, closure::ScopedClosure};
use js_sys::{Array, Function};
pub use messages::{
    Part, Search, add_message, channel_of_message, delete_message, edit_message, fts_query, message, message_count,
    message_for, message_with_nonce, messages, newest_message, root_of, search, set_mentions, thread_of, thread_with,
};
pub use migrations::Kind;
use moot_api::{ApiError, DID_NOT_WORK, ErrorCode};
pub use passkeys::{
    Known, add_passkey, credential_ids, known_passkey, passkey_hosts, passkeys, remove_passkey, rename_passkey,
    use_passkey,
};
use people::id_in;
pub use people::{
    NewUser, add_user, deactivate, demo_people, handle_changes, is_bot_of_webhook, is_deactivated, is_handle_of_bot,
    is_handle_taken, is_last_owner, known_here, me, people, reactivate, set_handles, set_profile, set_role, uid_of,
    user, user_of_account, users,
};
pub(crate) use people::{bot_rename, find_user, forget_rename, no_user, remember_rename};
pub use push::*;
pub use reactions::{add_reaction, remove_reaction};
pub use temporary_log::LogRun;
pub use timings::Timing;
pub use tokens::*;
pub use webhooks::{
    Delivery, Due, Hook, PendingHook, Way, add_webhook, delivered, leave_channels, next_for, outgoing, passed_over,
    pending_hooks, record_delivery, remove_webhook, waiting_for, webhook, webhook_behind, webhook_failed,
    webhook_heads, webhook_retry, webhooks,
};
pub use webhooks::{webhook_queues, webhook_recovery, webhook_tries, webhook_warnings};
pub use worker_expiry::{expire_membership, membership_expiry};
pub use worker_limits::AddressLimit;
pub use worker_row::Row;
pub use workspaces::{
    Place, add_membership, add_workspace, all_workspaces, call_workspace, delete_workspace, deleted_workspaces,
    deleted_workspaces_of, make_ready, open_workspaces, remove_deleted, remove_unready, restore_workspace,
    set_membership, set_memberships, workspace_at, workspaces, workspaces_of, workspaces_of_session,
};

/// Never transport a JS exception: a driver can include the statement and bound values in it.
#[derive(Debug)]
pub enum QueryError {
    Storage,
    Value,
    Missing,
}

#[derive(Debug)]
pub enum Error {
    Api(ApiError),
    RebaseMaker(worker_limits::MakerCorrection),
    Query(QueryError),
    Storage,
    Value,
    WrongSchema,
    Newer,
    /// Storage failed after the schema was confirmed compatible. The alarm may arm a retry.
    RetryOpen,
}

pub type Result<T> = std::result::Result<T, Error>;
impl Error {
    /// Storage refused, such as a write to a full database. Not a refusal of ours or a wrong value.
    pub fn is_storage(&self) -> bool {
        matches!(self, Self::Storage | Self::Query(QueryError::Storage))
    }
}

type QueryResult<T> = std::result::Result<T, QueryError>;

impl From<ApiError> for Error {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        match error {
            Error::Api(error) => error,
            _ => Self::new(ErrorCode::Internal, DID_NOT_WORK),
        }
    }
}

impl From<QueryError> for Error {
    fn from(error: QueryError) -> Self {
        Self::Query(error)
    }
}

trait OptionalExtension<T> {
    fn optional(self) -> QueryResult<Option<T>>;
}

impl<T> OptionalExtension<T> for QueryResult<T> {
    fn optional(self) -> QueryResult<Option<T>> {
        match self {
            Err(QueryError::Missing) => Ok(None),
            other => other.map(Some),
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::Value
    }
}

pub struct Store {
    owner: Rc<Owner>,
    action: Option<ActionSink>,
}

struct ActionSink {
    repair: Option<([u8; 32], i64)>,
    publish: Box<dyn Fn(crate::log::event::action::done) -> Option<moot_api::Time>>,
}

struct Owner {
    kind: Kind,
    // Reject nested transactions, including a write between two frames of the same commit.
    turn: RefCell<()>,
    changes: Cell<(u32, bool)>,
    /// Calls that storage could not count.
    unstored: worker_limits::Unstored,
    run: Function,
    exec: Function,
}

impl Store {
    /// Both functions are bound to the same object's storage, never supplied by a request.
    pub fn open(kind: Kind, run: Function, exec: Function) -> Result<Self> {
        let store = Self {
            owner: Rc::new(Owner {
                kind,
                turn: RefCell::new(()),
                changes: Cell::default(),
                unstored: Default::default(),
                run,
                exec,
            }),
            action: None,
        };
        let mut compatible = false;
        store.transaction(false, |tx| migrate(tx, kind, &mut compatible)).map_err(|error| match error {
            Error::Storage | Error::Query(QueryError::Storage) if compatible => Error::RetryOpen,
            other => other,
        })?;
        Ok(store)
    }

    /// Only this turn's writes have this sink. The SQL runner and reentry guard stay with the owner.
    /// During a repair the sink returns its observed time, or None once the override is invalid.
    pub fn with_actions(
        &self,
        repair: Option<&LogRun>,
        publish: impl Fn(crate::log::event::action::done) -> Option<moot_api::Time> + 'static,
    ) -> Self {
        let repair = repair.map(|run| (run.version, run.generation));
        Self { owner: self.owner.clone(), action: Some(ActionSink { repair, publish: Box::new(publish) }) }
    }

    /// Count live publications, not transactions. Credential changes also require an immediate check.
    pub fn take_changes(&self) -> (u32, bool) {
        self.owner.changes.take()
    }

    pub fn kind(&self) -> Kind {
        self.owner.kind
    }

    /// Opening succeeds only at this exact version.
    pub fn version(&self) -> usize {
        self.kind().migrations().len()
    }

    pub fn read<T>(&self, work: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let _turn = self.owner.turn.try_borrow_mut().map_err(|_| Error::Storage)?;
        self.transaction(true, work)
    }

    /// Publish only once the owner has committed, still in the same synchronous turn.
    pub fn write<T>(
        &self,
        work: impl FnOnce(&Transaction, &mut Out) -> Result<T>,
        mut publish: impl FnMut(Live),
    ) -> Result<T> {
        let _turn = self.owner.turn.try_borrow_mut().map_err(|_| Error::Storage)?;
        let mut out = Out::default();
        let written = self.transaction(false, |tx| {
            let value = work(tx, &mut out)?;
            let server = self.kind() == Kind::Server;
            if (server && !out.events.is_empty()) || out.action.as_ref().is_some_and(|a| a.is_server() != server) {
                return Err(Error::WrongSchema);
            }
            Ok((value, out.save(tx, Clock.now())?))
        });
        let (value, frames) = match written {
            // The creation rolled back. Only the refused bucket's clock correction may survive.
            Err(Error::RebaseMaker(clock)) => return Err(self.transaction(false, |tx| clock.correct(tx))?.into()),
            // The runner may have lost a commit receipt. Revalidate readers against storage;
            // never publish speculative events or treat uncertainty as a revocation.
            Err(Error::Storage) if !out.check.is_empty() => {
                self.owner.changes.set((self.owner.changes.get().0, true));
                return Err(Error::Storage);
            }
            other => other?,
        };
        let observation = self.action.as_ref().and_then(|sink| {
            let action = out.action.and_then(actions::Change::server_action)?;
            let seen = (sink.publish)(action);
            Some((sink.repair?, seen))
        });
        for item in frames.into_iter().map(Live::Event).chain(out.check.into_iter().map(Live::Check)) {
            let (count, check) = self.owner.changes.get();
            self.owner.changes.set((count.saturating_add(1), check || matches!(item, Live::Check(_))));
            publish(item);
        }
        if let Some(((version, generation), seen)) = observation {
            // Commit the observation before the next await, never inside the publication guard.
            drop(_turn);
            let _ = temporary_log::observe_repair(self, version, generation, seen);
        }
        Ok(value)
    }

    /// The callback cannot escape or suspend. A Rust refusal must throw *inside* the JS transaction.
    /// On success even the last statement can still roll back until the runner returns.
    fn transaction<T>(&self, read_only: bool, work: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut work = Some(work);
        let mut result = None;
        let returned = {
            let mut once = || {
                let Some(work) = work.take() else {
                    result = Some(Err(Error::Storage));
                    return false;
                };
                let outcome =
                    work(&Transaction { exec: &self.owner.exec, writable: (!read_only).then_some(self.kind()) });
                let ok = outcome.is_ok();
                result = Some(outcome);
                ok
            };
            let callback = ScopedClosure::<dyn FnMut() -> bool>::borrow_mut_aborting(&mut once);
            self.owner.run.call2(&JsValue::UNDEFINED, callback.as_ref(), &read_only.into())
        };
        match (result, returned) {
            (Some(Ok(value)), Ok(committed)) if committed.as_bool() == Some(true) => Ok(value),
            (Some(Err(error)), _) => Err(error),
            _ => Err(Error::Storage),
        }
    }
}

pub struct Transaction<'a> {
    exec: &'a Function,
    writable: Option<Kind>,
}

impl Transaction<'_> {
    pub(crate) fn is_postgres(&self) -> bool {
        false
    }

    pub fn prepare_cached<'a>(&'a self, sql: &'a str) -> QueryResult<Statement<'a>> {
        Ok(Statement { exec: self.exec, sql })
    }

    pub fn prepare<'a>(&'a self, sql: &'a str) -> QueryResult<Statement<'a>> {
        self.prepare_cached(sql)
    }

    pub fn query_row<T>(
        &self,
        sql: &str,
        values: impl Bind,
        map: impl FnOnce(&Row) -> QueryResult<T>,
    ) -> QueryResult<T> {
        self.prepare_cached(sql)?.query_row(values, map)
    }

    pub fn execute(&self, sql: &str, values: impl Bind) -> QueryResult<usize> {
        self.prepare_cached(sql)?.execute(values)
    }
}

pub struct Statement<'a> {
    exec: &'a Function,
    sql: &'a str,
}

pub(super) struct Rows {
    rows: Array,
    next: u32,
}

impl Rows {
    pub(super) fn next(&mut self) -> QueryResult<Option<Row>> {
        if self.next >= self.rows.length() {
            return Ok(None);
        }
        let row = Row::of(self.rows.get(self.next))?;
        self.next += 1;
        Ok(Some(row))
    }
}

impl Statement<'_> {
    pub(super) fn query(&mut self, values: impl Bind) -> QueryResult<Rows> {
        Ok(Rows { rows: self.rows(values)?, next: 0 })
    }

    pub fn execute(&mut self, values: impl Bind) -> QueryResult<usize> {
        self.rows(values)?;
        Statement { exec: self.exec, sql: "SELECT changes()" }.query_row([], |r| r.get(0))
    }

    pub fn exists(&mut self, values: impl Bind) -> QueryResult<bool> {
        Ok(self.rows(values)?.length() != 0)
    }

    fn rows(&self, values: impl Bind) -> QueryResult<Array> {
        let args = Array::new();
        for value in values.values() {
            args.push(&value.parameter()?);
        }
        self.exec
            .call2(&JsValue::UNDEFINED, &self.sql.into(), &args)
            .and_then(JsCast::dyn_into)
            .map_err(|_| QueryError::Storage)
    }

    pub fn query_row<T>(&mut self, values: impl Bind, map: impl FnOnce(&Row) -> QueryResult<T>) -> QueryResult<T> {
        let rows = self.rows(values)?;
        if rows.length() == 0 {
            return Err(QueryError::Missing);
        }
        map(&Row::of(rows.get(0))?)
    }

    pub fn query_map<T>(
        &mut self,
        values: impl Bind,
        mut map: impl FnMut(&Row) -> QueryResult<T>,
    ) -> QueryResult<impl Iterator<Item = QueryResult<T>>> {
        let rows = self.rows(values)?;
        Ok((0..rows.length()).map(move |i| map(&Row::of(rows.get(i))?)))
    }
}

/// Read back deletions after a lost commit receipt. Check the row, not its expiry.
pub fn session_exists(tx: &Transaction, id: i64) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM sessions WHERE id = ?1")?.exists([id])?)
}

pub fn account_token_exists(tx: &Transaction, account: i64, id: i64) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM tokens WHERE account_id = ?1 AND id = ?2")?.exists([account, id])?)
}

/// workerd refuses PRAGMA user_version. The stamp and every pending file commit together.
/// Probe without creating tables. Workerd may keep its own tables after deleteAll.
pub fn empty(exec: &Function) -> Result<bool> {
    let tx = Transaction { exec, writable: None };
    let sql =
        "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*' AND name NOT GLOB '_cf_*')";
    Ok(tx.query_row(sql, [], |r| r.get(0))?)
}

fn schema_kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Server => "server",
        Kind::Workspace => "workspace",
    }
}

/// Exercise the live writer without changing the stamp. A missing or replaced row is not a success.
pub fn probe_write(tx: &Transaction) -> Result<()> {
    let kind = tx.writable.ok_or(Error::WrongSchema)?;
    let sql = "UPDATE moot_schema SET version = version WHERE singleton = 1 AND kind = ?1 AND version = ?2";
    if tx.execute(sql, params![schema_kind(kind), kind.migrations().len() as i64])? != 1 {
        return Err(Error::WrongSchema);
    }
    Ok(())
}

fn migrate(tx: &Transaction, kind: Kind, compatible: &mut bool) -> Result<()> {
    let name = schema_kind(kind);
    let files = kind.migrations();
    let stamped: bool =
        tx.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = 'moot_schema')", [], |r| r.get(0))?;
    let have = if stamped {
        let (stored, version): (String, usize) =
            tx.query_row("SELECT kind, version FROM moot_schema WHERE singleton = 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if stored != name || version == 0 {
            return Err(Error::WrongSchema);
        }
        version
    } else {
        if !empty(tx.exec)? {
            return Err(Error::WrongSchema);
        }
        tx.execute(
            "CREATE TABLE moot_schema (singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
                    kind TEXT NOT NULL, version INTEGER NOT NULL CHECK(version > 0)) STRICT",
            [],
        )?;
        0
    };
    let pending = files.get(have..).ok_or(Error::Newer)?;
    *compatible = true;
    if pending.is_empty() {
        return Ok(());
    }
    for sql in pending {
        // A trailing comment is not a last statement in workerd. Never split trigger bodies at semicolons.
        tx.prepare_cached(&format!("{sql}\n;\nSELECT 1;"))?.rows([])?;
    }
    tx.execute(
        "INSERT INTO moot_schema VALUES (1, ?1, ?2) ON CONFLICT(singleton) DO UPDATE SET version = excluded.version",
        params![name, files.len() as i64],
    )?;
    Ok(())
}
