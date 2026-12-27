use moot_api::{ApiError, ErrorCode, Time, Token};
use rusqlite::{OptionalExtension, Row, Transaction};

use super::{Error, Result};

/// What a `Token` is made from, in the order `token_of` reads it.
const TOKEN: &str = "id, user_id, name, created_by, created_at, last_used_at";

fn token_of(r: &Row) -> rusqlite::Result<Token> {
    Ok(Token {
        id: r.get(0)?,
        user_id: r.get(1)?,
        name: r.get(2)?,
        created_by: r.get(3)?,
        created_at: Time(r.get(4)?),
        last_used_at: r.get::<_, Option<i64>>(5)?.map(Time),
    })
}

/// Those of one person or bot, the oldest first.
pub fn tokens_of(tx: &Transaction, user_id: i64) -> Result<Vec<Token>> {
    let mut all = tx.prepare_cached(&format!("SELECT {TOKEN} FROM tokens WHERE user_id = ?1 ORDER BY id"))?;
    Ok(all.query_map([user_id], token_of)?.collect::<rusqlite::Result<_>>()?)
}

pub fn token(tx: &Transaction, id: i64) -> Result<Token> {
    let sql = format!("SELECT {TOKEN} FROM tokens WHERE id = ?1");
    let token = tx.prepare_cached(&sql)?.query_row([id], token_of).optional()?;
    token.ok_or_else(no_token)
}

/// Also for one that belongs to somebody else.
pub fn no_token() -> Error {
    ApiError::new(ErrorCode::NotFound, "That token doesn’t exist.").into()
}

/// From here on it lets nobody in.
pub fn remove_token(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM tokens WHERE id = ?1", [id])?;
    Ok(())
}
