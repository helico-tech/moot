//! Writes which need one check or a repair marker on Server after Workspace admission.
use super::{CallResult, Database, Principal};
use crate::server::unavailable;
use moot_api::{ApiError, DeactivateUser, ErrorCode, OneUser, Time, User, UserRef};
use moot_server::{
    access,
    identity::{Asks, Caller},
    input, membership, preview, row,
    store::{
        self,
        lifecycle::{self, Key, Membership},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
pub enum Change {
    Rename(String),
    CreateBot(membership::Bot),
    Member(Box<Member>),
}

#[derive(Serialize, Deserialize)]
pub struct Member {
    pub returning: bool,
    pub account: Option<store::Uid>,
    active: Option<Membership>,
    user: User,
}

impl Member {
    /// A returning person must not inherit any word left from before they were taken out.
    pub fn returning_user(&self) -> Option<i64> {
        (self.returning && self.active.is_none() && self.account.is_some()).then_some(self.user.id)
    }

    fn look(tx: &store::Transaction, caller: &Caller, row: &row::Row, fields: Value, now: Time) -> store::Result<Self> {
        let returning = row.id == "user.reactivate";
        let user = if returning {
            let input: OneUser = input::read(fields)?;
            membership::beneath(tx, caller, &input.user, now)?.1
        } else {
            let input: DeactivateUser = input::read(fields)?;
            let sure = input.sure;
            let (asked, user) = membership::ask_deactivate(tx, caller, input, now)?;
            if !sure && let Some(lines) = asked.lines {
                let workspace = Some(store::workspace(tx)?.name);
                return Err(preview::sure_first(preview::about(workspace, row, lines, &asked.input)).into());
            }
            user
        };
        let account = store::uid_of(tx, user.id)?;
        let active = user.deactivated_at.is_none().then(|| lifecycle::active_membership(tx, user.id)).transpose()?;
        Ok(Self { returning, account, active, user })
    }

    fn commit(
        self,
        tx: &store::Transaction,
        out: &mut store::Out,
        caller: &Caller,
        actor: store::Actor,
        now: Time,
    ) -> store::Result<User> {
        let user = UserRef::Id(self.user.id);
        let current = membership::beneath(tx, caller, &user, now)?.1;
        if current != self.user
            || store::uid_of(tx, current.id)? != self.account
            || self.active.is_some() && self.active != Some(lifecycle::active_membership(tx, current.id)?)
        {
            return Err(ApiError::new(ErrorCode::Conflict, "This changed since you looked. Look again.").into());
        }
        if self.returning {
            membership::reactivate(tx, out, caller, OneUser { user }, actor, now)
        } else {
            membership::deactivate(tx, out, caller, DeactivateUser { user, sure: self.active.is_some() }, actor, now)
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Pending {
    pub change: Change,
    caller: Membership,
    token: Option<i64>,
    page: Option<Box<str>>,
}

impl Pending {
    pub(super) fn prepare(
        db: &Database,
        asks: &Asks,
        row: &row::Row,
        fields: Value,
        now: Time,
    ) -> Result<CallResult, ApiError> {
        let caller = asks.caller()?;
        let (original, change) = db.0.read(|tx| {
            let change = match row.id {
                "workspace.update" => Change::Rename(membership::workspace_name(input::read(fields)?)?),
                "user.create_bot" => Change::CreateBot(membership::Bot::new(input::read(fields)?)?),
                "user.deactivate" | "user.reactivate" => {
                    Change::Member(Box::new(Member::look(tx, caller, row, fields, now)?))
                }
                _ => return Err(unavailable().into()),
            };
            Ok((lifecycle::active_membership(tx, caller.id)?, change))
        })?;
        let pending = Self { change, caller: original, token: caller.token(), page: caller.page.clone() };
        if pending.departure().is_some() && pending.token.is_some() {
            db.0.charge_destroys(asks, now)?;
        }
        Ok(CallResult::Directory(pending))
    }

    /// Only a confirmed change, never a no-op, spends the destructive allowance.
    pub fn departure(&self) -> Option<Membership> {
        match &self.change {
            Change::Member(member) if !member.returning => member.active,
            _ => None,
        }
    }

    pub fn operation(&self) -> &'static str {
        match &self.change {
            Change::Member(member) if member.returning => "user.reactivate",
            Change::Member(_) => "user.deactivate",
            Change::Rename(_) => "workspace.update",
            Change::CreateBot(_) => "user.create_bot",
        }
    }

    pub(super) fn commit(
        self,
        db: &Database,
        key: &Key,
        principal: Principal,
        of_an_account: bool,
        now: Time,
    ) -> Result<Value, ApiError> {
        let row = row::find(self.operation()).ok_or_else(unavailable)?;
        let mut touch = None;
        let result = db.0.write(
            |tx, out| {
                let asks = principal.identify(tx, key, self.page.as_deref(), now)?;
                let caller = asks.caller()?;
                if lifecycle::active_membership(tx, caller.id)? != self.caller || caller.token() != self.token {
                    return Err(unavailable().into());
                }
                touch = Some(caller.clone());
                access::admit(&asks, row.who)?;
                access::key_opens(&asks, &row, None)?;
                let actor = asks.actor(row.id, row.noting().ok_or_else(unavailable)?, None)?;
                Ok(match self.change {
                    Change::Member(member) => serde_json::to_value(member.commit(tx, out, caller, actor, now)?)?,
                    Change::Rename(name) => serde_json::to_value(membership::rename(tx, out, name, actor)?)?,
                    Change::CreateBot(bot) => {
                        let make = |tx: &store::Transaction, _: &mut store::Out| tx.charge_makes(caller, now);
                        serde_json::to_value(bot.create(tx, out, of_an_account, actor, now, make)?)?
                    }
                })
            },
            |_| {},
        );
        if let Some(caller) = touch {
            db.touch_token(&caller, now);
        }
        Ok(result?)
    }
}
