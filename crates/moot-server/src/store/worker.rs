//! A single Durable Object, with its own local SQL and synchronous transaction runner.
mod bind;
#[cfg(feature = "worker-checks")]
pub mod checks;
mod events;
mod files;
mod messages;
mod migrations;
mod worker_row;

use std::cell::RefCell;

use crate::Clock;
use bind::{Bind, params};
pub use events::{Frame, Live, Out, Page, Sent, events_after, newest_seq};
pub use files::{
    NewFile, add_file, all_named, attach, avatar_of, is_avatar, is_named, is_upload_of, loose_file, remove_file,
    set_avatar,
};
use js_sys::wasm_bindgen::{JsCast, JsValue, closure::ScopedClosure};
use js_sys::{Array, Function};
pub use messages::{
    Part, Search, add_message, channel_of_message, delete_message, edit_message, fts_query, message, message_count,
    message_with_nonce, messages, newest_message, root_of, search, set_mentions, thread_of, thread_with,
};
pub use migrations::Kind;
pub use worker_row::Row;

/// Never transport a JS exception: a driver can include the statement and bound values in it.
#[derive(Debug)]
pub enum QueryError {
    Storage,
    Value,
    Missing,
}

#[derive(Debug)]
pub enum Error {
    Query(QueryError),
    Storage,
    Value,
    WrongSchema,
    Newer,
}

pub type Result<T> = std::result::Result<T, Error>;
type QueryResult<T> = std::result::Result<T, QueryError>;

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
    kind: Kind,
    // Reject nested transactions, including a write between two frames of the same commit.
    turn: RefCell<()>,
    run: Function,
    exec: Function,
}

impl Store {
    /// Both functions are bound to the same object's storage, never supplied by a request.
    pub fn open(kind: Kind, run: Function, exec: Function) -> Result<Self> {
        let store = Self { kind, turn: RefCell::new(()), run, exec };
        store.transaction(false, |tx| migrate(tx, kind))?;
        Ok(store)
    }

    /// Opening succeeds only at this exact version.
    pub fn version(&self) -> usize {
        self.kind.migrations().len()
    }

    pub fn read<T>(&self, work: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let _turn = self.turn.try_borrow_mut().map_err(|_| Error::Storage)?;
        self.transaction(true, work)
    }

    /// Publish only once the owner has committed, still in the same synchronous turn.
    pub fn write<T>(
        &self,
        work: impl FnOnce(&Transaction, &mut Out) -> Result<T>,
        mut publish: impl FnMut(Live),
    ) -> Result<T> {
        let _turn = self.turn.try_borrow_mut().map_err(|_| Error::Storage)?;
        let mut out = Out::default();
        let (value, frames) = self.transaction(false, |tx| {
            let value = work(tx, &mut out)?;
            if self.kind == Kind::Server && !out.events.is_empty() {
                return Err(Error::WrongSchema);
            }
            Ok((value, out.save_events(tx, Clock.now())?))
        })?;
        for item in frames.into_iter().map(Live::Event).chain(out.check.into_iter().map(Live::Check)) {
            publish(item);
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
                let outcome = work(&Transaction { exec: &self.exec });
                let ok = outcome.is_ok();
                result = Some(outcome);
                ok
            };
            let callback = ScopedClosure::<dyn FnMut() -> bool>::borrow_mut_aborting(&mut once);
            self.run.call2(&JsValue::UNDEFINED, callback.as_ref(), &read_only.into())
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

impl Statement<'_> {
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

/// workerd refuses PRAGMA user_version. The stamp and every pending file commit together.
fn migrate(tx: &Transaction, kind: Kind) -> Result<()> {
    let name = match kind {
        Kind::Server => "server",
        Kind::Workspace => "workspace",
    };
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
        let used: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*' AND name NOT GLOB '_cf_*')",
            [],
            |r| r.get(0),
        )?;
        if used {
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
