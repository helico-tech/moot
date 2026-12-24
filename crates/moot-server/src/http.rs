//! The router: every address of the server but the web app's files, which the binary adds.

use std::fmt::Debug;
use std::io;
use std::pin::pin;
use std::time::Duration;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::serve::Listener;
use axum::{Json, Router, middleware};
use moot_api::{ApiError, ErrorBody, ErrorCode};
use tokio::time::sleep;

use crate::{App, events};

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

pub fn router(app: App) -> Router {
    let nothing = async || Fail(ApiError::new(ErrorCode::NotFound, "There is nothing here."));
    Router::new()
        .route("/healthz", get(async || "ok"))
        .route("/api/v1/events", get(events::stream))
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
