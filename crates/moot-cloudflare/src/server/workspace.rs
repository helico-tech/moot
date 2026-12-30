//! A workspace token asks here. Its bearer, both question secrets and the proof stay in Server.
use super::{Command, Key, Principal, Request, Result, Server, unavailable};
use crate::workspace::{
    Authority, Grant, Mutation, MutationOutcome, PreparedApproval, Preview, Reviewed, RoleReceipt, RoleTarget,
    target_changed,
};
use moot_api::{ApiError, ErrorCode, NewInvite, NewToken, Time, Token, UserKind, UserRef};
use moot_server::{
    Clock, approval,
    identity::{self, Asks, SignedIn},
    input,
    passkeys::{self, Site},
    preview::{self, Asked},
    questions::{self, By, Question, Seen, State, Workspace},
    row::Row,
    store::{Uid, lifecycle},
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
            #[cfg(feature = "worker-checks")]
            "push.subscribe" => Ok(Self::Subscribe(input::read(input)?)),
            "webhook.create" => {
                let hook: moot_api::CreateWebhook = input::read(input)?;
                // No sender or verified destination policy. Never ask a person to approve it.
                #[cfg(not(feature = "worker-checks"))]
                if hook.kind == moot_api::WebhookKind::Outgoing {
                    return Err(ApiError::new(
                        ErrorCode::Unavailable,
                        "Outgoing webhooks are not available on this host.",
                    ));
                }
                Ok(Self::Webhook(hook))
            }
            "invite.create" => Ok(Self::Invite(input::read(input)?)),
            "token.create" => Ok(Self::Token(input::read(input)?)),
            "user.set_role" => Ok(Self::Role(input::read(input)?)),
            _ => Err(unavailable()),
        }
    }
}

impl Authority {
    pub(super) fn of(question: &Question) -> Option<(&Key, Self)> {
        let place = question.workspace.as_ref()?;
        if !Preview::handles(question.op.id) {
            return None;
        }
        let grant = match question.by {
            By::Token { id, hash, user, workspace } if user == place.membership.user && workspace == place.key.id => {
                Grant::Token(id, hash)
            }
            By::Session(id) if question.op.id == "push.subscribe" => Grant::Session(id),
            _ => return None,
        };
        Some((&place.key, Self { uid: question.uid, membership: place.membership, role: place.role, grant }))
    }
}

impl Server {
    pub(super) async fn ask_workspace(
        &mut self,
        asks: &Asks,
        op: Row,
        request: &Request,
        key: Key,
        principal: Principal,
    ) -> Result<Value> {
        let body = request.input();
        let mut requester = self.requester(asks, request);
        requester.workspace = Some(key.clone());
        // A completed answer outlives the grant, not the workspace incarnation that issued it.
        if key.id != 0
            && let Some(answer) = requester.answered(&op, body.as_ref().ok())
        {
            // Server already charged a session. Only a bearer needs its Workspace bucket.
            let Some(hash) = requester.bearer else { return answer };
            if !self.call::<bool>(&key, Command::CheckScope { hash }).await? {
                self.charge_address(super::AddressLimit::Anonymous, request.address(), Clock.now())?;
            }
            requester.now = Clock.now();
            return requester.answered(&op, body.as_ref().ok()).ok_or_else(questions::over)?;
        }
        let typed = body.and_then(|body| op.in_full(Value::Object(input::fields(&op, body)?)));
        let prepare =
            Command::PrepareApproval { principal, op: op.id.into(), site: request.site.clone(), valid: typed.is_ok() };
        let reply = self.call::<(PreparedApproval, Option<i64>)>(&key, prepare).await;
        if matches!(principal, Principal::Bearer(_)) && matches!(&reply, Err(e) if e.code == ErrorCode::Unauthorized) {
            self.charge_address(super::AddressLimit::WrongToken, request.address(), Clock.now())?;
        }
        let (prepared, wait) = reply?;
        let typed = typed?;
        let PreparedApproval { uid, membership, role, workspace, asked_with, not_noted } = prepared;
        if let Some(log) = &mut self.log {
            log.member(&key, membership.user);
            log.approval_wait.set(wait);
        }
        if not_noted {
            self.credential(super::CredentialEvent::TokenNotNoted);
        }
        if let Some(me) = &asks.account {
            self.check_session(me)?;
            self.touch(asks, request);
        }
        let mut requester = self.requester(asks, request);
        requester.workspace = Some(key.clone());
        let user = membership.user;
        let grant = match (&asked_with, requester.bearer) {
            (Some(one), Some(hash)) => {
                requester.by = Some(By::Token { id: one.token_id, hash, user, workspace: key.id });
                Grant::Token(one.token_id, hash)
            }
            (None, None) if asks.account()?.uid == uid => Grant::Session(asks.account()?.session()?.id),
            _ => return Err(unavailable()),
        };
        let authority = Authority { uid, membership, role, grant };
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
                if !question.is_about(&other.asked.input)
                    || other.role_target != question.workspace.as_ref().and_then(|w| w.role_target)
                {
                    return Err(questions::another());
                }
                requester.now = Clock.now();
                return requester.asked(&op, secret).ok_or_else(questions::over)?.answer(secret);
            }
            return question.answer(secret);
        }
        let site = passkeys::sites(Some(&request.site), None).pop().ok_or_else(unavailable)?;
        let preview = Preview::read(op, typed.clone())?;
        let Reviewed { asked: found, role_target } =
            self.check_approval(&key, authority, Some(preview)).await?.ok_or_else(unavailable)??;
        // Native returns a checked no-op before freshness or a program question.
        if let Some(already) = found.already {
            if let Grant::Session(_) = grant {
                self.check_session(asks.account()?)?;
            }
            return Ok(already);
        }
        if let Grant::Session(_) = grant
            && op.right == Some(moot_api::Right::Passkey)
        {
            let target = Preview::read(op, found.input)?;
            return match self
                .apply_in_workspace(&key, authority, asks.account()?, (target, role_target), &site, None)
                .await?
            {
                MutationOutcome::Applied(answer) => Ok(answer),
                MutationOutcome::PreviewChanged => Err(unavailable()),
            };
        }
        let new = questions::New {
            uid,
            by: requester.by.ok_or_else(unavailable)?,
            bearer: requester.bearer,
            asked_with,
            how: request.how(),
            from: request.address(),
            op,
            workspace: Some(Workspace { key, membership, role, role_target }),
            about: preview::about(Some(workspace), &op, found.lines.unwrap_or_default(), &found.input),
            input: found.input,
            target_id: found.target_id,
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
        self.retire_workspace_questions(key, |who| who == authority);
    }

    pub(super) fn retire_departure(&self, key: &Key, target: super::Departure) {
        self.retire_workspace_questions(key, |who| match target {
            super::Departure::Member(member) => who.membership == member,
            super::Departure::Token(token) => {
                who.membership.user == token.user && matches!(who.grant, Grant::Token(id, _) if id == token.token)
            }
        });
    }

    fn retire_management(&self, key: &Key, target: RoleTarget) {
        self.retire_workspace_questions(key, |who| who.membership.user == target.user && who.uid == target.uid);
    }

    fn retire_workspace_questions(&self, key: &Key, ended: impl Fn(Authority) -> bool) {
        let links = self
            .access
            .questions
            .retire(Clock.now(), |one| Authority::of(one).is_some_and(|(place, who)| place == key && ended(who)));
        if !links.is_empty() {
            self.access.attempts.retire(&links, |_, _| false);
        }
    }

    async fn check_approval(
        &self,
        key: &Key,
        authority: Authority,
        input: Option<Preview>,
    ) -> Result<Option<Result<Reviewed>>> {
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
        if let Grant::Session(id) = authority.grant
            && !self.db.read(|tx| moot_server::store::still_signed_in(tx, id, Clock.now()))?
        {
            return Err(questions::page_over());
        }
        let input = preview.then(|| Preview::read(question.op, question.input.clone())).transpose()?;
        let found = self
            .check_approval(key, authority, input)
            .await
            .map_err(|error| if error.code == ErrorCode::NotFound { questions::page_over() } else { error })?;
        let target = question.workspace.as_ref().and_then(|place| place.role_target);
        Ok(found.map(|review| {
            review.and_then(|review| {
                if review.role_target != target {
                    return Err(target_changed());
                }
                Ok(review.asked)
            })
        }))
    }

    pub(super) async fn approved_workspace(
        &self,
        question: &Question,
        me: &SignedIn,
        input: Value,
        site: &Site,
        seen: Seen,
    ) -> Result<MutationOutcome> {
        let (key, authority) = Authority::of(question).ok_or_else(questions::page_over)?;
        let target = Preview::read(question.op, input)?;
        let uid = question.workspace.as_ref().and_then(|place| place.role_target);
        self.apply_in_workspace(key, authority, me, (target, uid), site, Some((question, seen))).await
    }

    async fn apply_in_workspace(
        &self,
        key: &Key,
        authority: Authority,
        me: &SignedIn,
        (target, uid): (Preview, Option<Uid>),
        site: &Site,
        approval: Option<(&Question, Seen)>,
    ) -> Result<MutationOutcome> {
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
        let mut webhook = None;
        let (mutation, token) = match target {
            Preview::Webhook(input) => {
                use crate::workspace::Delivery;
                use moot_api::WebhookKind;
                let (delivery, post_url, secret) = match input.kind {
                    WebhookKind::Incoming => {
                        // Hold the Server turn over the account handle snapshot and the bot write.
                        let (url, hash) = moot_server::webhooks::post_url(Some(&site.address()), &key.address)?;
                        (Delivery::Incoming { names: self.names()?, hash }, Some(url), None)
                    }
                    #[cfg(not(feature = "worker-checks"))]
                    WebhookKind::Outgoing => return Err(unavailable()),
                    #[cfg(feature = "worker-checks")]
                    WebhookKind::Outgoing => {
                        let signing_key = moot_server::secrets::signing_key()?;
                        (Delivery::Outgoing { signing_key: signing_key.clone() }, None, Some(signing_key))
                    }
                };
                webhook = Some((input.kind, post_url, secret));
                (Mutation::Webhook { input, delivery, seen }, None)
            }
            #[cfg(feature = "worker-checks")]
            Preview::Subscribe(_) => return Err(unavailable()),
            Preview::Role(input) => {
                let UserRef::Id(user) = input.user else { return Err(unavailable()) };
                let target = RoleTarget { user, uid: uid.ok_or_else(unavailable)?, role: input.role };
                (Mutation::Role { target, seen }, None)
            }
            Preview::Invite(input) => (Mutation::Invite { input, site: site.address() }, None),
            Preview::Token(input) => {
                let (secret, hash) = workspace_tokens::secret()?;
                (Mutation::Token { input, hash, seen }, Some((secret, hash)))
            }
        };
        let unconfirmed = mutation.unconfirmed();
        let role = match mutation {
            Mutation::Role { target, .. } => Some(target),
            _ => None,
        };
        let compared = question.is_some() && !matches!(mutation, Mutation::Invite { .. });
        let command = Command::Create { authority, session, creation: mutation };
        let made = self.call::<MutationOutcome>(key, command).await.inspect_err(|error| {
            if error.code == ErrorCode::Gone {
                self.retire_grant(key, authority);
            }
        });
        if let Some(target) = role {
            return self.role_receipt(key, target, question.is_some(), made, unconfirmed).await;
        }
        let made = made?;
        let MutationOutcome::Applied(made) = made else {
            return if compared { Ok(made) } else { Err(unconfirmed) };
        };
        if let Some((kind, post_url, secret)) = webhook {
            let webhook: moot_api::Webhook = serde_json::from_value(made).map_err(|_| unconfirmed.clone())?;
            if webhook.kind != kind || webhook.created_by != authority.membership.user {
                return Err(unconfirmed);
            }
            return serde_json::to_value(moot_api::NewWebhook { webhook, post_url, secret })
                .map(MutationOutcome::Applied)
                .map_err(|_| unconfirmed);
        }
        let Some((secret, hash)) = token else {
            let invite: NewInvite = serde_json::from_value(made).map_err(|_| unconfirmed.clone())?;
            return serde_json::to_value(invite).map(MutationOutcome::Applied).map_err(|_| unconfirmed);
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
        serde_json::to_value(NewToken { token, secret }).map(MutationOutcome::Applied).map_err(|_| unconfirmed)
    }

    async fn role_receipt(
        &self,
        key: &Key,
        target: RoleTarget,
        approved: bool,
        result: Result<MutationOutcome>,
        unconfirmed: ApiError,
    ) -> Result<MutationOutcome> {
        match result {
            Ok(MutationOutcome::PreviewChanged) if approved => return Ok(MutationOutcome::PreviewChanged),
            Ok(MutationOutcome::Applied(value)) => {
                if let Ok(RoleReceipt { user, changed }) = serde_json::from_value(value)
                    && user.id == target.user
                    && user.kind == UserKind::Human
                    && user.role == target.role
                    && user.deactivated_at.is_none()
                {
                    if changed {
                        self.retire_management(key, target);
                    }
                    return serde_json::to_value(user).map(MutationOutcome::Applied).map_err(|_| unconfirmed);
                }
            }
            Err(error) if error.code != ErrorCode::Internal => return Err(error),
            _ => {}
        }
        // A missing receipt never authorizes replay or proves success. Check only this
        // person's management rights under the same lifecycle key, still in this turn.
        if matches!(self.call::<bool>(key, Command::CheckRoleLoss(target)).await, Ok(true)) {
            self.retire_management(key, target);
        }
        Err(unconfirmed)
    }
}
