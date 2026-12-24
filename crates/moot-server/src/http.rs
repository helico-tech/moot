//! The router: every address of the server but the web app's files, which the binary adds.

use std::fmt::Debug;
use std::future::poll_fn;
use std::io;
use std::pin::pin;
use std::sync::LazyLock;
use std::time::Duration;

use axum::body::{Body, HttpBody};
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, any_service, get, post};
use axum::serve::Listener;
use axum::{Json, Router, middleware};
use moot_api::{ApiError, ErrorBody, ErrorCode};
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::ops::{self, Cx, invalid};
use crate::{App, auth, events, mcp};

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
        (status, [(header::CACHE_CONTROL, "no-store")], Json(ErrorBody { error: self.0 })).into_response()
    }
}

async fn nothing() -> Fail {
    Fail(ApiError::new(ErrorCode::NotFound, "There is nothing here."))
}

/// `POST /api/v1/<noun>.<verb>`: every operation of the table.
async fn operation(
    State(app): State<App>,
    id: Result<Path<String>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Fail> {
    // Before any refusal: a client that is still sending when the connection closes does not see the answer.
    let body = read(body).await;
    let Some(row) = id.ok().and_then(|Path(id)| ops::find(&id)) else { return Err(nothing().await) };
    let cx = Cx { caller: auth::identify(&app, &headers).await? };
    let output = ops::call(&app, &cx, row, input(&headers, body)).await?;
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(output)).into_response())
}

async fn read(body: Body) -> Result<Vec<u8>, ApiError> {
    let mut body = pin!(body);
    let (mut all, mut size) = (Vec::new(), 0);
    while let Some(frame) = poll_fn(|cx| body.as_mut().poll_frame(cx)).await {
        let frame = frame.map_err(|_| invalid("The request broke off."))?;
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

/// Answers until `stop` ends. Then it takes nothing new, closes the streams with 1001 and lets open requests finish.
pub async fn serve<L: Listener<Addr: Debug>>(
    listener: L,
    app: App,
    router: Router,
    stop: impl Future<Output = ()> + Send + 'static,
) -> io::Result<()> {
    let stopping = app.clone();
    let server =
        axum::serve(listener, router.layer(middleware::map_response(headers))).with_graceful_shutdown(async move {
            stop.await;
            stopping.stopping.send_replace(true);
        });
    let patience = app.times.stop;
    let mut finished = pin!(async {
        server.await?;
        // axum does not wait for the streams.
        while !app.streams.is_empty() {
            sleep(Duration::from_millis(10)).await;
        }
        Ok(())
    });
    tokio::select! {
        done = &mut finished => return done,
        () = app.stopped() => {}
    }
    // Somebody who never finishes a request, or never answers the close of a stream, does not hold up the stop.
    tokio::time::timeout(patience, finished).await.unwrap_or(Ok(()))
}
