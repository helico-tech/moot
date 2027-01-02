//! Why a statement failed, in words for the log. Never those of rusqlite: they have the whole statement in them, or a value.

use rusqlite::Error as E;
use rusqlite::ffi::code_to_str;
use rusqlite::types::Type;

use crate::log::{Cause, Own};

/// What is broken in a statement, without the statement.
fn known(text: &str) -> Option<&'static str> {
    // In an INSERT a column that is not there has other words.
    let known = [
        ("no such column", "no such column"),
        ("has no column named", "no such column"),
        ("no such table", "no such table"),
        ("syntax error", "syntax error"),
    ];
    known.into_iter().find(|(said, _)| text.contains(said)).map(|(_, word)| word)
}

fn kind(of: Type) -> Own {
    match of {
        Type::Null => "Null",
        Type::Integer => "Integer",
        Type::Real => "Real",
        Type::Text => "Text",
        Type::Blob => "Blob",
    }
    .into()
}

impl From<&E> for Cause {
    fn from(e: &E) -> Self {
        match e {
            E::SqliteFailure(code, text) => {
                text.as_deref().and_then(known).unwrap_or_else(|| code_to_str(code.extended_code.get())).into()
            }
            E::SqlInputError { error, msg, .. } => {
                known(msg).unwrap_or_else(|| code_to_str(error.extended_code.get())).into()
            }
            E::FromSqlConversionFailure(at, of, _) => {
                Own::says("column {} does not fit, it is {}", &[(*at).into(), kind(*of)]).into()
            }
            E::InvalidColumnType(at, _, of) => {
                Own::says("column {} has another type, {}", &[(*at).into(), kind(*of)]).into()
            }
            E::IntegralValueOutOfRange(at, _) => {
                Own::says("column {} has a number that is too large", &[(*at).into()]).into()
            }
            E::ToSqlConversionFailure(reason)
                if let Some(pg) = reason.downcast_ref::<super::transaction::PostgresFailure>() =>
            {
                pg.0.into()
            }
            E::QueryReturnedNoRows => "no row".into(),
            _ => "another error of SQLite".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::time::Duration;

    use rusqlite::Connection;

    use super::*;
    use crate::store::Error;

    /// What every error that `store` can meet says. The marker stands for what somebody wrote.
    #[test]
    fn a_cause_has_nothing_of_anybody() {
        let _turn = crate::log::disk::TURN.blocking_lock();
        const MARKER: &str = "PRIVATE";
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE messages (id INTEGER PRIMARY KEY, text TEXT UNIQUE NOT NULL CHECK (length(text) < 100), kind TEXT);
             INSERT INTO messages VALUES (1, 'PRIVATE words', '\"PRIVATE\"');",
        )
        .unwrap();
        let one = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap_err();
        let run = |sql: &str| db.execute(sql, []).unwrap_err();
        // As `store` reads a word out of JSON.
        let word = |row: &rusqlite::Row| {
            let text: String = row.get(0)?;
            serde_json::from_str::<moot_api::Role>(&text)
                .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, e.into()))
        };
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("moot.db");
        std::fs::write(&file, "PRIVATE words, and no database at all").unwrap();
        let broken = Connection::open(&file).and_then(|db| db.query_row("SELECT 1 FROM sqlite_schema", [], |_| Ok(())));
        let held = Connection::open(folder.path().join("held.db")).unwrap();
        held.execute_batch("CREATE TABLE a (b); BEGIN IMMEDIATE").unwrap();
        let second = Connection::open(folder.path().join("held.db")).unwrap();
        second.busy_timeout(Duration::ZERO).unwrap();
        let full = Connection::open_in_memory().unwrap();
        full.execute_batch("PRAGMA max_page_count = 2; CREATE TABLE a (b)").unwrap();
        let too_much = full.execute("INSERT INTO a VALUES (zeroblob(100000))", []).unwrap_err();
        db.execute_batch("PRAGMA query_only = ON").unwrap();
        let read_only = run("INSERT INTO messages VALUES (2, 'PRIVATE', '')");
        db.execute_batch("PRAGMA query_only = OFF").unwrap();
        for (e, says) in [
            (one("SELECT lost FROM messages WHERE text = 'PRIVATE words'"), "no such column"),
            (one("INSERT INTO messages (lost) VALUES ('PRIVATE words')"), "no such column"),
            (one("SELECT * FROM lost WHERE text = 'PRIVATE words'"), "no such table"),
            (one("SELEC 'PRIVATE words'"), "syntax error"),
            (one("SELECT id FROM messages WHERE text = 'PRIVATE'"), "no row"),
            (one("SELECT text FROM messages"), "column 0 has another type, Text"),
            (one("SELECT NULL FROM messages"), "column 0 has another type, Null"),
            (db.query_row("SELECT kind FROM messages", [], word).unwrap_err(), "column 0 does not fit, it is Text"),
            (
                db.query_row("SELECT 300 FROM messages", [], |row| row.get::<_, u8>(0)).unwrap_err(),
                "column 0 has a number that is too large",
            ),
            (run("INSERT INTO messages VALUES (2, 'PRIVATE words', '')"), "constraint failed"),
            (run("INSERT INTO messages VALUES (2, NULL, 'PRIVATE')"), "constraint failed"),
            (run("INSERT INTO messages VALUES (1, 'PRIVATE', 'PRIVATE')"), "constraint failed"),
            (
                db.query_row("SELECT id FROM messages WHERE text = ?1", [], |_| Ok(())).unwrap_err(),
                "another error of SQLite",
            ),
            (
                db.query_row("SELECT id FROM messages", [], |row| row.get::<_, i64>("PRIVATE")).unwrap_err(),
                "another error of SQLite",
            ),
            (broken.unwrap_err(), "file is not a database"),
            (second.execute("INSERT INTO a VALUES (1)", []).unwrap_err(), "database is locked"),
            (too_much, "database or disk is full"),
            (read_only, "attempt to write a readonly database"),
        ] {
            let sentence = e.to_string();
            let e = Error::from(e);
            assert_eq!((Cause::from(&e).to_string(), e.to_string()), (says.into(), says.into()), "{sentence}");
            assert!(!says.contains(MARKER));
        }
        let broken = serde_json::from_str::<moot_api::Role>("\n  \"PRIVATE\"").unwrap_err();
        assert_eq!(Cause::from(&broken).to_string(), "JSON, line 2, column 11");
        let of_the_system = io::Error::from_raw_os_error(2);
        assert_eq!(Cause::from(&of_the_system).to_string(), "No such file or directory (os error 2)");
        // One that a library made can quote anything.
        assert_eq!(Cause::from(&io::Error::other(MARKER)).to_string(), "other error");
        let refused = Error::from(moot_api::ApiError::new(moot_api::ErrorCode::NotFound, MARKER));
        assert_eq!(Cause::from(&refused).to_string(), "not_found");
        let of_a_start = Error::Start(MARKER.into());
        assert!(!Cause::from(&of_a_start).to_string().contains(MARKER));
    }
}
