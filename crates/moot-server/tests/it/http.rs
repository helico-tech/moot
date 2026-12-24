//! What every answer has in common.

use axum::http::{HeaderMap, Method};
use serde_json::{Value, json};

use crate::server::{Client, TestServer, nothing};

const INFO: &str = "/api/v1/server.info";

/// Posts this body as it is: the status, the headers and the answer.
async fn post(client: &Client, path: &str, kind: &str, body: String) -> (u16, HeaderMap, Value) {
    let mut request = client.request(Method::POST, path).body(body);
    if !kind.is_empty() {
        request = request.header("content-type", kind);
    }
    let res = client.raw(request).await;
    (res.status().into(), res.headers().clone(), res.json().await.unwrap())
}

#[tokio::test]
async fn an_operation_takes_a_json_object() {
    let s = TestServer::start().await;
    let nobody = s.nobody();
    let json = "application/json";
    // The most that fits. Unknown fields that are null are left out, like all others.
    let longest = format!("{{{}}}", " ".repeat(256 * 1024 - 2));
    for (kind, body) in [
        (json, ""),
        (json, "{}"),
        ("Application/JSON; charset=utf-8", " {\n} "),
        (json, r#"{"nothing": null}"#),
        (json, &longest),
    ] {
        let (status, headers, answer) = post(&nobody, INFO, kind, body.into()).await;
        assert_eq!((status, &answer["name"]), (200, &json!("Test")), "{kind}, {} bytes", body.len());
        assert_eq!(headers["content-type"], json);
        assert_eq!(headers["cache-control"], "no-store");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["referrer-policy"], "same-origin");
    }

    let not_json = "Send JSON, with Content-Type: application/json.";
    for (kind, body, status, code, message) in [
        (json, r#"{"nmae": "x"}"#, 400, "invalid", "Check the input: unknown field `nmae`, there are no fields."),
        (json, "[]", 400, "invalid", "Send a JSON object."),
        (json, "null", 400, "invalid", "Send a JSON object."),
        (json, "{", 400, "invalid", "That is not JSON: EOF while parsing an object at line 1 column 1."),
        (json, &format!("{longest} "), 413, "too_large", "That is too much for one request."),
        ("", "{}", 400, "invalid", not_json),
        ("text/plain", "{}", 400, "invalid", not_json),
        ("application/x-www-form-urlencoded", "", 400, "invalid", not_json),
        ("application/jsonp", "{}", 400, "invalid", not_json),
    ] {
        let (got, headers, answer) = post(&nobody, INFO, kind, body.into()).await;
        let error = json!({"error": {"code": code, "message": message, "field": null, "retry_after": null}});
        assert_eq!((got, answer), (status, error), "{kind}, {} bytes", body.len());
        assert_eq!(headers["cache-control"], "no-store");
    }
}

/// Also for an operation that everyone may call: another site could else find out what runs here.
#[tokio::test]
async fn a_call_with_a_cookie_must_come_from_our_own_pages() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let e = ada.clone().without("sec-fetch-site").fails("server.info", nothing()).await;
    assert_eq!((e.status, e.code.as_str()), (403, "forbidden"));
    let token = ada.with_token().await;
    token.with("origin", "https://elsewhere.example").call("server.info", nothing()).await;
}

#[tokio::test]
async fn openapi_is_served() {
    let s = TestServer::start().await;
    let nobody = s.nobody();
    let res = nobody.raw(nobody.request(Method::GET, "/api/v1/openapi.json")).await;
    assert_eq!((res.status().as_u16(), &res.headers()["content-type"]), (200, &"application/json".parse().unwrap()));
    assert_eq!(res.text().await.unwrap(), moot_api::openapi());
}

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
        (Method::GET, INFO),
        (Method::OPTIONS, INFO),
        (Method::POST, "/api/v1/server.info/"),
        (Method::POST, "/api/v1/server%2Einfo%ff"),
        (Method::POST, "/api/v1/openapi.json"),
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
