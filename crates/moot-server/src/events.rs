//! `GET /<workspace>/api/v1/events`: a WebSocket that sends one person the events they may see.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, rejection::WebSocketUpgradeRejection};
use axum::extract::{ConnectInfo, Query, rejection::QueryRejection};
use axum::http::HeaderMap;
use axum::response::Response;
use moot_api::{ApiError, Close, ErrorCode, Event, EventBody, Time};
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, MissedTickBehavior, interval_at, sleep, sleep_until, timeout};

use crate::auth::{Asks, Browser, Caller, Key, SignedIn, Still};
use crate::http::{At, Fail};
use crate::log::{Request, event, via, within};
use crate::store::{Frame, Live, events_after, newest_seq};
use crate::{App, VERSION, auth};

const PAGE: u32 = 500;
/// The most a client may say at once; what it says is ignored.
const HEARD: usize = 4096;
const STREAMS_OF_ONE_USER: usize = 20;
/// So long somebody is there after a client of theirs said so, in milliseconds.
const ACTIVE: i64 = 10 * 60_000;
/// And so long they are looking at moot, and need no push.
const LOOKING: i64 = 2 * 60_000;

#[derive(Debug, Clone, Copy)]
pub struct Times {
    /// For the first line and the headers of a request, and how long a connection may wait for its next one.
    pub head: Duration,
    /// For the body of a request.
    pub body: Duration,
    /// How long a client may take nothing of an answer.
    pub answer: Duration,
    /// Between two pings.
    pub ping: Duration,
    /// A client that leaves a ping without an answer for this long is gone.
    pub silence: Duration,
    /// The most that one frame may take to send.
    pub write: Duration,
    /// Somebody whose last stream has closed without a word is away after this long: a connection that breaks off for a moment
    /// does not show.
    pub leave: Duration,
    /// How long a push service may take to answer.
    pub push: Duration,
    /// Between two clean-ups, and before the first.
    pub clean_up: Duration,
    /// How long restoring a workspace waits for whoever is still at work in the one that was deleted.
    pub close: Duration,
    /// How long a stop waits for open requests and streams. With what `moot serve` adds it is under 10 seconds.
    pub stop: Duration,
    /// For the answer of whoever gets the events of an outgoing webhook.
    pub hook: Duration,
    /// Between two tries of an outgoing webhook to send an event. The last one holds from there on.
    pub hook_tries: [Duration; 5],
}

impl Default for Times {
    fn default() -> Self {
        Self {
            head: Duration::from_secs(10),
            body: Duration::from_secs(30),
            answer: Duration::from_secs(60),
            ping: Duration::from_secs(15),
            silence: Duration::from_secs(45),
            write: Duration::from_secs(10),
            leave: Duration::from_secs(10),
            push: Duration::from_secs(10),
            clean_up: Duration::from_secs(60 * 60),
            close: Duration::from_secs(10),
            stop: Duration::from_secs(8),
            hook: Duration::from_secs(10),
            hook_tries: [5, 30, 2 * 60, 10 * 60, 30 * 60].map(Duration::from_secs),
        }
    }
}

/// Who has a stream open in a workspace, and who is there: contract.md, section 6, "Presence". Nothing of it is stored.
#[derive(Debug, Default)]
pub struct Streams(Mutex<Everyone>);

#[derive(Debug, Default)]
struct Everyone {
    users: HashMap<i64, Here>,
    /// Those of the made-up team who are there whatever happens.
    always: Vec<i64>,
    /// What the streams heard last of who is there.
    told: Vec<i64>,
}

#[derive(Debug, Default)]
struct Here {
    streams: usize,
    /// When the last one closed.
    left: Option<Instant>,
    /// When a client last said that they are there, and what it was signed in with. `None`: they are away.
    said: Option<(Time, Key)>,
}

impl Streams {
    pub fn count(&self) -> usize {
        self.lock().users.values().map(|here| here.streams).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().users.values().all(|here| here.streams == 0)
    }

    /// What a client says of this person. [`App::active`] tells the others.
    pub fn say(&self, who: &Caller, active: Option<Time>) {
        self.lock().users.entry(who.id).or_default().said = active.map(|now| (now, who.key));
    }

    /// Whoever signed out there is not there any more. What another client of theirs has said since still counts.
    fn unsay(&self, who: &Caller) {
        if let Some(here) = self.lock().users.get_mut(&who.id) {
            here.said = here.said.filter(|(_, key)| *key != who.key);
        }
    }

    /// The sessions that such a word came from.
    pub fn sessions(&self) -> Vec<i64> {
        let said = |here: &Here| match here.said {
            Some((_, Key::Session(id))) => Some(id),
            _ => None,
        };
        self.lock().users.values().filter_map(said).collect()
    }

    /// The same as [`Self::unsay`] for sessions that have ended. They can have no stream by then, and nobody else would say it.
    pub fn end(&self, sessions: &[i64]) {
        for here in self.lock().users.values_mut() {
            here.said = here.said.filter(|(_, key)| !matches!(key, Key::Session(id) if sessions.contains(id)));
        }
    }

    /// Whether a client of theirs said a moment ago that they are there. `away` ends it at once.
    pub fn is_looking(&self, user_id: i64, now: Time) -> bool {
        let said = self.lock().users.get(&user_id).and_then(|here| here.said);
        said.is_some_and(|(said, _)| now.0 - said.0 < LOOKING)
    }

    /// For the made-up team: these are always there.
    pub fn keep(&self, user_ids: Vec<i64>) {
        self.lock().always = user_ids;
    }

    /// `None`: this user has too many. The stream counts until the guard is dropped.
    fn open(self: &Arc<Self>, user_id: i64) -> Option<Open> {
        let mut all = self.lock();
        let here = all.users.entry(user_id).or_default();
        if here.streams >= STREAMS_OF_ONE_USER {
            return None;
        }
        here.streams += 1;
        Some(Open { streams: self.clone(), user_id })
    }

    fn lock(&self) -> MutexGuard<'_, Everyone> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Open {
    streams: Arc<Streams>,
    user_id: i64,
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(here) = self.streams.lock().users.get_mut(&self.user_id) {
            here.streams -= 1;
            here.left = Some(Instant::now());
        }
    }
}

impl App {
    /// Who is there now, by id. When that is not what the streams heard last, they hear it: whatever can have changed it ends
    /// with this, and every ping looks, for whoever has said nothing for too long.
    pub fn active(&self) -> Vec<i64> {
        let (now, leave) = (self.clock.now().0, self.times.leave);
        let mut all = self.streams.lock();
        let is_there = |here: &Here| {
            (here.streams > 0 || here.left.is_some_and(|left| left.elapsed() < leave))
                && here.said.is_some_and(|(said, _)| now - said.0 < ACTIVE)
        };
        let mut active: Vec<_> = all.users.iter().filter(|(_, here)| is_there(here)).map(|(id, _)| *id).collect();
        active.extend(&all.always);
        active.sort_unstable();
        active.dedup();
        if active != all.told {
            all.told.clone_from(&active);
            // Before the lock is free again: else two of these could go out in the wrong order.
            if let Err(e) = self.store.pass(EventBody::Presence { active_user_ids: active.clone() }, None) {
                event::stream::not_told { workspace: self.id, cause: (&e).into() }.log();
            }
        }
        active
    }
}

/// The client is no longer there, so there is nobody to tell why.
struct Gone;

#[derive(Deserialize)]
pub struct Since {
    since: Option<String>,
}

/// CORS does not cover WebSockets: the origin check in `identify` keeps other sites out.
pub async fn stream(
    At(app): At,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    query: Result<Query<Since>, QueryRejection>,
    headers: HeaderMap,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, Fail> {
    let ws = ws.map_err(|_| ApiError::new(ErrorCode::Invalid, "Open this address as a WebSocket."))?;
    let (browser, address) = (Browser::of(&app, &headers), auth::address(&app, &headers, peer.ip()));
    let request = Request::new("/{workspace}/api/v1/events", via(browser.how), Some(app.id));
    let me = match within(request.clone(), auth::identify(&app, Some(&app), &headers, address)).await {
        // Another site, and too many of those.
        Err(e) if [ErrorCode::Forbidden, ErrorCode::RateLimited].contains(&e.code) => return Err(e.into()),
        me => me,
    };
    if let (Ok(Asks { account: None, caller: None }), Some(kind)) = (&me, browser.key()) {
        let e = auth::wrong_key(&app, kind, address, auth::sign_in_first());
        if e.code == ErrorCode::RateLimited {
            return Err(e.into());
        }
    }
    let request = match &me {
        Ok(Asks { account: _, caller: Some(who) }) => {
            app.used(who);
            request.by(Some(who.id), None)
        }
        _ => request,
    };
    let since = match query {
        Ok(Query(Since { since })) => since.map(|s| s.parse()).transpose().map_err(|_| Close::BAD_SINCE),
        Err(_) => Err(Close::BAD_SINCE),
    };
    // A browser cannot read why an upgrade was refused, so from here on a problem is a close code.
    // The library goes on in a task of its own. What goes wrong there is still of this request, which has its answer by then.
    Ok(ws.max_message_size(HEARD).max_frame_size(HEARD).on_upgrade(async move |mut socket| {
        let work = async move {
            let why = match (me, since) {
                // The database is busy: not a reason to sign anyone out.
                (Err(_), _) => Close::RESTARTING,
                // The same for a workspace that they are not in and for an address that nobody has.
                (Ok(Asks { account: Some(_), caller: None }), _) => Close::DEACTIVATED,
                (Ok(Asks { caller: None, .. }), _) => Close::SIGNED_OUT,
                (_, Err(why)) => why,
                (Ok(Asks { account, caller: Some(who) }), Ok(since)) => {
                    return follow(app, account, who, since, socket).await;
                }
            };
            let write = app.times.write;
            drop(app);
            close(write, &mut socket, why).await;
        };
        within(request, work).await;
    }))
}

async fn follow(app: App, account: Option<SignedIn>, who: Caller, since: Option<i64>, mut socket: WebSocket) {
    // Held until the client has the close: a stop waits for that.
    let write = app.times.write;
    let Some(open) = app.streams.open(who.id) else { return close(write, &mut socket, Close::TOO_MANY).await };
    app.active();
    let (account, used_at) = (account.as_ref(), who.used_at);
    let mut stream = Stream { app: &app, account, who: &who, used_at, socket: &mut socket };
    let why = tokio::select! {
        why = stream.run(since) => why,
        () = app.stopped() => Ok(Close::RESTARTING),
        () = app.closed() => Ok(Close::DEACTIVATED),
    };
    if app.is_closed() {
        // Its database closes without waiting for this client.
        drop(app);
        return close(write, &mut socket, Close::DEACTIVATED).await;
    }
    if let Ok(why) = why {
        if why == Close::SIGNED_OUT {
            // Before the close, which waits for the client: their pushes go to their other devices from now on.
            app.streams.unsay(&who);
            app.active();
        }
        close(write, &mut socket, why).await;
    }
    drop((open, socket));
    // Unless they have come back by then. Nobody hears it when the server stops, or the workspace is deleted.
    tokio::select! { () = sleep(app.times.leave) => drop(app.active()), () = app.ended() => {} }
}

/// `most`: how long the client may take.
async fn put(most: Duration, socket: &mut WebSocket, message: Message) -> Result<(), Gone> {
    match timeout(most, socket.send(message)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(Gone),
    }
}

async fn close(most: Duration, socket: &mut WebSocket, Close { code, reason, .. }: Close) {
    if put(most, socket, Message::Close(Some(CloseFrame { code, reason: reason.into() }))).await.is_ok() {
        // Wait for the answer, else the client sees a broken connection and not the code.
        let _ = timeout(most, async { while let Some(Ok(_)) = socket.recv().await {} }).await;
    }
}

/// One signed-in client.
struct Stream<'a> {
    app: &'a App,
    /// Whose session it is. `None`: they came with a token.
    account: Option<&'a SignedIn>,
    who: &'a Caller,
    /// When their token was last used, as far as this stream knows.
    used_at: Option<Time>,
    socket: &'a mut WebSocket,
}

impl Stream<'_> {
    /// Ends with the reason to close the stream.
    async fn run(&mut self, since: Option<i64>) -> Result<Close, Gone> {
        let (app, me) = (self.app, self.who.id);
        // Listen first, then read: an event in between comes twice, and is skipped by its seq.
        let mut live = app.store.subscribe();
        // A sign-out is told by the server's database, for the streams of every workspace.
        let mut ended = app.accounts.subscribe();
        // After the lines above, so that a sign-out in between is not missed.
        if let Some(why) = self.signed_out().await {
            return Ok(why);
        }
        self.note_use().await;
        let mut last = match since {
            None => match app.store.read(newest_seq).await {
                Ok(newest) => newest,
                Err(_) => return Ok(Close::RESTARTING),
            },
            Some(since) => {
                let mut last = since;
                loop {
                    let page = match app.store.read(move |tx| events_after(tx, me, last, PAGE)).await {
                        Ok(Some(page)) => page,
                        Ok(None) => {
                            self.send(None, EventBody::Reset {}).await?;
                            return Ok(Close::RESET);
                        }
                        Err(_) => return Ok(Close::RESTARTING),
                    };
                    for (_, text) in page.frames {
                        self.put(Message::Text(text.into())).await?;
                    }
                    last = page.seq;
                    if !page.more {
                        break last;
                    }
                    // A client that reads slowly may be at this for a while.
                    if let Some(why) = self.signed_out().await {
                        return Ok(why);
                    }
                }
            }
        };
        self.send(None, EventBody::Presence { active_user_ids: app.active() }).await?;
        self.ping(last).await?;
        let mut ping = interval_at(Instant::now() + app.times.ping, app.times.ping);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        // When the first ping went out that has no answer yet. Our own slow look-ups do not count against the client.
        let mut asked: Option<Instant> = None;
        loop {
            tokio::select! {
                // In this order: what a client says must not hold up the rest, and it is silent only when nothing waits.
                biased;
                got = ended.recv() => {
                    let mine = match got.as_deref() {
                        Ok(Live::Check(account)) => self.account.is_some_and(|mine| mine.id == *account),
                        Ok(Live::Event(_)) => false,
                        // Theirs can have been among those that it missed.
                        Err(RecvError::Lagged(_)) => true,
                        Err(RecvError::Closed) => return Ok(Close::RESTARTING),
                    };
                    if mine && let Some(why) = self.signed_out().await {
                        return Ok(why);
                    }
                }
                got = live.recv() => match got.as_deref() {
                    // It has had this one already, from the database.
                    Ok(Live::Event(Frame { seq: Some(seq), .. })) if *seq <= last => {}
                    Ok(Live::Event(frame)) => {
                        last = frame.seq.unwrap_or(last);
                        if frame.is_for(me) {
                            self.put(Message::Text(frame.text.as_str().into())).await?;
                        }
                    }
                    Ok(Live::Check(user)) => {
                        if *user == me && let Some(why) = self.signed_out().await {
                            return Ok(why);
                        }
                    }
                    // It comes back with its last seq and reads the rest from the database.
                    Err(RecvError::Lagged(_)) => return Ok(Close::TOO_SLOW),
                    Err(RecvError::Closed) => return Ok(Close::RESTARTING),
                },
                _ = ping.tick() => {
                    if let Some(why) = self.signed_out().await {
                        return Ok(why);
                    }
                    self.note_use().await;
                    app.active();
                    self.ping(last).await?;
                    self.put(Message::Ping(Bytes::new())).await?;
                    asked = asked.or_else(|| Some(Instant::now()));
                }
                // Must be polled: this is what answers a ping of the client and sees it close.
                got = self.socket.recv() => match got {
                    Some(Ok(Message::Close(_))) => {
                        // One more read sends the answer to the close, else the client sees a broken connection.
                        let _ = timeout(app.times.write, self.socket.recv()).await;
                        return Err(Gone);
                    }
                    Some(Ok(_)) => asked = None,
                    Some(Err(_)) | None => return Err(Gone),
                },
                () = sleep_until(asked.unwrap_or_else(Instant::now) + app.times.silence), if asked.is_some() => return Err(Gone),
            }
        }
    }

    /// Looks the session or token up again: the reason to close when it is gone. A database that is busy is no sign-out.
    async fn signed_out(&mut self) -> Option<Close> {
        match auth::still(self.app, self.account, self.who).await {
            Ok(Still::SignedOut) => Some(Close::SIGNED_OUT),
            Ok(Still::Renewed) => Some(Close::NEW_COOKIE),
            Ok(Still::Out) => Some(Close::DEACTIVATED),
            Ok(Still::Here) | Err(_) => None,
        }
    }

    /// Whoever only listens uses their token too.
    async fn note_use(&mut self) {
        if auth::use_token(self.app, self.who, self.used_at).await {
            self.used_at = Some(self.app.clock.now());
        }
    }

    async fn ping(&mut self, last: i64) -> Result<(), Gone> {
        self.send(Some(last), EventBody::Ping { version: VERSION.into() }).await
    }

    /// A frame that is not a stored event.
    async fn send(&mut self, seq: Option<i64>, body: EventBody) -> Result<(), Gone> {
        let event = Event { seq, at: self.app.clock.now(), body };
        let text = serde_json::to_string(&event).map_err(|_| Gone)?;
        self.put(Message::Text(text.into())).await
    }

    async fn put(&mut self, message: Message) -> Result<(), Gone> {
        put(self.app.times.write, self.socket, message).await
    }
}
