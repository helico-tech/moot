//! A workspace token asks here. Its bearer, both question secrets and the proof stay in Server.
use super::{Command, Key, Principal, Request, Result, Server, unavailable};
use crate::workspace::{Authority, Inviter};
use moot_api::{CreateInvite, ErrorCode};
use moot_server::{
    Clock, approval,
    identity::{self, Asks, SignedIn},
    input, passkeys,
    preview::{self, Asked},
    questions::{self, By, Question, Workspace},
    row::Row,
    store::lifecycle,
};
use serde_json::Value;

impl Authority {
    fn of(question: &Question) -> Result<(&Key, Self)> {
        let place = question.workspace.as_ref().ok_or_else(questions::page_over)?;
        let By::Token { id, hash, user, workspace } = question.by else { return Err(questions::page_over()) };
        if workspace != place.key.id || question.op.id != "invite.create" {
            return Err(questions::page_over());
        }
        Ok((&place.key, Self { uid: question.uid, user, role: place.role, token: Some((id, hash)) }))
    }
}

impl Server {
    pub(super) async fn ask_invite(
        &self,
        asks: &Asks,
        op: Row,
        request: &Request,
        key: Key,
        principal: Principal,
    ) -> Result<Value> {
        let body = input::json(request.content_type.as_deref(), request.body.as_bytes());
        let mut requester = self.requester(asks, request);
        requester.workspace = Some(key.clone());
        // A completed answer outlives the grant, not the workspace incarnation that issued it.
        if key.id != 0 && requester.answered(&op, body.as_ref().ok()).is_some() {
            self.call::<()>(&key, Command::CheckScope).await?;
            requester.now = Clock.now();
            return requester.answered(&op, body.as_ref().ok()).ok_or_else(questions::over)?;
        }
        let typed = body.and_then(|body| op.in_full(Value::Object(input::fields(&op, body)?)));
        let prepare = Command::PrepareInvite { principal, site: request.site.clone(), valid: typed.is_ok() };
        let inviter: Inviter = self.call(&key, prepare).await?;
        let typed = typed?;
        if let Some(me) = &asks.account {
            self.check_session(me)?;
            self.touch(asks, request);
        }
        let Inviter { uid, user, role, workspace, asked_with } = inviter;
        let token = match (&asked_with, requester.bearer) {
            (Some(one), Some(hash)) => {
                requester.by = Some(By::Token { id: one.token_id, hash, user, workspace: key.id });
                Some((one.token_id, hash))
            }
            (None, None) if asks.account()?.uid == uid => None,
            _ => return Err(unavailable()),
        };
        if let Some(secret) = approval::question_in(Some(&typed)) {
            requester.now = Clock.now();
            let question = requester.asked(&op, secret).ok_or_else(questions::over)?;
            if question.uid != uid || question.workspace.as_ref().is_none_or(|place| place.role != role) {
                return Err(questions::over());
            }
            if !question.is_about(&typed) {
                return Err(questions::another());
            }
            return question.answer(secret);
        }
        let site = passkeys::sites(Some(&request.site), None).pop().ok_or_else(unavailable)?;
        let authority = Authority { uid, user, role, token };
        let found = self.invite_preview(&key, &authority, typed.clone()).await?;
        if token.is_none() {
            let me = asks.account()?;
            self.fresh(me, &[site], Clock.now())?;
            return self.create_invite(&key, authority, me, found.input, request).await;
        }
        let new = questions::New {
            uid,
            by: requester.by.ok_or_else(unavailable)?,
            bearer: requester.bearer,
            asked_with,
            how: approval::how(true, request.user_agent.as_deref()),
            from: request.address(),
            op,
            workspace: Some(Workspace { key, role }),
            about: preview::about(Some(workspace), &op, found.lines.unwrap_or_default(), &found.input),
            input: found.input,
            typed,
        };
        Err(self.access.questions.ask(&site.address(), new, Clock.now())?)
    }

    /// Check the directory before crossing objects. The workspace checks the same key inside its transaction.
    fn current_workspace(&self, key: &Key) -> Result<()> {
        if self.db.read(|tx| lifecycle::route(tx, &key.address))?.as_ref() != Some(key) {
            return Err(questions::page_over());
        }
        Ok(())
    }

    async fn invite_preview(&self, key: &Key, authority: &Authority, input: Value) -> Result<Asked> {
        let input = Some(input::read::<CreateInvite>(input)?);
        let check = Command::CheckInvite { authority: *authority, input };
        self.call::<Option<Result<Asked>>>(key, check).await?.ok_or_else(unavailable)?
    }

    pub(super) async fn check_inviter(&self, question: &Question, preview: bool) -> Result<Option<Result<Asked>>> {
        let (key, authority) = Authority::of(question)?;
        self.current_workspace(key)?;
        let input = preview.then(|| input::read(question.input.clone())).transpose()?;
        let check = Command::CheckInvite { authority, input };
        self.call(key, check).await.map_err(|error| match error.code {
            // Only a definitive loss of this grant, not a failed lookup or an operation refusal.
            ErrorCode::Gone => {
                let links = self.access.questions.retire(Clock.now(), |one| one.link == question.link);
                if !links.is_empty() {
                    self.access.attempts.retire(&links, |_, _| false);
                }
                error
            }
            ErrorCode::NotFound => questions::page_over(),
            _ => error,
        })
    }

    pub(super) async fn approved_invite(
        &self,
        question: &Question,
        me: &SignedIn,
        input: Value,
        request: &Request,
    ) -> Result<Value> {
        let (key, authority) = Authority::of(question)?;
        self.create_invite(key, authority, me, input, request).await
    }

    async fn create_invite(
        &self,
        key: &Key,
        authority: Authority,
        me: &SignedIn,
        input: Value,
        request: &Request,
    ) -> Result<Value> {
        self.current_workspace(key)?;
        self.check_session(me)?;
        if me.uid != authority.uid {
            return Err(identity::sign_in_first());
        }
        let command = Command::CreateInvite {
            authority,
            session: me.session()?.id,
            input: input::read(input)?,
            site: request.site.clone(),
        };
        self.call(key, command).await
    }
}
