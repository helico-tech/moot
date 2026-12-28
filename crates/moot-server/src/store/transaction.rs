//! Borrow the connection only inside its transaction. The writer owns commit and publication.
use std::pin::Pin;

use futures_util::TryStreamExt;
use rusqlite::{Error, Result};
use tokio::runtime::Handle;
use tokio_postgres::{Client, RowStream};

use super::{bind::Bind, row::Row};

pub enum Transaction<'a> {
    Sqlite(&'a rusqlite::Connection),
    Postgres(&'a Client),
}

pub enum Statement<'a> {
    Sqlite(rusqlite::CachedStatement<'a>),
    Postgres(&'a Client, tokio_postgres::Statement),
}

pub enum Rows<'a> {
    Sqlite(rusqlite::Rows<'a>),
    Postgres(Pin<Box<RowStream>>, Option<tokio_postgres::Row>),
}

// A driver's error can include the statement and its values. Keep only the kind of failure.
#[derive(Debug)]
pub(super) struct PostgresFailure(pub(super) &'static str);

impl std::fmt::Display for PostgresFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for PostgresFailure {}

fn failure(error: tokio_postgres::Error) -> Error {
    use tokio_postgres::error::SqlState;
    let reason = match error.code() {
        Some(&SqlState::DISK_FULL) => "Postgres disk full",
        Some(&SqlState::UNDEFINED_COLUMN) => "Postgres: no such column",
        Some(&SqlState::UNDEFINED_TABLE) => "Postgres: no such table",
        Some(&SqlState::UNIQUE_VIOLATION) => "Postgres: duplicate value",
        Some(&SqlState::INSUFFICIENT_PRIVILEGE) => "Postgres: permission denied",
        _ => "Postgres query failed",
    };
    Error::ToSqlConversionFailure(Box::new(PostgresFailure(reason)))
}

impl Transaction<'_> {
    pub(crate) fn is_postgres(&self) -> bool {
        matches!(self, Self::Postgres(_))
    }

    pub fn prepare_cached(&self, sql: &str) -> Result<Statement<'_>> {
        match self {
            Self::Sqlite(db) => db.prepare_cached(sql).map(Statement::Sqlite),
            Self::Postgres(db) => {
                // Shared statements use ?1, ?2, ... exclusively for parameters. Values never enter the SQL.
                let sql = sql.replace('?', "$");
                let stmt = Handle::current().block_on(db.prepare(&sql)).map_err(failure)?;
                Ok(Statement::Postgres(db, stmt))
            }
        }
    }

    pub fn prepare(&self, sql: &str) -> Result<Statement<'_>> {
        self.prepare_cached(sql)
    }

    pub fn execute(&self, sql: &str, values: impl Bind) -> Result<usize> {
        self.prepare_cached(sql)?.execute(values)
    }

    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        match self {
            Self::Sqlite(db) => db.execute_batch(sql),
            Self::Postgres(db) => Handle::current().block_on(db.batch_execute(sql)).map_err(failure),
        }
    }

    pub fn query_row<T>(&self, sql: &str, values: impl Bind, map: impl FnOnce(&Row) -> Result<T>) -> Result<T> {
        self.prepare_cached(sql)?.query_row(values, map)
    }
}

impl Statement<'_> {
    pub fn column_count(&self) -> usize {
        match self {
            Self::Sqlite(stmt) => stmt.column_count(),
            Self::Postgres(_, stmt) => stmt.columns().len(),
        }
    }

    pub fn column_names(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        match self {
            Self::Sqlite(stmt) => Box::new(stmt.column_names()),
            Self::Postgres(_, stmt) => Box::new(stmt.columns().iter().map(|column| column.name())),
        }
    }

    pub fn execute(&mut self, values: impl Bind) -> Result<usize> {
        match self {
            Self::Sqlite(stmt) => stmt.execute(values.sqlite()),
            Self::Postgres(db, stmt) => {
                let params = values.pg(stmt.params())?;
                let args = params.iter().map(|p| p.as_ref() as &(dyn tokio_postgres::types::ToSql + Sync));
                let count = Handle::current().block_on(db.execute_raw(&*stmt, args)).map_err(failure)?;
                usize::try_from(count).map_err(|_| Error::InvalidQuery)
            }
        }
    }

    pub fn query(&mut self, values: impl Bind) -> Result<Rows<'_>> {
        match self {
            Self::Sqlite(stmt) => stmt.query(values.sqlite()).map(Rows::Sqlite),
            Self::Postgres(db, stmt) => {
                let params = values.pg(stmt.params())?;
                let args = params.iter().map(|p| p.as_ref() as &(dyn tokio_postgres::types::ToSql + Sync));
                let rows = Handle::current().block_on(db.query_raw(&*stmt, args)).map_err(failure)?;
                Ok(Rows::Postgres(Box::pin(rows), None))
            }
        }
    }

    pub fn query_row<T>(&mut self, values: impl Bind, map: impl FnOnce(&Row) -> Result<T>) -> Result<T> {
        let mut rows = self.query(values)?;
        let row = rows.next()?.ok_or(Error::QueryReturnedNoRows)?;
        map(&row)
    }

    pub fn exists(&mut self, values: impl Bind) -> Result<bool> {
        Ok(self.query(values)?.next()?.is_some())
    }

    pub fn query_map<T>(
        &mut self,
        values: impl Bind,
        mut map: impl FnMut(&Row) -> Result<T>,
    ) -> Result<impl Iterator<Item = Result<T>>> {
        let mut rows = self.query(values)?;
        Ok(std::iter::from_fn(move || rows.next().transpose().map(|row| row.and_then(|r| map(&r)))))
    }
}

impl Rows<'_> {
    pub fn next(&mut self) -> Result<Option<Row<'_>>> {
        match self {
            Self::Sqlite(rows) => Ok(rows.next()?.map(Row::Sqlite)),
            Self::Postgres(stream, current) => {
                *current = Handle::current().block_on(stream.try_next()).map_err(failure)?;
                Ok(current.as_ref().map(Row::Postgres))
            }
        }
    }
}
