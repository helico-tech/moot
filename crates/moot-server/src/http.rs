//! The router: every address of the server but the web app's files, which the binary adds.

use std::collections::HashMap;
use std::convert::Infallible;
use std::future::poll_fn;
use std::io;
use std::net::SocketAddr;
use std::pin::{Pin, pin};
use std::sync::LazyLock;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{ConnectInfo, FromRequestParts, MatchedPath, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, any_service, get, post};
use axum::serve::Listener;
use axum::{Json, Router};
use hyper::server::conn::http1;
use hyper::service::{Service, service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use moot_api::{ApiError, ErrorBody, ErrorCode, Scope, Who};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::task::JoinSet;
use tokio::time::{Sleep, sleep, timeout};

use crate::auth::{Asks, Browser};
use crate::log::{self, event, via, within};
use crate::ops::{self, Cx, Place, invalid};
use crate::{App, Server, auth, events, files, hooks, mcp, passkeys, provider, push, store};

/// The most bytes of JSON in one request.
pub const MAX_BODY: usize = 256 * 1024;
/// How far a longer body is read, only to be thrown away.
const MAX_WASTE: usize = 40 * MAX_BODY;

/// `ApiError` lives in another crate, so `IntoResponse` needs a type of our own.
#[derive(Debug)]
pub struct Fail(ApiError);

impl From<ApiError> for Fail {
    fn from(error: ApiError) -> Self {
        Self(error)
    }
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.0.code.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let wait = self.0.retry_after.map(|seconds| [(header::RETRY_AFTER, HeaderValue::from(seconds))]);
        let error = ops::answered(self.0);
        (status, [(header::CACHE_CONTROL, "no-store")], wait, Json(ErrorBody { error })).into_response()
    }
}

async fn nothing() -> Fail {
    Fail(auth::nothing_here())
}

/// For an operation that this server does not have. What does not look like one is just a wrong address, and so is the
/// document at a workspace.
fn no_such(id: &str) -> Fail {
    let is_word = |word: &str| !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let is_one = id != "openapi.json"
        && id.len() <= 64
        && id.split_once('.').is_some_and(|(noun, verb)| is_word(noun) && is_word(verb));
    Fail(if is_one { ops::no_operation(id) } else { auth::nothing_here() })
}

/// For a path that is there, but not with this method.
async fn wrong_method(uri: Uri) -> Fail {
    let Some((workspace, id)) = uri.path().split_once("/api/v1/") else { return nothing().await };
    match ops::find(id) {
        Some(op) if (op.scope == Scope::Server) == workspace.is_empty() => Fail(ops::not_with_post(&op)),
        Some(op) => Fail(ops::elsewhere(&op)),
        None => no_such(id),
    }
}

/// The workspace that a path starts with. For an address that nobody has it is one that nobody is in, so whatever is asked
/// there gets the answer of a workspace that one is not in.
pub struct At(pub App);

impl FromRequestParts<Server> for At {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, server: &Server) -> Result<Self, Infallible> {
        // As it stands there: an address has no letter that a browser would write in another way.
        Ok(Self(server.at(first_part(parts.uri.path()))))
    }
}

/// `harbour-bikes` of `/harbour-bikes/mcp`.
pub fn first_part(path: &str) -> &str {
    path.split('/').nth(1).unwrap_or_default()
}

/// `POST /api/v1/<noun>.<verb>`: the operations of the server.
async fn of_the_server(
    State(server): State<Server>,
    peer: ConnectInfo<SocketAddr>,
    id: Id,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Fail> {
    let body = all_of(&server, body).await;
    operation(Place::Server(server), peer, id, uri, headers, body).await
}

/// `POST /<workspace>/api/v1/<noun>.<verb>`: those of a workspace.
async fn of_a_workspace(
    State(server): State<Server>,
    peer: ConnectInfo<SocketAddr>,
    id: Id,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Fail> {
    let body = all_of(&server, body).await;
    let app = server.at(first_part(uri.path()));
    operation(Place::Workspace(app), peer, id, uri, headers, body).await
}

/// What stands in the path, by its name in the route.
pub type Id = Result<Path<HashMap<String, String>>, PathRejection>;

async fn operation(
    place: Place,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    id: Id,
    uri: Uri,
    headers: HeaderMap,
    body: Result<Vec<u8>, ApiError>,
) -> Result<Response, Fail> {
    let (shared, app) = place.parts();
    let id = id.ok().and_then(|Path(mut path)| path.remove("op")).unwrap_or_default();
    let row = ops::find(&id).ok_or_else(|| no_such(&id))?;
    let browser = Browser::of(shared, &headers);
    let address = auth::address(shared, &headers, peer.ip());
    let request = log::Request::for_app(row.id, via(browser.how), app);
    let asks = within(request, auth::identify(shared, app, &headers, address)).await?;
    let cx = Cx { asks, address, browser };
    let mut res = match ops::call(&place, &cx, row, input(&headers, body)).await {
        Ok(output) => ([(header::CACHE_CONTROL, "no-store")], Json(output)).into_response(),
        // Else it is a passkey that moot does not know.
        Err(e) if row.who != Who::Anyone => Fail(auth::with_way_in(e, shared, &headers, uri.path())).into_response(),
        Err(e) => Fail(e).into_response(),
    };
    res.headers_mut().extend(cx.browser.headers());
    Ok(res)
}

/// `GET /oidc/start`: on to the login provider.
async fn to_provider(
    State(server): State<Server>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    query: Said,
) -> Result<Response, Fail> {
    let work = async {
        let cx = visitor(&server, peer, &headers).await?;
        let to = provider::go(&server, &cx, &said(query)).await;
        Ok(redirect(cx, &to))
    };
    within(log::Request::new("/oidc/start", "web", None), work).await
}

/// `GET /oidc/callback`: back from it.
async fn from_provider(
    State(server): State<Server>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    query: Said,
) -> Result<Response, Fail> {
    let work = async {
        let cx = visitor(&server, peer, &headers).await?;
        let to = provider::come_back(&server, &cx, said(query)).await;
        Ok(redirect(cx, &to))
    };
    within(log::Request::new("/oidc/callback", "web", None), work).await
}

/// What stands behind `?`. One that cannot be read says nothing.
type Said = Result<Query<HashMap<String, String>>, QueryRejection>;

fn said(query: Said) -> HashMap<String, String> {
    query.map(|Query(said)| said).unwrap_or_default()
}

/// Whoever is on the way to the login provider or back. No page of moot sends these requests, so they are not asked where they come from:
/// the attempt that they name says it, and the cookie that goes with it.
async fn visitor(server: &Server, peer: SocketAddr, headers: &HeaderMap) -> Result<Cx, Fail> {
    if server.provider.is_none() {
        return Err(nothing().await);
    }
    Ok(Cx {
        asks: Asks { account: auth::signed_in(server, headers).await?, caller: None },
        address: auth::address(server, headers, peer.ip()),
        browser: Browser::of(server, headers),
    })
}

fn redirect(cx: Cx, to: &str) -> Response {
    let mut res = ([(header::CACHE_CONTROL, "no-store")], Redirect::to(to)).into_response();
    res.headers_mut().extend(cx.browser.headers());
    res
}

/// `POST /<workspace>/hooks/{token}`: an incoming webhook. Whoever has the token may post.
async fn hook(
    State(server): State<Server>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    id: Id,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Fail> {
    let body = all_of(&server, body).await;
    let app = server.at(first_part(uri.path()));
    let Ok(Path(path)) = id else { return Err(nothing().await) };
    let token = path.get("token").map(String::as_str).unwrap_or_default();
    let request = log::Request::for_app(HOOK, "hook", Some(&app));
    within(request, hooks::take_in(&app, token, body, auth::address(&app, &headers, peer.ip()))).await?;
    // What Slack says.
    Ok(([(header::CONTENT_TYPE, "text/plain"), (header::CACHE_CONTROL, "no-store")], "ok").into_response())
}

pub fn broke_off() -> ApiError {
    invalid("The request broke off.")
}

/// The next bytes of a body. `None`: that was all of it.
pub async fn frame(body: &mut Body) -> Result<Option<Bytes>, ApiError> {
    while let Some(frame) = poll_fn(|cx| Pin::new(&mut *body).poll_frame(cx)).await {
        // The other kind of frame is a header at the end.
        if let Ok(data) = frame.map_err(|_| broke_off())?.into_data() {
            return Ok(Some(data));
        }
    }
    Ok(None)
}

/// All of a body of JSON. It is read before any refusal: a client that is still sending when the connection closes does not see the
/// answer. And before the workspace is looked up: one can be deleted meanwhile, and nobody holds it open with half a request.
pub async fn all_of(server: &Server, body: Body) -> Result<Vec<u8>, ApiError> {
    log::apart(timeout(server.times.body, read(body))).await.unwrap_or_else(|_| Err(broke_off()))
}

async fn read(mut body: Body) -> Result<Vec<u8>, ApiError> {
    let (mut all, mut size) = (Vec::new(), 0);
    while let Some(data) = frame(&mut body).await? {
        size += data.len();
        if size <= MAX_BODY {
            all.extend_from_slice(&data);
        } else if size > MAX_WASTE {
            break;
        }
    }
    if size > MAX_BODY {
        return Err(ApiError::new(ErrorCode::TooLarge, "That is too much for one request."));
    }
    Ok(all)
}

fn input(headers: &HeaderMap, body: Result<Vec<u8>, ApiError>) -> Result<Value, ApiError> {
    let body = body?;
    // No form can send this type, so a form on another site cannot get past here.
    let kind = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).and_then(|v| v.split(';').next());
    if !kind.is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json")) {
        return Err(invalid("Send JSON, with Content-Type: application/json."));
    }
    if body.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(&body)
        .map_err(|e| invalid(format!("That is not JSON. It goes wrong at line {}, column {}.", e.line(), e.column())))
}

async fn openapi() -> impl IntoResponse {
    static DOCUMENT: LazyLock<String> = LazyLock::new(moot_api::openapi);
    ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store")], DOCUMENT.as_str())
}

/// Every route of the server, and those of a workspace under its address. The names in [`crate::OURS`] keep the two apart.
pub fn router(server: Server) -> Router {
    let mcp = |scope| {
        let admit = middleware::from_fn_with_state((server.clone(), scope), mcp::admit);
        any_service(mcp::service(server.clone(), scope)).layer(admit)
    };
    Router::new()
        .route("/healthz", get(async || "ok"))
        .route(
            "/healthz/full",
            get(async |State(server): State<Server>| {
                if server.health.writable() {
                    (StatusCode::OK, "ok")
                } else {
                    log::refused("unavailable", None);
                    (StatusCode::SERVICE_UNAVAILABLE, "not well")
                }
            }),
        )
        .route("/oidc/start", get(to_provider))
        .route("/oidc/callback", get(from_provider))
        .route("/api/v1/{op}", post(of_the_server))
        .route("/api/v1/openapi.json", any(nothing).get(openapi))
        .route("/{workspace}/api/v1/{op}", post(of_a_workspace))
        .route("/{workspace}/api/v1/events", get(events::stream))
        .route("/{workspace}/api/v1/files", post(files::upload))
        .route("/{workspace}/files/{id}/{name}", get(files::download))
        .route("/{workspace}/mcp", mcp(Scope::Workspace))
        .route("/mcp", mcp(Scope::Server))
        .route(HOOK, post(hook))
        // `{*rest}` is at least one character.
        .route("/api", any(nothing))
        .route("/api/", any(nothing))
        .route("/api/{*rest}", any(nothing))
        // Where files were before 0.7.0. Else a program that follows an old address gets the web page.
        .route("/files", any(nothing))
        .route("/files/", any(nothing))
        .route("/files/{*rest}", any(nothing))
        .route("/{workspace}/api", any(nothing))
        .route("/{workspace}/api/", any(nothing))
        .route("/{workspace}/api/{*rest}", any(nothing))
        .method_not_allowed_fallback(wrong_method)
        .with_state(server)
}

/// An incoming webhook.
const HOOK: &str = "/{workspace}/hooks/{token}";
/// What the log says instead of a path that has no route here: a page of the web app, or nothing.
const PAGE: &str = "/{*page}";

/// The routes as the log names them. A path can have a secret in it, or a name. A test holds them against the router.
pub const PATTERNS: [&str; 12] = [
    "/healthz",
    "/healthz/full",
    "/oidc/start",
    "/oidc/callback",
    "/api/v1/{op}",
    "/api/v1/openapi.json",
    "/{workspace}/api/v1/{op}",
    "/{workspace}/api/v1/events",
    "/{workspace}/api/v1/files",
    "/{workspace}/files/{id}/{name}",
    "/{workspace}/mcp",
    "/mcp",
];

/// Every request goes through here, also one for a file or a page: it gets its number, and its line in the log.
async fn each(req: Request, next: Next) -> Response {
    let at = req.extensions().get::<MatchedPath>().map(MatchedPath::as_str);
    let op = at.and_then(|at| PATTERNS.into_iter().chain([HOOK]).find(|one| *one == at)).unwrap_or(PAGE);
    let via = match op {
        HOOK => "hook",
        op if op.ends_with("/mcp") => "mcp",
        _ => via(auth::how(req.headers())),
    };
    let work = async {
        let res = next.run(req).await;
        let status = res.status();
        // Mostly it has said more by now, and that counts.
        if (status.is_client_error() || status.is_server_error())
            && log::refused(word(status), None)
            && status.as_u16() >= 500
        {
            log::failed(ErrorCode::Internal, "an answer without a cause".into());
        }
        res
    };
    let (mut res, number) = log::whole(op, via, work).await;
    if let Ok(number) = HeaderValue::from_str(&number.to_string()) {
        res.headers_mut().insert("x-request-id", number);
    }
    res.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    res.headers_mut().insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    res
}

/// The code for what a library refused, which knows none of ours.
fn word(status: StatusCode) -> &'static str {
    match status.as_u16() {
        400 => "invalid",
        401 => "unauthorized",
        403 => "forbidden",
        404 => "not_found",
        405 => "no_operation",
        413 => "too_large",
        500 => "internal",
        503 => "unavailable",
        _ => "other",
    }
}

async fn command_links(server: &Server) {
    let mut stopping = false;
    loop {
        if let Err(e) = store::log_links(&server.accounts).await {
            drop(ApiError::from(e));
        }
        if stopping {
            return;
        }
        tokio::select! {
            () = server.stopped() => stopping = true,
            () = sleep(Duration::from_secs(60)) => {},
        }
    }
}

async fn keep_clean(server: &Server) {
    loop {
        sleep(server.times.clean_up).await;
        clean_up(server).await;
    }
}

/// What could not be removed now is still there the next time.
async fn clean_up(server: &Server) {
    within(log::Request::behind("clean_up", None), all_old(server)).await;
}

async fn all_old(server: &Server) {
    let began = std::time::Instant::now();
    let now = server.clock.now();
    let mut cleaned = event::server::cleaned { sessions: 0, events: 0, files: 0, bytes: 0, ms: 0.0 };
    match server.accounts.write(move |tx, _| store::clean_up_accounts(tx, now)).await {
        Ok(sessions) => cleaned.sessions = sessions,
        Err(e) => event::server::not_cleaned { what: "accounts", workspace: None, cause: (&e).into() }.log(),
    }
    server.end_deleted().await;
    push::end_old(server).await;
    for app in server.workspaces() {
        let done = match app.store.write(move |tx, out| store::clean_up(tx, out, now)).await {
            Ok((events, loose)) => {
                cleaned.events += events;
                app.files.clean_up(&app.store, now, loose).await
            }
            Err(e) => Err(e),
        };
        match done {
            Ok((files, bytes)) => {
                cleaned.files += files;
                cleaned.bytes += bytes;
            }
            Err(e) => {
                event::server::not_cleaned { what: "workspace", workspace: Some(app.id), cause: (&e).into() }.log()
            }
        }
    }
    cleaned.ms = log::ms(began);
    cleaned.log();
}

/// A connection that fails when its client takes nothing of an answer for a while. Else one person who asks for files and never
/// reads them takes all the files that the server may have open.
struct Taken<T> {
    io: T,
    most: Duration,
    /// Since the client stopped taking.
    stuck: Option<Pin<Box<Sleep>>>,
}

impl<T> Taken<T> {
    fn or_too_slow<R>(&mut self, cx: &mut Context, sent: Poll<io::Result<R>>) -> Poll<io::Result<R>> {
        if sent.is_ready() {
            self.stuck = None;
            return sent;
        }
        let most = self.most;
        let stuck = self.stuck.get_or_insert_with(|| Box::pin(sleep(most)));
        stuck.as_mut().poll(cx).map(|()| Err(io::ErrorKind::TimedOut.into()))
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Taken<T> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context, buf: &mut ReadBuf) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Taken<T> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context, buf: &[u8]) -> Poll<io::Result<usize>> {
        let sent = Pin::new(&mut self.io).poll_write(cx, buf);
        self.or_too_slow(cx, sent)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context,
        bufs: &[io::IoSlice],
    ) -> Poll<io::Result<usize>> {
        let sent = Pin::new(&mut self.io).poll_write_vectored(cx, bufs);
        self.or_too_slow(cx, sent)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

/// Answers until `stop` ends. Then it takes nothing new, closes the streams with 1001 and lets open requests finish.
/// Not `axum::serve`, which waits for ever for the headers of a request.
pub async fn serve<L: Listener<Addr = SocketAddr>>(
    mut listener: L,
    server: Server,
    router: Router,
    stop: impl Future<Output = ()> + Send + 'static,
) {
    let service = TowerToHyperService::new(router.layer(middleware::from_fn(each)));
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new()).header_read_timeout(server.times.head);
    let mut open = JoinSet::new();
    // A test of old data only has to move its clock and start again.
    if server.clock.is_stopped() {
        clean_up(&server).await;
    }
    let links = server.clone();
    open.spawn(async move {
        crate::supervise("links", || within(log::Request::behind("links", None), command_links(&links))).await
    });
    let cleaner = server.clone();
    open.spawn(async move {
        tokio::select! {
            () = cleaner.stopped() => {},
            () = crate::supervise("clean_up", || keep_clean(&cleaner)) => {},
            () = crate::supervise("hour", || crate::hour::run(&cleaner)) => {},
            () = crate::supervise("health", || crate::health::watch(&cleaner)) => {},
        }
    });
    let port = listener.local_addr().ok().map(|at| {
        let _ = server.health.external.set(!at.ip().is_loopback());
        at.port()
    });
    let _ = server.sites.set(passkeys::sites(server.url.as_deref(), port));
    // They say where people open moot.
    within(log::Request::behind("start", None), server.senders.start_all(&server)).await;
    let mut stop = pin!(stop);
    loop {
        let (io, peer) = tokio::select! {
            accepted = listener.accept() => accepted,
            Some(_) = open.join_next() => continue,
            () = &mut stop => break,
        };
        let service = service.clone();
        let service = service_fn(move |mut req: hyper::Request<_>| {
            req.extensions_mut().insert(ConnectInfo(peer));
            service.call(req)
        });
        let io = Taken { io, most: server.times.answer, stuck: None };
        let connection = http.serve_connection(TokioIo::new(io), service).with_upgrades();
        let server = server.clone();
        open.spawn(async move {
            let _count = crate::metrics::connected();
            let mut connection = pin!(connection);
            // It fails when the client breaks off or takes too long, which nobody has to know.
            tokio::select! {
                _ = connection.as_mut() => {}
                () = server.stopped() => {
                    connection.as_mut().graceful_shutdown();
                    let _ = connection.await;
                }
            }
        });
    }
    drop(listener);
    server.stopping.send_replace(true);
    let finished = async {
        while open.join_next().await.is_some() {}
        server.senders.finished().await;
        // A connection that became a stream is no longer one of them.
        while server.workspaces().iter().any(|app| !app.streams.is_empty()) {
            sleep(Duration::from_millis(10)).await;
        }
    };
    // Somebody who never finishes a request, or never answers the close of a stream, does not hold up the stop.
    if timeout(server.times.stop, finished).await.is_err() {
        let streams = server.workspaces().iter().map(|app| app.streams.count() as i64).sum();
        let (connections, streams) = (Some(open.len() as i64), Some(streams));
        event::server::cut_off { what: "clients", connections, streams }.log();
    }
}
