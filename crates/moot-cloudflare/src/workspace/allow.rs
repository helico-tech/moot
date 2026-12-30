//! The workspace checks its own grants. It never sees the browser's proof, cookie or question.
use super::{Key, Principal};
use crate::Database;
use crate::server::unavailable;
use moot_api::{ApiError, AskedWith, CreateInvite, CreateToken, ErrorCode, May, Role, Time};
use moot_server::{
    access,
    identity::{self, Asks, Caller},
    invitations,
    preview::Asked,
    questions, row,
    store::{self, Transaction, Uid, View, lifecycle},
    workspace_tokens,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
pub struct Prepared {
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
    pub grant: Grant,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Grant {
    Session(i64),
    Token(i64, [u8; 32]),
}

#[derive(Serialize, Deserialize)]
pub enum Preview {
    Invite(CreateInvite),
    Token(CreateToken),
}

impl Preview {
    pub(super) fn look(self, tx: &Transaction, caller: &Caller, now: Time) -> store::Result<Asked> {
        match self {
            Self::Invite(input) => invitations::asks::create(tx, input, now),
            Self::Token(input) => workspace_tokens::ask_create(tx, caller, input, now),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub enum Creation {
    Invite { input: CreateInvite, site: String },
    Token { input: CreateToken, hash: [u8; 32], seen: Option<questions::Seen> },
}

/// Only this explicit no-write reply lets Server reopen a question. Keep the existing
/// object shape for successful creations; malformed results must never authorize a retry.
#[derive(Serialize, Deserialize)]
pub enum CreationOutcome {
    PreviewChanged,
    #[serde(untagged)]
    Created(Value),
}

impl Creation {
    /// A lost handoff or commit receipt is not a request to repeat the write.
    pub fn unconfirmed(&self) -> ApiError {
        let advice = match self {
            Self::Invite { .. } => {
                "The invite link may have been created. Check your invites and revoke any unwanted link before asking again."
            }
            Self::Token { .. } => {
                "The token may have been created. Check your tokens and revoke any unwanted token before asking again."
            }
        };
        ApiError::new(ErrorCode::Internal, advice)
    }
}

impl Database {
    pub(super) fn prepare_approval(
        &self,
        key: &Key,
        principal: Principal,
        op: &str,
        site: &str,
        valid: bool,
        now: Time,
    ) -> store::Result<Prepared> {
        let op =
            row::find(op).filter(|row| matches!(row.id, "invite.create" | "token.create")).ok_or_else(unavailable)?;
        let (prepared, asks) = self.0.read(|tx| {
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
            Ok((Prepared { uid, user: caller.id, role: caller.person, workspace, asked_with }, asks))
        })?;
        if valid {
            self.touch_token(asks.caller()?, now);
        }
        Ok(prepared)
    }
}

impl Authority {
    pub(super) fn check(&self, tx: &Transaction, key: &Key, now: Time) -> store::Result<Caller> {
        lifecycle::gate(tx, key, false)?;
        if store::user_of_account(tx, &self.uid)? != Some((self.user, self.role)) {
            return Err(questions::page_over().into());
        }
        match self.grant {
            Grant::Session(id) => {
                Ok(Caller::new(self.user, key.id, self.role, identity::Key::Session(id), May::Manage, None))
            }
            Grant::Token(id, hash) => store::token_caller(tx, key.id, None, &hash, now)?
                .filter(|one| one.token() == Some(id) && one.id == self.user && !one.is_bot && one.may == May::Manage)
                .ok_or_else(|| questions::page_over().into()),
        }
    }

    pub(super) fn create(
        self,
        db: &Database,
        key: &Key,
        session: i64,
        creation: Creation,
        now: Time,
    ) -> store::Result<CreationOutcome> {
        let op = row::find(match creation {
            Creation::Invite { .. } => "invite.create",
            Creation::Token { .. } => "token.create",
        })
        .ok_or_else(unavailable)?;
        let unconfirmed = creation.unconfirmed();
        let mut issued = false;
        db.0.write(
            |tx, out| {
                let requester = self.check(tx, key, now)?;
                let caller =
                    Caller::new(self.user, key.id, self.role, identity::Key::Session(session), May::Manage, None);
                let asks = Asks { account: None, caller: Some(caller) };
                access::admit(&asks, op.who)?;
                let actor = asks.actor(op.id, op.noting().ok_or_else(unavailable)?, requester.token())?;
                let caller = asks.caller()?;
                let made = match creation {
                    Creation::Invite { input, site } => {
                        serde_json::to_value(invitations::create(tx, out, caller, input, actor, now, &site)?)?
                    }
                    Creation::Token { input, hash, seen } => {
                        // Even a bot renamed between the last preview and this write must not silently change the approval.
                        if requester.token().is_some()
                            && Some(workspace_tokens::ask_create(tx, caller, input.clone(), now)?.seen()) != seen
                        {
                            return Ok(CreationOutcome::PreviewChanged);
                        }
                        serde_json::to_value(workspace_tokens::create(tx, out, caller, input, actor, now, &hash)?)?
                    }
                };
                issued = true;
                Ok(CreationOutcome::Created(made))
            },
            |_| {},
        )
        .map_err(|error| match error {
            // The body ran but the synchronous transaction runner lost its commit receipt.
            store::Error::Storage if issued => unconfirmed.into(),
            _ => error,
        })
    }
}
