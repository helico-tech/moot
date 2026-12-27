//! The router: every address of the server but the web app's files, which the binary adds.

use std::collections::HashMap;
use std::convert::Infallible;
use std::future::poll_fn;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::LazyLock;
use std::time::Duration;

use axum::body::{Body, HttpBody};
use axum::extract::rejection::PathRejection;
use axum::extract::rejection::QueryRejection;
use axum::extract::{ConnectInfo, FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, any_service, get, post};
use axum::serve::Listener;
use axum::{Json, Router, middleware};
use hyper::server::conn::http1;
use hyper::service::{Service, service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use moot_api::{ApiError, ErrorBody, ErrorCode};
use serde_json::{Value, json};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

use crate::auth::{Asks, Browser};
use crate::ops::{self, Cx, Place, invalid};
use crate::{App, Server, auth, events, hooks, log, mcp, passkeys, provider, store};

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
        (status, [(header::CACHE_CONTROL, "no-store")], wait, Json(ErrorBody { error: self.0 })).into_response()
    }
}

async fn nothing() -> Fail {
    Fail(auth::nothing_here())
}

/// The workspace that a path starts with. For an address that nobody has it is one that nobody is in, so whatever is asked
/// there gets the answer of a workspace that one is not in.
pub struct At(pub App);

impl FromRequestParts<Server> for At {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, server: &Server) -> Result<Self, Infallible> {
        // As it stands there: an address has no letter that a browser would write in another way.
        Ok(Self(server.at(parts.uri.path().split('/').nth(1).unwrap_or_default())))
    }
}

/// `POST /api/v1/<noun>.<verb>`: the operations of the server.
async fn of_the_server(
    State(server): State<Server>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    id: Id,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Fail> {
    operation(Place::Server(server), peer, id, headers, body).await
}

/// `POST /<workspace>/api/v1/<noun>.<verb>`: those of a workspace.
async fn of_a_workspace(
    At(app): At,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    id: Id,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Fail> {
    operation(Place::Workspace(app), peer, id, headers, body).await
}

/// What stands in the path, by its name in the route.
type Id = Result<Path<HashMap<String, String>>, PathRejection>;

async fn operation(place: Place, peer: SocketAddr, id: Id, headers: HeaderMap, body: Body) -> Result<Response, Fail> {
    let (shared, app) = place.parts();
    // Before any refusal: a client that is still sending when the connection closes does not see the answer.
    let body = timeout(shared.times.body, read(body)).await.unwrap_or_else(|_| Err(broke_off()));
    let row = id.ok().and_then(|Path(path)| ops::find(path.get("op")?));
    let Some(row) = row else { return Err(nothing().await) };
    let cx = Cx {
        asks: auth::identify(shared, app, &headers).await?,
        address: auth::address(shared, &headers, peer.ip()),
        browser: Browser::of(shared, &headers),
    };
    let mut res = match ops::call(&place, &cx, row, input(&headers, body)).await {
        Ok(output) => ([(header::CACHE_CONTROL, "no-store")], Json(output)).into_response(),
        Err(e) => Fail(e).into_response(),
    };
    set_cookies(&mut res, cx.browser);
    Ok(res)
}

fn set_cookies(res: &mut Response, browser: Browser) {
    for cookie in browser.cookies() {
        res.headers_mut().append(header::SET_COOKIE, cookie);
    }
}

/// `GET /oidc/start`: on to the login provider.
async fn to_provider(
    State(server): State<Server>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    query: Said,
) -> Result<Response, Fail> {
    let cx = visitor(&server, peer, &headers).await?;
    let to = provider::go(&server, &cx, &said(query)).await;
    Ok(redirect(cx, &to))
}

/// `GET /oidc/callback`: back from it.
async fn from_provider(
    State(server): State<Server>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    query: Said,
) -> Result<Response, Fail> {
    let cx = visitor(&server, peer, &headers).await?;
    let to = provider::come_back(&server, &cx, said(query)).await;
    Ok(redirect(cx, &to))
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
    set_cookies(&mut res, cx.browser);
    res
}

/// `POST /<workspace>/hooks/{token}`: an incoming webhook. Whoever has the token may post.
async fn hook(
    At(app): At,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    id: Id,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Fail> {
    let body = timeout(app.times.body, read(body)).await.unwrap_or_else(|_| Err(broke_off()));
    let Ok(Path(path)) = id else { return Err(nothing().await) };
    let token = path.get("token").map(String::as_str).unwrap_or_default();
    hooks::take_in(&app, token, body, auth::address(&app, &headers, peer.ip())).await?;
    // What Slack says.
    Ok(([(header::CONTENT_TYPE, "text/plain"), (header::CACHE_CONTROL, "no-store")], "ok").into_response())
}

fn broke_off() -> ApiError {
    invalid("The request broke off.")
}

async fn read(body: Body) -> Result<Vec<u8>, ApiError> {
    let mut body = pin!(body);
    let (mut all, mut size) = (Vec::new(), 0);
    while let Some(frame) = poll_fn(|cx| body.as_mut().poll_frame(cx)).await {
        let frame = frame.map_err(|_| broke_off())?;
        let Some(data) = frame.data_ref() else { continue };
        size += data.len();
        if size <= MAX_BODY {
            all.extend_from_slice(data);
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
    serde_json::from_slice(&body).map_err(|e| invalid(format!("That is not JSON: {e}.")))
}

async fn openapi() -> impl IntoResponse {
    static DOCUMENT: LazyLock<String> = LazyLock::new(moot_api::openapi);
    ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store")], DOCUMENT.as_str())
}

/// Every route of the server, and those of a workspace under its address. The names in [`crate::OURS`] keep the two apart.
pub fn router(server: Server) -> Router {
    let mcp =
        any_service(mcp::service(server.clone())).layer(middleware::from_fn_with_state(server.clone(), mcp::admit));
    Router::new()
        .route("/healthz", get(async || "ok"))
        .route("/oidc/start", get(to_provider))
        .route("/oidc/callback", get(from_provider))
        .route("/api/v1/{op}", post(of_the_server))
        .route("/api/v1/openapi.json", get(openapi))
        .route("/{workspace}/api/v1/{op}", post(of_a_workspace))
        .route("/{workspace}/api/v1/events", get(events::stream))
        .route("/{workspace}/mcp", mcp)
        .route("/{workspace}/hooks/{token}", post(hook))
        // `{*rest}` is at least one character.
        .route("/api", any(nothing))
        .route("/api/", any(nothing))
        .route("/api/{*rest}", any(nothing))
        .route("/{workspace}/api", any(nothing))
        .route("/{workspace}/api/", any(nothing))
        .route("/{workspace}/api/{*rest}", any(nothing))
        .method_not_allowed_fallback(nothing)
        .with_state(server)
}

/// Every answer has these, also a file and a page.
async fn headers(mut res: Response) -> Response {
    res.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    res.headers_mut().insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    res
}

async fn keep_clean(server: &Server) {
    loop {
        sleep(server.times.clean_up).await;
        clean_up(server).await;
    }
}

/// What could not be removed now is still there the next time.
async fn clean_up(server: &Server) {
    let now = server.clock.now();
    if let Err(e) = server.accounts.write(move |tx, _| store::clean_up_accounts(tx, now)).await {
        log(format_args!("The clean-up failed: {e}"));
    }
    for app in server.workspaces() {
        if let Err(e) = app.store.write(move |tx, _| store::clean_up(tx, now)).await {
            log(format_args!("The clean-up of /{} failed: {e}", app.address));
        }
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
    let service = TowerToHyperService::new(router.layer(middleware::map_response(headers)));
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new()).header_read_timeout(server.times.head);
    let mut open = JoinSet::new();
    // A test of old data only has to move its clock and start again.
    if server.clock.is_stopped() {
        clean_up(&server).await;
    }
    let cleaner = server.clone();
    open.spawn(async move {
        tokio::select! { () = cleaner.stopped() => {}, () = keep_clean(&cleaner) => {} }
    });
    server.senders.start_all(&server).await;
    let port = listener.local_addr().ok().map(|at| at.port());
    let _ = server.sites.set(passkeys::sites(server.url.as_deref(), port));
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
        let connection = http.serve_connection(TokioIo::new(io), service).with_upgrades();
        let server = server.clone();
        open.spawn(async move {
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
    let _ = timeout(server.times.stop, finished).await;
}
