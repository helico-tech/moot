//! Web Push: a message for somebody goes, encrypted for their browser, to the push service of its maker. contract.md, section 6,
//! "Who is notified".

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use axum::http::StatusCode;
use reqwest::{Client, redirect::Policy};
use tokio::time::Instant;

use crate::events::Times;
use crate::hooks::NotSent;
use crate::log::{self, event, no_answer};
use crate::push_protocol::{addressed, news, recipients, service_of};
use crate::store::{self, Store, Subscription};
use crate::turns::{Silent, Turns, Whose};
use crate::{App, Server, auth};

/// For the connection alone: a firewall that drops everything on its way to one of them holds a place no longer than this.
const CONNECT: Duration = Duration::from_secs(3);

/// What sends them, for all workspaces.
#[derive(Default)]
pub struct Post {
    /// Made for the first push: a server without one never needs it.
    client: OnceLock<Option<Client>>,
    turns: Arc<Turns<Push>>,
    silent: Silent,
    workspaces: Mutex<HashMap<i64, Weak<Store>>>,
    failures: Mutex<HashMap<&'static str, Failures>>,
}

/// One message for one browser. What it says is read when its turn comes.
struct Push {
    app: Arc<App>,
    message_id: i64,
    service: Option<&'static str>,
    to: Subscription,
    /// For the log: it comes from the request that wrote the message.
    request: Option<Arc<log::Request>>,
}

/// Ten minutes with no success, and three different browsers failing in that time, or all there are.
const WINDOW: i64 = 10 * 60_000;

struct Failures {
    since: i64,
    timer: tokio::task::AbortHandle,
    failed: i64,
    reason: &'static str,
    /// Only the last three different browsers can matter. No addresses.
    recent: Vec<([u8; 32], i64)>,
    down: bool,
}

impl Post {
    pub(crate) fn add_workspace(&self, id: i64, store: &Arc<Store>) {
        self.workspaces.lock().unwrap_or_else(PoisonError::into_inner).insert(id, Arc::downgrade(store));
    }

    pub(crate) fn down(&self, service: &str) -> bool {
        self.failures.lock().unwrap_or_else(PoisonError::into_inner).get(service).is_some_and(|one| one.down)
    }

    fn sent(&self, service: &'static str) {
        let mut all = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(one) = all.remove(service) {
            one.timer.abort();
            if one.down {
                event::push::works_again { service, failed: one.failed }.log();
            }
        }
    }

    async fn failed(self: &Arc<Self>, service: &'static str, endpoint: &str, reason: &'static str, now: i64) {
        {
            let mut all = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
            let one = all.entry(service).or_insert_with(|| {
                // Also when nothing more is sent. Never keep a workspace open for this.
                let post = Arc::downgrade(self);
                let timer = log::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(WINDOW as u64)).await;
                    if let Some(post) = post.upgrade() {
                        post.check(service, now + WINDOW).await;
                    }
                });
                Failures { since: now, timer: timer.abort_handle(), failed: 0, reason, recent: Vec::new(), down: false }
            });
            one.failed += 1;
            if one.down {
                return;
            }
            one.reason = reason;
            let browser = auth::hash(endpoint);
            one.recent.retain(|(id, _)| *id != browser);
            one.recent.insert(0, (browser, now));
            one.recent.truncate(3);
            if now - one.since < WINDOW {
                return;
            }
        }
        self.check(service, now).await;
    }

    async fn check(&self, service: &'static str, now: i64) {
        let (since, failed, recent) = {
            let all = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(one) = all.get(service) else { return };
            if one.down || now - one.since < WINDOW {
                return;
            }
            let recent = one.recent.iter().filter(|(_, when)| now - when <= WINDOW).map(|(id, _)| *id);
            (one.since, one.failed, recent.collect::<Vec<_>>())
        };
        if recent.len() < 3 && !self.all_failed(service, &recent).await {
            return;
        }
        // A success, or a more recent check, can have come in while looking at the subscriptions.
        let mut all = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(one) = all.get_mut(service)
            && !one.down
            && (one.since, one.failed) == (since, failed)
        {
            one.down = true;
            event::push::service_down { service, reason: one.reason, browsers: recent.len() as i64 }.log();
        }
    }

    /// Only needed when there may be just one or two for this service, counting all workspaces.
    async fn all_failed(&self, service: &'static str, recent: &[[u8; 32]]) -> bool {
        let stores = self.workspaces.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut found = false;
        for (workspace, store) in stores {
            let Some(store) = store.upgrade() else { continue };
            let recent = recent.to_vec();
            let browsers = store.read(move |tx| {
                Subscription::all_failed(tx, |endpoint| {
                    (service_of(endpoint).unwrap_or("test") == service).then(|| recent.contains(&auth::hash(endpoint)))
                })
            });
            match browsers.await {
                Ok(None) => continue,
                Ok(Some(false)) => return false,
                Ok(Some(true)) => found = true,
                Err(e) => {
                    not_sent(workspace, Some(service), e.into());
                    return false;
                }
            }
        }
        found
    }

    fn client(&self, times: &Times) -> Result<&Client, &'static str> {
        // No redirects: they could lead to a server that nobody checked.
        let make =
            || Client::builder().connect_timeout(CONNECT).timeout(times.push).redirect(Policy::none()).build().ok();
        self.client.get_or_init(make).as_ref().ok_or("tls")
    }
}

/// Test servers can also send to their own receiver. Its address is never a service label.
pub(crate) fn service(endpoint: &str, any: bool) -> Option<&'static str> {
    service_of(endpoint).or(any.then_some("test"))
}

/// Lets everyone know whom a new message is for, once it is stored. It returns at once: nobody waits for a push service.
// shortcut: what is on its way when the server stops is lost, keep them in a table when somebody misses one
pub fn tell(app: &App, message_id: i64) {
    // Nothing of the made-up team leaves the server.
    if app.demo {
        return;
    }
    let (app, request) = (Arc::new(app.clone()), log::Request::behind("pushes", Some(app.id)));
    let work = async move {
        let everyone = app.store.read(move |tx| recipients(tx, message_id));
        let everyone = match everyone.await {
            Ok(everyone) => everyone,
            Err(e) => return not_sent(app.id, None, e.into()),
        };
        let now = app.clock.now();
        let mut all = Vec::new();
        for browsers in everyone {
            if browsers.is_empty() {
                skipped(&app, None, "no_subscription");
            }
            for to in browsers {
                let service = service(&to.endpoint, app.any_push_service);
                if app.streams.is_looking(to.user_id, now) {
                    skipped(&app, service, "looking");
                    continue;
                }
                let whose = Whose { service: service.unwrap_or_default(), workspace: app.id, user: to.user_id };
                all.push((whose, Push { app: app.clone(), message_id, service, to, request: log::now() }));
            }
        }
        let dropped = app.post.turns.add(app.id, all.into_iter());
        if app.is_closed() {
            // It was deleted meanwhile, and what waits would keep it open.
            return forget_all(&app);
        }
        if dropped > 0 {
            event::push::dropped { workspace: app.id, pushes: dropped as i64 }.log();
        }
        send(&app.post);
    };
    tokio::spawn(log::within(request, work));
}

/// Nothing more goes out for a workspace that was deleted.
pub fn forget_all(app: &App) {
    app.post.turns.forget(app.id);
    app.post.workspaces.lock().unwrap_or_else(PoisonError::into_inner).remove(&app.id);
}

/// Sends what has its turn now. Each that is done makes a place for another one.
fn send(post: &Arc<Post>) {
    while let Some((turn, push)) = post.turns.next() {
        let post = post.clone();
        tokio::spawn(log::again(push.request.clone(), async move {
            let began = std::time::Instant::now();
            let done = tokio::select! {
                done = attempt(&push) => done,
                () = push.app.closed() => Attempt::Skipped("deleted"),
            };
            match done {
                Attempt::Sent => {
                    crate::hour::push(true);
                    push.app.deliveries.push(push.service, true, push.app.clock.now());
                    if let Some(service) = push.service {
                        event::push::sent { service, ms: log::ms(began) }.log();
                        post.sent(service);
                    }
                }
                Attempt::Skipped(reason) => skipped(&push.app, push.service, reason),
                Attempt::Failed(why) => {
                    crate::hour::push(false);
                    push.app.deliveries.push(push.service, false, push.app.clock.now());
                    let reason = why.reason;
                    not_sent(push.app.id, push.service, why);
                    // A broken row or a database failure says nothing about the service.
                    if let Some(service) = push.service
                        && !matches!(reason, "not_allowed" | "broken_key" | "database")
                    {
                        post.failed(service, &push.to.endpoint, reason, push.app.clock.now().0).await;
                    }
                }
            }
            drop(turn);
            send(&post);
        }));
    }
}

/// The line in the log. Never the address: whoever knows it can send there.
fn not_sent(workspace: i64, service: Option<&'static str>, why: NotSent) {
    let NotSent { reason, status, cause } = why;
    event::push::failed { workspace, service, reason, status, cause }.log();
}

enum Attempt {
    Sent,
    Skipped(&'static str),
    Failed(NotSent),
}

/// It is tried once.
async fn attempt(push: &Push) -> Attempt {
    send_once(push).await.unwrap_or_else(Attempt::Failed)
}

async fn send_once(push: &Push) -> Result<Attempt, NotSent> {
    let Push { app, message_id, service, to, .. } = push;
    if app.post.silent.rests(&to.endpoint, Instant::now()) {
        return Ok(Attempt::Skipped("resting"));
    }
    // Again: the row can have come with a data folder of somebody else.
    if service.is_none() {
        forget(app, to, "not_allowed").await?;
        return Err("not_allowed".into());
    }
    let browser = match addressed(to) {
        Ok(browser) => browser,
        Err(_) => {
            forget(app, to, "broken_key").await?;
            return Err("broken_key".into());
        }
    };
    let (session, now) = (to.session_id, app.clock.now());
    // As late as can be: whoever has signed out since gets nothing more on that device.
    let workspaces = app.accounts.read(move |tx| store::workspaces_of_session(tx, session, now)).await;
    let Some(workspaces) = workspaces? else {
        forget(app, to, "signed_out").await?;
        return Ok(Attempt::Skipped("signed_out"));
    };
    let id = *message_id;
    let news = app.store.read(move |tx| news(tx, id, browser)).await?;
    let Some(news) = news else { return Ok(Attempt::Skipped("deleted")) };
    let (parts, body) = news.encrypt(workspaces, app.url.as_deref())?.into_parts();
    let answer = app.post.client(&app.times)?.post(&to.endpoint).headers(parts.headers).body(body).send().await;
    let answered = !answer.as_ref().is_err_and(reqwest::Error::is_timeout);
    if app.post.silent.note(&to.endpoint, answered, Instant::now()) {
        return Err("silent".into());
    }
    let answer = answer.map_err(|e| no_answer(&e))?;
    match answer.status() {
        // The browser has taken its subscription back.
        StatusCode::NOT_FOUND | StatusCode::GONE => {
            forget(app, to, "gone").await?;
            Ok(Attempt::Skipped("gone"))
        }
        status if status.is_success() => Ok(Attempt::Sent),
        status if *service == Some("push.apple.com") => {
            Err(NotSent { reason: apple_reason(answer).await, ..status.into() })
        }
        status => Err(status.into()),
    }
}

/// Apple tells what went wrong. Never copy words from the answer, even when it says it is JSON.
async fn apple_reason(mut answer: reqwest::Response) -> &'static str {
    const MOST: usize = 1024;
    let mut body = Vec::new();
    while body.len() < MOST {
        match answer.chunk().await {
            Ok(Some(chunk)) if chunk.len() <= MOST - body.len() => body.extend_from_slice(&chunk),
            Ok(None) => break,
            _ => return "other",
        }
    }
    let Ok(answer) = serde_json::from_slice::<serde_json::Value>(&body) else { return "other" };
    ["BadJwtToken", "VapidPkHashMismatch"].into_iter().find(|word| answer["reason"] == *word).unwrap_or("other")
}

fn skipped(app: &App, service: Option<&'static str>, reason: &'static str) {
    app.deliveries.skipped(service, reason);
    event::push::skipped { reason }.log();
}

pub(crate) fn too_many(app: &App, user: i64) {
    skipped(app, None, "too_many");
    event::push::ended { workspace: app.id, user, reason: "too_many" }.log();
}

async fn forget(app: &App, to: &Subscription, reason: &'static str) -> store::Result<()> {
    let old = to.clone();
    if app.store.write(move |tx, _| store::end_subscription(tx, &old)).await? {
        event::push::ended { workspace: app.id, user: to.user_id, reason }.log();
    }
    Ok(())
}

/// Takes away the subscriptions of sessions that have ended, in every workspace, and their word that somebody is there: from now on
/// the pushes go to the other devices. Nothing goes to the ended ones any more in any case: see [`attempt`]. So a failure is only a
/// line in the log, and the next clean-up does it.
pub async fn end_old(server: &Server) {
    for app in server.workspaces() {
        if let Err(e) = end_old_in(&app).await {
            event::server::not_cleaned { what: "pushes", workspace: Some(app.id), cause: (&e).into() }.log();
        }
    }
}

async fn end_old_in(app: &App) -> store::Result<()> {
    let (mut sessions, now) = (app.store.read(store::subscribed_sessions).await?, app.clock.now());
    sessions.extend(app.streams.sessions());
    if sessions.is_empty() {
        return Ok(());
    }
    let ended = app.accounts.read(move |tx| {
        let all = sessions.into_iter().map(|id| Ok((id, store::still_signed_in(tx, id, now)?)));
        let all = all.collect::<store::Result<Vec<_>>>()?;
        Ok(all.into_iter().filter(|(_, still)| !still).map(|(id, _)| id).collect::<Vec<_>>())
    });
    let ended = ended.await?;
    if ended.is_empty() {
        return Ok(());
    }
    app.streams.end(&ended);
    app.active();
    let users = app.store.write(move |tx, _| store::end_subscriptions(tx, &ended)).await?;
    for user in users {
        event::push::ended { workspace: app.id, user, reason: "signed_out" }.log();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn the_log_names_the_service_and_never_the_address() {
        // Nobody listens there.
        let refused = Client::new().post("http://127.0.0.1:1/only-this-browser").send().await.unwrap_err();
        assert_eq!(no_answer(&refused), "connect");
        let status = NotSent::from(StatusCode::FORBIDDEN);
        assert_eq!((status.reason, status.status), ("status", Some(403)));
        // One of our own list, whatever the address is.
        assert_eq!(service_of("https://fcm.googleapis.com/only-this-browser"), Some("fcm.googleapis.com"));
        assert_eq!(service_of("https://only-this-browser.example/"), None);
    }

    #[tokio::test]
    async fn only_our_words_from_the_first_kilobyte_of_apples_answer() {
        let answer = |body: String| reqwest::Response::from(axum::http::Response::new(body));
        for (word, expected) in
            [("BadJwtToken", "BadJwtToken"), ("VapidPkHashMismatch", "VapidPkHashMismatch"), ("private", "other")]
        {
            let body = json!({"reason": word, "message": "private"}).to_string();
            assert_eq!(apple_reason(answer(body.clone())).await, expected);
            assert_eq!(apple_reason(answer(format!("{}{body}", " ".repeat(1024)))).await, "other");
        }
        assert_eq!(apple_reason(answer("private".into())).await, "other");
    }

    #[tokio::test]
    async fn three_different_browsers_in_the_last_ten_minutes() {
        let post = Arc::new(Post::default());
        let failed = async |browser: &str, at| post.failed("test", browser, "timeout", at).await;
        let down = || post.down("test");
        failed("one", 0).await;
        failed("two", WINDOW - 1).await;
        failed("three", WINDOW - 1).await;
        assert!(!down());
        failed("two", WINDOW + 1).await;
        assert!(!down(), "one was too long ago, and two is the same browser");
        failed("one", WINDOW + 2).await;
        assert!(down());
        post.sent("another");
        assert!(down());
        post.sent("test");
        assert!(!down());
        post.check("test", 2 * WINDOW).await;
        assert!(!down());
    }
}
