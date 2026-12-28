//! What a person has to say yes to: contract.md, section 1, "A person says yes". Here is what becomes of a call to a row with `passkey` or
//! `browser`, and the two steps of the page where one presses Allow.

use moot_api::{
    AllowDone, AllowOutcome, AllowShown, AnswerAllow, ApiError, AskedWith, ErrorCode, May, Prove, Right, ShowAllow,
    Start,
};
use serde_json::{Map, Value};

use super::question::{Asked, Hit, about};
use super::{Cx, Place, Row, admit, auth as signing_in, request, run};
use crate::auth::{self, Asks, Caller, Key, Shows, SignedIn, With};
use crate::log::{self, event};
use crate::passkeys::{self, Site, What, Whose};
use crate::questions::{self, By, Question, Seen, State};
use crate::store::{self, View};
use crate::{App, Server, Shared, limits};

/// Who asks, by the key that they came with.
fn by(cx: &Cx) -> Option<By> {
    match &cx.asks {
        Asks { account: Some(me), .. } => Some(match &me.with {
            With::Session(session) => By::Session(session.id),
            With::Token(key) => By::AccountToken { id: key.id, hash: me.hash, account: me.id },
        }),
        Asks { caller: Some(Caller { id, workspace, key: Key::Token(token), .. }), .. } => {
            Some(By::Token { id: *token, hash: cx.browser.bearer?, user: *id, workspace: *workspace })
        }
        _ => None,
    }
}

fn question_in(input: Option<&Value>) -> Option<&str> {
    input?.get("question")?.as_str()
}

/// The question that a call sends back, when it is one of whoever calls, about this row, in this place.
fn asked(shared: &Shared, app: Option<&App>, cx: &Cx, op: &Row, question: &str) -> Option<Question> {
    let found = shared.questions.asked(question, by(cx), cx.browser.bearer, shared.clock.now())?;
    let is_here = found.op.id == op.id && found.workspace.as_ref().map(|(id, _)| *id) == app.map(|app| app.id);
    is_here.then_some(found)
}

/// What came of a question, for the call that sends it back. `None`: nobody answered it yet, or it is none of theirs. It goes before every
/// other check: the operation can be why the token that asked has ended, or may only write now.
pub fn answered(
    shared: &Shared,
    app: Option<&App>,
    cx: &Cx,
    op: &Row,
    input: Option<&Value>,
) -> Option<Result<Value, ApiError>> {
    let question = question_in(input).filter(|_| op.needs_a_person())?;
    let found = asked(shared, app, cx, op, question).filter(|one| one.state.is_answered())?;
    let given = (op.second?.in_full)(input?.clone()).ok()?;
    // With another name for the same thing it is looked up later, for who may still ask.
    found.is_about(&given).then(|| found.answer(question))
}

/// What becomes of a call, once whoever calls may do it: it is done for a browser that showed a passkey just now, and else a person is
/// asked.
pub async fn meant(place: &Place, cx: &Cx, op: &Row, fields: Map<String, Value>) -> Result<Value, ApiError> {
    let ((shared, app), fields) = (place.parts(), Value::Object(fields));
    let second = op.second.ok_or_else(no_second)?;
    let typed = (second.in_full)(fields.clone())?;
    if let Some(question) = question_in(Some(&fields)) {
        let found = asked(shared, app, cx, op, question).ok_or_else(questions::over)?;
        let is_same = found.is_about(&typed) || {
            let ids = second.look(place, cx, op, typed).await.map_err(|_| questions::another())?.input;
            found.is_about(&ids)
        };
        return if is_same { found.answer(question) } else { Err(questions::another()) };
    }
    let by = by(cx);
    let is_program = matches!(by, Some(By::Token { .. } | By::AccountToken { .. }));
    let needs_fresh = op.right == Some(Right::Passkey) && !is_program;
    if needs_fresh && !shared.demo {
        // Nothing of this kind is done where nobody can show a passkey.
        cx.site(shared)?;
    }
    let found = second.look(place, cx, op, typed.clone()).await?;
    if let Some(already) = found.already {
        return Ok(already);
    }
    if needs_fresh {
        auth::fresh(shared, cx).await?;
        return run(place, cx, op, found.input).await;
    }
    let by = by.ok_or_else(auth::sign_in_first)?;
    let (uid, asked_with) = who_asks(shared, app, cx, by).await?;
    let new = questions::New {
        uid,
        by,
        bearer: cx.browser.bearer,
        asked_with,
        how: cx.browser.how,
        from: cx.address.ip,
        op: *op,
        workspace: app.map(|app| (app.id, app.address.clone())),
        about: about(app, op, found.lines.unwrap_or_default(), &found.input).await?,
        input: found.input,
        typed,
    };
    // Where people open moot and can sign in, wherever the program asked. A browser stays where it is signed in.
    let here = cx.browser.site.as_ref().filter(|_| !is_program);
    let address = here.or(shared.sites().first()).map_or_else(|| shared.open_url(), Site::address);
    let asked = shared.questions.ask(&address, new, shared.clock.now());
    Err(asked.inspect_err(|_| {
        event::http::limited { limit: "questions", who: limits::who(cx), behind_proxy: None }.log();
    })?)
}

/// The person whose yes is needed, and the token that asks.
async fn who_asks(
    shared: &Shared,
    app: Option<&App>,
    cx: &Cx,
    by: By,
) -> Result<(store::Uid, Option<AskedWith>), ApiError> {
    match (by, app) {
        (By::Session(_), _) => Ok((cx.account()?.uid, None)),
        (By::Token { id, user, .. }, Some(app)) => {
            let (now, workspace_address) = (shared.clock.now(), app.address.to_string());
            let found = app.store.read(move |tx| {
                let token = store::token(tx, id, View { now, mine: None })?;
                Ok((store::uid_of(tx, user)?, token))
            });
            let (uid, token) = found.await?;
            let asked_with = AskedWith {
                token_id: id,
                name: token.name,
                created_at: token.created_at,
                workspace_address: Some(workspace_address),
            };
            Ok((uid.ok_or_else(auth::sign_in_first)?, Some(asked_with)))
        }
        (By::AccountToken { id, account, .. }, None) => {
            let now = shared.clock.now();
            let token = shared.accounts.read(move |tx| store::account_token(tx, account, id, View { now, mine: None }));
            let token = token.await?;
            let asked_with =
                AskedWith { token_id: id, name: token.name, created_at: token.created_at, workspace_address: None };
            Ok((cx.account()?.uid, Some(asked_with)))
        }
        // Each token opens one door, so these two never come.
        (By::Token { .. }, None) | (By::AccountToken { .. }, Some(_)) => Err(auth::sign_in_first()),
    }
}

/// Whether what asked is still there, and may still manage. Else its question is over.
async fn may_still_ask(server: &Server, question: &Question) -> Result<(), ApiError> {
    let now = server.clock.now();
    let may = match (question.by, &question.workspace) {
        (By::Session(id), _) => server.accounts.read(move |tx| store::still_signed_in(tx, id, now)).await?,
        (By::Token { hash, workspace, .. }, Some((_, address))) => {
            let app = server.at(address);
            // By its hash: the id of one that is gone can be that of a new one.
            let token = app.store.read(move |tx| store::token_caller(tx, workspace, None, &hash, now)).await?;
            app.id == workspace && token.is_some_and(|token| token.may == May::Manage)
        }
        (By::AccountToken { hash, .. }, None) => {
            let token = server.accounts.read(move |tx| store::account_of_token(tx, None, &hash, now)).await?;
            token.as_ref().and_then(SignedIn::token).is_some_and(|key| key.may == May::Manage)
        }
        (By::Token { .. }, None) | (By::AccountToken { .. }, Some(_)) => false,
    };
    if may { Ok(()) } else { Err(questions::page_over()) }
}

/// Where the operation runs, and as whom: the person who is at the page, in their browser.
async fn at_the_page(server: &Server, cx: &Cx, me: &SignedIn, question: &Question) -> Result<(Place, Cx), ApiError> {
    let (place, caller) = match &question.workspace {
        None => (Place::Server(server.clone()), None),
        Some((id, address)) => {
            let app = server.at(address);
            if app.id != *id {
                return Err(questions::page_over());
            }
            let caller = auth::caller(&app, me).await?;
            (Place::Workspace(app), caller)
        }
    };
    let asks = Asks { account: Some(me.clone()), caller };
    let browser = cx.browser.saying_yes_for(match question.by {
        By::Session(_) => None,
        By::Token { id, .. } | By::AccountToken { id, .. } => Some(id),
    });
    Ok((place, Cx { asks, address: cx.address, browser }))
}

/// What the row would do by now, with the ids that the question has.
async fn look(place: &Place, cx: &Cx, question: &Question) -> Result<Asked, ApiError> {
    admit(cx, question.op.who)?;
    let second = question.op.second.ok_or_else(no_second)?;
    second.look(place, cx, &question.op, question.input.clone()).await
}

/// The table does not compile without one.
fn no_second() -> ApiError {
    store::Error::Other("nothing says what this row would do".into()).into()
}

/// What Allow asks somebody to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Proof {
    /// Nothing more.
    None,
    Passkey,
    Provider,
    /// They have nothing yet, and it needs something.
    MakePasskey,
}

async fn proof(server: &Server, me: &SignedIn, question: &Question) -> Result<Proof, ApiError> {
    // Notifications in this browser are no power over anything.
    if server.demo || question.op.id == "push.subscribe" {
        return Ok(Proof::None);
    }
    Ok(match auth::shows(server, me).await? {
        Shows::Passkey => Proof::Passkey,
        Shows::Provider if question.proved == me.session_id() => Proof::None,
        Shows::Provider => Proof::Provider,
        // The first passkey of somebody can only be made without one.
        Shows::Nothing | Shows::OldProvider if question.op.right == Some(Right::Browser) => Proof::None,
        Shows::Nothing | Shows::OldProvider => Proof::MakePasskey,
    })
}

pub async fn show(server: &Server, cx: &Cx, input: ShowAllow) -> Result<AllowShown, ApiError> {
    let (me, now) = (cx.account()?, server.clock.now());
    let question = server.questions.behind(&input.secret, &me.uid, now).ok_or_else(questions::page_over)?;
    let mut shown = AllowShown {
        operation: question.op.id.into(),
        action: question.about.action.clone(),
        workspace_name: question.about.workspace.clone(),
        workspace_address: question.workspace.as_ref().map(|(_, address)| address.to_string()),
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
        State::Running => return Err(questions::page_over()),
        State::Open | State::Going(_) => {}
    }
    may_still_ask(server, &question).await?;
    let (place, inner) = at_the_page(server, cx, me, &question).await?;
    let found = match look(&place, &inner, &question).await {
        Ok(found) => found,
        // Trouble of the server itself, which can be over in a moment.
        Err(e) if e.code.status() >= 500 => return Err(e),
        // Nobody can say yes to it any more, so who asked does not have to wait.
        Err(e) => {
            let answer = Err(e);
            let AllowDone { outcome, message } = told(&answer);
            if server.questions.start(&question.link, State::Running, now) {
                done(&place, &inner, &question, answer).await;
            }
            return Ok(AllowShown { outcome: Some(outcome), message, ..shown });
        }
    };
    let seen = found.seen();
    // Somebody else did the same meanwhile: then there is nothing to say yes to, and Allow says that it is done.
    shown.lines = found.lines.unwrap_or(shown.lines);
    if shown.outcome.is_some() {
        return Ok(shown);
    }
    match proof(server, me, &question).await? {
        Proof::None => {
            server.questions.change(&question.link, now, |one| one.seen = Some(seen));
        }
        Proof::Provider => shown.prove = Some(Prove::Provider),
        Proof::MakePasskey => shown.needs_passkey = true,
        Proof::Passkey => {
            let site = cx.site(server)?;
            let (options, state) = passkeys::ask_for_one(site)?;
            let what = What::Allow { question: question.link, session: me.session()?.id, seen, state };
            let attempt = server.attempts.add(Whose::of(cx), site, what, now)?;
            shown.prove = Some(Prove::Passkey);
            shown.start = Some(Start { attempt, options });
        }
    }
    Ok(shown)
}

/// What the page hears of an answer. Never what is in it: that is for who asked.
fn told(answer: &Result<Value, ApiError>) -> AllowDone {
    match answer {
        Ok(_) => AllowDone { outcome: AllowOutcome::Done, message: None },
        Err(e) => AllowDone { outcome: AllowOutcome::Refused, message: Some(e.message.clone()) },
    }
}

pub async fn answer(server: &Server, cx: &Cx, input: AnswerAllow) -> Result<AllowDone, ApiError> {
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    let found = server.questions.behind(&input.secret, &me.uid, now);
    let question = found.filter(|one| matches!(one.state, State::Open | State::Going(_)));
    let question = question.ok_or_else(questions::page_over)?;
    if !input.allow {
        if !server.questions.start(&question.link, State::Running, now) {
            return Err(questions::page_over());
        }
        server.questions.done(&question.link, State::No, now);
        return Ok(AllowDone { outcome: AllowOutcome::No, message: None });
    }
    let site = cx.site(server)?;
    may_still_ask(server, &question).await?;
    let (me, seen, session) = match proof(server, &me, &question).await? {
        Proof::Passkey => {
            let (Some(attempt), Some(credential)) = (input.attempt, input.credential) else {
                return Err(auth::passkey_first());
            };
            passkeys::check_size(&credential)?;
            // Only the challenge that this page got for this question, and never one of signing in.
            let (seen, state) = match server.attempts.take(&attempt, site, now)? {
                What::Allow { question: of, session, seen, state }
                    if of == question.link && me.session_id() == Some(session) =>
                {
                    (seen, state)
                }
                _ => return Err(passkeys::too_late()),
            };
            let (session, me) = signing_in::show_passkey(server, cx, site, state, credential, Some(me.uid)).await?;
            (me, seen, Some(session))
        }
        Proof::Provider => {
            let name = server.provider.as_ref().map(|one| one.name().to_string()).unwrap_or_default();
            return Err(auth::provider_first(&name));
        }
        Proof::MakePasskey => return Err(ApiError::new(ErrorCode::Conflict, "Make a passkey first.")),
        Proof::None => (me, question.seen.clone().ok_or_else(changed)?, None),
    };
    let answered = settle(server, cx, me, question, seen).await;
    // Behind what the operation itself sent: it can have signed this very browser out.
    if let Some(session) = session {
        cx.browser.keep(&session);
    }
    answered
}

fn changed() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "This changed since you looked. Look again.")
}

/// Does what somebody said yes to, once, to the end, and keeps the answer for who asked.
async fn settle(server: &Server, cx: &Cx, me: SignedIn, question: Question, seen: Seen) -> Result<AllowDone, ApiError> {
    let (place, inner) = at_the_page(server, cx, &me, &question).await?;
    let is_going = question.op.right == Some(Right::Browser);
    let next = if is_going { State::Going(me.session()?.id) } else { State::Running };
    if !server.questions.start(&question.link, next, server.clock.now()) {
        return Err(questions::page_over());
    }
    let server = server.clone();
    let work = async move {
        // A handle leads to one account as long as nobody changes theirs.
        let is_handle = question.op.id.starts_with("account.");
        let _turn = if is_handle { Some(server.turn.clone().lock_owned().await) } else { None };
        let answer = match look(&place, &inner, &question).await {
            Ok(Asked { already: Some(already), .. }) => Ok(already),
            Ok(found) if found.seen() != seen => {
                server.questions.reopen(&question.link, server.clock.now());
                return Err(changed());
            }
            Ok(_) if is_going => return Ok((AllowDone { outcome: AllowOutcome::Go, message: None }, inner.browser)),
            // It is that row that runs, whoever called this one.
            Ok(found) => {
                let own = request(&place, &inner, &question.op);
                log::within(own, run(&place, &inner, &question.op, found.input)).await
            }
            Err(e) => Err(e),
        };
        let told = told(&answer);
        done(&place, &inner, &question, answer).await;
        Ok((told, inner.browser))
    };
    let (told, browser) = auth::to_the_end(work).await?;
    cx.browser.send_what(&browser);
    Ok(told)
}

/// Keeps an answer for who asked, and writes in the log what was allowed.
async fn done(place: &Place, cx: &Cx, question: &Question, answer: Result<Value, ApiError>) {
    let (server, _) = place.parts();
    if let Ok(answer) = &answer
        && !question.op.logs_itself()
    {
        let hit = Hit::of(place, cx, &question.op, &question.input).await;
        // Of that row too, so the line says of which workspace the numbers are.
        log::within(request(place, cx, &question.op), async { hit.log(cx, answer) }).await;
    }
    server.questions.done(&question.link, State::Done(answer), server.clock.now());
}

/// The question of a link that a step of a `browser` row brings along, when this very session said yes to it. `app`: where the step is.
pub fn going(server: &Shared, app: Option<&App>, cx: &Cx, secret: &str, op: &str) -> Result<Question, ApiError> {
    let me = cx.account()?;
    let found = server.questions.behind(secret, &me.uid, server.clock.now()).filter(|one| {
        one.op.id == op
            && one.workspace.as_ref().map(|(id, _)| *id) == app.map(|app| app.id)
            && matches!(one.state, State::Going(session) if me.session_id() == Some(session))
    });
    found.ok_or_else(questions::page_over)
}

/// The step did it: this is the answer to the question.
pub async fn did(place: Place, cx: &Cx, question: &Question, answer: impl serde::Serialize) {
    let answer = serde_json::to_value(answer).map_err(|e| store::Error::from(e).into());
    done(&place, cx, question, answer).await;
}
