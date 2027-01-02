//! What people upload: contract.md, section 7, and testing.md, section 9.3. Who may read a file is in `access.rs` too.

use std::fs;
use std::path::Path;
use std::time::Duration;

use axum::http::{HeaderValue, Method};
use moot_server::events::Times;
use moot_server::uploads::Uploads;
use reqwest::Response;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

use crate::hostile::scripts;
use crate::numbers;
use crate::ops::types;
use crate::server::{Client, Options, TestServer, name_query, nothing};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nand so on";
const HOUR: Duration = Duration::from_secs(3600);
const GONE: &str = "That file is gone.";

/// Every file under `files/` of the workspace, by its path in there.
fn on_disk(s: &TestServer) -> Vec<String> {
    let files = s.dir().join("workspaces/1/files");
    let inside = |folder: &Path| -> Vec<String> {
        let all = fs::read_dir(folder).into_iter().flatten();
        all.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
    };
    let folders = inside(&files).into_iter();
    let mut all: Vec<_> = folders
        .flat_map(|folder| inside(&files.join(&folder)).into_iter().map(move |name| format!("{folder}/{name}")))
        .collect();
    all.sort();
    all
}

/// Of the bytes `hi`.
const HI: &str = "8f/8f434346648f6b96df89dda901c5176b10a6d83961dd3c1ac88b59b2dc327aa4";

async fn rows(s: &TestServer) -> Value {
    s.ask("SELECT CAST(count(*) AS TEXT) FROM files").await
}

/// An upload as it is: `query` stands behind the address.
async fn post(client: &Client, query: &str, kind: Option<&str>, body: impl Into<reqwest::Body>) -> Response {
    let mut request = client.request(Method::POST, &format!("/{}/api/v1/files{query}", client.address)).body(body);
    if let Some(kind) = kind {
        request = request.header("content-type", kind);
    }
    client.raw(request).await
}

async fn refused(res: Response) -> (u16, String) {
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap();
    (status, body["error"]["message"].as_str().unwrap_or_else(|| panic!("{body}")).to_string())
}

async fn get(client: &Client, url: &str, headers: &[(&str, &str)]) -> Response {
    let mut request = client.request(Method::GET, url);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    client.raw(request).await
}

fn header<'a>(res: &'a Response, name: &str) -> &'a str {
    res.headers().get(name).map_or("", |value| value.to_str().unwrap())
}

#[tokio::test]
async fn bytes_go_in_and_come_out() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let res = post(&ada, "?name=Frame%20plan.png&width=1600&height=1200", Some("text/plain"), PNG).await;
    assert_eq!((res.status().as_u16(), header(&res, "cache-control")), (200, "no-store"));
    let file: Value = res.json().await.unwrap();
    let expected = json!({
        "id": 1, "user_id": ada.id, "message_id": null, "name": "Frame plan.png", "type": "image/png",
        "size": PNG.len(), "width": 1600, "height": 1200, "url": "/test/files/1/Frame%20plan.png",
        "created_at": s.clock().now(),
    });
    assert_eq!(file, expected);
    let url = file["url"].as_str().unwrap();

    // Before it is sent it is hers alone.
    assert_eq!(get(&ada, url, &[]).await.status(), 200);
    assert_eq!(refused(get(&ben, url, &[]).await).await, (404, GONE.into()));
    ada.call("message.send", json!({"channel": "general", "file_ids": [1]})).await;

    let res = get(&ben, url, &[]).await;
    assert_eq!(res.status(), 200);
    let tag = header(&res, "etag").to_string();
    assert_eq!(tag.len(), 66);
    let policy = "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox";
    let all = [
        ("content-type", "image/png"),
        ("content-disposition", "inline; filename=\"Frame plan.png\"; filename*=UTF-8''Frame%20plan.png"),
        ("content-length", "17"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "same-origin"),
        ("content-security-policy", policy),
        ("cross-origin-resource-policy", "same-origin"),
        ("cache-control", "private, no-cache"),
        ("accept-ranges", "bytes"),
    ];
    for (name, value) in all {
        assert_eq!(header(&res, name), value, "{name}");
    }
    assert!(res.headers().get("set-cookie").is_none());
    assert_eq!(res.bytes().await.unwrap(), PNG);

    // The name in the address is only for people, and an image on plain HTTP comes without a word of where it is shown.
    let (image, token) = (ben.clone().without("sec-fetch-site"), ben.with_token().await);
    for (client, name) in [(&image, "x"), (&token, "%2e%2e%2f"), (&ben, "Frame%20plan.png")] {
        let res = get(client, &format!("/test/files/1/{name}"), &[]).await;
        assert_eq!((res.status().as_u16(), res.bytes().await.unwrap().as_ref()), (200, PNG));
    }
    for url in [
        "/test/files/2/x",
        "/test/files/0/x",
        "/test/files/-1/x",
        "/test/files/x/x",
        "/test/files/99999999999999999999/x",
    ] {
        assert_eq!(refused(get(&ben, url, &[]).await).await, (404, GONE.into()), "{url}");
    }

    // What the browser has already.
    for given in [tag.clone(), format!("\"x\", W/{tag}"), "*".into()] {
        let res = get(&ben, url, &[("if-none-match", &given)]).await;
        assert_eq!((res.status().as_u16(), header(&res, "etag")), (304, tag.as_str()));
        assert_eq!(header(&res, "content-security-policy"), policy);
        assert!(res.bytes().await.unwrap().is_empty());
    }
    assert_eq!(get(&ben, url, &[("if-none-match", "\"x\"")]).await.status(), 200);

    // A part of it, for a player and for a download that goes on.
    for (asked, given, bytes) in [
        ("bytes=0-1", "bytes 0-1/17", &PNG[..2]),
        ("bytes=8-", "bytes 8-16/17", &PNG[8..]),
        ("bytes=-3", "bytes 14-16/17", &PNG[14..]),
    ] {
        for more in [vec![], vec![("if-range", tag.as_str())]] {
            let res = get(&ben, url, &[vec![("range", asked)], more].concat()).await;
            assert_eq!((res.status().as_u16(), header(&res, "content-range")), (206, given));
            assert_eq!(header(&res, "content-length"), bytes.len().to_string());
            assert_eq!(header(&res, "content-security-policy"), policy);
            assert_eq!(res.bytes().await.unwrap(), bytes);
        }
    }
    let res = get(&ben, url, &[("range", "bytes=17-")]).await;
    assert_eq!(header(&res, "content-range"), "bytes */17");
    assert_eq!(refused(res).await, (416, "This file has no such part.".into()));
    let res = get(&ben, url, &[("range", "bytes=2-"), ("if-range", "\"x\"")]).await;
    assert_eq!((res.status().as_u16(), res.bytes().await.unwrap().as_ref()), (200, PNG), "of another file");

    // A non-ASCII opaque tag is present but cannot match the ASCII digest.
    let opaque = HeaderValue::from_bytes(b"\"\x80\"").unwrap();
    let request = ben.request(Method::GET, url).header("range", "bytes=2-").header("if-range", opaque);
    let res = ben.raw(request).await;
    assert_eq!((res.status().as_u16(), res.bytes().await.unwrap().as_ref()), (200, PNG));

    let head = ben.raw(ben.request(Method::HEAD, url)).await;
    assert_eq!((head.status().as_u16(), header(&head, "content-length")), (200, "17"));
}

#[tokio::test]
async fn private_attachment_on_disk() {
    private_attachment(Uploads::default(), false).await;
}

#[tokio::test]
async fn private_attachment_in_an_object_store() {
    private_attachment(Uploads::in_memory(), true).await;
}

/// Use a new disposable prefix for each run. The server checks that it is empty and leaves its ownership marker there.
#[tokio::test]
#[ignore = "needs a private S3 bucket or Azure container with a fresh moot-test- prefix"]
async fn private_attachment_on_a_remote_service() {
    use moot_server::settings::{Sources, choose};

    let provider = std::env::var("TEST_MOOT_UPLOADS").unwrap();
    assert!(matches!(provider.as_str(), "s3" | "azure"));
    assert!(std::env::var("TEST_MOOT_STORAGE_CASE").is_ok_and(|case| case == format!("attachment_{provider}")));
    assert!(std::env::var("TEST_MOOT_UPLOAD_INIT").as_deref() == Ok("1"));
    let prefix = std::env::var("TEST_MOOT_UPLOAD_PREFIX").unwrap();
    assert!(prefix.starts_with("moot-test-"));
    // This test bypasses the CLI. Keep its endpoint guard and use only test destinations.
    let (endpoints, credentials): (&[&str], &[&str]) = if provider == "s3" {
        (
            &["AWS_ENDPOINT_URL", "AWS_ENDPOINT_URL_S3", "AWS_ENDPOINT_URL_STS", "AWS_ENDPOINT"],
            &[
                "AWS_ACCESS_KEY_ID",
                "AWS_SECRET_ACCESS_KEY",
                "AWS_SESSION_TOKEN",
                "AWS_ROLE_ARN",
                "AWS_WEB_IDENTITY_TOKEN_FILE",
            ],
        )
    } else {
        (
            &["AZURE_STORAGE_ENDPOINT", "AZURE_ENDPOINT"],
            &["AZURE_STORAGE_ACCOUNT_KEY", "AZURE_TENANT_ID", "AZURE_CLIENT_ID", "AZURE_FEDERATED_TOKEN_FILE"],
        )
    };
    assert!(endpoints.iter().all(|name| std::env::var_os(name).is_none()));
    let env = |name: &str| match name {
        "MOOT_UPLOADS" => Some(provider.as_str().into()),
        "MOOT_UPLOAD_PREFIX" => Some(prefix.as_str().into()),
        "MOOT_S3_BUCKET" | "MOOT_AZURE_CONTAINER" => std::env::var_os(format!("TEST_{name}")),
        "AWS_REGION" => std::env::var_os("TEST_MOOT_AWS_REGION"),
        "AZURE_STORAGE_ACCOUNT_NAME" => std::env::var_os("TEST_MOOT_AZURE_STORAGE_ACCOUNT_NAME"),
        _ if credentials.contains(&name) => std::env::var_os(name),
        _ => None,
    };
    let from = Sources {
        typed: &|_| None,
        env: &env,
        wants: &|_| true,
        whole: &|path, _| Ok(path.into()),
        open: &|_, _| panic!("expected only provider credentials"),
    };
    let (config, _) = choose(&Default::default(), &from).unwrap();
    private_attachment(Uploads::from_config(&config, true).unwrap(), true).await;
}

async fn private_attachment(uploads: Uploads, remote: bool) {
    let s = TestServer::with(Options { uploads, ..Default::default() }).await;
    check_private_attachment(s, remote).await;
}

#[tokio::test]
#[ignore = "needs scripts/test-postgres.sh"]
async fn private_attachment_with_postgres() {
    let s = TestServer::with(Options { postgres: true, uploads: Uploads::in_memory(), ..Default::default() }).await;
    check_private_attachment(s, true).await;
}

/// Two file records may share the bytes, but never the right to read them.
async fn check_private_attachment(s: TestServer, remote: bool) {
    let (ada, ben, cara) = (s.member("ada").await, s.member("ben").await, s.member("cara").await);
    let channel = s.private("plans", &[ada.id, ben.id]).await;
    let first = ada.upload("plan.png", "image/png", PNG).await;
    let url = format!("/test/files/{first}/plan.png");
    assert_eq!(refused(get(&ben, &url, &[]).await).await, (404, GONE.into()));
    ada.call("message.send", json!({"channel": channel, "file_ids": [first]})).await;
    assert_eq!(ben.call("file.show", json!({"file_id": first})).await["url"], url);
    assert_eq!(get(&s.nobody(), &url, &[]).await.status(), 401);
    assert_eq!(refused(get(&cara, &url, &[]).await).await, (404, GONE.into()));
    assert_eq!(cara.fails("file.download", json!({"file_id": first})).await.status, 404);

    let res = get(&ben, &url, &[]).await;
    assert_eq!(res.status(), 200);
    let tag = header(&res, "etag").to_owned();
    let digest: String =
        s.app.store.read(|tx| Ok(tx.query_row("SELECT sha256 FROM files", [], |r| r.get(0))?)).await.unwrap();
    assert_eq!(tag, format!("\"{digest}\""));
    assert_eq!(res.bytes().await.unwrap(), PNG);
    let cached = [("if-none-match", tag.as_str())];
    assert_eq!(get(&ben, &url, &cached).await.status(), 304);
    let range = [("range", "bytes=4-9"), ("if-range", tag.as_str())];
    let part = get(&ben, &url, &range).await;
    assert_eq!((part.status().as_u16(), header(&part, "content-range")), (206, "bytes 4-9/17"));
    assert_eq!(header(&part, "etag"), tag);
    assert_eq!(part.bytes().await.unwrap(), &PNG[4..10]);
    let link = gives(&ben, first).await;
    assert_eq!(get(&s.nobody(), &link, &range).await.bytes().await.unwrap(), &PNG[4..10]);

    let keys = async |s: &TestServer| {
        let keys: Vec<String> = s
            .app
            .store
            .read(|tx| {
                let mut query = tx.prepare("SELECT object_key FROM upload_objects ORDER BY object_key")?;
                Ok(query.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
            })
            .await
            .unwrap();
        json!(keys)
    };
    let original = keys(&s).await;
    assert_eq!(original.as_array().unwrap().len(), usize::from(remote));
    let second = cara.upload("copy.png", "image/png", PNG).await;
    let copy = format!("/test/files/{second}/copy.png");
    assert_ne!(first, second);
    assert_eq!(keys(&s).await, original);
    assert_eq!(on_disk(&s).len(), usize::from(!remote));
    for headers in [&range[..], &cached[..]] {
        assert_eq!(refused(get(&cara, &url, headers).await).await, (404, GONE.into()));
    }
    assert_eq!(refused(get(&ben, &copy, &[]).await).await, (404, GONE.into()));

    ada.call("file.delete", json!({"file_id": first})).await;
    assert_eq!(refused(get(&ben, &url, &[]).await).await, (404, GONE.into()));
    assert_eq!(refused(get(&s.nobody(), &link, &[]).await).await, (404, GONE.into()));
    let s = s.restart().await;
    assert_eq!(keys(&s).await, original);
    let res = get(&cara, &copy, &[]).await;
    assert_eq!(header(&res, "etag"), tag);
    assert_eq!(res.bytes().await.unwrap(), PNG);
    cara.call("file.delete", json!({"file_id": second})).await;
    assert_eq!(refused(get(&cara, &copy, &[]).await).await, (404, GONE.into()));
    assert_eq!((rows(&s).await, keys(&s).await, on_disk(&s)), (json!(0), json!([]), vec![]));

    // A delayed delete of the old remote object must not reach this one (ADR 0012).
    let again = ada.upload("plan.png", "image/png", PNG).await;
    assert!(again > second);
    if remote {
        assert_ne!(keys(&s).await, original);
    }
    let res = get(&ada, &format!("/test/files/{again}/plan.png"), &[]).await;
    assert_eq!(res.bytes().await.unwrap(), PNG);
    ada.call("file.delete", json!({"file_id": again})).await;
}

/// Longer than what is in memory at once, on the way in and on the way out.
#[tokio::test]
async fn a_large_file_is_whole() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let bytes: Vec<u8> = (0..3_000_000_u32).map(|i| (i % 251) as u8).collect();
    let id = ada.upload("large.bin", "application/zip", &bytes).await;
    let url = format!("/test/files/{id}/x");
    assert!(get(&ada, &url, &[]).await.bytes().await.unwrap() == bytes);
    let part = get(&ada, &url, &[("range", "bytes=200000-2900000")]).await;
    assert!(part.bytes().await.unwrap() == bytes[200_000..=2_900_000]);
    // Somebody who does not wait for the end is no trouble.
    drop(get(&ada, &url, &[]).await);
    let s = s.restart().await;
    assert!(get(&ada, &url, &[]).await.bytes().await.unwrap() == bytes);
    assert_eq!(on_disk(&s).len(), 1);
}

#[tokio::test]
async fn a_name_is_never_a_path_nor_a_header() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let long = "é".repeat(300) + ".pdf";
    let mut names = vec![
        ("../../x".to_string(), "x".to_string()),
        ("a/b".into(), "b".into()),
        ("C:\\x".into(), "x".into()),
        ("a\0b".into(), "ab".into()),
        ("a\r\nSet-Cookie: x=1".into(), "a Set-Cookie: x=1".into()),
        (long, "é".repeat(196) + ".pdf"),
        ("..".into(), "file".into()),
        ("".into(), "file".into()),
    ];
    // What tries to run: it is text, but for what stands before a slash and for what nobody can see.
    names.extend(scripts().into_iter().map(|text| {
        let seen = text.replace(['\0', '\u{202e}'], "");
        let last = seen.rsplit('/').next().unwrap().trim().to_string();
        (text, if last.is_empty() { "file".into() } else { last })
    }));
    for (typed, name) in names {
        let res = post(&ada, &format!("?{}", name_query(&typed)), Some("text/plain"), "hi").await;
        assert_eq!(res.status(), 200, "{typed:?}");
        let file: Value = res.json().await.unwrap();
        assert_eq!(file["name"], name, "{typed:?}");
        let url = file["url"].as_str().unwrap();
        assert_eq!(url.matches('/').count(), 4, "{url}");
        let res = get(&ada, url, &[]).await;
        assert_eq!((res.status().as_u16(), res.headers().get("set-cookie")), (200, None), "{url}");
        let way = header(&res, "content-disposition");
        assert!(way.is_ascii() && way.starts_with("attachment; filename=\""), "{way}");
        assert_eq!(way.matches('"').count(), 2, "{way}");
        assert_eq!(way.rsplit("''").next(), url.rsplit('/').next());
        assert_eq!(res.text().await.unwrap(), "hi");
    }
    assert_eq!(on_disk(&s), [HI]);
    let mut here: Vec<_> = fs::read_dir(s.dir()).unwrap().map(|e| e.unwrap().file_name()).collect();
    here.retain(|name| !name.to_str().unwrap().contains(".db"));
    here.sort();
    assert_eq!(here, ["server.state", "workspaces"]);
}

/// Whatever somebody says it is, it never runs as a page of moot.
#[tokio::test]
async fn the_bytes_say_how_it_is_shown() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let page = &b"<!doctype html><script>window.pwned=1</script>"[..];
    let svg = &b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>window.pwned=1</script></svg>"[..];
    let binary = "application/octet-stream";
    for (bytes, said, kind, served, way) in [
        (page, "image/png", binary, binary, "attachment"),
        (page, "text/html", binary, binary, "attachment"),
        (page, "application/xhtml+xml", "application/xhtml+xml", binary, "attachment"),
        (&b"GIF89a/*<script>*/=1;alert(1)"[..], "text/javascript", "image/gif", "image/gif", "inline"),
        (svg, "image/svg+xml", "image/svg+xml", binary, "attachment"),
        (b"%PDF-1.7", binary, "application/pdf", "application/pdf", "inline"),
        (b"notes", "text/plain;charset=utf-8", "text/plain", binary, "attachment"),
    ] {
        let id = ada.upload("a", said, bytes).await;
        assert_eq!(ada.call("file.show", json!({"file_id": id})).await["type"], kind);
        for range in ["", "bytes=0-3"] {
            let res =
                get(&ada, &format!("/test/files/{id}/a.html"), &[("range", range)][..usize::from(!range.is_empty())])
                    .await;
            assert_eq!(header(&res, "content-type"), served, "{kind}");
            assert!(header(&res, "content-disposition").starts_with(way), "{kind}");
            assert_eq!(header(&res, "x-content-type-options"), "nosniff");
            assert!(header(&res, "content-security-policy").ends_with("; sandbox"));
        }
    }
    // Nothing is said of what it is.
    let res: Value = post(&ada, "?name=a", None, "hi").await.json().await.unwrap();
    assert_eq!(res["type"], binary);
}

#[tokio::test]
async fn the_size_of_a_picture_is_what_the_browser_says() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    for (query, bytes, width, height) in [
        ("&width=1&height=65535", PNG, json!(1), json!(65535)),
        ("&width=100000&height=100000", PNG, json!(null), json!(null)),
        ("&width=100&height=65536", PNG, json!(null), json!(null)),
        ("&width=0&height=1", PNG, json!(null), json!(null)),
        ("&width=100", PNG, json!(null), json!(null)),
        ("&width=a&height=-1", PNG, json!(null), json!(null)),
        ("&width=100&height=100", b"notes", json!(null), json!(null)),
    ] {
        let file: Value = post(&ada, &format!("?name=a{query}"), None, bytes).await.json().await.unwrap();
        assert_eq!((&file["width"], &file["height"]), (&width, &height), "{query}");
    }
}

/// A request by hand, up to its body.
async fn start(s: &TestServer, client: &Client, headers: &str) -> TcpStream {
    let mut tcp = TcpStream::connect(s.addr).await.unwrap();
    let head = format!(
        "POST /test/api/v1/files?name=plan.pdf HTTP/1.1\r\nhost: {}\r\ncookie: {}\r\nsec-fetch-site: same-origin\r\n{headers}\r\n\r\n",
        client.header("host"),
        client.header("cookie"),
    );
    tcp.write_all(head.as_bytes()).await.unwrap();
    tcp
}

async fn answer(tcp: &mut TcpStream) -> String {
    let mut got = vec![0; 4096];
    let count = timeout(Duration::from_secs(2), tcp.read(&mut got)).await.expect("no answer").unwrap();
    String::from_utf8_lossy(&got[..count]).into_owned()
}

#[tokio::test]
async fn a_file_must_fit_the_unsent_allowance_even_with_a_higher_setting() {
    let s = TestServer::with(Options { max_upload: 2_000_000_000, ..Default::default() }).await;
    let ada = s.member("ada").await;
    assert_eq!(ada.call("client.boot", nothing()).await["max_upload"], 1_000_000_000);
    // The length alone is enough. Never stage a body that could not fit even with no other uploads.
    let mut tcp = start(&s, &ada, "content-length: 1000000001").await;
    assert!(answer(&mut tcp).await.starts_with("HTTP/1.1 413 "));
    assert_eq!((on_disk(&s), rows(&s).await), (vec![], json!(0)));
}

#[tokio::test]
async fn what_is_too_big_stops_at_the_limit() {
    let times = Times { body: Duration::from_millis(500), ..Default::default() };
    let s = TestServer::with(Options { max_upload: 1_000_000, times, ..Default::default() }).await;
    let ada = s.member("ada").await;
    assert_eq!(ada.call("client.boot", nothing()).await["max_upload"], 1_000_000);
    let too_big = (413, "plan.pdf is too big. The limit is 1 MB.".to_string());

    // Just what fits, and one more: a client that sends all of it still hears why.
    ada.upload("plan.pdf", "application/pdf", &vec![b'a'; 1_000_000]).await;
    let before = on_disk(&s);
    assert_eq!(refused(post(&ada, "?name=plan.pdf", None, vec![b'a'; 1_000_001]).await).await, too_big);
    assert_eq!(refused(post(&ada, "?name=plan.pdf", None, vec![b'a'; 8_000_000]).await).await, too_big);

    // It says that it is long, and that is enough.
    let mut tcp = start(&s, &ada, "content-length: 100000000000").await;
    assert!(answer(&mut tcp).await.starts_with("HTTP/1.1 413 "));
    let end = timeout(Duration::from_secs(2), tcp.read(&mut [0; 9])).await.expect("the connection stays open");
    assert!(matches!(end, Ok(0) | Err(_)));

    // It does not say so, and goes on for ever.
    let mut tcp = start(&s, &ada, "transfer-encoding: chunked").await;
    let (mut from, mut to) = tcp.split();
    let piece = [b"10000\r\n".to_vec(), vec![b'a'; 0x10000], b"\r\n".to_vec()].concat();
    let sent = async {
        let mut sent = 0;
        while to.write_all(&piece).await.is_ok() {
            sent += 0x10000;
            assert!(sent < 100_000_000, "it takes everything");
        }
    };
    let heard = async {
        let mut got = [0; 12];
        from.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, b"HTTP/1.1 413");
    };
    tokio::join!(sent, heard);

    assert_eq!(refused(post(&ada, "?name=plan.pdf", None, "").await).await, (400, "This file is empty.".into()));
    let no_name = (400, "Say what the file is called: ?name=plan.pdf.".to_string());
    for query in ["", "?nmae=plan.pdf"] {
        assert_eq!(refused(post(&ada, query, None, "hi").await).await, no_name);
    }
    // Less than was said, and nothing more comes.
    let mut tcp = start(&s, &ada, "content-length: 9").await;
    tcp.write_all(b"hi").await.unwrap();
    assert!(answer(&mut tcp).await.starts_with("HTTP/1.1 400 "));

    assert_eq!((on_disk(&s), rows(&s).await), (before, json!(1)));
}

/// It is the pause that counts, not how long all of it takes.
#[tokio::test]
async fn a_slow_line_is_no_reason_to_stop() {
    let times = Times { body: Duration::from_millis(400), ..Default::default() };
    let s = TestServer::with(Options { times, ..Default::default() }).await;
    let ada = s.member("ada").await;
    let mut tcp = start(&s, &ada, "content-length: 10").await;
    for _ in 0..10 {
        sleep(Duration::from_millis(80)).await;
        tcp.write_all(b"a").await.unwrap();
    }
    assert!(answer(&mut tcp).await.starts_with("HTTP/1.1 200 "));
}

/// A download by hand, that nobody reads yet.
async fn ask(s: &TestServer, client: &Client) -> TcpStream {
    let mut tcp = TcpStream::connect(s.addr).await.unwrap();
    let get = format!(
        "GET /test/files/1/film.mp4 HTTP/1.1\r\nhost: {}\r\ncookie: {}\r\nconnection: close\r\n\r\n",
        s.addr,
        client.header("cookie")
    );
    tcp.write_all(get.as_bytes()).await.unwrap();
    tcp
}

/// The same for who sends them, a byte now and then. Each upload holds two files for as long as it goes on.
#[tokio::test]
async fn one_person_sends_ten_files_at_once() {
    let s = TestServer::with(Options { limits: true, ..Default::default() }).await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let mut open = Vec::new();
    for _ in 0..10 {
        let mut tcp = start(&s, &ada, "content-length: 9").await;
        tcp.write_all(b"a").await.unwrap();
        open.push(tcp);
    }
    let becomes = async |count: usize| {
        for _ in 0..500 {
            if on_disk(&s).len() == count {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("{:?}", on_disk(&s));
    };
    becomes(10).await;
    // Not with a token of hers either, and nobody else is held up.
    let words = "You have 10 files on their way already. Wait until one is there and try again.";
    for client in [&ada, &ada.with_token().await] {
        assert_eq!(refused(post(client, "?name=a", None, "hi").await).await, (429, words.into()));
    }
    let address = takes(&ada, json!({"name": "a"})).await;
    assert_eq!(refused(send(&s, &address, "hi").await).await, (429, words.into()));
    ben.upload("hi.txt", "text/plain", b"hi").await;
    // One that ends makes room, whether it came whole or not.
    drop(open.pop());
    open[0].write_all(&[b'a'; 8]).await.unwrap();
    assert!(answer(&mut open[0]).await.starts_with("HTTP/1.1 200 "));
    becomes(10).await;
    for _ in 0..3 {
        ada.upload("hi.txt", "text/plain", b"hi").await;
    }
}

/// And for who asks for them. The next one waits a moment for its turn: a page with many pictures asks for each of them once.
#[tokio::test]
async fn one_person_gets_twenty_files_at_once() {
    let times = Times { body: Duration::from_secs(1), ..Default::default() };
    let s = TestServer::with(Options { limits: true, times, ..Default::default() }).await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    ada.upload("film.mp4", "video/mp4", &vec![b'a'; 20_000_000]).await;
    ada.call("message.send", json!({"channel": "general", "file_ids": [1]})).await;
    let mut open = Vec::new();
    for _ in 0..20 {
        let mut tcp = ask(&s, &ada).await;
        tcp.read_exact(&mut [0; 12]).await.unwrap();
        open.push(tcp);
    }
    let words = "You have 20 files on their way already. Wait until one is there and try again.";
    assert_eq!(refused(get(&ada, "/test/files/1/x", &[]).await).await, (429, words.into()));
    assert_eq!(get(&ben, "/test/files/1/x", &[]).await.status(), 200);
    let (res, ()) = tokio::join!(get(&ada, "/test/files/1/x", &[]), async {
        sleep(Duration::from_millis(100)).await;
        drop(open.pop());
    });
    assert_eq!(res.status(), 200);
}

/// Else one person who asks for files and reads none of them takes all the files that the server may have open.
#[tokio::test]
async fn a_download_that_nobody_reads_ends() {
    const SIZE: usize = 20_000_000;
    let answer = Duration::from_millis(500);
    let times = Times { answer, ..Default::default() };
    let s = TestServer::with(Options { times, ..Default::default() }).await;
    let ada = s.member("ada").await;
    ada.upload("film.mp4", "video/mp4", &vec![b'a'; SIZE]).await;
    let ask = || ask(&s, &ada);
    // What is on its way still comes, and then nothing more.
    let mut idle = ask().await;
    sleep(answer * 4).await;
    let mut got = Vec::new();
    let _ = timeout(Duration::from_secs(5), idle.read_to_end(&mut got)).await.expect("it goes on");
    assert!(got.starts_with(b"HTTP/1.1 200 ") && got.len() < SIZE, "{}", got.len());

    // It is the pause that counts, not how long all of it takes.
    let (mut slow, mut count, begin) = (ask().await, 0, std::time::Instant::now());
    loop {
        match (&mut slow).take(1_000_000).read_to_end(&mut got).await.unwrap() {
            0 => break,
            more => count += more,
        }
        sleep(answer / 10).await;
    }
    assert!(count > SIZE && begin.elapsed() > answer, "{count} in {:?}", begin.elapsed());
}

#[tokio::test]
async fn a_connection_that_breaks_leaves_nothing() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    for headers in ["content-length: 9000000", "transfer-encoding: chunked"] {
        let mut tcp = start(&s, &ada, headers).await;
        // More than one piece, so that some of it is on disk.
        tcp.write_all(&[b"80000\r\n".to_vec(), vec![b'a'; 0x80000]].concat()).await.unwrap();
        let becomes = async |count: usize| {
            for _ in 0..200 {
                if on_disk(&s).len() == count {
                    return;
                }
                sleep(Duration::from_millis(10)).await;
            }
            panic!("{headers}: {:?}", on_disk(&s));
        };
        becomes(1).await;
        assert!(on_disk(&s)[0].starts_with("tmp/"));
        drop(tcp);
        becomes(0).await;
    }
    assert_eq!(rows(&s).await, 0);
}

#[tokio::test]
async fn only_our_own_pages_upload() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    for (i, (client, ours)) in crate::events::from_sites(&ada).await.into_iter().enumerate() {
        let status = post(&client, "?name=a", Some("text/plain"), "hi").await.status();
        assert_eq!(status, if ours { 200 } else { 403 }, "case {i}");
    }
    let before = rows(&s).await;
    let other = (401, "Sign in to go on.".to_string());
    assert_eq!(refused(post(&s.nobody(), "?name=a", None, "hi").await).await, other);
    assert_eq!(rows(&s).await, before);
}

/// Leave two bytes of room without transferring a gigabyte. Only the recorded size counts towards the limit.
async fn nearly_full(s: &TestServer, client: &Client) {
    let id = client.upload("large", "text/plain", b"large").await;
    s.app
        .store
        .write(move |tx, _| Ok(tx.execute("UPDATE files SET size = ?1 WHERE id = ?2", [999_999_998, id])?))
        .await
        .unwrap();
}

#[tokio::test]
async fn unsent_uploads_share_one_limit_on_disk() {
    unsent_uploads(Uploads::default(), false).await;
}

#[tokio::test]
async fn unsent_uploads_share_one_limit_in_an_object_store() {
    unsent_uploads(Uploads::in_memory(), true).await;
}

async fn unsent_uploads(uploads: Uploads, remote: bool) {
    let s = TestServer::with(Options { uploads, ..Default::default() }).await;
    let ada = s.member("ada").await;
    let avatar = ada.upload("me.png", "image/png", PNG).await;
    ada.call("user.update", json!({"avatar_id": avatar})).await;
    nearly_full(&s, &ada).await;
    assert_eq!(post(&ada, "?name=three", None, "abc").await.status(), 413);
    let first = ada.upload("one", "text/plain", b"x").await;

    // Both requests share the existing bytes, but only one more file fits, even with another token.
    let token = ada.with_token().await;
    let (a, b) = tokio::join!(post(&ada, "?name=a", None, "x"), post(&token, "?name=b", None, "x"));
    let mut statuses = [a.status().as_u16(), b.status().as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 413]);
    let error = ada.fails("file.upload", json!({"name": "copy", "content": "eA=="})).await;
    assert_eq!((error.status, error.code.as_str()), (413, "too_large"));
    assert!(error.message.contains("1 GB") && error.message.contains("Send or delete"));
    let path = takes(&ada, json!({"name": "new"})).await;
    assert_eq!(refused(send(&s, &path, "y").await).await, (413, error.message));
    assert_eq!(rows(&s).await, 4);
    assert_eq!(on_disk(&s).len(), if remote { 0 } else { 3 });
    assert_eq!(s.ask("SELECT json(count(*)) FROM upload_objects").await, if remote { 3 } else { 0 });
    // Even a sweep that considers every object must find no rejected bytes.
    assert_eq!(s.app.files.clean_up(&s.app.store, moot_api::Time(i64::MAX), vec![]).await.unwrap(), (0, 0));

    // A refusal did not spend the address. Sending and deleting each make room for another byte.
    ada.call("message.send", json!({"channel": "general", "file_ids": [first]})).await;
    let accepted = send(&s, &path, "y").await;
    assert_eq!(accepted.status(), 200);
    let new: Value = accepted.json().await.unwrap();
    assert_eq!(post(&ada, "?name=z", None, "z").await.status(), 413);
    ada.call("file.delete", json!({"file_id": new["id"]})).await;
    ada.upload("again", "text/plain", b"z").await;

    // The same person elsewhere and a bot here each have their own allowance.
    s.workspace("other").await.member("ada").await.upload("another", "text/plain", b"x").await;
    let bot = s.bot("bot").await;
    nearly_full(&s, &bot).await;
    bot.upload("two", "text/plain", b"xx").await;
    assert_eq!(post(&bot.with_token().await, "?name=copy", None, "x").await.status(), 413);

    s.clock().advance(24 * HOUR);
    let s = s.restart().await;
    ada.upload("after", "text/plain", b"abc").await;
    assert_eq!(rows(&s).await, 3); // the sent file, the avatar and the new upload
    assert_eq!(get(&ada, &format!("/test/files/{first}/one"), &[]).await.bytes().await.unwrap(), "x");
    assert_eq!(get(&ada, &format!("/test/files/{avatar}/me.png"), &[]).await.bytes().await.unwrap(), PNG);
}

/// The same bytes are there once, for as long as one of them needs them.
#[tokio::test]
async fn the_same_bytes_from_two_people() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let mut messages = Vec::new();
    for client in [&ada, &ben] {
        let id = client.upload("hi.txt", "text/plain", b"hi").await;
        let sent = client.call("message.send", json!({"channel": "general", "text": "Look", "file_ids": [id]})).await;
        messages.push(sent["id"].clone());
    }
    assert_eq!(on_disk(&s), [HI]);
    let mut events = ben.events().await;
    ada.call("message.delete", json!({"message_id": messages[0]})).await;
    let told = events.up_to_now().await;
    assert_eq!((types(&told), &told[0]["data"]["message"]["files"]), (vec!["message.deleted"], &json!([])));
    assert_eq!(refused(get(&ada, "/test/files/1/hi.txt", &[]).await).await, (404, GONE.into()));
    assert_eq!(get(&ada, "/test/files/2/hi.txt", &[]).await.text().await.unwrap(), "hi");
    // Whoever missed all of it finds no trace of the file either.
    let past = ben.events_since(0).await.until(|e| e["type"] == "ping").await;
    let first = past.iter().find(|e| e["data"]["message"]["id"] == messages[0]).unwrap();
    assert_eq!((&first["type"], &first["data"]["message"]["files"]), (&json!("message.created"), &json!([])));

    ben.call("message.delete", json!({"message_id": messages[1]})).await;
    assert_eq!((on_disk(&s), rows(&s).await), (vec![], json!(0)));
    // Nor does a new one get the number of an old one.
    assert_eq!(ada.upload("hi.txt", "text/plain", b"hi").await, 3);
}

/// The same when it is only the file that goes, and not its message.
#[tokio::test]
async fn one_of_two_deletes_their_file() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    for client in [&ada, &ben] {
        let id = client.upload("hi.txt", "text/plain", b"hi").await;
        client.call("message.send", json!({"channel": "general", "text": "Look", "file_ids": [id]})).await;
    }
    ada.call("file.delete", json!({"file_id": 1})).await;
    assert_eq!(refused(get(&ada, "/test/files/1/hi.txt", &[]).await).await, (404, GONE.into()));
    assert_eq!(get(&ada, "/test/files/2/hi.txt", &[]).await.text().await.unwrap(), "hi");
    assert_eq!(on_disk(&s), [HI]);
    ben.call("file.delete", json!({"file_id": 2})).await;
    assert_eq!((on_disk(&s), rows(&s).await), (vec![], json!(0)));
}

/// One takes the bytes away while another brings the same ones.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_never_loses_its_bytes_to_a_delete() {
    for uploads in [Uploads::default(), Uploads::in_memory()] {
        upload_while_deleting(TestServer::with(Options { uploads, ..Default::default() }).await).await;
    }
}

async fn upload_while_deleting(s: TestServer) {
    let (ada, ben) = (s.member("ada").await.keeping(), s.member("ben").await.keeping());
    for _ in 0..30 {
        let id = ada.upload("hi.txt", "text/plain", b"hi").await;
        let sent = ada.call("message.send", json!({"channel": "general", "file_ids": [id]})).await;
        let (_, id) = tokio::join!(
            ada.call("message.delete", json!({"message_id": sent["id"]})),
            ben.upload("hi.txt", "text/plain", b"hi")
        );
        assert_eq!(get(&ben, &format!("/test/files/{id}/hi.txt"), &[]).await.status(), 200);
        let sent = ben.call("message.send", json!({"channel": "general", "file_ids": [id]})).await;
        ben.call("message.delete", json!({"message_id": sent["id"]})).await;
        assert_eq!(on_disk(&s), [""; 0]);
    }
}

/// Not only from every answer: whoever reads the database file finds nothing of it either.
#[tokio::test]
async fn what_is_deleted_is_not_in_the_database_file() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let say = |text: String| ada.call("message.send", json!({"channel": "general", "text": text}));
    say("Harbour".into()).await;
    let file = ada.upload("zebrafish.txt", "text/plain", b"hi").await;
    let long = format!("Quokka {}", "wombat ".repeat(1_000));
    let sent = ada.call("message.send", json!({"channel": "general", "text": long, "file_ids": [file]})).await;
    // Of these only the old text goes.
    let changed = say("Numbat".into()).await;
    for i in 0..50 {
        say(format!("After {i}")).await;
    }
    ada.call("message.edit", json!({"message_id": changed["id"], "text": "Lighthouse"})).await;
    ada.call("message.delete", json!({"message_id": sent["id"]})).await;
    drop(ada);
    let dir = s.close().await;
    let db = fs::read(dir.path().join("workspaces/1/moot.db")).unwrap().to_ascii_lowercase();
    let has = |what: &str| db.windows(what.len()).any(|part| part == what.as_bytes());
    assert!(has("harbour") && has("lighthouse"));
    // The index has a word without the letters that it shares with the one before.
    for gone in ["quokka", "wombat", "ombat", "numbat", "zebrafish"] {
        assert!(!has(gone), "{gone}");
    }
}

/// contract.md, section 2, "Clean-up".
#[tokio::test]
async fn cleans_up() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let sent = ada.upload("sent", "text/plain", b"sent").await;
    ada.call("message.send", json!({"channel": "general", "file_ids": [sent]})).await;
    ada.upload("loose", "text/plain", b"loose").await;
    // Nobody sent this one either, but some bytes are those of the first.
    ada.upload("loose too", "text/plain", b"sent").await;
    let avatar = ada.upload("me.png", "image/png", PNG).await;
    ada.call("user.update", json!({"avatar_id": avatar})).await;
    // What a crash leaves, and something that is not ours.
    let files = s.dir().join("workspaces/1/files");
    let lost = format!("ab/ab{}", "0".repeat(62));
    fs::create_dir(files.join("ab")).unwrap();
    let half = format!("tmp/{}", "h".repeat(43));
    for name in [&half, &lost, "tmp/thesis.txt", "ab/notes.txt"] {
        fs::write(files.join(name), "left").unwrap();
    }
    let has = |s: &TestServer, name: &str| on_disk(s).iter().any(|there| there == name);

    // It cleans up before the first answer.
    let later = async |s: TestServer, by: Duration| {
        s.clock().advance(by);
        let s = s.restart().await;
        ada.call("client.boot", nothing()).await;
        s
    };

    let s = later(s, HOUR - Duration::from_secs(60)).await;
    assert_eq!((on_disk(&s).len(), rows(&s).await), (7, json!(4)));
    let s = later(s, Duration::from_secs(120)).await;
    assert!(!has(&s, &half) && !has(&s, &lost), "{:?}", on_disk(&s));
    assert!(has(&s, "tmp/thesis.txt") && has(&s, "ab/notes.txt"), "{:?}", on_disk(&s));
    assert_eq!((on_disk(&s).len(), rows(&s).await), (5, json!(4)));

    let s = later(s, 23 * HOUR).await;
    assert_eq!((on_disk(&s).len(), rows(&s).await), (4, json!(2)));
    for (id, status) in [(1, 200), (2, 404), (3, 404), (4, 200)] {
        assert_eq!(get(&ada, &format!("/test/files/{id}/x"), &[]).await.status(), status, "{id}");
    }
}

/// A picture of somebody is for everybody here, and stays theirs.
#[tokio::test]
async fn an_avatar_is_for_everybody_here() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let id = ada.upload("me.png", "image/png", PNG).await;
    assert_eq!(ben.fails("file.show", json!({"file_id": id})).await.status, 404);
    ada.call("user.update", json!({"avatar_id": id})).await;
    assert_eq!(ben.call("file.show", json!({"file_id": id})).await["id"], id);
    let url = format!("/test/files/{id}/me.png");
    assert_eq!(get(&s.bot("bot").await, &url, &[]).await.status(), 200);
    assert_eq!(get(&s.nobody(), &url, &[]).await.status(), 401);
    let e = ada.fails("message.send", json!({"channel": "general", "file_ids": [id]})).await;
    assert_eq!((e.status, e.message.as_str()), (404, GONE));
}

/// contract.md, section 4, `user.update`: only an upload of one's own that is nowhere yet, and only a picture that is not large.
#[tokio::test]
async fn what_can_be_a_picture_of_somebody() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
    let bot = s.bot("bot").await;
    let no = async |client: &Client, id: i64, status: u16, message: &str| {
        let e = client.fails("user.update", json!({"avatar_id": id})).await;
        assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (status, message, Some("avatar_id")));
    };
    let mut events = ben.events().await;

    // Somebody else's, one that is on a message, one that is a picture of somebody already, and none at all.
    let hers = ada.upload("me.png", "image/png", PNG).await;
    no(&ben, hers, 404, GONE).await;
    let sent = ada.upload("sent.png", "image/png", PNG).await;
    ada.call("message.send", json!({"channel": "general", "file_ids": [sent]})).await;
    no(&ada, sent, 404, GONE).await;
    let of_the_bot = ben.upload("bot.png", "image/png", PNG).await;
    ben.call("user.update", json!({"user": bot.id, "avatar_id": of_the_bot})).await;
    no(&ben, of_the_bot, 404, GONE).await;
    for id in [0, -1, 999] {
        no(&ada, id, 404, GONE).await;
    }

    // What the first bytes say counts, and not what somebody calls it.
    let gif = [&b"GIF89a"[..], &[0; 2_000_000 - 6]].concat();
    let types = "Use a PNG, JPEG, GIF or WebP picture.";
    for (bytes, said) in [
        (&b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"[..], "image/svg+xml"),
        (b"<script>1</script>", "image/png"),
        (b"\0\0\0\x1cftypavif", "image/avif"),
        (b"%PDF-1.7", "application/pdf"),
    ] {
        no(&ada, ada.upload("me.png", said, bytes).await, 400, types).await;
    }
    let large = ada.upload("me.gif", "image/gif", &[&gif[..], b"!"].concat()).await;
    no(&ada, large, 400, "That picture is too big. The limit is 2 MB.").await;
    assert_eq!(events.up_to_now().await.iter().filter(|e| e["type"] == "user.updated").count(), 1, "that of the bot");

    for bytes in [PNG, b"\xff\xd8\xff\xe0", b"RIFF\0\0\0\0WEBP", &gif] {
        let id = ada.upload("me", "text/plain", bytes).await;
        ada.call("user.update", json!({"avatar_id": id})).await;
    }
}

/// The one before goes, with its bytes when nobody else needs them.
#[tokio::test]
async fn a_new_picture_takes_the_place_of_the_old_one() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let first = ada.upload("me.png", "image/png", PNG).await;
    let me = ada.call("user.update", json!({"avatar_id": first})).await;
    assert_eq!(me["user"]["avatar_url"], format!("/test/files/{first}/me.png"));
    let second = ada.upload("Me now.gif", "image/gif", b"GIF89a").await;
    let me = ada.call("user.update", json!({"avatar_id": second})).await;
    assert_eq!(me["user"]["avatar_url"], format!("/test/files/{second}/Me%20now.gif"));
    assert_eq!(get(&ben, &format!("/test/files/{first}/me.png"), &[]).await.status(), 404);
    assert_eq!(get(&ben, &format!("/test/files/{second}/x"), &[]).await.bytes().await.unwrap(), &b"GIF89a"[..]);
    assert_eq!((on_disk(&s).len(), rows(&s).await), (1, json!(1)));

    // The same one again changes nothing. Another change leaves it.
    let mut events = ben.events().await;
    assert_eq!(ada.call("user.update", json!({"avatar_id": second})).await, me);
    assert!(events.up_to_now().await.is_empty());
    ada.call("user.update", json!({"status": "Out"})).await;
    assert_eq!(get(&ben, &format!("/test/files/{second}/x"), &[]).await.status(), 200);

    // Ben has a file with the same bytes: his stays.
    let his = ben.upload("same.gif", "image/gif", b"GIF89a").await;
    assert_eq!(ada.call("user.update", json!({"remove_avatar": true})).await["user"]["avatar_url"], json!(null));
    assert_eq!(get(&ada, &format!("/test/files/{second}/x"), &[]).await.status(), 404);
    assert_eq!(get(&ben, &format!("/test/files/{his}/x"), &[]).await.status(), 200);
    assert_eq!((on_disk(&s).len(), rows(&s).await), (1, json!(1)));
}

#[tokio::test]
async fn a_file_whose_bytes_are_lost_is_gone() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let id = ada.upload("hi.txt", "text/plain", b"hi").await;
    fs::remove_file(s.dir().join("workspaces/1/files").join(HI)).unwrap();
    assert_eq!(refused(get(&ada, &format!("/test/files/{id}/x"), &[]).await).await, (404, GONE.into()));
    // The same bytes again bring it back.
    ada.upload("hi.txt", "text/plain", b"hi").await;
    assert_eq!(get(&ada, &format!("/test/files/{id}/x"), &[]).await.status(), 200);
}

#[tokio::test]
async fn the_same_upload_repairs_missing_remote_bytes_for_every_reference() {
    let s = TestServer::with(Options { uploads: Uploads::in_memory(), ..Default::default() }).await;
    let ada = s.member("ada").await;
    let first = ada.upload("hi.txt", "text/plain", b"hi").await;
    let url = format!("/test/files/{first}/hi.txt");
    // Point at a valid object name absent from this store, as after an external deletion.
    s.app
        .store
        .write(|tx, _| {
            tx.execute("UPDATE upload_objects SET object_key = ?1", ["a".repeat(64)])?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(refused(get(&ada, &url, &[]).await).await, (404, GONE.into()));
    let (a, b) = tokio::join!(ada.upload("a", "text/plain", b"hi"), ada.upload("b", "text/plain", b"hi"));
    for id in [first, a, b] {
        assert_eq!(get(&ada, &format!("/test/files/{id}/x"), &[]).await.bytes().await.unwrap(), "hi");
    }
    assert_eq!(s.ask("SELECT json(count(*)) FROM upload_objects").await, 1);
}

#[tokio::test]
async fn losing_the_server_binding_does_not_make_remote_workspaces_local() {
    for deleted in [false, true] {
        lost_binding(deleted).await;
    }
}

async fn lost_binding(deleted: bool) {
    let s = TestServer::with(Options { uploads: Uploads::in_memory(), ..Default::default() }).await;
    s.member("ada").await.upload("hi.txt", "text/plain", b"hi").await;
    if deleted {
        s.server
            .accounts
            .write(|tx, _| {
                tx.execute("UPDATE workspaces SET deleted_at = 1", [])?;
                Ok(())
            })
            .await
            .unwrap();
    }
    s.server
        .accounts
        .write(|tx, _| {
            tx.execute("DELETE FROM upload_binding", [])?;
            Ok(())
        })
        .await
        .unwrap();
    let dir = s.stop().await;
    let result = moot_server::Server::open(dir.path(), Default::default()).await;
    let Err(error) = result else { panic!("a remote workspace opened with local uploads") };
    assert!(error.to_string().contains("different upload store"), "{error}");
}

#[tokio::test]
async fn a_download_that_breaks_off_names_the_file_and_the_request() {
    let s = numbers::server().await;
    let ada = s.member("ada").await;
    let id = ada.upload("private.bin", "application/octet-stream", &vec![0; 1_000_000]).await;
    // Enough to begin the answer, not enough to finish it.
    let path = s.dir().join("workspaces/1/files").join(&on_disk(&s)[0]);
    fs::File::options().write(true).open(path).unwrap().set_len(999_999).unwrap();
    let res = get(&ada, &format!("/test/files/{id}/private.bin"), &[]).await;
    let number = header(&res, "x-request-id").to_owned();
    assert_eq!(res.status(), 200);
    assert!(res.bytes().await.is_err());
    let lines = numbers::lines_of(&number).await;
    let line = lines.iter().find(|line| line["event"] == "files.not_read").unwrap();
    assert_eq!((&line["file"], &line["workspace"]), (&json!(id), &json!(s.app.id)));
    assert_eq!(line["cause"], std::io::ErrorKind::UnexpectedEof.to_string());
    assert!(!line.to_string().contains("private.bin"));
}

#[tokio::test]
async fn a_failed_inline_read_and_a_failed_upload_each_say_why_once() {
    let s = numbers::server().await;
    let ada = s.member("ada").await;
    let id = ada.upload("private.txt", "text/plain", b"hi").await;
    // A folder instead of the bytes: the read fails, and so does a new upload of the same bytes.
    let path = s.dir().join("workspaces/1/files").join(HI);
    fs::remove_file(&path).unwrap();
    fs::create_dir(path).unwrap();
    let read = ada.request(Method::POST, "/test/api/v1/file.download").json(&json!({"file_id": id, "inline": true}));
    let res = ada.raw(read).await;
    assert_eq!(res.status(), 500);
    let lines = numbers::lines_of(header(&res, "x-request-id")).await;
    let errors: Vec<_> = lines.iter().filter(|line| line["level"] == "error").collect();
    assert_eq!(errors.len(), 1, "{lines:?}");
    assert_eq!((&errors[0]["event"], &errors[0]["file"]), (&json!("files.not_read"), &json!(id)));

    let res = post(&ada, "?name=private.txt", None, "hi").await;
    assert_eq!(res.status(), 500);
    let lines = numbers::lines_of(header(&res, "x-request-id")).await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!((&lines[0]["event"], &lines[0]["op"]), (&json!("http.failed"), &json!("file.upload")));
    assert!(lines[0]["cause"].is_string() && !lines[0].to_string().contains("private.txt"));
}

/// The data can have come with somebody else's files, and then the names in it are theirs too.
#[tokio::test]
async fn a_name_in_the_database_leads_to_no_other_file() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let thesis = s.dir().join("thesis.txt");
    fs::write(&thesis, "thesis").unwrap();
    let absolute = thesis.to_str().unwrap().to_string();
    let names = [absolute.clone(), "../../thesis.txt".into(), "é".into(), String::new()];
    let (me, now, mut files) = (ada.id, s.clock().now().0, Vec::new());
    for sha256 in names {
        // One that is deleted, one that goes with its message, and one that the clean-up finds.
        for _ in 0..3 {
            let (sql, name) = (
                "INSERT INTO files (user_id, name, type, size, sha256, created_at) VALUES (?1, 'x', 'text/plain', 6, ?2, ?3) RETURNING id",
                sha256.clone(),
            );
            let add =
                s.app.store.write(move |tx, _| Ok(tx.query_row(sql, (me, name, now), |row| row.get::<_, i64>(0))?));
            files.push(add.await.unwrap());
        }
    }
    for of in files.chunks(3) {
        for id in of {
            assert_eq!(refused(get(&ada, &format!("/test/files/{id}/x"), &[]).await).await, (404, GONE.into()));
        }
        ada.call("file.delete", json!({"file_id": of[0]})).await;
        let sent = ada.call("message.send", json!({"channel": "general", "file_ids": [of[1]]})).await;
        ada.call("message.delete", json!({"message_id": sent["id"]})).await;
        assert!(thesis.exists(), "{of:?}");
    }
    assert_eq!(rows(&s).await, 4);
    s.clock().advance(25 * HOUR);
    let s = s.restart().await;
    ada.call("client.boot", nothing()).await;
    assert_eq!((rows(&s).await, fs::read_to_string(s.dir().join("thesis.txt")).unwrap()), (json!(0), "thesis".into()));
}

/// Wherever an address of a file stands, a program joins it to that of the server, and nothing else.
#[tokio::test]
async fn the_address_is_from_the_root_of_the_server() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let mut heard = ada.events().await;
    let (plan, me) =
        (ada.upload("The plan.pdf", "text/plain", b"plan").await, ada.upload("me.png", "image/png", PNG).await);
    ada.call("user.update", json!({"avatar_id": me})).await;
    ada.call("message.send", json!({"channel": "general", "file_ids": [plan]})).await;

    let boot = ada.call("client.boot", nothing()).await;
    let list = ada.call("message.list", json!({"channel": "general"})).await;
    let page = ada.call("event.list", json!({"since": 0})).await;
    let stream = json!(heard.up_to_now().await);
    // Every one that is somewhere in it, with the bytes behind it.
    fn found(value: &Value, all: &mut Vec<(String, &'static [u8])>) {
        for (key, value) in value.as_object().into_iter().flatten() {
            match (key.as_str(), value.as_str()) {
                ("url", Some(url)) => all.push((url.into(), b"plan")),
                ("avatar_url", Some(url)) => all.push((url.into(), PNG)),
                _ => found(value, all),
            }
        }
        value.as_array().into_iter().flatten().for_each(|value| found(value, all));
    }
    let server = reqwest::Url::parse(&format!("http://{}/any/page", s.addr)).unwrap();
    for (place, answer, count) in [("boot", &boot, 2), ("list", &list, 1), ("page", &page, 2), ("stream", &stream, 2)] {
        let mut all = Vec::new();
        found(answer, &mut all);
        assert_eq!(all.len(), count, "{place}: {answer}");
        for (url, bytes) in all {
            let whole = server.join(&url).unwrap();
            let res = ada.raw(ada.request(Method::GET, whole.path())).await;
            assert_eq!((res.status().as_u16(), res.bytes().await.unwrap().as_ref()), (200, bytes), "{place}: {url}");
        }
    }

    // Where they were before 0.7.0 is an error, and never the web page.
    for path in ["/files/1/x", "/files/1", "/files/", "/files"] {
        let res = get(&ada, path, &[("accept", "text/html")]).await;
        assert_eq!((res.status().as_u16(), header(&res, "content-type")), (404, "application/json"), "{path}");
        assert_eq!(res.json::<Value>().await.unwrap()["error"]["code"], "not_found");
    }
}

/// Only its owner can look into it: the folder that moot is in may be open to others.
#[tokio::test]
async fn files_are_private_on_disk() {
    use std::os::unix::fs::PermissionsExt;
    let s = TestServer::start().await;
    s.member("ada").await.upload("hi.txt", "text/plain", b"hi").await;
    let files = s.dir().join("workspaces/1/files");
    let mode = |path: &str| fs::metadata(files.join(path)).unwrap().permissions().mode() & 0o777;
    assert_eq!([mode(""), mode("tmp"), mode("8f"), mode(HI)], [0o700, 0o700, 0o700, 0o600]);
}

/// The made-up team has them in memory.
#[tokio::test]
async fn the_demo_takes_files_too() {
    let s = TestServer::with(Options { demo: true, ..Default::default() }).await;
    let (_, _, sanne) = s.nobody().at("stroopwafel").sign_in("auth.demo", json!({"handle": "sanne"})).await;
    let sanne = sanne.at("stroopwafel");
    let id = sanne.upload("hi.txt", "text/plain", b"hi").await;
    let res = get(&sanne, &format!("/stroopwafel/files/{id}/hi.txt"), &[("range", "bytes=1-")]).await;
    assert_eq!((res.status().as_u16(), res.text().await.unwrap().as_str()), (206, "i"));
    let sent = sanne.call("message.send", json!({"channel": "general", "file_ids": [id]})).await;
    sanne.call("message.delete", json!({"message_id": sent["id"]})).await;
    assert_eq!(get(&sanne, &format!("/stroopwafel/files/{id}/hi.txt"), &[]).await.status(), 404);
    assert_eq!(fs::read_dir(s.dir()).unwrap().count(), 0);
}

/// What stands behind the server in a whole address, with its key.
fn path_of(url: &Value) -> String {
    let url = reqwest::Url::parse(url.as_str().unwrap_or_else(|| panic!("no address: {url}"))).unwrap();
    format!("{}?{}", url.path(), url.query().unwrap())
}

/// A new address that takes a file.
async fn takes(client: &Client, input: Value) -> String {
    path_of(&client.call("file.upload", input).await["upload_url"])
}

/// And one that gives a file.
async fn gives(client: &Client, id: i64) -> String {
    path_of(&client.call("file.download", json!({"file_id": id})).await["download_url"])
}

/// Bytes to an address, as `curl --data-binary` sends them: without any key, and with a type that is not true.
async fn send(s: &TestServer, path: &str, body: impl Into<reqwest::Body>) -> Response {
    let form = "application/x-www-form-urlencoded";
    s.nobody().raw(s.nobody().request(Method::POST, path).header("content-type", form).body(body)).await
}

fn ended() -> (u16, String) {
    (410, "This address has ended. Ask for a new one.".into())
}

/// contract.md, section 7: whoever has the address needs nothing else, and it takes one file.
#[tokio::test]
async fn an_address_takes_one_file() {
    let s = TestServer::with(Options { max_upload: 1_000_000, ..Default::default() }).await;
    let ada = s.member("ada").await.with_token().await;
    let path = takes(&ada, json!({"name": "Frame.png", "width": 1600, "height": 1200})).await;
    // What is refused keeps nothing, and the address waits for the file.
    assert_eq!(refused(send(&s, &path, "").await).await, (400, "This file is empty.".into()));
    let too_big = (413, "Frame.png is too big. The limit is 1 MB.".to_string());
    assert_eq!(refused(send(&s, &path, vec![b'a'; 1_000_001]).await).await, too_big);
    let key = path.split_once("?key=").unwrap().1;
    let mut tcp = TcpStream::connect(s.addr).await.unwrap();
    let head = format!("POST {path} HTTP/1.1\r\nhost: x\r\ncontent-length: 9000000000\r\n\r\n");
    tcp.write_all(head.as_bytes()).await.unwrap();
    assert!(answer(&mut tcp).await.starts_with("HTTP/1.1 413 "));
    assert_eq!((on_disk(&s).len(), rows(&s).await), (0, json!(0)));

    // What the request says of the file does not count, nor do the cookie and the token of somebody else, nor where it comes from.
    let ben = s.member("ben").await.with("sec-fetch-site", "cross-site").with("authorization", "Bearer moot_nothing");
    let query = format!("?name=other.txt&width=1&height=1&key={key}");
    let res = post(&ben, &query, Some("text/plain"), PNG).await;
    assert_eq!((res.status().as_u16(), header(&res, "cache-control")), (200, "no-store"));
    assert!(res.headers().get("set-cookie").is_none());
    let file: Value = res.json().await.unwrap();
    let expected = json!({
        "id": 1, "user_id": ada.id, "message_id": null, "name": "Frame.png", "type": "image/png",
        "size": PNG.len(), "width": 1600, "height": 1200, "url": "/test/files/1/Frame.png",
        "created_at": s.clock().now(),
    });
    assert_eq!(file, expected);
    assert_eq!(refused(send(&s, &path, "hi").await).await, ended());

    // Two at the same moment.
    let path = takes(&ada, json!({"name": "a"})).await;
    let (one, two) = tokio::join!(send(&s, &path, "one"), send(&s, &path, "two"));
    let mut both = [one.status().as_u16(), two.status().as_u16()];
    both.sort_unstable();
    assert_eq!((both, rows(&s).await), ([200, 410], json!(2)));

    // One that never was, one for the other direction, and one of another workspace: all the same, also where no workspace is.
    let other = s.workspace("other").await;
    let theirs = takes(&other.owner(), json!({"name": "a"})).await.replace("/other/", "/test/");
    let down = gives(&ada, 1).await;
    let wrong = format!("/test/api/v1/files?key={}", down.split_once("?key=").unwrap().1);
    let nowhere = takes(&ada, json!({"name": "a"})).await.replace("/test/", "/nowhere/");
    for path in [theirs, wrong, nowhere, "/test/api/v1/files?key=".into(), "/test/api/v1/files?name=a&key=x".into()] {
        assert_eq!(refused(send(&s, &path, "hi").await).await, ended(), "{path}");
    }
    assert_eq!(rows(&s).await, 2);
}

#[tokio::test]
async fn an_address_gives_one_file_as_the_person_would_get_it() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let (id, other) = (ada.upload("a.png", "", PNG).await, ada.upload("b", "", b"b").await);
    let path = gives(&ada, id).await;
    // As often as one likes, with the same headers, and whoever else is signed in.
    for client in [&s.nobody(), &ben, &ben.with_token().await, &ada] {
        let res = get(client, &path, &[]).await;
        let mut hers = get(&ada, &format!("/test/files/{id}/a.png"), &[]).await.headers().clone();
        assert_eq!(res.status(), 200);
        for (name, value) in hers
            .drain()
            .filter_map(|(name, value)| Some((name?, value)))
            .filter(|(n, _)| n != "date" && n != "x-request-id")
        {
            assert_eq!(res.headers().get(&name), Some(&value), "{name}");
        }
        assert_eq!(res.bytes().await.unwrap(), PNG);
    }
    let res = get(&s.nobody(), &path, &[("range", "bytes=0-1")]).await;
    assert_eq!((res.status().as_u16(), res.bytes().await.unwrap().as_ref()), (206, &PNG[..2]));
    // Another unit than bytes is none that moot knows, so it gives all of it.
    let res = get(&s.nobody(), &path, &[("range", "lines=0-1")]).await;
    assert_eq!((res.status().as_u16(), res.bytes().await.unwrap().as_ref()), (200, PNG));

    // The number of another file, no number, and an address that takes a file.
    let key = path.split_once("?key=").unwrap().1;
    let up = takes(&ada, json!({"name": "a"})).await.split_once("?key=").unwrap().1.to_string();
    for path in [
        format!("/test/files/{other}/b?key={key}"),
        format!("/test/files/999/b?key={key}"),
        format!("/test/files/x/b?key={key}"),
        format!("/nowhere/files/{id}/a.png?key={key}"),
        format!("/test/files/{id}/a.png?key={up}"),
        format!("/test/files/{id}/a.png?key="),
    ] {
        // Also for who could read it: the address says who asks.
        for client in [&s.nobody(), &ada] {
            assert_eq!(refused(get(client, &path, &[]).await).await, ended(), "{path}");
        }
    }
    // A deleted file is gone, as for everybody.
    ada.call("file.delete", json!({"file_id": id})).await;
    assert_eq!(refused(get(&s.nobody(), &path, &[]).await).await, (404, GONE.into()));
}

/// Both kinds end after 10 minutes, and with what whoever asked for them came with.
#[tokio::test]
async fn an_address_ends() {
    let s = TestServer::start().await;
    let (olga, ada) = (s.owner(), s.member("ada").await);
    let id = ada.upload("a", "", PNG).await;
    ada.call("message.send", json!({"channel": "general", "file_ids": [id]})).await;
    let both = async |client: &Client| (takes(client, json!({"name": "a"})).await, gives(client, id).await);
    let over = async |s: &TestServer, (up, down): &(String, String), why: &str| {
        assert_eq!(refused(send(s, up, "hi").await).await, ended(), "{why}");
        assert_eq!(refused(get(&s.nobody(), down, &[]).await).await, ended(), "{why}");
    };

    let (early, late) = (both(&ada).await, both(&ada).await);
    s.clock().advance(Duration::from_millis(599_999));
    assert_eq!(send(&s, &early.0, "hi").await.status(), 200);
    assert_eq!(get(&s.nobody(), &early.1, &[]).await.status(), 200);
    s.clock().advance(Duration::from_millis(1));
    over(&s, &late, "10 minutes").await;

    let made = ada.call("token.create", json!({"name": "agent"})).await;
    let bearer = format!("Bearer {}", made["secret"].as_str().unwrap());
    let agent = ada.clone().without("cookie").with("authorization", &bearer);
    let (hers, his) = (both(&ada).await, both(&agent).await);
    ada.call("token.revoke", json!({"token_id": made["token"]["id"]})).await;
    over(&s, &his, "its token was revoked").await;
    // It was the newest one. The next token is another one, whoever makes it.
    let next = s.member("sanne").await.with_token().await;
    over(&s, &his, "somebody made a new token").await;
    assert_eq!(get(&s.nobody(), &both(&next).await.1, &[]).await.status(), 200);
    // Only what came with that token.
    assert_eq!(get(&s.nobody(), &hers.1, &[]).await.status(), 200);
    let there = both(&ada.with_session().await).await;
    let session = ada.with_session().await;
    let out = both(&session).await;
    session.call("auth.logout", nothing()).await;
    over(&s, &out, "signed out").await;
    assert_eq!(send(&s, &there.0, "hi").await.status(), 200, "another session");

    let robot = s.bot("robot").await;
    let its = both(&robot).await;
    let hers = both(&ada).await;
    for user in ["ada", "robot"] {
        olga.call("user.deactivate", json!({"user": user})).await;
    }
    over(&s, &hers, "she is out").await;
    over(&s, &its, "it is out").await;

    // Whoever may not read the file any more gets nothing for it. An address that takes one is not about a channel.
    let ben = s.member("ben").await;
    let secret = s.private("secret", &[olga.id, ben.id]).await;
    let hidden = olga.upload("hidden", "", PNG).await;
    olga.call("message.send", json!({"channel": secret, "file_ids": [hidden]})).await;
    let (up, down) = (takes(&ben, json!({"name": "a"})).await, gives(&ben, hidden).await);
    assert_eq!(get(&s.nobody(), &down, &[]).await.status(), 200);
    olga.call("channel.remove_member", json!({"channel": secret, "user": "ben"})).await;
    assert_eq!(refused(get(&s.nobody(), &down, &[]).await).await, (404, GONE.into()));
    assert_eq!(send(&s, &up, "hi").await.status(), 200);

    // They are in memory only.
    let left = both(&ben).await;
    let s = s.restart().await;
    over(&s, &left, "a restart").await;
}

/// The same tries as with a session: testing.md, section 9.3.
#[tokio::test]
async fn an_address_is_no_way_around_the_checks() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let long = "é".repeat(300) + ".pdf";
    let end = "é".repeat(196) + ".pdf";
    for (typed, name) in [
        ("../../x", "x"),
        ("a/b", "b"),
        ("C:\\x", "x"),
        ("a\0b", "ab"),
        ("a\r\nSet-Cookie: x=1", "a Set-Cookie: x=1"),
        ("..", "file"),
        ("", "file"),
        (&long, &end),
    ] {
        let file: Value = send(&s, &takes(&ada, json!({"name": typed})).await, "hi").await.json().await.unwrap();
        assert_eq!(file["name"], name, "{typed:?}");
        let res = get(&s.nobody(), &gives(&ada, file["id"].as_i64().unwrap()).await, &[]).await;
        assert_eq!((res.status().as_u16(), res.headers().get("set-cookie")), (200, None), "{typed:?}");
        let way = header(&res, "content-disposition");
        assert!(way.is_ascii() && way.starts_with("attachment; filename=\""), "{way}");
        assert_eq!(way.matches('"').count(), 2, "{way}");
    }
    assert_eq!(on_disk(&s), [HI]);

    let page = &b"<!doctype html><script>window.pwned=1</script>"[..];
    let svg = &b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>window.pwned=1</script></svg>"[..];
    let binary = "application/octet-stream";
    for (bytes, said, kind, served, way) in [
        (page, "image/png", binary, binary, "attachment"),
        (page, "text/html", binary, binary, "attachment"),
        (&b"GIF89a/*<script>*/=1;alert(1)"[..], "text/javascript", "image/gif", "image/gif", "inline"),
        (svg, "image/svg+xml", "image/svg+xml", binary, "attachment"),
        (b"notes", "text/plain", "text/plain", binary, "attachment"),
        (b"notes", "a type", binary, binary, "attachment"),
    ] {
        let path = takes(&ada, json!({"name": "a", "type": said, "width": 5, "height": 5})).await;
        let file: Value = send(&s, &path, bytes).await.json().await.unwrap();
        assert_eq!((&file["type"], file["width"] == 5), (&json!(kind), kind.starts_with("image/")), "{said}");
        let res = get(&s.nobody(), &gives(&ada, file["id"].as_i64().unwrap()).await, &[]).await;
        assert_eq!(header(&res, "content-type"), served, "{said}");
        assert!(header(&res, "content-disposition").starts_with(way), "{said}");
        assert!(header(&res, "content-security-policy").ends_with("; sandbox"));
        assert_eq!(header(&res, "x-content-type-options"), "nosniff");
    }

    // A line that breaks half way leaves nothing, and the address takes the file at the second try.
    let (path, before) = (takes(&ada, json!({"name": "a"})).await, on_disk(&s).len());
    let mut tcp = TcpStream::connect(s.addr).await.unwrap();
    let head = format!("POST {path} HTTP/1.1\r\nhost: x\r\ncontent-length: 9000000\r\n\r\n");
    tcp.write_all(&[head.into_bytes(), vec![b'a'; 0x80000]].concat()).await.unwrap();
    let becomes = async |count: usize| {
        for _ in 0..500 {
            if on_disk(&s).len() == count {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("{:?}", on_disk(&s));
    };
    becomes(before + 1).await;
    assert_eq!(refused(send(&s, &path, "hi").await).await, ended(), "it is in use");
    drop(tcp);
    becomes(before).await;
    let mut tries = 0;
    while send(&s, &path, "hi").await.status() != 200 {
        tries += 1;
        assert!(tries < 100, "the address does not come back");
        sleep(Duration::from_millis(10)).await;
    }
}

/// `curl -F file=@plan.pdf` is how most people send a file. The form itself is none.
#[tokio::test]
async fn a_form_is_refused() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let form =
        "--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"plan.pdf\"\r\n\r\n%PDF-1.7\r\n--x--\r\n";
    let how = "Send the bytes of the file as the body, not as a form: curl --data-binary @plan.pdf";
    let path = takes(&ada, json!({"name": "plan.pdf"})).await;
    let key = path.split_once('?').unwrap().1;
    for query in ["?name=plan.pdf".to_string(), format!("?{key}")] {
        for kind in ["multipart/form-data; boundary=x", "Multipart/Form-Data"] {
            assert_eq!(refused(post(&ada, &query, Some(kind), form).await).await, (400, how.into()), "{query}");
        }
    }
    assert_eq!((on_disk(&s).len(), rows(&s).await), (0, json!(0)));
    // A web page that was saved as one file is none, whatever its parts look like.
    let file: Value = post(&ada, "?name=page.mhtml", Some("multipart/related"), form).await.json().await.unwrap();
    assert_eq!((&file["name"], &file["type"]), (&json!("page.mhtml"), &json!("multipart/related")));
    // The address still takes the file, and what `curl --data-binary` says by itself is no type.
    let form = Some("application/x-www-form-urlencoded");
    for query in [format!("?{key}"), "?name=notes".into()] {
        let file: Value = post(&ada, &query, form, "a=b&c").await.json().await.unwrap();
        assert_eq!(file["type"], "application/octet-stream", "{query}");
        let got = ada.call("file.download", json!({"file_id": file["id"], "inline": true})).await;
        assert_eq!((&got["content"], &got["content_is_base64"]), (&json!("a=b&c"), &json!(false)));
    }
}

/// Else somebody fills the memory of the server with them.
#[tokio::test]
async fn one_person_has_a_thousand_addresses() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await.keeping(), s.member("ben").await);
    let his = takes(&ben, json!({"name": "a"})).await;
    let first = takes(&ada, json!({"name": "a"})).await;
    s.clock().advance(Duration::from_millis(1));
    let second = takes(&ada, json!({"name": "a"})).await;
    for _ in 0..999 {
        takes(&ada, json!({"name": "a"})).await;
    }
    assert_eq!(refused(send(&s, &first, "hi").await).await, ended());
    for path in [second, his] {
        assert_eq!(send(&s, &path, "hi").await.status(), 200);
    }
}
