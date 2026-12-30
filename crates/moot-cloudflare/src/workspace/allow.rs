//! The workspace checks its own grants. It never sees the browser's proof, cookie or question.
use super::{Key, Principal};
use crate::Database;
use crate::server::unavailable;
use moot_api::{ApiError, AskedWith, CreateInvite, CreateToken, ErrorCode, May, Role, SetRole, Time, User, UserRef};
use moot_server::{
    access,
    identity::{self, Asks, Caller},
    invitations, membership,
    preview::Asked,
    questions, row,
    store::{self, Transaction, Uid, View, lifecycle},
    workspace_tokens,
};
#[cfg(feature = "worker-checks")]
use moot_server::{
    store::checks::webhooks::synthetic,
    webhooks::{self, Wanted},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
pub struct PreparedApproval {
    pub uid: Uid,
    pub membership: lifecycle::Membership,
    pub role: Role,
    pub workspace: String,
    pub asked_with: Option<AskedWith>,
}

/// The person and, for an Allow question, the exact grant that asked.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Authority {
    pub uid: Uid,
    pub membership: lifecycle::Membership,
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
    Role(SetRole),
    #[cfg(feature = "worker-checks")]
    Subscribe(moot_api::OnlyQuestion),
    #[cfg(feature = "worker-checks")]
    Webhook(moot_api::CreateWebhook),
}

/// Keep the account binding out of the public preview and operation input.
#[derive(Serialize, Deserialize)]
pub struct Reviewed {
    #[serde(flatten)]
    pub asked: Asked,
    pub role_target: Option<Uid>,
}

impl Preview {
    pub fn handles(op: &str) -> bool {
        matches!(op, "invite.create" | "token.create" | "user.set_role")
            || cfg!(feature = "worker-checks") && matches!(op, "push.subscribe" | "webhook.create")
    }

    pub(super) fn look(self, tx: &Transaction, caller: &Caller, now: Time) -> store::Result<Reviewed> {
        let (asked, role_target) = match self {
            #[cfg(feature = "worker-checks")]
            Self::Subscribe(input) => (moot_server::push_protocol::ask_subscribe(input)?, None),
            #[cfg(feature = "worker-checks")]
            Self::Webhook(input) => {
                let asked = match webhooks::wanted(input)? {
                    Wanted::Incoming(hook) => hook.ask_create(tx, caller, now)?,
                    Wanted::Outgoing(hook) => synthetic(hook)?.ask_create(tx, caller, now)?,
                };
                (asked, None)
            }
            Self::Invite(input) => (invitations::asks::create(tx, input, now)?, None),
            Self::Token(input) => (workspace_tokens::ask_create(tx, caller, input, now)?, None),
            Self::Role(input) => {
                let (asked, id) = membership::ask_set_role(tx, caller, input, now)?;
                (asked, Some(store::uid_of(tx, id)?.ok_or_else(target_changed)?))
            }
        };
        Ok(Reviewed { asked, role_target })
    }
}

pub fn target_changed() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "That person changed. Check who it is and ask again.")
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct RoleTarget {
    pub user: i64,
    pub uid: Uid,
    pub role: Role,
}

#[derive(Serialize, Deserialize)]
pub struct RoleReceipt {
    pub user: User,
    pub changed: bool,
}

#[cfg(feature = "worker-checks")]
#[derive(Serialize, Deserialize)]
pub enum Delivery {
    Incoming { names: super::Names, hash: [u8; 32] },
    Outgoing { signing_key: String },
}

#[derive(Serialize, Deserialize)]
pub enum Mutation {
    #[cfg(feature = "worker-checks")]
    Webhook {
        input: moot_api::CreateWebhook,
        delivery: Delivery,
        seen: Option<questions::Seen>,
    },
    Invite {
        input: CreateInvite,
        site: String,
    },
    Role {
        target: RoleTarget,
        seen: Option<questions::Seen>,
    },
    Token {
        input: CreateToken,
        hash: [u8; 32],
        seen: Option<questions::Seen>,
    },
}

/// Only this explicit no-write reply lets Server reopen a question. Keep the existing
/// object shape for successful mutations; malformed results must never authorize a retry.
#[derive(Serialize, Deserialize)]
pub enum MutationOutcome {
    PreviewChanged,
    #[serde(untagged)]
    Applied(Value),
}

impl Mutation {
    /// A lost handoff or commit receipt is not a request to repeat the write.
    pub fn unconfirmed(&self) -> ApiError {
        let advice = match self {
            #[cfg(feature = "worker-checks")]
            Self::Webhook { .. } => {
                "The webhook may have been created. Check your webhooks and delete any unwanted one before asking again."
            }
            Self::Invite { .. } => {
                "The invite link may have been created. Check your invites and revoke any unwanted link before asking again."
            }
            Self::Role { .. } => "The role may have changed. Check the person’s role before asking again.",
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
        calls: &super::calls::Calls<'_>,
        principal: Principal,
        op: &str,
        site: &str,
        valid: bool,
        now: Time,
    ) -> store::Result<PreparedApproval> {
        let op = row::find(op).filter(|row| Preview::handles(row.id)).ok_or_else(unavailable)?;
        let key = calls.key;
        let page = matches!(principal, Principal::Bearer(_)).then(|| format!("{site}/{}/settings/tokens", key.address));
        let asks = self.0.read(|tx| principal.recheck(tx, key, page.as_deref(), now))?;
        self.0.charge(&asks, op.limit, now)?;
        if let Some(token) = asks.caller()?.token() {
            calls.record(&self.0, asks.caller()?.id, token, now);
        }
        let prepared = self.0.read(|tx| {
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
            Ok(PreparedApproval {
                uid,
                membership: lifecycle::active_membership(tx, caller.id)?,
                role: caller.person,
                workspace,
                asked_with,
            })
        })?;
        if valid {
            self.touch_token(asks.caller()?, now);
        }
        Ok(prepared)
    }
}

impl Authority {
    pub(crate) fn check(&self, tx: &Transaction, key: &Key, now: Time) -> store::Result<Caller> {
        lifecycle::gate(tx, key, false)?;
        if store::user_of_account(tx, &self.uid)? != Some((self.membership.user, self.role))
            || lifecycle::active_membership(tx, self.membership.user)? != self.membership
        {
            return Err(questions::page_over().into());
        }
        match self.grant {
            Grant::Session(id) => {
                Ok(Caller::new(self.membership.user, key.id, self.role, identity::Key::Session(id), May::Manage, None))
            }
            Grant::Token(id, hash) => store::token_caller(tx, key.id, None, &hash, now)?
                .filter(|one| {
                    one.token() == Some(id) && one.id == self.membership.user && !one.is_bot && one.may == May::Manage
                })
                .ok_or_else(|| questions::page_over().into()),
        }
    }

    pub(super) fn apply(
        self,
        db: &Database,
        key: &Key,
        session: i64,
        mutation: Mutation,
        now: Time,
    ) -> store::Result<MutationOutcome> {
        let op = row::find(match mutation {
            #[cfg(feature = "worker-checks")]
            Mutation::Webhook { .. } => "webhook.create",
            Mutation::Invite { .. } => "invite.create",
            Mutation::Token { .. } => "token.create",
            Mutation::Role { .. } => "user.set_role",
        })
        .ok_or_else(unavailable)?;
        let unconfirmed = mutation.unconfirmed();
        let mut applied = false;
        db.0.write(
            |tx, out| {
                let requester = self.check(tx, key, now)?;
                let caller = Caller::new(
                    self.membership.user,
                    key.id,
                    self.role,
                    identity::Key::Session(session),
                    May::Manage,
                    None,
                );
                let asks = Asks { account: None, caller: Some(caller) };
                access::admit(&asks, op.who)?;
                let actor = asks.actor(op.id, op.noting().ok_or_else(unavailable)?, requester.token())?;
                let caller = asks.caller()?;
                let made = match mutation {
                    #[cfg(feature = "worker-checks")]
                    Mutation::Webhook { input, delivery, seen } => {
                        if requester.token().is_some()
                            && Some(Preview::Webhook(input.clone()).look(tx, caller, now)?.asked.seen()) != seen
                        {
                            return Ok(MutationOutcome::PreviewChanged);
                        }
                        let hook = match (webhooks::wanted(input)?, delivery) {
                            (Wanted::Incoming(hook), Delivery::Incoming { names, hash }) => {
                                let bot = webhooks::Bot { accounts: &names.into(), hash: &hash };
                                hook.create(tx, out, caller, actor, now, bot)?
                            }
                            (Wanted::Outgoing(hook), Delivery::Outgoing { signing_key }) => {
                                synthetic(hook)?.create(tx, out, caller, actor, now, &signing_key)?
                            }
                            _ => return Err(unavailable().into()),
                        };
                        serde_json::to_value(hook)?
                    }
                    Mutation::Invite { input, site } => {
                        serde_json::to_value(invitations::create(tx, out, caller, input, actor, now, &site)?)?
                    }
                    Mutation::Role { target, seen } => {
                        if store::uid_of(tx, target.user)? != Some(target.uid) {
                            return Err(target_changed().into());
                        }
                        let input = SetRole { user: UserRef::Id(target.user), role: target.role, question: None };
                        if requester.token().is_some() {
                            let (asked, _) = membership::ask_set_role(tx, caller, input.clone(), now)?;
                            // As in Questions::decide, an exact no-op needs no new proof.
                            if asked.already.is_none() && Some(asked.seen()) != seen {
                                return Ok(MutationOutcome::PreviewChanged);
                            }
                        }
                        let (user, changed) = membership::set_role(tx, out, caller, input, actor, now)?;
                        serde_json::to_value(RoleReceipt { user, changed })?
                    }
                    Mutation::Token { input, hash, seen } => {
                        // Even a bot renamed between the last preview and this write must not silently change the approval.
                        if requester.token().is_some()
                            && Some(workspace_tokens::ask_create(tx, caller, input.clone(), now)?.seen()) != seen
                        {
                            return Ok(MutationOutcome::PreviewChanged);
                        }
                        serde_json::to_value(workspace_tokens::create(tx, out, caller, input, actor, now, &hash)?)?
                    }
                };
                applied = true;
                Ok(MutationOutcome::Applied(made))
            },
            |_| {},
        )
        .map_err(|error| match error {
            // The body ran but the synchronous transaction runner lost its commit receipt.
            store::Error::Storage if applied => unconfirmed.into(),
            _ => error,
        })
    }
}
