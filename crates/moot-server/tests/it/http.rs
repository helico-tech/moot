//! What every answer has in common.

use std::time::Duration;

use axum::http::{HeaderMap, Method};
use moot_server::VERSION;
use moot_server::events::Times;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::server::{Client, Options, TestServer, nothing};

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
        assert_eq!((status, &answer["needs_setup"]), (200, &json!(false)), "{kind}, {} bytes", body.len());
        assert_eq!(headers["content-type"], json);
        assert_eq!(headers["cache-control"], "no-store");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["referrer-policy"], "same-origin");
    }

    let not_json = "Send JSON, with Content-Type: application/json.";
    let unknown = format!("This moot ({VERSION}) does not know nmae. server.info takes no input.");
    let unknown = unknown.as_str();
    for (kind, body, status, code, message) in [
        (json, r#"{"nmae": "x"}"#, 400, "invalid", unknown),
        (json, "[]", 400, "invalid", "Send a JSON object."),
        (json, "null", 400, "invalid", "Send a JSON object."),
        (json, "{", 400, "invalid", "That is not JSON. It goes wrong at line 1, column 1."),
        (json, &format!("{longest} "), 413, "too_large", "That is too much for one request."),
        ("", "{}", 400, "invalid", not_json),
        ("text/plain", "{}", 400, "invalid", not_json),
        ("application/x-www-form-urlencoded", "", 400, "invalid", not_json),
        ("application/jsonp", "{}", 400, "invalid", not_json),
    ] {
        let (got, headers, answer) = post(&nobody, INFO, kind, body.into()).await;
        let field = (message == unknown).then_some("nmae");
        let error = json!({"error": {
            "code": code, "message": message, "field": field, "retry_after": null,
            "open_url": null, "question": null, "expires_at": null, "prove": null, "about": null,
            "request": headers["x-request-id"].to_str().unwrap(),
        }});
        assert_eq!((got, answer), (status, error), "{kind}, {} bytes", body.len());
        assert_eq!(headers["cache-control"], "no-store");
    }
}

/// Also for an operation that everyone may call: another site could else find out what runs here.
#[tokio::test]
async fn a_call_with_a_cookie_must_come_from_our_own_pages() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    for (i, (client, ours)) in crate::events::from_sites(&ada).await.into_iter().enumerate() {
        println!("case {i}"); // shown when the call below fails
        if ours {
            client.call("server.info", nothing()).await;
        } else {
            for op in ["server.info", "auth.logout", "client.boot"] {
                let e = client.fails(op, nothing()).await;
                let other = "This request came from another site.";
                assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", other));
            }
        }
    }
    ada.call("client.boot", nothing()).await;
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
    let text = format!("This moot ({VERSION}) has no no.such. It may be older than your program.");
    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (404, "no_operation", text.as_str()));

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
        (Method::GET, "/api/v1/events"),
        // A workspace has the same, whether it is there or not.
        (Method::POST, "/test/api/v1/events"),
        (Method::GET, "/test/api"),
        (Method::GET, "/test/api/"),
        (Method::GET, "/test/api/nothing"),
        (Method::GET, "/test/api/v1/client.boot"),
        (Method::GET, "/test/api/v1/openapi.json"),
        (Method::GET, "/nowhere/api/nothing"),
        (Method::POST, "/nowhere/api/v1/no.such"),
    ];
    for (method, path) in wrong {
        let res = ada.raw(ada.request(method, path)).await;
        assert_eq!(res.status(), 404, "{path}");
        assert_eq!(res.headers()["cache-control"], "no-store");
        assert_eq!(res.headers()["content-type"], "application/json");
    }
}

/// contract.md, section 1, "Requests and answers".
#[tokio::test]
async fn an_operation_that_is_not_there_says_so() {
    let s = TestServer::start().await;
    let (ada, nobody, cara) = (s.member("ada").await, s.nobody(), s.outside("cara", false).await);
    let version = format!("This is moot {VERSION}.");
    let post = |id: &str| format!("Call {id} with POST. {version}");
    let none = |id: &str| format!("This moot ({VERSION}) has no {id}. It may be older than your program.");
    let of_a_workspace = format!("client.boot belongs to a workspace: POST /<workspace>/api/v1/client.boot. {version}");
    let nowhere = "There is nothing here.".to_string();
    let long = format!("a.{}", "b".repeat(70));
    let (get, by_post) = (Method::GET, Method::POST);
    let info = nobody.raw(nobody.request(Method::POST, "/api/v1/server%2Einfo").json(&json!({}))).await;
    assert_eq!(info.status(), 200);
    for (method, path, code, message) in [
        (&get, INFO, "no_operation", post("server.info")),
        (&Method::PUT, INFO, "no_operation", post("server.info")),
        (&get, "/test/api/v1/message.list", "no_operation", post("message.list")),
        (&get, "/nowhere/api/v1/message.list", "no_operation", post("message.list")),
        (&get, "/api/v1/client.boot", "no_operation", of_a_workspace),
        (&get, "/api/v1/message.sned", "no_operation", none("message.sned")),
        (&by_post, "/api/v1/message.sned", "no_operation", none("message.sned")),
        (&by_post, "/test/api/v1/message.sned", "no_operation", none("message.sned")),
        (&by_post, "/test/api/v1/message%2Esned", "no_operation", none("message.sned")),
        (&by_post, "/test/api/v1/message%252Esned", "not_found", nowhere.clone()),
        (&by_post, "/test/api/v1/message%2Esned%ff", "not_found", nowhere.clone()),
        (&by_post, "/nowhere/api/v1/message.sned", "no_operation", none("message.sned")),
        // Whatever does not look like one is an address with nothing at it, and is not said again.
        (&by_post, "/api/v1/openapi.json", "not_found", nowhere.clone()),
        (&by_post, "/test/api/v1/openapi.json", "not_found", nowhere.clone()),
        (&get, "/nowhere/api/v1/openapi.json", "not_found", nowhere.clone()),
        (&by_post, "/test/api/v1/events", "not_found", nowhere.clone()),
        (&by_post, "/test/api/v1/%3Cb%3E.x", "not_found", nowhere.clone()),
        (&by_post, &format!("/test/api/v1/{long}"), "not_found", nowhere.clone()),
    ] {
        // Whoever asks: it is about the address, and nobody learns more from it.
        for client in [&ada, &nobody, &cara] {
            let res = client.raw(client.request(method.clone(), path).json(&json!({}))).await;
            assert_eq!(res.status(), 404, "{method} {path}");
            let error = res.json::<Value>().await.unwrap()["error"].take();
            assert_eq!((&error["code"], &error["message"]), (&json!(code), &json!(message)), "{method} {path}");
        }
    }
    // One that is there: as before, the same at every address where somebody is not in.
    for address in ["test", "nowhere"] {
        let e = nobody.at(address).fails("client.boot", nothing()).await;
        assert_eq!((e.status, e.code.as_str()), (401, "unauthorized"));
        let e = cara.at(address).fails("client.boot", nothing()).await;
        assert_eq!((e.status, e.message.as_str()), (404, "There is no workspace here, or you are not in it."));
    }
}

/// Whoever has no key is told where one is made: at the address that was asked, and at `MOOT_URL` when there is one.
#[tokio::test]
async fn an_answer_without_a_key_has_a_way_in() {
    let s = TestServer::start().await;
    let here = format!("http://localhost:{}", s.addr.port());
    let dead = |client: Client| client.with("authorization", "Bearer moot_not-a-real-token");
    let way = async |client: &Client, method: Method, path: &str| {
        let res = client.raw(client.request(method, path).json(&json!({}))).await;
        let status = res.status().as_u16();
        (status, res.json::<Value>().await.unwrap()["error"]["open_url"].take())
    };
    for client in [s.nobody(), dead(s.nobody())] {
        for (method, path, page) in [
            (Method::POST, "/test/api/v1/client.boot", "/test/settings/tokens"),
            // Not a word on whether it is there.
            (Method::POST, "/nowhere/api/v1/client.boot", "/nowhere/settings/tokens"),
            (Method::POST, "/test/api/v1/files?name=a.txt", "/test/settings/tokens"),
            (Method::GET, "/test/files/1/a.txt", "/test/settings/tokens"),
            (Method::POST, "/api/v1/account.show", "/account/tokens"),
        ] {
            assert_eq!(way(&client, method, path).await, (401, json!(format!("{here}{page}"))), "{path}");
        }
    }
    // Without a token one gets in there, and hears it from each tool: `mcp_says_what_http_says` compares them.
    for (path, page) in [("/test/mcp", "/test/settings/tokens"), ("/mcp", "/account/tokens")] {
        let answer = way(&dead(s.nobody()), Method::POST, path).await;
        assert_eq!(answer, (401, json!(format!("{here}{page}"))), "{path}");
    }
    // Who may not, and a passkey that moot does not know, are not helped by a token.
    let ada = s.member("ada").await;
    assert_eq!(way(&ada, Method::POST, "/test/api/v1/webhook.list").await, (403, json!(null)));

    let url = Some("https://chat.example.com".to_string());
    let s = TestServer::with(Options { url, ..Default::default() }).await;
    let page = json!("https://chat.example.com/test/settings/tokens");
    assert_eq!(way(&s.nobody(), Method::POST, "/test/api/v1/client.boot").await, (401, page));
}

#[tokio::test]
async fn the_stream_without_a_websocket_is_invalid() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let res = ada.raw(ada.request(Method::GET, "/test/api/v1/events")).await;
    assert_eq!(res.status(), 400);
    assert!(res.text().await.unwrap().contains(r#""code":"invalid""#));
}

/// Else one client that holds many of them open takes all the files the server may have open, and nobody else gets in.
#[tokio::test]
async fn an_unfinished_request_is_given_up() {
    let part = Duration::from_millis(100);
    let times = Times { head: part, body: part, ..Default::default() };
    let s = TestServer::with(Options { times, ..Default::default() }).await;
    let post = "POST /api/v1/server.info HTTP/1.1\r\nhost: x\r\ncontent-type: application/json\r\n";
    let mcp = "POST /test/mcp HTTP/1.1\r\nhost: x\r\ncontent-type: application/json\r\naccept: application/json, text/event-stream\r\n";
    for (sent, answer) in [
        ("", ""),
        (post, ""),
        // This one has been answered, and nothing comes after it.
        (&format!("{post}content-length: 2\r\n\r\n{{}}"), "HTTP/1.1 200 OK"),
        (&format!("{post}content-length: 9\r\n\r\n{{}}"), "HTTP/1.1 400 Bad Request"),
        (&format!("{mcp}content-length: 9\r\n\r\n{{}}"), "HTTP/1.1 400 Bad Request"),
        (&format!("{post}transfer-encoding: chunked\r\n\r\n2\r\n{{}}\r\n"), "HTTP/1.1 400 Bad Request"),
    ] {
        let mut tcp = TcpStream::connect(s.addr).await.unwrap();
        tcp.write_all(sent.as_bytes()).await.unwrap();
        let mut got = Vec::new();
        let end = timeout(Duration::from_secs(2), tcp.read_to_end(&mut got)).await;
        end.unwrap_or_else(|_| panic!("still open after {sent:?}")).unwrap();
        let got = String::from_utf8(got).unwrap();
        assert_eq!(got.lines().next().unwrap_or_default(), answer, "{sent:?}: {got}");
    }
    // A stream says nothing for longer than that.
    let mut events = s.member("ada").await.events().await;
    tokio::time::sleep(part * 3).await;
    crate::events::tell(&s, "still here").await;
    events.next("workspace.updated").await;
}
