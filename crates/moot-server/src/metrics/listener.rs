//! The metrics port has neither the router nor any of the middleware of the chat.

use std::convert::Infallible;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::serve::Listener;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::task::JoinSet;
use tokio::time::timeout;

use super::Metrics;
use crate::Server;
use crate::log::{Own, event};

impl Metrics {
    pub async fn serve(&'static self, mut listener: impl Listener<Addr = SocketAddr>, server: Server) {
        let local = listener.local_addr().ok().map(|addr| addr.ip().to_canonical());
        if local.is_some_and(crate::hooks::is_open) {
            let what =
                Own::from("Anyone who can reach the metrics port can read it. Use a private address for metrics.");
            event::server::setting { what }.log();
        }
        let local_only = local.is_none_or(|ip| ip.is_loopback());
        let mut http = http1::Builder::new();
        http.timer(TokioTimer::new()).header_read_timeout(server.times.head).keep_alive(false);
        let most = server.times.head + server.times.answer;
        let mut open = JoinSet::new();
        loop {
            let (io, peer) = tokio::select! {
                biased;
                () = server.stopped() => return,
                Some(_) = open.join_next() => continue,
                accepted = listener.accept() => accepted,
            };
            if open.len() >= 8 {
                continue;
            }
            // A wildcard listener also accepts requests over loopback.
            let check_host = local_only || peer.ip().to_canonical().is_loopback();
            let state = server.clone();
            let read = service_fn(move |req| {
                let server = state.clone();
                async move {
                    let response = if check_host && !allowed(req.headers()) {
                        StatusCode::FORBIDDEN.into_response()
                    } else if req.uri().path() != "/metrics" {
                        StatusCode::NOT_FOUND.into_response()
                    } else if req.method() != Method::GET {
                        (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "GET")]).into_response()
                    } else {
                        self.answer(server).await
                    };
                    Ok::<_, Infallible>(response)
                }
            });
            let connection = http.serve_connection(TokioIo::new(io), read);
            open.spawn(timeout(most, connection));
        }
    }

    async fn answer(&'static self, server: Server) -> Response {
        // Reading the process files can wait on the OS, not on a thread that answers the chat.
        match tokio::task::spawn_blocking(move || self.page(&server)).await {
            Ok(text) => (
                [
                    (header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8"),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                text,
            )
                .into_response(),
            Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
}

/// One Host, and no name that a web page could point back at this machine.
fn allowed(headers: &HeaderMap) -> bool {
    let mut hosts = headers.get_all(header::HOST).iter();
    let Some(host) = hosts.next().and_then(|h| h.to_str().ok()) else { return false };
    if hosts.next().is_some() {
        return false;
    }
    let host = match host.rsplit_once(':') {
        Some((host, port))
            if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok() =>
        {
            host
        }
        _ => host,
    };
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<Ipv4Addr>().is_ok()
        || host.strip_prefix('[').and_then(|s| s.strip_suffix(']')).is_some_and(|s| s.parse::<Ipv6Addr>().is_ok())
}
