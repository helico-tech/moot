//! What every answer has in common.

use axum::http::Method;

use crate::server::{TestServer, nothing};

#[tokio::test]
async fn healthz() {
    let s = TestServer::start().await;
    let nobody = s.nobody();
    let res = nobody.raw(nobody.request(Method::GET, "/healthz")).await;
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["x-content-type-options"], "nosniff");
    assert_eq!(res.headers()["referrer-policy"], "same-origin");
    assert_eq!(res.text().await.unwrap(), "ok");
}

#[tokio::test]
async fn a_wrong_address_under_api_is_a_404_as_json() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let e = ada.fails("no.such", nothing()).await;
    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (404, "not_found", "There is nothing here."));

    let wrong = [
        (Method::POST, "/api/v1/events"),
        (Method::GET, "/api/nothing"),
        (Method::GET, "/api/v2/x/y"),
        (Method::GET, "/api/"),
        (Method::POST, "/api"),
    ];
    for (method, path) in wrong {
        let res = ada.raw(ada.request(method, path)).await;
        assert_eq!(res.status(), 404, "{path}");
        assert_eq!(res.headers()["cache-control"], "no-store");
        assert_eq!(res.headers()["content-type"], "application/json");
    }
}

#[tokio::test]
async fn the_stream_without_a_websocket_is_invalid() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let res = ada.raw(ada.request(Method::GET, "/api/v1/events")).await;
    assert_eq!(res.status(), 400);
    assert!(res.text().await.unwrap().contains(r#""code":"invalid""#));
}
