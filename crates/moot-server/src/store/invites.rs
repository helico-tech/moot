use moot_api::{ApiError, ErrorCode, Invite, Time};

use super::{
    OptionalExtension, QueryResult, Result, Row, Transaction,
    bind::{comparison, params},
};

/// What an `Invite` is made from, in the order `invite_of` reads it.
const INVITE: &str = "id, created_by, created_at, expires_at, max_uses, uses";
/// Whether an invite still lets people in, when `?1` is the time.
const OPEN: &str = "revoked_at IS NULL AND uses < max_uses AND expires_at > ?1";

fn invite_of(r: &Row) -> QueryResult<Invite> {
    Ok(Invite {
        id: r.get(0)?,
        created_by: r.get(1)?,
        created_at: Time(r.get(2)?),
        expires_at: Time(r.get(3)?),
        max_uses: r.get(4)?,
        uses: r.get(5)?,
    })
}

/// `hash` is that of the token in the link: see [`crate::secrets::hash`].
pub fn add_invite(
    tx: &Transaction,
    hash: &[u8; 32],
    created_by: i64,
    now: Time,
    expires_at: Time,
    max_uses: u32,
) -> Result<Invite> {
    let sql = format!(
        "INSERT INTO invites (hash, created_by, created_at, expires_at, max_uses)
         VALUES (?1, ?2, ?3, ?4, ?5) RETURNING {INVITE}"
    );
    Ok(tx.query_row(&sql, params![hash, created_by, now.0, expires_at.0, max_uses], invite_of)?)
}

/// The invites that still work, newest first: those of one person, or of everyone.
pub fn open_invites(tx: &Transaction, of: Option<i64>, now: Time) -> Result<Vec<Invite>> {
    let sql = format!(
        "SELECT {INVITE} FROM invites WHERE {OPEN} AND (CAST(?2 AS BIGINT) IS NULL OR created_by = ?2) ORDER BY id DESC"
    );
    Ok(tx.prepare_cached(&sql)?.query_map(params![now.0, of], invite_of)?.collect::<QueryResult<_>>()?)
}

/// One invite. `None`: it lets nobody in any more. With `of`, only one that this person made: any other does not exist for them.
pub fn invite(tx: &Transaction, id: i64, of: Option<i64>, now: Time) -> Result<Option<Invite>> {
    let sql = format!(
        "SELECT {INVITE}, {OPEN} FROM invites WHERE id = CAST(?2 AS BIGINT) AND (CAST(?3 AS BIGINT) IS NULL OR created_by = ?3)"
    );
    let found =
        tx.prepare_cached(&sql)?.query_row(params![now.0, comparison(id), of], |r| Ok((invite_of(r)?, r.get(6)?)));
    let found: Option<(Invite, bool)> = found.optional()?;
    let (invite, open) = found.ok_or_else(|| ApiError::new(ErrorCode::NotFound, "That invite doesn’t exist."))?;
    Ok(open.then_some(invite))
}

/// From here on nobody can join with it. One that has ended already stays as it is. `of` as in [`invite`].
pub fn revoke_invite(tx: &Transaction, id: i64, of: Option<i64>, now: Time) -> Result<bool> {
    invite(tx, id, of, now)?;
    Ok(tx.execute(
        &format!("UPDATE invites SET revoked_at = ?1 WHERE id = CAST(?2 AS BIGINT) AND {OPEN}"),
        params![now.0, comparison(id)],
    )? != 0)
}

/// The same for every invite that still works.
pub fn revoke_open_invites(tx: &Transaction, now: Time) -> Result<()> {
    tx.execute(&format!("UPDATE invites SET revoked_at = ?1 WHERE {OPEN}"), [now.0])?;
    Ok(())
}

/// The invite behind the token with this hash, or why it lets nobody in.
pub fn invite_behind(tx: &Transaction, hash: &[u8; 32], now: Time) -> Result<Invite> {
    match find_invite(tx, hash, now)? {
        (invite, None) => Ok(invite),
        (_, Some(why)) => Err(ApiError::new(ErrorCode::Gone, why).into()),
    }
}

/// The same, also when it has ended: then with how it did.
pub fn find_invite(tx: &Transaction, hash: &[u8; 32], now: Time) -> Result<(Invite, Option<&'static str>)> {
    let sql = format!("SELECT {INVITE}, revoked_at IS NOT NULL FROM invites WHERE hash = ?1");
    let found = tx.prepare_cached(&sql)?.query_row([hash], |r| Ok((invite_of(r)?, r.get(6)?))).optional()?;
    let Some((invite, revoked)) = found else {
        return Err(ApiError::new(ErrorCode::NotFound, "This invite link doesn’t work.").into());
    };
    // In this order: one that was used up or cancelled in time did not end because it was too old.
    let why = if revoked {
        Some("This invite was cancelled.")
    } else if invite.uses >= invite.max_uses {
        Some("This invite was already used.")
    } else if invite.expires_at <= now {
        Some("This invite has expired.")
    } else {
        None
    };
    Ok((invite, why))
}

/// One more has joined with it.
pub fn count_use(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("UPDATE invites SET uses = uses + 1 WHERE id = ?1", [id])?;
    Ok(())
}

/// How long an invite is still there after its end, to say what became of it: 30 days.
#[cfg(not(target_arch = "wasm32"))]
const ENDED: i64 = 30 * 86_400_000;

/// One that was used up counts from the day on which it would have expired: when the last one joined is not written down.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn remove_old_invites(tx: &Transaction, now: Time) -> Result<()> {
    tx.execute("DELETE FROM invites WHERE coalesce(revoked_at, expires_at) <= ?1", [now.0 - ENDED])?;
    Ok(())
}
