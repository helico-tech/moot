//! The per-call identity is only for the individual warning, never for a repeat or problem.
use super::{AskedHow, Levels, Number, Record, Saved, Time, Who, event, line, row, via};
use moot_api::{Limit, Scope};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum CredentialEvent {
    BadSession,
    BadToken,
    BadWebhook,
    BadInvite,
    BadSignInLink,
    BadSetupLink,
    SessionNotNoted,
    ServerTokenNotNoted,
    TokenNotNoted,
}

pub struct CredentialCall {
    pub op: &'static str,
    pub how: AskedHow,
    pub number: Option<Number>,
    pub account: Option<i64>,
    pub member: Option<(i64, i64)>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedCredential {
    credential: CredentialEvent,
    op: String,
    workspace: Option<i64>,
}

impl SavedCredential {
    pub(super) fn record(&self) -> Option<Record> {
        use CredentialEvent::*;
        let bad =
            matches!(self.credential, BadSession | BadToken | BadWebhook | BadInvite | BadSignInLink | BadSetupLink);
        let op = match (self.credential, self.op.as_str()) {
            (BadWebhook, "/{workspace}/hooks/{token}") => "/{workspace}/hooks/{token}",
            (BadWebhook, _) => return None,
            (BadToken, "/mcp") => "/mcp",
            (BadToken, "/{workspace}/mcp") => "/{workspace}/mcp",
            (BadToken | BadSession, "/{workspace}/api/v1/files") => "/{workspace}/api/v1/files",
            (BadToken | BadSession, "/{workspace}/files/{id}/{name}") => "/{workspace}/files/{id}/{name}",
            (BadToken | BadSession, "/{workspace}/api/v1/events") => "/{workspace}/api/v1/events",
            _ => {
                let op = row::find(&self.op)?;
                // On a Workspace MCP URL, server.info uses the Workspace token.
                let workspace = op.scope == Scope::Workspace
                    || (op.id == "server.info" && matches!(self.credential, TokenNotNoted));
                if !bad && self.workspace.is_some() != workspace {
                    return None;
                }
                op.id
            }
        };
        if self.workspace.is_some_and(|id| bad || !(1..=9_007_199_254_740_991).contains(&id)) {
            return None;
        }
        let mut record = match self.credential {
            BadSession => Record::from(event::auth::bad_key { kind: "session" }),
            BadToken => Record::from(event::auth::bad_key { kind: "token" }),
            BadWebhook => Record::from(event::auth::bad_key { kind: "webhook" }),
            BadInvite => Record::from(event::auth::bad_key { kind: "invite" }),
            BadSignInLink => Record::from(event::auth::bad_key { kind: "sign_in_link" }),
            BadSetupLink => Record::from(event::auth::bad_key { kind: "setup_link" }),
            other => {
                let what = match other {
                    SessionNotNoted => "session",
                    ServerTokenNotNoted if self.workspace.is_none() => "server_token",
                    TokenNotNoted if self.workspace.is_some() => "token",
                    _ => return None,
                };
                Record::from(event::db::not_noted { what, workspace: self.workspace, cause: "unavailable".into() })
            }
        };
        record.fields.push(("op", op.into()));
        Some(record)
    }
}

impl CredentialCall {
    pub(crate) fn observation(
        &self,
        credential: CredentialEvent,
        now: Time,
        levels: Levels,
    ) -> Option<(Saved, &'static line::Row, String, Option<String>)> {
        // A caller can present a valid workspace token and a bad invitation together.
        // Only a failed use write belongs to that member, never a guessed key.
        let workspace = match credential {
            CredentialEvent::SessionNotNoted | CredentialEvent::TokenNotNoted => self.member.map(|(id, _)| id),
            _ => None,
        };
        let saved = SavedCredential { credential, op: self.op.into(), workspace };
        let record = saved.record()?;
        let row = record.row;
        let key = row.key(&record.fields);
        let line = record.json(now, levels, |fields| {
            let source = if matches!(credential, CredentialEvent::BadWebhook) { "hook" } else { via(self.how) };
            line::put(fields, true, "via", &source.into());
            if row.level <= line::Level::Warn {
                line::put(fields, true, "user", &self.member.map(|(_, user)| user).into());
                line::put(fields, true, "account", &self.account.into());
            }
            line::put(fields, true, "request", &self.number.into());
        });
        Some((Saved::Credential(saved), row, key, line))
    }
}

/// A refusal of a wrong key can cause both events. Neither takes a request context.
pub enum AddressEvent {
    WrongKey,
    Limited(Limit),
}

/// The address exists only while building the first line and its grouping key.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum AddressWarning {
    Guessing { tries: u32 },
    Limited { limit: String },
}

impl AddressWarning {
    fn with_address(&self, ip: Option<IpAddr>) -> Option<Record> {
        match self {
            Self::Guessing { tries } if *tries >= 20 => {
                let tries = i64::from(*tries);
                Some(match ip {
                    Some(ip) => event::auth::guessing { ip, tries }.into(),
                    None => Record { row: &event::auth::guessing::ROW, fields: vec![("tries", tries.into())] },
                })
            }
            Self::Limited { limit } => {
                let limit = [Limit::Links, Limit::Others].into_iter().find(|l| l.word() == limit)?.word();
                Some(match ip {
                    Some(ip) => event::http::limited { limit, who: Who::Ip(ip), behind_proxy: None }.into(),
                    None => Record { row: &event::http::limited::ROW, fields: vec![("limit", limit.into())] },
                })
            }
            _ => None,
        }
    }

    pub(super) fn record(&self) -> Option<Record> {
        self.with_address(None)
    }

    pub(crate) fn observation(
        &self,
        ip: IpAddr,
        now: Time,
        levels: Levels,
    ) -> Option<(&'static line::Row, String, Option<String>)> {
        let record = self.with_address(Some(ip))?;
        let row = record.row;
        let key = row.key(&record.fields);
        Some((row, key, record.json(now, levels, |_| {})))
    }
}

/// Redirect problems are unnumbered. Validate the saved words again before rendering a problem or repeat.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProviderFailure {
    step: String,
    reason: String,
    status: Option<i64>,
}

impl ProviderFailure {
    pub(super) fn record(&self) -> Option<Record> {
        let step = ["discovery", "answer", "token", "id_token"].into_iter().find(|word| *word == self.step)?;
        let reason = [
            "timeout",
            "tls",
            "connect",
            "too_large",
            "other",
            "status",
            "wrong_issuer",
            "no_answer_of_one",
            "own_address",
            "no_code",
            "no_token_endpoint",
            "missing",
            "wrong_subject",
            "expired",
            "wrong_audience",
            "wrong_nonce",
            "bad_signature",
        ]
        .into_iter()
        .chain(crate::oidc::CODES)
        .find(|word| *word == self.reason)?;
        if self.status.is_some_and(|s| !(100..=599).contains(&s)) {
            return None;
        }
        Some(event::auth::provider_failed { step, reason, status: self.status, cause: None }.into())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Refusal {
    with: String,
    reason: String,
}

impl Refusal {
    pub(super) fn record(&self) -> Option<Record> {
        let with = ["provider", "passkey"].into_iter().find(|word| *word == self.with)?;
        let reason = [
            "late",
            "cancelled",
            "other",
            "stale",
            "taken",
            "unknown",
            "another_address",
            "another_challenge",
            "nobody_confirmed",
            "used_before",
            "does_not_fit",
            "no_passkey",
            "long_id",
        ]
        .into_iter()
        .find(|word| *word == self.reason)?;
        Some(event::auth::not_signed_in { with, reason }.into())
    }
}

pub enum AuthFailure {
    Provider(event::auth::provider_failed),
    Refused(event::auth::not_signed_in),
}

impl AuthFailure {
    pub(crate) fn observation(
        self,
        now: Time,
        levels: Levels,
        call: Option<&CredentialCall>,
    ) -> Option<(Saved, &'static line::Row, String, Option<String>)> {
        let (saved, record) = match self {
            Self::Provider(event) => {
                let saved =
                    ProviderFailure { step: event.step.into(), reason: event.reason.into(), status: event.status };
                let record = saved.record()?;
                (Saved::Provider(saved), record)
            }
            Self::Refused(event) => {
                let saved = Refusal { with: event.with.into(), reason: event.reason.into() };
                let record = saved.record()?;
                (Saved::Refusal(saved), record)
            }
        };
        let row = record.row;
        let key = row.key(&record.fields);
        Some((saved, row, key, record.json(now, levels, |fields| context(fields, call))))
    }
}

impl event::auth::provider_works_again {
    pub fn line(self, now: Time, levels: Levels) -> Option<String> {
        Record::from(self).json(now, levels, |_| {})
    }
}

impl event::auth::signed_in {
    pub fn line(self, now: Time, levels: Levels, call: Option<&CredentialCall>) -> Option<String> {
        Record::from(self).json(now, levels, |fields| context(fields, call))
    }
}

fn context(fields: &mut String, call: Option<&CredentialCall>) {
    if let Some(call) = call {
        line::put(fields, true, "op", &call.op.into());
        line::put(fields, true, "via", &via(call.how).into());
        line::put(fields, true, "request", &call.number.into());
    }
}
