//! A workspace token asks here. Its bearer, both question secrets and the proof stay in Server.
use super::{Command, Key, Principal, Request, Result, Server, unavailable};
use crate::workspace::{Authority, Creation, CreationOutcome, Grant, Prepared, Preview};
use moot_api::{ApiError, ErrorCode, NewInvite, NewToken, Time, Token};
use moot_server::{
    Clock, approval,
    identity::{self, Asks, SignedIn},
    input,
    passkeys::{self, Site},
    preview::{self, Asked},
    questions::{self, By, Question, Seen, State, Workspace},
    row::Row,
    store::lifecycle,
    workspace_tokens,
};
use serde_json::Value;

impl Preview {
    fn read(op: Row, mut input: Value) -> Result<Self> {
        // A program can poll using another spelling of the same target. Resolve only the
        // operation fields: the question belongs to Server even on this second lookup.
        if let Some(fields) = input.as_object_mut() {
            fields.remove("question");
        }
        match op.id {
            "invite.create" => Ok(Self::Invite(input::read(input)?)),
            "token.create" => Ok(Self::Token(input::read(input)?)),
            _ => Err(unavailable()),
        }
    }
}

impl Authority {
    fn of(question: &Question) -> Option<(&Key, Self)> {
        let place = question.workspace.as_ref()?;
        let By::Token { id, hash, user, workspace } = question.by else { return None };
        if workspace != place.key.id || !matches!(question.op.id, "invite.create" | "token.create") {
            return None;
        }
        Some((&place.key, Self { uid: question.uid, user, role: place.role, grant: Grant::Token(id, hash) }))
    }
}

impl Server {
    pub(super) async fn ask_workspace(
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
        let prepare =
            Command::PrepareApproval { principal, op: op.id.into(), site: request.site.clone(), valid: typed.is_ok() };
        let prepared: Prepared = self.call(&key, prepare).await?;
        let typed = typed?;
        if let Some(me) = &asks.account {
            self.check_session(me)?;
            self.touch(asks, request);
        }
        let Prepared { uid, user, role, workspace, asked_with } = prepared;
        let grant = match (&asked_with, requester.bearer) {
            (Some(one), Some(hash)) => {
                requester.by = Some(By::Token { id: one.token_id, hash, user, workspace: key.id });
                Grant::Token(one.token_id, hash)
            }
            (None, None) if asks.account()?.uid == uid => Grant::Session(asks.account()?.session()?.id),
            _ => return Err(unavailable()),
        };
        let authority = Authority { uid, user, role, grant };
        if let Some(secret) = approval::question_in(Some(&typed)) {
            requester.now = Clock.now();
            let question = requester.asked(&op, secret).ok_or_else(questions::over)?;
            let (_, original) = Authority::of(&question).ok_or_else(questions::over)?;
            if original != authority {
                self.retire_grant(&key, original);
                return Err(questions::over());
            }
            if !question.is_about(&typed) {
                let preview = Preview::read(op, typed.clone())?;
                let other = self
                    .check_approval(&key, authority, Some(preview))
                    .await?
                    .ok_or_else(unavailable)?
                    .map_err(|_| questions::another())?;
                if !question.is_about(&other.input) {
                    return Err(questions::another());
                }
                requester.now = Clock.now();
                return requester.asked(&op, secret).ok_or_else(questions::over)?.answer(secret);
            }
            return question.answer(secret);
        }
        let site = passkeys::sites(Some(&request.site), None).pop().ok_or_else(unavailable)?;
        let preview = Preview::read(op, typed.clone())?;
        let found = self.check_approval(&key, authority, Some(preview)).await?.ok_or_else(unavailable)??;
        if let Grant::Session(_) = grant {
            let target = Preview::read(op, found.input)?;
            return match self.create_in_workspace(&key, authority, asks.account()?, target, &site, None).await? {
                CreationOutcome::Created(answer) => Ok(answer),
                CreationOutcome::PreviewChanged => Err(unavailable()),
            };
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

    /// One grant can have several questions. A changed role, UID or token can already
    /// have its own valid questions, even in the same workspace and under the same id.
    fn retire_grant(&self, key: &Key, authority: Authority) {
        let links = self.access.questions.retire(Clock.now(), |one| Authority::of(one) == Some((key, authority)));
        if !links.is_empty() {
            self.access.attempts.retire(&links, |_, _| false);
        }
    }

    async fn check_approval(
        &self,
        key: &Key,
        authority: Authority,
        input: Option<Preview>,
    ) -> Result<Option<Result<Asked>>> {
        let check = Command::CheckApproval { authority, input };
        self.call(key, check).await.inspect_err(|error| {
            // A target refusal is in the inner result. Only the authority check reports Gone here.
            if error.code == ErrorCode::Gone {
                self.retire_grant(key, authority);
            }
        })
    }

    pub(super) async fn check_workspace_requester(
        &self,
        question: &Question,
        preview: bool,
    ) -> Result<Option<Result<Asked>>> {
        let (key, authority) = Authority::of(question).ok_or_else(questions::page_over)?;
        self.current_workspace(key)?;
        let input = preview.then(|| Preview::read(question.op, question.input.clone())).transpose()?;
        self.check_approval(key, authority, input)
            .await
            .map_err(|error| if error.code == ErrorCode::NotFound { questions::page_over() } else { error })
    }

    pub(super) async fn approved_workspace(
        &self,
        question: &Question,
        me: &SignedIn,
        input: Value,
        site: &Site,
        seen: Seen,
    ) -> Result<CreationOutcome> {
        let (key, authority) = Authority::of(question).ok_or_else(questions::page_over)?;
        let target = Preview::read(question.op, input)?;
        self.create_in_workspace(key, authority, me, target, site, Some((question, seen))).await
    }

    async fn create_in_workspace(
        &self,
        key: &Key,
        authority: Authority,
        me: &SignedIn,
        target: Preview,
        site: &Site,
        approval: Option<(&Question, Seen)>,
    ) -> Result<CreationOutcome> {
        let session = me.session()?.id;
        let (question, seen) = approval.unzip();
        let live = || {
            self.current_workspace(key)?;
            self.check_session(me)?;
            if me.uid != authority.uid {
                return Err(identity::sign_in_first());
            }
            match (question, authority.grant) {
                (None, Grant::Session(id)) if id == session => self.fresh(me, std::slice::from_ref(site), Clock.now()),
                (Some(question), Grant::Token(..)) => {
                    // A timely claim starts its own Running window, independent of the Open deadline.
                    let current = self.access.questions.by_link(&question.link, &me.uid, Clock.now());
                    current.filter(|one| matches!(one.state, State::Running)).map(drop).ok_or_else(questions::page_over)
                }
                _ => Err(questions::page_over()),
            }
        };
        live()?;
        let (creation, token) = match target {
            Preview::Invite(input) => (Creation::Invite { input, site: site.address() }, None),
            Preview::Token(input) => {
                let (secret, hash) = workspace_tokens::secret()?;
                (Creation::Token { input, hash, seen }, Some((secret, hash)))
            }
        };
        let unconfirmed = creation.unconfirmed();
        let command = Command::Create { authority, session, creation };
        let made: CreationOutcome = self.call(key, command).await.inspect_err(|error| {
            if error.code == ErrorCode::Gone {
                self.retire_grant(key, authority);
            }
        })?;
        let CreationOutcome::Created(made) = made else {
            // Neither direct browser requests nor invitations sent a token preview to compare.
            return if question.is_some() && token.is_some() { Ok(made) } else { Err(unconfirmed) };
        };
        let Some((secret, hash)) = token else {
            let invite: NewInvite = serde_json::from_value(made).map_err(|_| unconfirmed.clone())?;
            return serde_json::to_value(invite).map(CreationOutcome::Created).map_err(|_| unconfirmed);
        };
        let token: Token = serde_json::from_value(made).map_err(|_| unconfirmed.clone())?;
        // As on native, a token must not become a way to stay after losing access.
        // Do not compensate an ambiguous create: only a confirmed id and our digest may be undone.
        let confirm = Command::ConfirmToken { authority, id: token.id, hash };
        let checked = self
            .call::<Option<Time>>(key, confirm)
            .await
            .and_then(|until| match (authority.grant, until) {
                (Grant::Session(_), None) => Ok(()),
                (Grant::Token(..), Some(end)) if Clock.now().0 >= end.0 => Err(questions::page_over()),
                (Grant::Token(..), Some(_)) => Ok(()),
                _ => Err(unavailable()),
            })
            .inspect_err(|error| {
                if error.code == ErrorCode::Gone {
                    self.retire_grant(key, authority);
                }
            })
            // Losing this session or Running claim does not revoke the grant's other questions.
            .and_then(|()| live());
        if let Err(error) = checked {
            let undo = Command::UndoToken { id: token.id, hash };
            self.call::<()>(key, undo).await.map_err(|_| unconfirmed.clone())?;
            // The program can collect only this answer, never retry a compensated write.
            if question.is_some() && error.code.is_for_now() {
                return Err(ApiError::new(
                    ErrorCode::Internal,
                    "No token was issued. Start a new request for approval.",
                ));
            }
            return Err(error);
        }
        serde_json::to_value(NewToken { token, secret }).map(CreationOutcome::Created).map_err(|_| unconfirmed)
    }
}
