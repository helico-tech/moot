//! The Server owns the whole approval turn, including any workspace deletion it authorizes.
use super::{Request, Result, Server, unavailable};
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
    store::lifecycle,
    tokens,
};
use serde_json::Value;

/// A confirmed credential change, not a cookie rotation. Changing management rights
/// ends approvals but does not revoke the token's ordinary access.
#[derive(Clone, Copy)]
pub(super) enum Revoked<'a> {
    Session(i64),
    AccountToken { account: i64, id: i64 },
    Management(i64),
    EverywhereElse(&'a SignedIn),
}

impl Revoked<'_> {
    fn session(self, id: i64, belongs: impl FnOnce(&SignedIn) -> bool) -> bool {
        match self {
            Self::Session(ended) => id == ended,
            Self::EverywhereElse(me) => belongs(me) && Some(id) != me.session_id(),
            _ => false,
        }
    }

    fn question(self, one: &Question) -> bool {
        let ended = |id| self.session(id, |me| one.uid == me.uid);
        if matches!(one.state, State::Going(id) if ended(id)) {
            return true; // Only the browser that pressed Allow could finish it.
        }
        match one.by {
            By::Session(id) => ended(id),
            By::AccountToken { account, id, .. } => match self {
                Self::AccountToken { account: owner, id: token } => account == owner && id == token,
                Self::Management(owner) => account == owner,
                Self::EverywhereElse(me) => account == me.id,
                Self::Session(_) => false,
            },
            By::Token { .. } => false,
        }
    }
}

impl Server {
    /// Call synchronously after commit, before leaving this Server turn.
    pub(super) fn retire(&self, revoked: Revoked<'_>) {
        let links = self.access.questions.retire(Clock.now(), |one| revoked.question(one));
        if !links.is_empty() || matches!(revoked, Revoked::Session(_) | Revoked::EverywhereElse(_)) {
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
            typed,
        };
        Err(self.access.questions.ask(&site.address(), new, Clock.now())?)
    }

    pub(super) fn may_still_ask(&self, question: &Question) -> Result<()> {
        if question.workspace.is_some() || !self.db.read(|tx| approval::may_still_ask(tx, question.by, Clock.now()))? {
            return Err(questions::page_over());
        }
        Ok(())
    }

    pub(super) fn going(&self, me: &SignedIn, secret: &str, op: &str) -> Result<Question> {
        let question = self.access.questions.going(me, secret, op, None, Clock.now())?;
        self.may_still_ask(&question)?;
        Ok(question)
    }

    fn proof(&self, me: &SignedIn, site: &Site, question: &Question) -> Result<Proof> {
        let shows = self.shows(me, std::slice::from_ref(site))?;
        Ok(approval::proof(shows, me, question))
    }

    pub(super) fn show(&self, asks: &Asks, site: &Site, input: ShowAllow) -> Result<AllowShown> {
        let (me, now, questions) = (asks.account()?, Clock.now(), &self.access.questions);
        let question = questions.behind(&input.secret, &me.uid, now).ok_or_else(questions::page_over)?;
        let mut shown = approval::shown(&question, me)?;
        if question.state.is_answered() {
            return Ok(shown);
        }
        self.may_still_ask(&question)?;
        let found = self.look(asks, site, &question.op, question.input.clone());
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
        self.may_still_ask(&question)?;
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
                    .db
                    .write(|tx, out| shown.open(tx, out, &opening, now), |_| {})?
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
        let found = self.look(&asks, site, &question.op, question.input.clone());
        match questions.decide(question, asks.account()?, seen, found, Clock.now())? {
            Decision::Return(told) => Ok(told),
            Decision::Run(input) => {
                let answer = self.run(&asks, question.op, input, request, question.asked_by()).await;
                Ok(questions.finish(question, answer, Clock.now()))
            }
        }
    }
}
