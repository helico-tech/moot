//! A workspace's open invites. Only the approved creation returns the link itself.
use crate::identity::{self, Caller};
use crate::store::{self, Actor, Out, Transaction};
use crate::{secrets, time};
use moot_api::{ApiError, CreateInvite, Done, ErrorCode, Invite, List, NewInvite, RevokeInvite, Role, Time, UserRef};

/// How many can be open at the same time.
const MOST: u32 = 100;

fn room(tx: &Transaction, now: Time) -> store::Result<()> {
    if store::open_invites(tx, None, now)?.len() >= MOST as usize {
        let text = format!("There are already {MOST} open invites. Revoke one first.");
        return Err(ApiError::new(ErrorCode::Conflict, text).into());
    }
    Ok(())
}

/// After passkey approval. `site` is the server's trusted address, not part of the input.
pub fn create(
    tx: &Transaction,
    out: &mut Out,
    caller: &Caller,
    input: CreateInvite,
    actor: Actor,
    now: Time,
    site: &str,
) -> store::Result<NewInvite> {
    // Whoever was taken out since they asked would have one that was not there to be cancelled.
    if store::is_deactivated(tx, caller.id)? {
        return Err(identity::no_workspace().into());
    }
    room(tx, now)?;
    let token = secrets::secret()?;
    let url = format!("{site}/{}/invite#{token}", store::workspace(tx)?.address);
    let expires_at = Time(now.0 + i64::from(input.days) * time::DAY);
    let invite = store::add_invite(tx, &secrets::hash(&token), caller.id, now, expires_at, input.max_uses)?;
    out.note(actor.on("invite", invite.id));
    Ok(NewInvite { invite, url })
}

/// Whose invites somebody sees and may cancel: their own. `None`: everyone's, for an admin.
fn whose(caller: &Caller) -> Option<i64> {
    (caller.role == Role::Member).then_some(caller.id)
}

pub fn list(tx: &Transaction, caller: &Caller, now: Time) -> store::Result<List<Invite>> {
    let items = store::open_invites(tx, whose(caller), now)?;
    // There are never more than fit on one page.
    Ok(List { count: items.len() as u32, limit: MOST, truncated: false, next_cursor: None, items })
}

pub fn revoke(
    tx: &Transaction,
    out: &mut Out,
    caller: &Caller,
    input: RevokeInvite,
    actor: Actor,
    now: Time,
) -> store::Result<Done> {
    if store::revoke_invite(tx, input.invite_id, whose(caller), now)? {
        out.note(actor.on("invite", input.invite_id));
    }
    Ok(Done {})
}

pub mod asks {
    use super::*;
    use crate::preview::{Asked, thousands};

    pub fn create(tx: &Transaction, input: CreateInvite, now: Time) -> store::Result<Asked> {
        room(tx, now)?;
        let people = if input.max_uses == 1 { "1 person".into() } else { format!("{} people", input.max_uses) };
        let days = if input.days == 1 { "1 day".into() } else { format!("{} days", input.days) };
        Asked::new(input, Some(vec![format!("{people}, for {days}")]))
    }

    /// One that no longer works lets nobody in already.
    pub fn revoke(tx: &Transaction, caller: &Caller, input: RevokeInvite, now: Time) -> store::Result<Asked> {
        let Some(invite) = store::invite(tx, input.invite_id, whose(caller), now)? else {
            return Asked::new(input, None);
        };
        let by = store::user(tx, &UserRef::Id(invite.created_by))?.handle;
        let (uses, most) = (thousands(invite.uses), thousands(invite.max_uses));
        let until = time::day(invite.expires_at, now);
        let line = format!("made by @{by}, {uses} of {most} used, works until {until}");
        // The displayed year can disappear at midnight. Compare the exact expiry instead.
        Ok(Asked::new(input, Some(vec![line]))?.fixed(vec![
            invite.id.to_string(),
            invite.created_by.to_string(),
            by,
            invite.created_at.0.to_string(),
            invite.uses.to_string(),
            invite.max_uses.to_string(),
            invite.expires_at.0.to_string(),
        ]))
    }
}
