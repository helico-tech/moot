//! The approval protocol shared by both hosts. Questions and proofs live only in the Server's memory.
use crate::credentials::{self, Shows};
use crate::identity::{Asks, Caller, Key, SignedIn, With};
use crate::passkeys::{self, Attempts, Site, What, Whose};
use crate::preview::Asked;
use crate::questions::{self, By, Question, Questions, Seen, State};
use crate::row::Row;
use crate::store::{self, Transaction, View};
use moot_api::{
    AllowDone, AllowOutcome, AllowShown, AnswerAllow, ApiError, AskedWith, ErrorCode, May, Right, Start, Time,
};
use serde_json::{Map, Value};
use webauthn_rs::prelude::DiscoverableAuthentication;

/// Who asks, by the key that they came with.
pub fn by(asks: &Asks, bearer: Option<[u8; 32]>) -> Option<By> {
    match asks {
        Asks { account: Some(me), .. } => Some(match &me.with {
            With::Session(session) => By::Session(session.id),
            With::Token(key) => By::AccountToken { id: key.id, hash: me.hash, account: me.id },
        }),
        Asks { caller: Some(Caller { id, workspace, key: Key::Token(token), .. }), .. } => {
            Some(By::Token { id: *token, hash: bearer?, user: *id, workspace: *workspace })
        }
        _ => None,
    }
}

pub fn question_in(input: Option<&Value>) -> Option<&str> {
    input?.get("question")?.as_str()
}

/// The identity and scope that may collect a result. A revoked token can collect only a completed answer.
pub struct Requester<'a> {
    pub questions: &'a Questions,
    pub by: Option<By>,
    pub bearer: Option<[u8; 32]>,
    pub workspace: Option<questions::WorkspaceKey>,
    pub now: Time,
}

impl Requester<'_> {
    pub fn asked(&self, op: &Row, question: &str) -> Option<Question> {
        let found = self.questions.asked(question, self.by, self.bearer, self.now)?;
        let is_here =
            found.op.id == op.id && found.workspace.as_ref().map(|place| &place.key) == self.workspace.as_ref();
        is_here.then_some(found)
    }

    /// Before role and grant checks: what the caller asked for can have ended its own grant.
    pub fn answered(&self, op: &Row, input: Option<&Value>) -> Option<Result<Value, ApiError>> {
        let question = question_in(input).filter(|_| op.needs_a_person())?;
        let found = self.asked(op, question).filter(|one| one.state.is_answered())?;
        let fields = crate::input::fields(op, input?.clone()).ok()?;
        let given = op.in_full(Value::Object(fields)).ok()?;
        found.is_about(&given).then(|| found.answer(question))
    }
}

pub fn asked_with(tx: &Transaction, id: i64, account: i64, now: Time) -> store::Result<AskedWith> {
    let token = store::account_token(tx, account, id, View { now, mine: None })?;
    Ok(AskedWith { token_id: id, name: token.name, created_at: token.created_at, workspace_address: None })
}

/// The session id is never reused. For a token, also check the original hash and the current grant.
pub fn may_still_ask(tx: &Transaction, by: By, now: Time) -> store::Result<bool> {
    match by {
        By::Session(id) => store::still_signed_in(tx, id, now),
        By::AccountToken { hash, account, id } => {
            let token = store::account_of_token(tx, None, &hash, now)?;
            Ok(token.is_some_and(|me| {
                me.id == account && me.token().is_some_and(|key| key.id == id && key.may == May::Manage)
            }))
        }
        By::Token { .. } => Ok(false),
    }
}

/// What Allow asks somebody to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proof {
    /// Nothing more.
    None,
    Passkey,
    Provider,
    /// They have nothing yet, and it needs something.
    MakePasskey,
}

pub fn proof(shows: Shows, me: &SignedIn, question: &Question) -> Proof {
    match shows {
        Shows::Passkey => Proof::Passkey,
        Shows::Provider if question.proved == me.session_id() => Proof::None,
        Shows::Provider => Proof::Provider,
        // The first passkey of somebody can only be made without one.
        Shows::Nothing | Shows::OldProvider if question.op.right == Some(Right::Browser) => Proof::None,
        Shows::Nothing | Shows::OldProvider => Proof::MakePasskey,
    }
}

/// The page sees the outcome, never the answer itself.
pub fn shown(question: &Question, me: &SignedIn) -> Result<AllowShown, ApiError> {
    let mut shown = AllowShown {
        operation: question.op.id.into(),
        action: question.about.action.clone(),
        workspace_name: question.about.workspace.clone(),
        workspace_address: question.workspace.as_ref().map(|place| place.address().to_string()),
        lines: question.about.lines.clone(),
        asked_with: question.asked_with.clone(),
        asked_how: question.how,
        asked_from: question.from.to_string(),
        asked_at: question.asked_at,
        expires_at: question.expires_at,
        prove: None,
        needs_passkey: false,
        start: None,
        outcome: None,
        message: None,
    };
    match &question.state {
        State::Done(answer) => {
            let AllowDone { outcome, message } = told(answer);
            return Ok(AllowShown { outcome: Some(outcome), message, ..shown });
        }
        State::No => return Ok(AllowShown { outcome: Some(AllowOutcome::No), ..shown }),
        // In this browser: the page was loaded again, or it came back from the login provider.
        State::Going(session) if me.session_id() == Some(*session) => shown.outcome = Some(AllowOutcome::Go),
        // Somebody pressed in another tab just now.
        State::Running | State::Going(_) => return Err(questions::page_over()),
        State::Open => {}
    }
    Ok(shown)
}

impl Questions {
    /// A definitive refusal or an authorized no-op ends the question without asking for proof.
    pub fn review(
        &self,
        question: &Question,
        shown: &mut AllowShown,
        found: Result<Asked, ApiError>,
        now: Time,
    ) -> Result<Option<Seen>, ApiError> {
        let answer = match found {
            Ok(found) if found.target_id != question.target_id => Err(question.replaced()),
            Ok(Asked { already: Some(answer), .. }) => Ok(answer),
            Ok(found) => {
                let seen = found.seen();
                if let Some(lines) = found.lines {
                    shown.lines = lines;
                }
                return Ok(shown.outcome.is_none().then_some(seen));
            }
            Err(e) if e.code.is_for_now() || e.code.status() >= 500 => return Err(e),
            Err(e) => Err(e),
        };
        self.claim(question, now)?;
        let AllowDone { outcome, message } = self.finish(question, answer, now);
        shown.outcome = Some(outcome);
        shown.message = message;
        Ok(None)
    }

    /// When no passkey challenge carries the preview, bind it to the browser session here.
    pub fn remember(&self, question: &Question, me: &SignedIn, seen: Seen, now: Time) -> Result<(), ApiError> {
        let session = me.session()?.id;
        self.change(&question.link, now, |one| {
            if !matches!(one.state, State::Open) {
                return Err(questions::page_over());
            }
            one.seen.retain(|(id, _)| *id != session);
            if one.seen.len() >= store::SESSIONS as usize {
                one.seen.pop_front();
            }
            one.seen.push_back((session, seen));
            Ok(())
        })
        .ok_or_else(questions::page_over)?
    }

    pub fn open(&self, input: &AnswerAllow, me: &SignedIn, now: Time) -> Result<Question, ApiError> {
        self.behind(&input.secret, &me.uid, now)
            .filter(|one| match one.state {
                State::Open => true,
                // The browser may still say No instead of completing the step. Resume via show, not a second yes.
                State::Going(session) => !input.allow && me.session_id() == Some(session),
                _ => false,
            })
            .ok_or_else(questions::page_over)
    }

    pub fn cancel(&self, question: &Question, now: Time) -> Result<AllowDone, ApiError> {
        self.claim(question, now)?;
        self.done(&question.link, State::No, now);
        Ok(AllowDone { outcome: AllowOutcome::No, message: None })
    }

    pub fn begin(&self, question: &Question, now: Time) -> Result<(), ApiError> {
        if !matches!(question.state, State::Open) {
            return Err(questions::page_over());
        }
        self.claim(question, now)
    }

    /// Retain the answer slot while an already-approved browser step waits for its receipt.
    pub fn begin_step(&self, question: &Question, now: Time) -> Result<(), ApiError> {
        if !matches!(question.state, State::Going(_)) {
            return Err(questions::page_over());
        }
        self.claim(question, now)
    }

    /// Only a definite refusal can return the step to its original browser and deadline.
    pub fn resume_step(&self, question: &Question, now: Time) -> Result<(), ApiError> {
        let State::Going(session) = question.state else { return Err(questions::page_over()) };
        self.resume(&question.link, State::Going(session), now)
    }

    /// Check the exact preview after taking the turn, immediately before running the operation.
    pub fn decide(
        &self,
        question: &Question,
        me: &SignedIn,
        seen: Seen,
        found: Result<Asked, ApiError>,
        now: Time,
    ) -> Result<Decision, ApiError> {
        match found {
            Ok(found) if found.target_id != question.target_id => {
                self.finish(question, Err(question.replaced()), now);
                Err(crate::preview::replaced())
            }
            Ok(Asked { already: Some(already), .. }) => Ok(Decision::Return(self.finish(question, Ok(already), now))),
            Ok(found) if found.seen() != seen => Err(self.preview_changed(question, now)),
            Ok(_) if question.op.right == Some(Right::Browser) => {
                self.resume(&question.link, State::Going(me.session()?.id), now)?;
                Ok(Decision::Return(AllowDone { outcome: AllowOutcome::Go, message: None }))
            }
            Ok(found) => Ok(Decision::Run(found.input)),
            // Only the final lookup failed. No operation has been dispatched yet.
            Err(e) if e.code.is_for_now() => {
                self.resume(&question.link, State::Open, now)?;
                Err(e)
            }
            Err(e) => Ok(Decision::Return(self.finish(question, Err(e), now))),
        }
    }

    /// A mismatch, even inside the write transaction, is a step error, not the operation's answer.
    pub fn preview_changed(&self, question: &Question, now: Time) -> ApiError {
        match self.resume(&question.link, State::Open, now) {
            Ok(()) => changed(),
            Err(over) => over,
        }
    }

    pub fn finish(&self, question: &Question, answer: Result<Value, ApiError>, now: Time) -> AllowDone {
        let told = told(&answer);
        self.done(&question.link, State::Done(answer), now);
        told
    }

    /// Only a step of this row in the very session that pressed Allow can finish it.
    pub fn going(
        &self,
        me: &SignedIn,
        secret: &str,
        op: &str,
        workspace: Option<questions::WorkspaceKey>,
        now: Time,
    ) -> Result<Question, ApiError> {
        self.behind(secret, &me.uid, now)
            .filter(|one| {
                one.op.id == op
                    && one.workspace.as_ref().map(|place| &place.key) == workspace.as_ref()
                    && matches!(one.state, State::Going(session) if me.session_id() == Some(session))
            })
            .ok_or_else(questions::page_over)
    }
}

pub enum Decision {
    Run(Value),
    Return(AllowDone),
}

pub fn challenge(
    attempts: &Attempts,
    site: &Site,
    question: &Question,
    me: &SignedIn,
    seen: Seen,
    now: Time,
) -> Result<Start, ApiError> {
    let (options, state) = passkeys::ask_for_one(site)?;
    let what = What::Allow { question: question.link, session: me.session()?.id, seen, state };
    let attempt = attempts.add(Whose::Account(me.id), site, what, now)?;
    Ok(Start { attempt, options })
}

pub struct Assertion {
    pub seen: Seen,
    pub state: DiscoverableAuthentication,
    pub credential: Map<String, Value>,
}

pub fn take(
    attempts: &Attempts,
    site: &Site,
    question: &Question,
    me: &SignedIn,
    input: AnswerAllow,
    now: Time,
) -> Result<Assertion, ApiError> {
    let (Some(attempt), Some(credential)) = (input.attempt, input.credential) else {
        return Err(credentials::passkey_first());
    };
    passkeys::check_size(&credential)?;
    // Only the challenge that this page got for this question, and never one of signing in.
    let (seen, state) = match attempts.take(&attempt, site, now)? {
        What::Allow { question: of, session, seen, state }
            if of == question.link && me.session_id() == Some(session) =>
        {
            (seen, state)
        }
        _ => return Err(passkeys::too_late()),
    };
    Ok(Assertion { seen, state, credential })
}

pub fn make_passkey() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "Make a passkey first.")
}

/// What the page hears of an answer. Never what is in it: that is for who asked.
fn told(answer: &Result<Value, ApiError>) -> AllowDone {
    match answer {
        Ok(_) => AllowDone { outcome: AllowOutcome::Done, message: None },
        Err(e) => AllowDone { outcome: AllowOutcome::Refused, message: Some(e.message.clone()) },
    }
}

fn changed() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "This changed since you looked. Look again.")
}

/// Over what a request came, except for MCP, which knows directly.
pub fn how(bearer: bool, agent: Option<&str>) -> moot_api::AskedHow {
    use moot_api::AskedHow;
    if !bearer {
        AskedHow::Web
    } else if agent.is_some_and(|agent| agent.starts_with("moot/")) {
        AskedHow::Cli
    } else {
        AskedHow::Http
    }
}

impl Question {
    /// A workspace at a reused address is not the program's to learn about. Deletion
    /// has no operation conflict: the original question is over, even on first review.
    fn replaced(&self) -> ApiError {
        if self.op.id == "workspace.delete" { questions::over() } else { crate::preview::replaced() }
    }

    pub fn seen_by(&self, me: &SignedIn) -> Result<Seen, ApiError> {
        let session = me.session()?.id;
        self.seen.iter().find(|(id, _)| *id == session).map(|(_, seen)| seen.clone()).ok_or_else(changed)
    }

    pub fn asked_by(&self) -> Option<i64> {
        match self.by {
            By::Session(_) => None,
            By::Token { id, .. } | By::AccountToken { id, .. } => Some(id),
        }
    }
}
