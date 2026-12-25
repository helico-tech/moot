//! The router: every address of the server but the web app's files, which the binary adds.

use std::future::poll_fn;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::LazyLock;
use std::time::Duration;

use axum::body::{Body, HttpBody};
use axum::extract::rejection::PathRejection;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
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

use crate::auth::Browser;
use crate::ops::{self, Cx, invalid};
use crate::{App, auth, events, log, mcp, store};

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
    Fail(ApiError::new(ErrorCode::NotFound, "There is nothing here."))
}

/// `POST /api/v1/<noun>.<verb>`: every operation of the table.
async fn operation(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    id: Result<Path<String>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Fail> {
    // Before any refusal: a client that is still sending when the connection closes does not see the answer.
    let body = timeout(app.times.body, read(body)).await.unwrap_or_else(|_| Err(broke_off()));
    let Some(row) = id.ok().and_then(|Path(id)| ops::find(&id)) else { return Err(nothing().await) };
    let cx = Cx {
        caller: auth::identify(&app, &headers).await?,
        address: auth::address(&app, &headers, peer.ip()),
        browser: Browser::of(&app, &headers),
    };
    let mut res = match ops::call(&app, &cx, row, input(&headers, body)).await {
        Ok(output) => ([(header::CACHE_CONTROL, "no-store")], Json(output)).into_response(),
        Err(e) => Fail(e).into_response(),
    };
    if let Some(cookie) = cx.browser.cookie() {
        res.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    Ok(res)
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

pub fn router(app: App) -> Router {
    let mcp = any_service(mcp::service(app.clone())).layer(middleware::from_fn_with_state(app.clone(), mcp::admit));
    Router::new()
        .route("/healthz", get(async || "ok"))
        .route("/mcp", mcp)
        .route("/api/v1/{op}", post(operation))
        .route("/api/v1/events", get(events::stream))
        .route("/api/v1/openapi.json", get(openapi))
        // `{*rest}` is at least one character.
        .route("/api", any(nothing))
        .route("/api/", any(nothing))
        .route("/api/{*rest}", any(nothing))
        .method_not_allowed_fallback(nothing)
        .with_state(app)
}

/// Every answer has these, also a file and a page.
async fn headers(mut res: Response) -> Response {
    res.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    res.headers_mut().insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    res
}

async fn keep_clean(app: &App) {
    loop {
        sleep(app.times.clean_up).await;
        clean_up(app).await;
    }
}

/// What could not be removed now is still there the next time.
async fn clean_up(app: &App) {
    let now = app.clock.now();
    if let Err(e) = app.store.write(move |tx, _| store::clean_up(tx, now)).await {
        log(format_args!("The clean-up failed: {e}"));
    }
}

/// Answers until `stop` ends. Then it takes nothing new, closes the streams with 1001 and lets open requests finish.
/// Not `axum::serve`, which waits for ever for the headers of a request.
pub async fn serve<L: Listener<Addr = SocketAddr>>(
    mut listener: L,
    app: App,
    router: Router,
    stop: impl Future<Output = ()> + Send + 'static,
) {
    let service = TowerToHyperService::new(router.layer(middleware::map_response(headers)));
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new()).header_read_timeout(app.times.head);
    let mut open = JoinSet::new();
    // A test of old data only has to move its clock and start again.
    if app.clock.is_stopped() {
        clean_up(&app).await;
    }
    let cleaner = app.clone();
    open.spawn(async move {
        tokio::select! { () = cleaner.stopped() => {}, () = keep_clean(&cleaner) => {} }
    });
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
        let app = app.clone();
        open.spawn(async move {
            let mut connection = pin!(connection);
            // It fails when the client breaks off or takes too long, which nobody has to know.
            tokio::select! {
                _ = connection.as_mut() => {}
                () = app.stopped() => {
                    connection.as_mut().graceful_shutdown();
                    let _ = connection.await;
                }
            }
        });
    }
    drop(listener);
    app.stopping.send_replace(true);
    let finished = async {
        while open.join_next().await.is_some() {}
        // A connection that became a stream is no longer one of them.
        while !app.streams.is_empty() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    // Somebody who never finishes a request, or never answers the close of a stream, does not hold up the stop.
    let _ = timeout(app.times.stop, finished).await;
}
