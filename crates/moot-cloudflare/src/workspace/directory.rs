//! A profile needs the directory's handle check and a confirmed write before copying a name.
use super::{CallResult, Database, Principal};
use crate::server::unavailable;
use moot_api::{ApiError, ErrorCode, Time, User, UserKind};
use moot_server::{
    access,
    identity::Caller,
    input, profile, row,
    store::{
        self, Uid,
        lifecycle::{self, Key, Membership},
        upload_cleanup,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Private RPC only. Never accept a resolved target or the account lookup from the client.
#[derive(Serialize, Deserialize)]
pub struct Pending {
    pub update: profile::Update,
    caller: Membership,
    token: Option<i64>,
    page: Option<Box<str>>,
    target: User,
    replay: bool,
    account: Option<Uid>,
    active: Option<Membership>,
    changes_avatar: bool,
}

impl Pending {
    pub(super) fn prepare(db: &Database, caller: &Caller, fields: Value) -> Result<CallResult, ApiError> {
        let update = profile::Update::new(input::read(fields)?)?;
        let pending = db.0.read(|tx| {
            let profile::Target { me, replay } = update.target(tx, caller)?;
            let target = me.user;
            let active =
                target.deactivated_at.is_none().then(|| lifecycle::active_membership(tx, target.id)).transpose()?;
            Ok(Self {
                caller: lifecycle::active_membership(tx, caller.id)?,
                token: caller.token(),
                page: caller.page.clone(),
                account: store::uid_of(tx, target.id)?,
                changes_avatar: update.changes_avatar(tx, target.id)?,
                target,
                replay,
                active,
                update,
            })
        })?;
        Ok(CallResult::Directory(Box::new(pending)))
    }

    pub fn name_copy(&self) -> Option<(Uid, String)> {
        if self.target.kind != UserKind::Human || self.target.id != self.caller.user {
            return None;
        }
        Some((self.account?, self.update.name.clone()?))
    }

    pub(super) fn commit(
        self,
        db: &Database,
        key: &Key,
        principal: Principal,
        of_an_account: bool,
        now: Time,
    ) -> Result<Value, ApiError> {
        let row = row::find("user.update").ok_or_else(unavailable)?;
        Ok(db.0.write(
            |tx, out| {
                let asks = principal.recheck(tx, key, self.page.as_deref(), now)?;
                access::admit(&asks, row.who)?;
                access::key_opens(&asks, &row, None)?;
                let caller = asks.caller()?;
                if lifecycle::active_membership(tx, caller.id)? != self.caller || caller.token() != self.token {
                    return Err(unavailable().into());
                }
                let before = self.update.target(tx, caller)?;
                // Resolve the original selector again, but never follow it to a replacement
                // or let a receipt turn into permission to write.
                let id = before.me.user.id;
                if before.replay != self.replay
                    || before.me.user != self.target
                    || store::uid_of(tx, id)? != self.account
                    || self.active.is_some() && self.active != Some(lifecycle::active_membership(tx, id)?)
                    || self.changes_avatar != self.update.changes_avatar(tx, id)?
                {
                    return Err(ApiError::new(ErrorCode::Conflict, "This changed since you looked. Look again.").into());
                }
                let actor = asks.actor(row.id, row.noting().ok_or_else(unavailable)?, None)?;
                let (after, removed) = self.update.apply(tx, out, caller, actor, before, of_an_account)?;
                upload_cleanup::retire(tx, &removed, now)?;
                Ok(serde_json::to_value(after)?)
            },
            |_| {},
        )?)
    }
}
