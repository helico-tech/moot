//! The workspace checks its own grants. It never sees the browser's proof, cookie or question.
use super::{Key, Principal};
use crate::Database;
use crate::server::{unavailable, unconfirmed_invite};
use moot_api::{AskedWith, CreateInvite, May, NewInvite, Role, Time};
use moot_server::{
    access,
    identity::{self, Asks, Caller},
    invitations, questions, row,
    store::{self, Transaction, Uid, View, lifecycle},
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Inviter {
    pub uid: Uid,
    pub user: i64,
    pub role: Role,
    pub workspace: String,
    pub asked_with: Option<AskedWith>,
}

/// The person and, for an Allow question, the exact grant that asked.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Authority {
    pub uid: Uid,
    pub user: i64,
    pub role: Role,
    pub token: Option<(i64, [u8; 32])>,
}

impl Database {
    pub(super) fn inviter(
        &self,
        key: &Key,
        principal: Principal,
        site: &str,
        valid: bool,
        now: Time,
    ) -> store::Result<Inviter> {
        let op = row::find("invite.create").ok_or_else(unavailable)?;
        let (inviter, asks) = self.0.read(|tx| {
            let page =
                matches!(principal, Principal::Bearer(_)).then(|| format!("{site}/{}/settings/tokens", key.address));
            let asks = principal.identify(tx, key, page.as_deref(), now)?;
            let caller = asks.caller()?;
            access::admit(&asks, op.who)?;
            access::key_opens(&asks, &op, None)?;
            let uid = store::uid_of(tx, caller.id)?.ok_or_else(identity::sign_in_first)?;
            let asked_with = if let Some(id) = caller.token() {
                let token = store::token(tx, id, View { now, mine: None })?;
                Some(AskedWith {
                    token_id: id,
                    name: token.name,
                    created_at: token.created_at,
                    workspace_address: Some(key.address.clone()),
                })
            } else {
                None
            };
            let workspace = store::workspace(tx)?.name;
            Ok((Inviter { uid, user: caller.id, role: caller.person, workspace, asked_with }, asks))
        })?;
        if valid {
            self.touch_token(asks.caller()?, now);
        }
        Ok(inviter)
    }
}

impl Authority {
    pub(super) fn check(&self, tx: &Transaction, key: &Key, now: Time) -> store::Result<()> {
        lifecycle::gate(tx, key, false)?;
        if store::user_of_account(tx, &self.uid)? != Some((self.user, self.role)) {
            return Err(questions::page_over().into());
        }
        if let Some((id, hash)) = self.token {
            let token = store::token_caller(tx, key.id, None, &hash, now)?;
            if !token.is_some_and(|one| {
                one.token() == Some(id) && one.id == self.user && !one.is_bot && one.may == May::Manage
            }) {
                return Err(questions::page_over().into());
            }
        }
        Ok(())
    }

    pub(super) fn create(
        self,
        db: &Database,
        key: &Key,
        session: i64,
        input: CreateInvite,
        site: &str,
        now: Time,
    ) -> store::Result<NewInvite> {
        let op = row::find("invite.create").ok_or_else(unavailable)?;
        let mut issued = false;
        db.0.write(
            |tx, out| {
                self.check(tx, key, now)?;
                let caller =
                    Caller::new(self.user, key.id, self.role, identity::Key::Session(session), May::Manage, None);
                let asks = Asks { account: None, caller: Some(caller) };
                access::admit(&asks, op.who)?;
                let actor = asks.actor(op.id, op.noting().ok_or_else(unavailable)?, self.token.map(|(id, _)| id))?;
                let made = invitations::create(tx, out, asks.caller()?, input, actor, now, site)?;
                issued = true;
                Ok(made)
            },
            |_| {},
        )
        .map_err(|error| match error {
            // The body ran but the synchronous transaction runner lost its commit receipt.
            store::Error::Storage if issued => unconfirmed_invite().into(),
            _ => error,
        })
    }
}
