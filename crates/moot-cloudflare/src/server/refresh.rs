//! Only Server sees the approval link and cookie. Workspace checks the subscription and original grant.
use super::{Command, Key, Principal, Request, Result, Server, unavailable};
use crate::{
    push::Refresh,
    workspace::{Authority, Grant},
};
use moot_api::{ApiError, ErrorCode};
use moot_server::{
    Clock,
    identity::Asks,
    input, questions, row,
    store::{self, push_expiry},
};
use serde_json::Value;

impl Server {
    pub(super) async fn refresh(
        &mut self,
        request: &Request,
        asks: &Asks,
        key: &Key,
        principal: Principal,
    ) -> Result<Value> {
        let row = row::find("push.keep").ok_or_else(unavailable)?;
        let mut secret = None;
        let fields = request.input().and_then(|body| {
            let mut fields = input::fields(&row, body)?;
            secret = fields.remove("secret");
            Ok(Value::Object(fields))
        });
        let command =
            |commit| Command::Refresh { principal, site: request.site.clone(), fields: fields.clone(), commit };
        // Authenticate in Workspace before any alarm write can disclose its existence.
        let reply = self.call::<(i64, Option<i64>, Result<Option<push_expiry::Off>>)>(key, command(None)).await;
        if matches!(principal, Principal::Bearer(_)) && matches!(&reply, Err(e) if e.code == ErrorCode::Unauthorized) {
            self.charge_address(super::AddressLimit::WrongToken, request.address(), Clock.now())?;
        }
        let (user, wait, checked) = reply?;
        if let Some(log) = &mut self.log {
            log.member(key, user);
            log.approval_wait.set(wait);
        }
        let result = async {
            let off = checked?;
            let me = asks.account()?;
            let session = me.session()?.id;
            let questions = &self.access.questions;
            let going = || {
                secret
                    .as_ref()
                    .map(|value| {
                        questions.going(
                            me,
                            value.as_str().ok_or_else(questions::page_over)?,
                            "push.subscribe",
                            Some(key.clone()),
                            Clock.now(),
                        )
                    })
                    .transpose()
            };
            if let Some(question) = going()? {
                self.may_still_ask(&question).await?;
            }
            // The alarm may not have reached this browser yet. A different sign-in
            // is not enough: only an ended session releases its own opt-out.
            if let Some(old) = &off
                && self.db.read(|tx| store::still_signed_in(tx, old.session, Clock.now()))?
            {
                return Err(store::pushes_off());
            }
            self.arm(true).await?;
            let question = going()?;
            let approval = question
                .as_ref()
                .map(|question| -> Result<_> {
                    let (_, who) = Authority::of(question).ok_or_else(questions::page_over)?;
                    let mut until = question.expires_at;
                    if let Grant::Session(id) = who.grant {
                        until.0 = until.0.min(self.db.read(|tx| push_expiry::deadline(tx, id))?);
                        if until.0 <= Clock.now().0 {
                            return Err(questions::page_over());
                        }
                    }
                    Ok((who, until))
                })
                .transpose()?;
            let now = Clock.now();
            let expires = self.db.write(
                |tx, _| {
                    Self::still_here(tx, key, asks, principal, now)?;
                    if let Some(old) = &off
                        && store::still_signed_in(tx, old.session, now)?
                    {
                        return Err(store::pushes_off().into());
                    }
                    push_expiry::watch(tx, key, session, now)
                },
                |_| {},
            )?;
            let commit = Refresh { user, expires, ended: off, approval };
            // Retain a timely claim across the RPC, without extending Workspace's write deadline.
            if let Some(question) = &question {
                questions.begin_step(question, Clock.now())?;
            }
            let answer =
                self.call::<Result<moot_api::Done>>(key, command(Some(commit))).await.flatten().and_then(super::json);
            if let Some(question) = question {
                if let Err(error) = &answer
                    && !matches!(error.code, ErrorCode::Internal | ErrorCode::Unavailable)
                {
                    questions.resume_step(&question, Clock.now())?;
                    return answer;
                }
                // Never repeat an uncertain write.
                let receipt = answer.clone().map_err(|_| {
                    ApiError::new(
                        ErrorCode::Internal,
                        "Notifications may be on. Check this browser before asking again.",
                    )
                });
                questions.finish(&question, receipt, Clock.now());
            }
            answer
        }
        .await;
        self.touch(asks, request);
        result
    }
}
