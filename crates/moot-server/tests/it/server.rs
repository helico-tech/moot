//! A real server on a port of its own with a temporary data folder, and what tests drive it with.

use std::fs;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use axum::http::{HeaderMap, HeaderName, HeaderValue, Method};
use axum::serve::Listener;
use futures_util::{SinkExt, StreamExt};
use moot_api::{ChannelKind, Role, Time, UserKind};
use moot_server::events::Times;
use moot_server::store::{self, NewUser, Store};
use moot_server::{App, Clock, auth, http};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

/// How long a test waits for a thing that should happen.
const SOON: Duration = Duration::from_secs(2);
/// So a test does not pay for argon2id. No password fits.
const NO_PASSWORD: &str = "$argon2id$v=19$m=19456,t=2,p=1$bm9wYXNzd29yZA$bm9wYXNzd29yZGZpdHN0aGlz";

#[derive(Clone, Default)]
pub struct Options {
    /// Where the clock stands. Without it: at the time of the start. Either way it moves only when told.
    pub now: Option<i64>,
    pub limits: bool,
    /// The address that everybody seems to come from. Without it: 127.0.0.1.
    pub from: Option<IpAddr>,
    pub times: Times,
    /// `MOOT_URL`
    pub url: Option<String>,
    /// Nobody has set it up: no owner, no `general`.
    pub empty: bool,
    /// It starts on a copy of this database instead of an empty one, and nobody sets it up again.
    pub db: Option<PathBuf>,
}

pub struct TestServer {
    pub app: App,
    pub addr: SocketAddr,
    pub general: i64,
    options: Options,
    owner: Client,
    dir: tempfile::TempDir,
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl TestServer {
    pub async fn start() -> Self {
        Self::with(Options::default()).await
    }

    pub async fn with(options: Options) -> Self {
        let dir = tempfile::tempdir().unwrap();
        if let Some(db) = &options.db {
            fs::copy(db, dir.path().join("moot.db")).unwrap();
        }
        let clock = Clock::stopped_at(options.now.map_or_else(|| Clock::default().now(), Time));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (app, stop, task) = run(listener, dir.path().join("moot.db"), clock, &options);

        let nobody = Client::new(&app, addr, 0);
        let mut s = Self { app, addr, general: 0, options, owner: nobody, dir, stop, task };
        if !s.options.empty && s.options.db.is_none() {
            s.set_up().await;
        }
        s
    }

    async fn set_up(&mut self) {
        self.owner = person(&self.app, self.addr, "olga", UserKind::Human, Role::Owner, None).await;
        let (id, now) = (self.owner.id, self.clock().now());
        let general = self.app.store.write(move |tx, _| {
            let general = store::add_channel(tx, ChannelKind::Public, "general", "", id, now)?;
            store::add_member(tx, general, id, now)?;
            store::name_workspace(tx, "Test", general)?;
            Ok(general)
        });
        self.general = general.await.unwrap();
    }

    /// A person in `general`, with a session.
    pub async fn member(&self, handle: &str) -> Client {
        person(&self.app, self.addr, handle, UserKind::Human, Role::Member, Some(self.general)).await
    }

    pub async fn admin(&self, handle: &str) -> Client {
        person(&self.app, self.addr, handle, UserKind::Human, Role::Admin, Some(self.general)).await
    }

    /// A bot, which is in no channel, with a token.
    pub async fn bot(&self, handle: &str) -> Client {
        person(&self.app, self.addr, handle, UserKind::Bot, Role::Member, None).await.with_token().await
    }

    pub fn owner(&self) -> Client {
        self.owner.clone()
    }

    /// Someone who is in the database already, with a token.
    pub async fn user(&self, id: i64) -> Client {
        Client::new(&self.app, self.addr, id).with_token().await
    }

    /// Someone who was deactivated, with the session they had.
    pub async fn gone(&self, handle: &str) -> Client {
        let client = self.member(handle).await;
        let (id, now) = (client.id, self.clock().now());
        self.app.store.write(move |tx, _| store::deactivate(tx, id, now)).await.unwrap();
        client
    }

    /// A private channel with these people in it. The first one made it.
    pub async fn private(&self, name: &str, people: &[i64]) -> i64 {
        self.channel(ChannelKind::Private, name, people).await
    }

    /// The same, of any kind but a direct message.
    pub async fn channel(&self, kind: ChannelKind, name: &str, people: &[i64]) -> i64 {
        let (name, people, now) = (name.to_string(), people.to_vec(), self.clock().now());
        let add = self.app.store.write(move |tx, _| {
            let id = store::add_channel(tx, kind, &name, "", people[0], now)?;
            for user in people {
                store::add_member(tx, id, user, now)?;
            }
            Ok(id)
        });
        add.await.unwrap()
    }

    /// Gives somebody a password that fits.
    pub async fn set_password(&self, client: &Client, password: &str) {
        let hash = auth::hash_password(&self.app, password.into()).await.unwrap();
        let id = client.id;
        let set = self
            .app
            .store
            .write(move |tx, _| Ok(tx.execute("UPDATE users SET password_hash = ?1 WHERE id = ?2", (hash, id))?));
        assert_eq!(set.await.unwrap(), 1);
    }

    /// The token of a new setup link.
    pub async fn setup_token(&self) -> String {
        let token = auth::secret().unwrap();
        let (hash, now) = (auth::hash(&token), self.clock().now());
        self.app.store.write(move |tx, _| store::add_setup_link(tx, &hash, now)).await.unwrap();
        token
    }

    /// The answer to a question in SQL that has one: for what no operation tells.
    pub async fn ask(&self, sql: &'static str) -> Value {
        let text = self.app.store.read(move |tx| Ok(tx.query_row(sql, [], |r| r.get::<_, String>(0))?)).await.unwrap();
        serde_json::from_str(&text).unwrap()
    }

    /// No session, no token.
    pub fn nobody(&self) -> Client {
        Client::new(&self.app, self.addr, 0)
    }

    pub fn clock(&self) -> &Clock {
        &self.app.clock
    }

    pub fn db(&self) -> PathBuf {
        self.dir.path().join("moot.db")
    }

    /// Ends the server as SIGTERM does, and hands over its folder.
    pub async fn stop(self) -> tempfile::TempDir {
        self.stop.send(()).unwrap();
        self.task.await.unwrap();
        self.dir
    }

    /// The same folder, port and clock.
    pub async fn restart(self) -> Self {
        let Self { app, addr, general, options, owner, dir, stop, task } = self;
        stop.send(()).unwrap();
        task.await.unwrap();
        let clock = app.clock.clone();
        drop(app);
        let listener = TcpListener::bind(addr).await.unwrap();
        let (app, stop, task) = run(listener, dir.path().join("moot.db"), clock, &options);
        Self { app, addr, general, options, owner, dir, stop, task }
    }
}

fn run(listener: TcpListener, db: PathBuf, clock: Clock, o: &Options) -> (App, oneshot::Sender<()>, JoinHandle<()>) {
    let store = Store::open(&db, clock.clone()).unwrap();
    let app = App { limits: o.limits, times: o.times, url: o.url.clone(), ..App::new(store, clock) };
    let (stop, stopped) = oneshot::channel();
    let listener = From { tcp: listener, from: o.from };
    let serve = http::serve(listener, app.clone(), http::router(app.clone()), async {
        let _ = stopped.await;
    });
    let task = tokio::spawn(serve);
    (app, stop, task)
}

/// Says of every connection that it is from this address.
struct From {
    tcp: TcpListener,
    from: Option<IpAddr>,
}

impl Listener for From {
    type Io = TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        let (io, peer) = Listener::accept(&mut self.tcp).await;
        (io, SocketAddr::new(self.from.unwrap_or(peer.ip()), peer.port()))
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.tcp.local_addr()
    }
}

/// Writes someone straight into the store, with a session as a browser has it.
async fn person(app: &App, addr: SocketAddr, handle: &str, kind: UserKind, role: Role, channel: Option<i64>) -> Client {
    let cookie = auth::secret().unwrap();
    let (hash, now, handle) = (auth::hash(&cookie), app.clock.now(), handle.to_string());
    let id = app.store.write(move |tx, _| {
        let password_hash = (kind == UserKind::Human).then_some(NO_PASSWORD);
        let id = store::add_user(tx, &NewUser { kind, handle: &handle, name: &handle, role, password_hash }, now)?;
        store::add_session(tx, id, &hash, "a test", now)?;
        if let Some(channel) = channel {
            store::add_member(tx, channel, id, now)?;
        }
        Ok(id)
    });
    Client::new(app, addr, id.await.unwrap()).in_browser(&cookie)
}

/// Someone who talks to the server over HTTP.
#[derive(Clone)]
pub struct Client {
    pub id: i64,
    pub addr: SocketAddr,
    store: Arc<Store>,
    clock: Clock,
    headers: HeaderMap,
    /// Keeps its connections, for `keeping`.
    kept: Option<reqwest::Client>,
}

#[derive(Debug, PartialEq)]
pub struct ApiError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub field: Option<String>,
    pub retry_after: Option<u64>,
}

impl Client {
    /// Without any header, so not signed in.
    fn new(app: &App, addr: SocketAddr, id: i64) -> Self {
        Self { id, addr, store: app.store.clone(), clock: app.clock.clone(), headers: HeaderMap::new(), kept: None }
    }

    /// The same person with a token instead of a cookie.
    pub async fn with_token(&self) -> Self {
        let token = format!("moot_{}", auth::secret().unwrap());
        let (id, hash, now) = (self.id, auth::hash(&token), self.clock.now());
        self.store.write(move |tx, _| store::add_token(tx, id, "a test", &hash, id, now)).await.unwrap();
        Self { headers: HeaderMap::new(), ..self.clone() }.with("authorization", &format!("Bearer {token}"))
    }

    /// The same person in another browser: with a session of its own.
    pub async fn with_session(&self) -> Self {
        let cookie = auth::secret().unwrap();
        let (id, hash, now) = (self.id, auth::hash(&cookie), self.clock.now());
        self.store.write(move |tx, _| store::add_session(tx, id, &hash, "a test", now)).await.unwrap();
        self.clone().without("authorization").in_browser(&cookie)
    }

    fn in_browser(self, cookie: &str) -> Self {
        self.with("cookie", &format!("moot_session={cookie}")).with("sec-fetch-site", "same-origin")
    }

    /// The same client with another header, in the place of an earlier one of that name.
    pub fn with(mut self, name: &'static str, value: &str) -> Self {
        self.headers.insert(HeaderName::from_static(name), HeaderValue::from_bytes(value.as_bytes()).unwrap());
        self
    }

    /// The same client on a connection that it keeps. For who asks hundreds of times: each connection takes one of the
    /// machine's ports, for half a minute.
    pub fn keeping(self) -> Self {
        Self { kept: Some(reqwest::Client::new()), ..self }
    }

    pub fn without(mut self, name: &str) -> Self {
        self.headers.remove(name);
        self
    }

    pub fn header(&self, name: &str) -> &str {
        self.headers[name].to_str().unwrap()
    }

    /// Calls an operation that must work.
    pub async fn call(&self, id: &str, input: Value) -> Value {
        let res = self.raw(self.request(Method::POST, &format!("/api/v1/{id}")).json(&input)).await;
        let status = res.status();
        let body = res.text().await.unwrap();
        assert_eq!(status, 200, "{id}: {body}");
        serde_json::from_str(&body).unwrap()
    }

    /// Calls an operation that must not work.
    pub async fn fails(&self, id: &str, input: Value) -> ApiError {
        let res = self.raw(self.request(Method::POST, &format!("/api/v1/{id}")).json(&input)).await;
        let status = res.status().as_u16();
        let wait = res.headers().get("retry-after").map(|v| v.to_str().unwrap().parse::<u64>().unwrap());
        let body: Value = res.json().await.unwrap();
        assert_ne!(status, 200, "{id}: {body}");
        let retry_after = body["error"]["retry_after"].as_u64();
        assert_eq!((wait, retry_after.is_some()), (retry_after, status == 429), "{id}: {body}");
        let text = |name: &str| body["error"][name].as_str().unwrap().to_string();
        let field = body["error"]["field"].as_str().map(str::to_string);
        ApiError { status, code: text("code"), message: text("message"), field, retry_after }
    }

    /// Calls an operation that signs a browser in: the answer, its `Set-Cookie`, and the client with that cookie.
    pub async fn sign_in(&self, id: &str, input: Value) -> (Value, String, Self) {
        let res = self.raw(self.request(Method::POST, &format!("/api/v1/{id}")).json(&input)).await;
        let cookie = res.headers().get("set-cookie").map(|v| v.to_str().unwrap().to_string());
        let body: Value = res.json().await.unwrap();
        let cookie = cookie.unwrap_or_else(|| panic!("{id} gave no cookie: {body}"));
        let mut client = self.clone().with("cookie", cookie.split(';').next().unwrap());
        client.id = body["user"]["id"].as_i64().unwrap();
        (body, cookie, client.with("sec-fetch-site", "same-origin"))
    }

    /// Makes an invite, and tells the token of its link.
    pub async fn invite(&self, input: Value) -> String {
        let made = self.call("invite.create", input).await;
        made["url"].as_str().unwrap().split_once("/invite#").unwrap().1.to_string()
    }

    /// The start of any request, with this client's headers.
    pub fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        // Else no connection is kept: it would not live through a restart of the server.
        let once = || reqwest::Client::builder().pool_max_idle_per_host(0).build().unwrap();
        let http = self.kept.clone().unwrap_or_else(once);
        http.request(method, format!("http://{}{path}", self.addr)).headers(self.headers.clone())
    }

    pub async fn raw(&self, request: reqwest::RequestBuilder) -> reqwest::Response {
        request.send().await.unwrap()
    }

    /// Opens the stream without a `since`, and waits until it is up to date.
    pub async fn events(&self) -> Events {
        let mut events = self.stream("").await;
        events.next("ping").await;
        events
    }

    pub async fn events_since(&self, seq: i64) -> Events {
        self.stream(&format!("?since={seq}")).await
    }

    pub async fn stream(&self, query: &str) -> Events {
        let mut request = format!("ws://{}/api/v1/events{query}", self.addr).into_client_request().unwrap();
        request.headers_mut().extend(self.headers.clone());
        Events { socket: connect_async(request).await.unwrap().0, reader: self.clone() }
    }

    /// The first owner of the same server, signed in anew.
    async fn owner(&self) -> Self {
        let owner = "SELECT min(id) FROM users WHERE role = 'owner'";
        let id = self.store.read(move |tx| Ok(tx.query_row(owner, [], |r| r.get(0))?)).await.unwrap();
        Self { id, ..self.clone() }.with_token().await
    }
}

/// The real WebSocket. It answers the server's pings while a test reads from it, and only then.
pub struct Events {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    /// Whose it is.
    reader: Client,
}

impl Events {
    /// The next frame: an event, or the code and the reason of the close.
    pub async fn frame(&mut self) -> Result<Value, (u16, String)> {
        loop {
            let got = timeout(SOON, self.socket.next()).await.expect("nothing came for 2 s");
            match got {
                Some(Ok(Message::Text(text))) => return Ok(serde_json::from_str(&text).unwrap()),
                Some(Ok(Message::Close(Some(why)))) => {
                    // Sends the answer to the close.
                    while let Some(Ok(_)) = self.socket.next().await {}
                    return Err((why.code.into(), why.reason.to_string()));
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                other => panic!("the connection broke: {other:?}"),
            }
        }
    }

    /// The next event of this type, whatever comes before it.
    pub async fn next(&mut self, kind: &str) -> Value {
        let next = timeout(SOON, self.until(|e| e["type"] == kind)).await;
        next.unwrap_or_else(|_| panic!("no {kind} for 2 s")).pop().unwrap()
    }

    /// Every event up to the first one that fits, which is the last of them.
    pub async fn until(&mut self, fits: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut all = Vec::new();
        loop {
            all.push(self.frame().await.unwrap_or_else(|why| panic!("closed with {why:?} after {all:?}")));
            if all.last().is_some_and(&fits) {
                return all;
            }
        }
    }

    /// Every event so far. The owner renames the workspace, of which everyone is told: what has not come before that was not
    /// for this reader. Names that come from here for other readers are left out.
    pub async fn up_to_now(&mut self) -> Vec<Value> {
        const NAME: &str = "Up to now, ";
        // Another one each time. The same one again would change nothing, and tell nobody.
        static TIMES: AtomicU32 = AtomicU32::new(1);
        let name = format!("{NAME}{}", TIMES.fetch_add(1, Ordering::Relaxed));
        self.reader.owner().await.call("workspace.update", json!({"name": name})).await;
        let all = timeout(SOON, self.until(|e| e["data"]["workspace"]["name"] == name.as_str()));
        let mut all = all.await.expect("the new name did not come for 2 s");
        let ours = |e: &Value| e["data"]["workspace"]["name"].as_str().is_some_and(|name| name.starts_with(NAME));
        all.retain(|e| e["type"] != "ping" && !ours(e));
        all
    }

    /// Reads on until the server closes: the code and the reason.
    pub async fn closed(&mut self) -> (u16, String) {
        let closed = async {
            loop {
                if let Err(why) = self.frame().await {
                    return why;
                }
            }
        };
        timeout(SOON, closed).await.expect("still open after 2 s")
    }

    pub async fn say(&mut self, text: String) {
        self.socket.send(Message::Text(text.into())).await.unwrap();
    }

    /// Closes the stream from this side. The answer is still to be read.
    pub async fn leave(&mut self) {
        self.socket.close(None).await.unwrap();
    }

    /// Whether the connection ended without a word.
    pub async fn broke(&mut self) -> bool {
        timeout(SOON, async {
            loop {
                match self.socket.next().await {
                    Some(Ok(Message::Close(_))) => return false,
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => return true,
                }
            }
        })
        .await
        .expect("still open after 2 s")
    }
}

/// What a test tells apart events by.
pub fn names(events: &[Value]) -> Vec<&str> {
    events.iter().filter_map(|e| e["data"]["workspace"]["name"].as_str()).collect()
}

/// An empty input.
pub fn nothing() -> Value {
    json!({})
}
