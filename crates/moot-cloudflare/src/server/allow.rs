//! The Server owns the whole approval turn, including any workspace deletion it authorizes.
use super::{Request, Result, Server, login::same_session, unavailable};
use crate::workspace::MutationOutcome;
use moot_api::{AllowDone, AllowShown, AnswerAllow, Prove, Right, ShowAllow};
use moot_server::{
    Clock, access,
    approval::{self, Decision, Proof, Requester},
    credentials, directory,
    identity::{self, Asks, SignedIn},
    input,
    passkeys::{self, Site, Whose},
    preview::{self, Asked},
    questions::{self, By, Question, Seen, State},
    row::Row,
    secrets, session,
    store::{self, Out, Transaction, access_expiry::Ended, lifecycle},
    tokens,
};
use serde_json::Value;

/// A change in authority, not a cookie rotation. Changing management rights
/// ends approvals but does not revoke the token's ordinary access.
pub(super) enum Revoked<'a> {
    Session(i64),
    Expired(&'a Ended),
    AccountToken { account: i64, id: i64 },
    Management { account: i64, admin: bool },
    Passkey { me: &'a SignedIn, id: i64 },
    Provider(&'a SignedIn),
    Closed(lifecycle::Key),
}

impl Revoked<'_> {
    /// Only called after the write body succeeded but the storage receipt was lost.
    fn confirmed(&self, tx: &Transaction) -> store::Result<bool> {
        Ok(match *self {
            Self::Session(id) => !store::session_exists(tx, id)?,
            Self::Expired(batch) => batch.confirmed(tx)?,
            Self::AccountToken { account, id } => !store::account_token_exists(tx, account, id)?,
            Self::Management { account, admin } => store::account(tx, account)?.server_admin == admin,
            Self::Passkey { me, id } => !store::passkeys(tx, me, None)?.iter().any(|key| key.id == id),
            Self::Provider(me) => store::connected_to(tx, me.id)?.is_none(),
            Self::Closed(ref key) => lifecycle::current(tx, key)?.deleted.is_some(),
        })
    }

    fn session(&self, id: i64, belongs: impl FnOnce(&SignedIn) -> bool) -> bool {
        match *self {
            Self::Session(ended) => id == ended,
            Self::Expired(batch) => batch.sessions.contains(&id),
            Self::Passkey { me, .. } | Self::Provider(me) => belongs(me) && Some(id) != me.session_id(),
            _ => false,
        }
    }

    fn question(&self, one: &Question) -> bool {
        if let Self::Closed(closed) = self {
            // transition incremented the generation of exactly this incarnation.
            return one.workspace.as_ref().is_some_and(|place| {
                let key = &place.key;
                key.id == closed.id
                    && key.address == closed.address
                    && key.stamp == closed.stamp
                    && key.generation.checked_add(1) == Some(closed.generation)
            });
        }
        let ended = |id| self.session(id, |me| one.uid == me.uid);
        if matches!(one.state, State::Going(id) if ended(id)) {
            return true; // Only the browser that pressed Allow could finish it.
        }
        match one.by {
            By::Session(id) => ended(id),
            By::AccountToken { account, id, .. } => match *self {
                Self::AccountToken { account: owner, id: token } => account == owner && id == token,
                Self::Expired(batch) => batch.tokens.contains(&(account, id)),
                Self::Management { account: owner, .. } => account == owner,
                Self::Passkey { me, .. } | Self::Provider(me) => account == me.id,
                Self::Session(_) | Self::Closed(_) => false,
            },
            By::Token { .. } => false,
        }
    }
}

impl Server {
    /// Reconcile only the credentials changed by this transaction. Never turn a lost
    /// receipt into success or do a readback for a rejected operation.
    pub(super) fn write_credentials<'a, T>(
        &self,
        work: impl FnOnce(&Transaction, &mut Out) -> store::Result<T>,
        revoked: impl FnOnce(&T) -> Option<Revoked<'a>>,
    ) -> store::Result<T> {
        let mut change = None;
        let mut trimmed = Vec::new();
        let result = self.db.write(
            |tx, out| {
                let value = work(tx, out)?;
                change = revoked(&value);
                trimmed = std::mem::take(&mut out.trimmed);
                Ok(value)
            },
            |_| {},
        );
        for one in change.into_iter().chain(trimmed.into_iter().map(Revoked::Session)) {
            self.retire_after(&result, one);
        }
        result
    }

    /// Confirm synchronously before leaving this Server turn. A full expiry batch
    /// needs just one readback on receipt loss and one retirement per collection.
    pub(super) fn retire_after<T>(&self, result: &store::Result<T>, revoked: Revoked<'_>) {
        let committed = match result {
            Ok(_) => Some(true),
            Err(store::Error::Storage) => self.db.read(|tx| revoked.confirmed(tx)).ok(),
            Err(_) => Some(false),
        };
        // An uncertain disconnect must still block a pending reconnection. Only
        // a confirmed change can retire unrelated sessions and their approvals.
        if let Revoked::Provider(me) = revoked
            && committed != Some(false)
        {
            self.access.attempts.disconnected(me.id);
        }
        if committed != Some(true) {
            return;
        }
        let sessions = match revoked {
            Revoked::Expired(batch) if batch.sessions.is_empty() && batch.tokens.is_empty() => return,
            Revoked::Expired(batch) => !batch.sessions.is_empty(),
            Revoked::Session(_) | Revoked::Passkey { .. } | Revoked::Provider(_) => true,
            _ => false,
        };
        let links = self.access.questions.retire(Clock.now(), |one| revoked.question(one));
        if sessions || !links.is_empty() {
            self.access.attempts.retire(&links, |whose, id| revoked.session(id, |me| whose == Whose::Account(me.id)));
        }
    }

    pub(super) fn requester(&self, asks: &Asks, request: &Request) -> Requester<'_> {
        let bearer = request.bearer().map(secrets::hash);
        Requester {
            questions: &self.access.questions,
            by: approval::by(asks, bearer),
            bearer,
            workspace: None,
            now: Clock.now(),
        }
    }

    /// First ask, show and final execution all resolve the target with the same transactions.
    fn look(&self, asks: &Asks, site: &Site, op: &Row, input: Value) -> Result<Asked> {
        access::admit(asks, op.who)?;
        let (me, now) = (asks.account()?, Clock.now());
        if op.id == "workspace.delete" {
            let floor = self.db.write(|tx, _| lifecycle::heartbeat(tx, now), |_| {})?;
            return Ok(self.db.read(|tx| directory::ask_delete(tx, me, input::read(input)?, now, floor))?);
        }
        Ok(self.db.read(|tx| match op.id {
            "account.set_admin" => directory::ask_set_admin(tx, me, input::read(input)?, now),
            "account.create_token" => tokens::ask_create(tx, me, input::read(input)?, now),
            "account.sign_in_link" => credentials::ask_link(tx, me, input::read(input)?, now),
            "auth.revoke_session" => credentials::ask_revoke(tx, me, input::read(input)?, now),
            "provider.connect" => {
                let provider = self.provider()?;
                credentials::ask_connect(tx, me.id, &provider.protocol.issuer(), &provider.name, input::read(input)?)
            }
            "provider.disconnect" => {
                credentials::ask_disconnect(tx, me, Some(site.host()), &self.provider()?.name, input::read(input)?)
            }
            "passkey.create" => credentials::ask_create(tx, me, input::read(input)?),
            "passkey.delete" => credentials::ask_delete(tx, me, Some(site.host()), input::read(input)?),
            _ => Err(unavailable().into()),
        })?)
    }

    pub(super) async fn meant(&self, asks: &Asks, op: Row, input: Value, request: &Request) -> Result<Value> {
        let me = asks.account()?;
        let site = passkeys::sites(Some(&request.site), None).pop().ok_or_else(unavailable)?;
        let requester = self.requester(asks, request);
        let typed = op.in_full(input)?;
        if let Some(question) = approval::question_in(Some(&typed)) {
            let found = requester.asked(&op, question).ok_or_else(questions::over)?;
            if !found.is_about(&typed) {
                let other = self.look(asks, &site, &op, typed.clone()).map_err(|_| questions::another())?;
                if !found.is_about(&other.input) {
                    return Err(questions::another());
                }
            }
            return found.answer(question);
        }
        let found = self.look(asks, &site, &op, typed.clone())?;
        if let Some(already) = found.already {
            if op.id == "workspace.delete" {
                // A direct retry may still have the closing handoff to do. Never delete again.
                return super::json(self.sync_deleted(input::read(already)?).await);
            }
            return Ok(already);
        }
        if op.right == Some(Right::Passkey) && me.session_id().is_some() {
            self.fresh(me, &[site], Clock.now())?;
            return self.run(asks, op, found.input, request, None).await;
        }
        let by = requester.by.ok_or_else(identity::sign_in_first)?;
        let asked_with = match by {
            By::Session(_) => None,
            By::AccountToken { id, account, .. } => {
                Some(self.db.read(|tx| approval::asked_with(tx, id, account, Clock.now()))?)
            }
            By::Token { .. } => return Err(identity::sign_in_first()),
        };
        let new = questions::New {
            uid: me.uid,
            by,
            bearer: requester.bearer,
            asked_with,
            how: approval::how(requester.bearer.is_some(), request.user_agent.as_deref()),
            from: request.address(),
            op,
            workspace: None,
            about: preview::about(None, &op, found.lines.unwrap_or_default(), &found.input),
            input: found.input,
            target_id: found.target_id,
            typed,
        };
        Err(self.access.questions.ask(&site.address(), new, Clock.now())?)
    }

    pub(super) async fn may_still_ask(&self, question: &Question) -> Result<()> {
        if question.workspace.is_some() {
            self.check_workspace_requester(question, false).await.map(drop)
        } else {
            self.may_ask_here(question)
        }
    }

    fn may_ask_here(&self, question: &Question) -> Result<()> {
        if question.workspace.is_some() || !self.db.read(|tx| approval::may_still_ask(tx, question.by, Clock.now()))? {
            return Err(questions::page_over());
        }
        Ok(())
    }

    pub(super) fn going(&self, me: &SignedIn, secret: &str, op: &str) -> Result<Question> {
        let question = self.access.questions.going(me, secret, op, None, Clock.now())?;
        self.may_ask_here(&question)?;
        Ok(question)
    }

    fn proof(&self, me: &SignedIn, site: &Site, question: &Question) -> Result<Proof> {
        // As on native, notifications confer no power over anything else.
        if question.op.id == "push.subscribe" {
            return Ok(Proof::None);
        }
        let shows = self.shows(me, std::slice::from_ref(site))?;
        Ok(approval::proof(shows, me, question))
    }

    /// A Workspace round trip can outlast the proving session, even under the Server gate.
    pub(super) fn check_session(&self, me: &SignedIn) -> Result<()> {
        if !self.db.read(|tx| same_session(tx, Some(me), Clock.now()))? {
            return Err(identity::sign_in_first());
        }
        Ok(())
    }

    /// Keep a lost requester separate from a refused operation: only the latter is an answer.
    async fn look_again(&self, asks: &Asks, site: &Site, question: &Question) -> Result<Result<Asked>> {
        if question.workspace.is_some() {
            self.check_workspace_requester(question, true).await?.ok_or_else(unavailable)
        } else {
            self.may_ask_here(question)?;
            Ok(self.look(asks, site, &question.op, question.input.clone()))
        }
    }

    pub(super) async fn show(&self, asks: &Asks, site: &Site, input: ShowAllow) -> Result<AllowShown> {
        let (me, now, questions) = (asks.account()?, Clock.now(), &self.access.questions);
        let question = questions.behind(&input.secret, &me.uid, now).ok_or_else(questions::page_over)?;
        let mut shown = approval::shown(&question, me)?;
        if question.state.is_answered() {
            return Ok(shown);
        }
        let found = self.look_again(asks, site, &question).await?;
        if question.workspace.is_some() {
            self.check_session(me)?;
        }
        let now = Clock.now();
        if now.0 >= question.expires_at.0 {
            return Err(questions::page_over());
        }
        let Some(seen) = questions.review(&question, &mut shown, found, now)? else {
            return Ok(shown);
        };
        match self.proof(me, site, &question)? {
            Proof::None => questions.remember(&question, me, seen, now)?,
            Proof::MakePasskey => shown.needs_passkey = true,
            Proof::Passkey => {
                shown.prove = Some(Prove::Passkey);
                shown.start = Some(approval::challenge(&self.access.attempts, site, &question, me, seen, now)?);
            }
            Proof::Provider => shown.prove = Some(Prove::Provider),
        }
        Ok(shown)
    }

    pub(super) async fn answer(
        &self,
        asks: &Asks,
        site: &Site,
        input: AnswerAllow,
        request: &Request,
    ) -> Result<AllowDone> {
        let (me, now, questions) = (asks.account()?, Clock.now(), &self.access.questions);
        let question = questions.open(&input, me, now)?;
        self.may_still_ask(&question).await?;
        if question.workspace.is_some() {
            self.check_session(me)?;
        }
        let now = Clock.now();
        if now.0 >= question.expires_at.0 {
            return Err(questions::page_over());
        }
        if !input.allow {
            return questions.cancel(&question, now);
        }
        let (me, seen, cookie) = match self.proof(me, site, &question)? {
            Proof::Passkey => {
                let approval::Assertion { seen, state, credential } =
                    approval::take(&self.access.attempts, site, &question, me, input, now)?;
                let lookup = session::lookup_passkey(site.clone(), credential, Some(question.uid))?;
                let shown = self.db.read(lookup)?.verify(state)?;
                let (cookie, opening) = request.opening(asks)?;
                let signed = self
                    .write_credentials(|tx, out| shown.open(tx, out, &opening, now), |_| None)?
                    .ok_or_else(passkeys::unknown)?;
                (signed, seen, Some(cookie))
            }
            Proof::MakePasskey => return Err(approval::make_passkey()),
            Proof::None => (me.clone(), question.seen_by(me)?, None),
            Proof::Provider => return Err(credentials::provider_first(&self.provider()?.name)),
        };
        let answer = self.settle(me, site, &question, seen, request).await;
        // Revoking this session takes precedence. Even a changed preview must return a rotated cookie.
        if let Some(cookie) = cookie {
            let _ = self.cookie.set(cookie);
        }
        answer
    }

    async fn settle(
        &self,
        me: SignedIn,
        site: &Site,
        question: &Question,
        seen: Seen,
        request: &Request,
    ) -> Result<AllowDone> {
        let questions = &self.access.questions;
        questions.begin(question, Clock.now())?;
        let asks = Asks { account: Some(me), caller: None };
        let found = self.look_again(&asks, site, question).await.unwrap_or_else(Err);
        match questions.decide(question, asks.account()?, seen.clone(), found, Clock.now())? {
            Decision::Return(told) => Ok(told),
            Decision::Run(input) => {
                let answer = if question.workspace.is_some() {
                    match self.approved_workspace(question, asks.account()?, input, site, seen).await {
                        Ok(MutationOutcome::PreviewChanged) => {
                            return Err(questions.preview_changed(question, Clock.now()));
                        }
                        Ok(MutationOutcome::Applied(answer)) => Ok(answer),
                        Err(error) => Err(error),
                    }
                } else {
                    self.run(&asks, question.op, input, request, Some(question)).await
                };
                Ok(questions.finish(question, answer, Clock.now()))
            }
        }
    }
}
