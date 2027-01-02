//! What a person has to say yes to: contract.md, section 1, "A person says yes". Here is what becomes of a call to a row with `passkey` or
//! `browser`, and the two steps of the page where one presses Allow.

use moot_api::{AllowDone, AllowShown, AnswerAllow, ApiError, AskedWith, May, Prove, Right, ShowAllow};
use serde_json::{Map, Value};

use super::question::{Asked, about};
use super::{Cx, Place, Row, admit, auth as signing_in, request, run};
use crate::approval::{self, Decision, Proof, Requester, question_in};
use crate::auth::{self, Asks, SignedIn};
use crate::log::{self, event};
use crate::passkeys::Site;
use crate::questions::{self, By, Question, Seen};
use crate::store::{self, View};
use crate::{App, Server, Shared, limits};

fn requester<'a>(shared: &'a Shared, app: Option<&App>, cx: &Cx) -> Requester<'a> {
    let bearer = cx.browser.bearer;
    Requester {
        questions: &shared.questions,
        by: approval::by(&cx.asks, bearer),
        bearer,
        workspace: app.map(|app| app.id),
        now: shared.clock.now(),
    }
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
    requester(shared, app, cx).answered(op, input)
}

/// What becomes of a call, once whoever calls may do it: it is done for a browser that showed a passkey just now, and else a person is
/// asked.
pub async fn meant(place: &Place, cx: &Cx, op: &Row, fields: Map<String, Value>) -> Result<Value, ApiError> {
    let ((shared, app), fields) = (place.parts(), Value::Object(fields));
    let second = op.second().ok_or_else(no_second)?;
    let typed = op.in_full(fields.clone())?;
    let requester = requester(shared, app, cx);
    if let Some(question) = question_in(Some(&fields)) {
        let found = requester.asked(op, question).ok_or_else(questions::over)?;
        let is_same = found.is_about(&typed) || {
            let ids = second.look(place, cx, op, typed).await.map_err(|_| questions::another())?.input;
            found.is_about(&ids)
        };
        return if is_same { found.answer(question) } else { Err(questions::another()) };
    }
    let by = requester.by;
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
        workspace: app.map(|app| questions::Workspace { key: app.id, address: app.address.clone() }),
        about: about(app, op, found.lines.unwrap_or_default(), &found.input).await?,
        input: found.input,
        target_id: found.target_id,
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
            let asked_with = shared.accounts.read(move |tx| approval::asked_with(tx, id, account, now)).await?;
            Ok((cx.account()?.uid, Some(asked_with)))
        }
        // Each token opens one door, so these two never come.
        (By::Token { .. }, None) | (By::AccountToken { .. }, Some(_)) => Err(auth::sign_in_first()),
    }
}

/// Whether what asked is still there, and may still manage. Else its question is over.
async fn may_still_ask(server: &Server, question: &Question) -> Result<(), ApiError> {
    if requester_live(server, question).await? {
        return Ok(());
    }
    server.questions.end_request(&question.link, false, server.clock.now());
    Err(questions::page_over())
}

async fn requester_live(server: &Server, question: &Question) -> Result<bool, ApiError> {
    let clock = server.clock.clone();
    let may = match (question.by, &question.workspace) {
        (by @ By::Session(_), _) | (by @ By::AccountToken { .. }, None) => {
            server.accounts.read(move |tx| approval::may_still_ask(tx, by, clock.now())).await?
        }
        (By::Token { hash, workspace, .. }, Some(questions::Workspace { address, .. })) => {
            let app = server.at(address);
            // By its hash: the id of one that is gone can be that of a new one.
            let token = app.store.read(move |tx| store::token_caller(tx, workspace, None, &hash, clock.now())).await?;
            app.id == workspace && token.is_some_and(|token| token.may == May::Manage)
        }
        (By::Token { .. }, None) | (By::AccountToken { .. }, Some(_)) => false,
    };
    Ok(may)
}

/// Where the operation runs, and as whom: the person who is at the page, in their browser.
async fn at_the_page(server: &Server, cx: &Cx, me: &SignedIn, question: &Question) -> Result<(Place, Cx), ApiError> {
    let (place, caller) = match &question.workspace {
        None => (Place::Server(server.clone()), None),
        Some(questions::Workspace { key: id, address }) => {
            let app = server.at(address);
            if app.id != *id {
                return Err(questions::page_over());
            }
            let caller = auth::caller(&app, me).await?;
            (Place::Workspace(app), caller)
        }
    };
    let asks = Asks { account: Some(me.clone()), caller };
    let browser = cx.browser.saying_yes_for(question);
    Ok((place, Cx { asks, address: cx.address, browser }))
}

/// What the row would do by now, with the ids that the question has.
async fn look(place: &Place, cx: &Cx, question: &Question) -> Result<Asked, ApiError> {
    admit(cx, question.op.who)?;
    let second = question.op.second().ok_or_else(no_second)?;
    second.look(place, cx, &question.op, question.input.clone()).await
}

/// The table does not compile without one.
fn no_second() -> ApiError {
    store::Error::Other("nothing says what this row would do".into()).into()
}

async fn proof(server: &Server, me: &SignedIn, question: &Question) -> Result<Proof, ApiError> {
    // Notifications in this browser are no power over anything.
    if server.demo || question.op.id == "push.subscribe" {
        return Ok(Proof::None);
    }
    Ok(approval::proof(auth::shows(server, me).await?, me, question))
}

/// Check the browser that just proved its identity, not the cookie from before rotation.
async fn current_page(server: &Server, me: &SignedIn) -> Result<(), ApiError> {
    let (clock, hash, id) = (server.clock.clone(), me.hash, me.session()?.id);
    let current = server.accounts.read(move |tx| store::session(tx, &hash, clock.now())).await?;
    if current.is_some_and(|one| one.uid == me.uid && one.session_id() == Some(id)) {
        Ok(())
    } else {
        Err(questions::page_over())
    }
}

async fn review(
    server: &Server,
    cx: &Cx,
    me: &SignedIn,
    question: &Question,
    shown: &mut AllowShown,
) -> Result<Option<Seen>, ApiError> {
    let (place, inner) = at_the_page(server, cx, me, question).await?;
    let found = look(&place, &inner, question).await;
    // A no-op can complete here without another press or a write.
    if found.as_ref().is_ok_and(|asked| asked.already.is_some()) {
        current_page(server, me).await?;
        may_still_ask(server, question).await?;
    }
    server.questions.review(question, shown, found, server.clock.now())
}

pub async fn show(server: &Server, cx: &Cx, input: ShowAllow) -> Result<AllowShown, ApiError> {
    let (me, now) = (cx.account()?, server.clock.now());
    let question = server.questions.behind(&input.secret, &me.uid, now).ok_or_else(questions::page_over)?;
    let mut shown = approval::shown(&question, me)?;
    if question.state.is_answered() {
        return Ok(shown);
    }
    may_still_ask(server, &question).await?;
    let Some(seen) = review(server, cx, me, &question, &mut shown).await? else {
        return Ok(shown);
    };
    match proof(server, me, &question).await? {
        Proof::None => server.questions.remember(&question, me, seen, now)?,
        Proof::Provider => shown.prove = Some(Prove::Provider),
        Proof::MakePasskey => shown.needs_passkey = true,
        Proof::Passkey => {
            let site = cx.site(server)?;
            shown.prove = Some(Prove::Passkey);
            shown.start = Some(approval::challenge(&server.attempts, site, &question, me, seen, now)?);
        }
    }
    Ok(shown)
}

pub async fn answer(server: &Server, cx: &Cx, input: AnswerAllow) -> Result<AllowDone, ApiError> {
    let (me, now) = (cx.account()?.clone(), server.clock.now());
    let question = server.questions.open(&input, &me, now)?;
    may_still_ask(server, &question).await?;
    if !input.allow {
        return server.questions.cancel(&question, server.clock.now());
    }
    let site = cx.site(server)?;
    let (me, seen, session) = match proof(server, &me, &question).await? {
        Proof::Passkey => {
            let approval::Assertion { seen, state, credential } =
                approval::take(&server.attempts, site, &question, &me, input, now)?;
            let (session, me) = signing_in::show_passkey(server, cx, site, state, credential, Some(me.uid)).await?;
            (me, seen, Some(session))
        }
        Proof::Provider => {
            let name = server.provider.as_ref().map(|one| one.name().to_string()).unwrap_or_default();
            return Err(auth::provider_first(&name));
        }
        Proof::MakePasskey => return Err(approval::make_passkey()),
        Proof::None => (me.clone(), question.seen_by(&me)?, None),
    };
    let answered = settle(server, cx, me, question, seen).await;
    // Behind what the operation itself sent: it can have signed this very browser out.
    if let Some(session) = session {
        cx.browser.keep(&session);
    }
    answered
}

/// Does what somebody said yes to, once, to the end, and keeps the answer for who asked.
async fn settle(server: &Server, cx: &Cx, me: SignedIn, question: Question, seen: Seen) -> Result<AllowDone, ApiError> {
    let (place, inner) = at_the_page(server, cx, &me, &question).await?;
    server.questions.begin(&question, server.clock.now())?;
    let server = server.clone();
    let work = async move {
        // A handle leads to one account as long as nobody changes theirs.
        let is_handle = question.op.id.starts_with("account.");
        let _turn = if is_handle { Some(server.turn.clone().lock_owned().await) } else { None };
        let found = look(&place, &inner, &question).await;
        // A preview can match again after the grant that asked for it has ended.
        let live = async {
            current_page(&server, &me).await?;
            requester_live(&server, &question).await
        }
        .await;
        let now = server.clock.now();
        match live {
            Ok(false) => {
                server.questions.end_request(&question.link, true, now);
                return Err(questions::page_over());
            }
            Err(error) => {
                // A failed lookup or a stale browser says nothing about another browser's right to answer.
                server.questions.resume(&question.link, questions::State::Open, now)?;
                return Err(error);
            }
            Ok(true) => {
                let running =
                    server.questions.change(&question.link, now, |one| matches!(one.state, questions::State::Running));
                if running != Some(true) {
                    return Err(questions::page_over());
                }
            }
        }
        let told = match server.questions.decide(&question, &me, seen, found, now)? {
            Decision::Return(told) => told,
            Decision::Run(input) => {
                let own = request(&place, &inner, &question.op);
                let answer = log::within(own, run(&place, &inner, &question.op, input)).await;
                server.questions.finish(&question, answer, server.clock.now())
            }
        };
        Ok((told, inner.browser))
    };
    let (told, browser) = auth::to_the_end(work).await?;
    cx.browser.send_what(&browser);
    Ok(told)
}

/// The question of a link that a step of a `browser` row brings along, when this very session said yes to it. `app`: where the step is.
pub fn going(server: &Shared, app: Option<&App>, cx: &Cx, secret: &str, op: &str) -> Result<Question, ApiError> {
    let me = cx.account()?;
    server.questions.going(me, secret, op, app.map(|app| app.id), server.clock.now())
}

/// The step did it: this is the answer to the question.
pub fn did(server: &Shared, question: &Question, answer: impl serde::Serialize) {
    let answer = serde_json::to_value(answer).map_err(|e| store::Error::from(e).into());
    server.questions.finish(question, answer, server.clock.now());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{Address, Browser};
    use crate::{Clock, Settings, ops};
    use serde_json::json;

    /// Sanne steps down between the first requester check and the browser's preview.
    #[tokio::test]
    async fn a_role_change_that_ends_management_cannot_answer_the_tokens_question() {
        let clock = Clock::stopped_at(Clock::default().now());
        let server = crate::demo::server(Settings { clock, ..Default::default() }).await.unwrap();
        let app = server.at("stroopwafel");
        let (now, workspace) = (server.clock.now(), app.id);
        let sanne = server.accounts.read(move |tx| store::session(tx, &[1; 32], now)).await.unwrap().unwrap();
        let cx = |account, caller| Cx {
            asks: Asks { account, caller },
            address: Address::here(),
            browser: Browser::default(),
        };
        let page = cx(Some(sanne.clone()), None);
        let as_sanne = cx(Some(sanne.clone()), auth::caller(&app, &sanne).await.unwrap());
        let hash = [3; 32]; // Sanne’s management token in the demo.
        let caller = app.store.read(move |tx| store::token_caller(tx, workspace, None, &hash, now)).await.unwrap();
        let mut program = cx(None, caller);
        program.browser.bearer = Some(hash);

        let op = ops::find("user.set_role").unwrap();
        let place = Place::Workspace(app.clone());
        ops::call(&place, &as_sanne, op, Ok(json!({"user": "daan", "role": "owner"}))).await.unwrap();
        let input = json!({"user": "sanne", "role": "admin"});
        let ask = async || {
            let asked = ops::call(&place, &program, op, Ok(input.clone())).await.unwrap_err();
            requester(&server, Some(&app), &program).asked(&op, &asked.question.unwrap()).unwrap()
        };
        let (showing, deciding, waiting, running) = (ask().await, ask().await, ask().await, ask().await);
        let mut shown = approval::shown(&showing, &sanne).unwrap();
        let mut earlier = approval::shown(&deciding, &sanne).unwrap();
        let seen = review(&server, &page, &sanne, &deciding, &mut earlier).await.unwrap().unwrap();
        // Losing just the browser does not retire the program's question.
        let stale = SignedIn { hash: [0; 32], ..sanne.clone() };
        let rejected = settle(&server, &page, stale, deciding.clone(), seen.clone()).await;
        assert_eq!(rejected.err(), Some(questions::page_over()));
        let competing = server.questions.by_link(&deciding.link, &deciding.uid, now).unwrap();
        assert!(matches!(competing.state, questions::State::Open));
        for question in [&showing, &deciding, &competing, &waiting, &running] {
            may_still_ask(&server, question).await.unwrap();
        }
        server.questions.begin(&running, now).unwrap();

        server.clock.advance(std::time::Duration::from_secs(60));
        ops::call(&place, &as_sanne, op, Ok(input)).await.unwrap();
        let reviewed = review(&server, &page, &sanne, &showing, &mut shown).await;
        let decided = settle(&server, &page, sanne.clone(), deciding.clone(), seen.clone()).await;
        assert_eq!((reviewed.err(), decided.err()), (Some(questions::page_over()), Some(questions::page_over())));

        // Restoring the original preview does not restore the grant. One competing press
        // has the same question and another has not tried to claim its question yet.
        let daan = server
            .accounts
            .write(move |tx, _| {
                let id = store::account_with(tx, "daan")?.unwrap();
                store::add_session(tx, id, &[42; 32], None, "test", now)?;
                store::session(tx, &[42; 32], now)
            })
            .await
            .unwrap()
            .unwrap();
        let as_daan = cx(Some(daan.clone()), auth::caller(&app, &daan).await.unwrap());
        ops::call(&place, &as_daan, op, Ok(json!({"user": "sanne", "role": "owner"}))).await.unwrap();
        let other = settle(&server, &page, sanne.clone(), competing, seen.clone()).await;
        let first = settle(&server, &page, sanne.clone(), waiting.clone(), seen).await;
        assert_eq!((other.err(), first.err()), (Some(questions::page_over()), Some(questions::page_over())));
        assert_eq!(auth::caller(&app, &sanne).await.unwrap().unwrap().role, moot_api::Role::Owner);
        let current = |q: &Question| server.questions.by_link(&q.link, &q.uid, server.clock.now());
        for question in [&showing, &deciding, &waiting] {
            assert!(current(question).is_none());
        }

        // A stale page cannot discard a different press's claim or completed answer.
        let late = async || may_still_ask(&server, &running).await.unwrap_err();
        assert_eq!(late().await, questions::page_over());
        assert!(matches!(current(&running).unwrap().state, questions::State::Running));
        server.questions.finish(&running, Ok(json!({})), server.clock.now());
        assert_eq!(late().await, questions::page_over());
        assert!(matches!(current(&running).unwrap().state, questions::State::Done(Ok(_))));
    }
}
