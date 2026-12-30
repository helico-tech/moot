//! Physical cleanup only. Authorization and invite errors use the original rows and the request clock.
use super::{Result, Transaction, invites::ENDED, tokens::UNUSED};
use moot_api::Time;

/// The two scalar reads start at the first key of their respective expiry indexes.
pub fn membership_expiry(tx: &Transaction) -> Result<Option<Time>> {
    let sql = "SELECT
        (SELECT coalesce(revoked_at, expires_at) FROM invites ORDER BY coalesce(revoked_at, expires_at) LIMIT 1),
        (SELECT coalesce(last_used_at, created_at) FROM tokens WHERE human = 1
         ORDER BY coalesce(last_used_at, created_at) LIMIT 1)";
    let (invite, token): (Option<i64>, Option<i64>) = tx.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(invite.map(|at| Time(at + ENDED)).into_iter().chain(token.map(|at| Time(at + UNUSED))).min())
}

/// At most one page per index. A wrong hint can neither delete a bot's token nor stall the next page.
pub fn expire_membership(tx: &Transaction, now: Time) -> Result<Option<Time>> {
    const BATCH: i64 = 64;
    tx.execute(
        "DELETE FROM invites WHERE id IN (SELECT id FROM invites WHERE coalesce(revoked_at, expires_at) <= ?1
         ORDER BY coalesce(revoked_at, expires_at) LIMIT ?2)",
        [now.0 - ENDED, BATCH],
    )?;
    let due = "id IN (SELECT id FROM tokens WHERE human = 1 AND coalesce(last_used_at, created_at) <= ?1
               ORDER BY coalesce(last_used_at, created_at) LIMIT ?2)";
    let person = "EXISTS (SELECT 1 FROM users WHERE id = tokens.user_id AND kind = 'human')";
    let cutoff = now.0 - UNUSED;
    let repaired = tx.execute(&format!("UPDATE tokens SET human = 0 WHERE {due} AND NOT {person}"), [cutoff, BATCH])?;
    tx.execute(&format!("DELETE FROM tokens WHERE {due} AND {person}"), [cutoff, BATCH - repaired as i64])?;
    membership_expiry(tx)
}
