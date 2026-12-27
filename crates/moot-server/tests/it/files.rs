//! What people upload: contract.md, section 7, and testing.md, section 9.3. Who may read a file is in `access.rs` too.

use std::fs;
use std::path::Path;
use std::time::Duration;

use axum::http::Method;
use moot_server::events::Times;
use reqwest::Response;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

use crate::hostile::scripts;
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
    s.ask("SELECT json(count(*)) FROM files").await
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
    let mut request = client.request(Method::GET, &format!("/{}{url}", client.address));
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
        "size": PNG.len(), "width": 1600, "height": 1200, "url": "/files/1/Frame%20plan.png",
        "created_at": s.clock().now(),
    });
    assert_eq!(file, expected);
    let url = file["url"].as_str().unwrap();

    // Before it is sent it is hers alone.
    assert_eq!(get(&ada, url, &[]).await.status(), 200);
    assert_eq!(refused(get(&ben, url, &[]).await).await, (404, GONE.into()));
    ada.call("message.send", json!({"channel": "general", "files": [1]})).await;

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
        let res = get(client, &format!("/files/1/{name}"), &[]).await;
        assert_eq!((res.status().as_u16(), res.bytes().await.unwrap().as_ref()), (200, PNG));
    }
    for url in ["/files/2/x", "/files/0/x", "/files/-1/x", "/files/x/x", "/files/99999999999999999999/x"] {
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

    let head = ben.raw(ben.request(Method::HEAD, &format!("/test{url}"))).await;
    assert_eq!((head.status().as_u16(), header(&head, "content-length")), (200, "17"));
}

/// Longer than what is in memory at once, on the way in and on the way out.
#[tokio::test]
async fn a_large_file_is_whole() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let bytes: Vec<u8> = (0..3_000_000_u32).map(|i| (i % 251) as u8).collect();
    let id = ada.upload("large.bin", "application/zip", &bytes).await;
    let url = format!("/files/{id}/x");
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
        assert_eq!(url.matches('/').count(), 3, "{url}");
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
    assert_eq!(here, ["workspaces"]);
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
                get(&ada, &format!("/files/{id}/a.html"), &[("range", range)][..usize::from(!range.is_empty())]).await;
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

/// The same bytes are there once, for as long as one of them needs them.
#[tokio::test]
async fn the_same_bytes_from_two_people() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let mut messages = Vec::new();
    for client in [&ada, &ben] {
        let id = client.upload("hi.txt", "text/plain", b"hi").await;
        let sent = client.call("message.send", json!({"channel": "general", "text": "Look", "files": [id]})).await;
        messages.push(sent["id"].clone());
    }
    assert_eq!(on_disk(&s), [HI]);
    let mut events = ben.events().await;
    ada.call("message.delete", json!({"message_id": messages[0]})).await;
    let told = events.up_to_now().await;
    assert_eq!((types(&told), &told[0]["data"]["message"]["files"]), (vec!["message.deleted"], &json!([])));
    assert_eq!(refused(get(&ada, "/files/1/hi.txt", &[]).await).await, (404, GONE.into()));
    assert_eq!(get(&ada, "/files/2/hi.txt", &[]).await.text().await.unwrap(), "hi");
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
        client.call("message.send", json!({"channel": "general", "text": "Look", "files": [id]})).await;
    }
    ada.call("file.delete", json!({"file_id": 1})).await;
    assert_eq!(refused(get(&ada, "/files/1/hi.txt", &[]).await).await, (404, GONE.into()));
    assert_eq!(get(&ada, "/files/2/hi.txt", &[]).await.text().await.unwrap(), "hi");
    assert_eq!(on_disk(&s), [HI]);
    ben.call("file.delete", json!({"file_id": 2})).await;
    assert_eq!((on_disk(&s), rows(&s).await), (vec![], json!(0)));
}

/// One takes the bytes away while another brings the same ones.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_never_loses_its_bytes_to_a_delete() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await.keeping(), s.member("ben").await.keeping());
    for _ in 0..30 {
        let id = ada.upload("hi.txt", "text/plain", b"hi").await;
        let sent = ada.call("message.send", json!({"channel": "general", "files": [id]})).await;
        let (_, id) = tokio::join!(
            ada.call("message.delete", json!({"message_id": sent["id"]})),
            ben.upload("hi.txt", "text/plain", b"hi")
        );
        assert_eq!(get(&ben, &format!("/files/{id}/hi.txt"), &[]).await.status(), 200);
        let sent = ben.call("message.send", json!({"channel": "general", "files": [id]})).await;
        ben.call("message.delete", json!({"message_id": sent["id"]})).await;
        assert_eq!(on_disk(&s), [""; 0]);
    }
}

/// contract.md, section 2, "Clean-up".
#[tokio::test]
async fn cleans_up() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let sent = ada.upload("sent", "text/plain", b"sent").await;
    ada.call("message.send", json!({"channel": "general", "files": [sent]})).await;
    ada.upload("loose", "text/plain", b"loose").await;
    // Nobody sent this one either, but some bytes are those of the first.
    ada.upload("loose too", "text/plain", b"sent").await;
    let avatar = ada.upload("me.png", "image/png", PNG).await;
    ada.call("user.update", json!({"avatar": avatar})).await;
    // What a crash leaves, and something that is not ours.
    let files = s.dir().join("workspaces/1/files");
    let lost = format!("ab/ab{}", "0".repeat(62));
    fs::create_dir(files.join("ab")).unwrap();
    for name in ["tmp/half", &lost, "ab/notes.txt"] {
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
    assert_eq!((on_disk(&s).len(), rows(&s).await), (6, json!(4)));
    let s = later(s, Duration::from_secs(120)).await;
    assert!(!has(&s, "tmp/half") && !has(&s, &lost) && has(&s, "ab/notes.txt"), "{:?}", on_disk(&s));
    assert_eq!((on_disk(&s).len(), rows(&s).await), (4, json!(4)));

    let s = later(s, 23 * HOUR).await;
    assert_eq!((on_disk(&s).len(), rows(&s).await), (3, json!(2)));
    for (id, status) in [(1, 200), (2, 404), (3, 404), (4, 200)] {
        assert_eq!(get(&ada, &format!("/files/{id}/x"), &[]).await.status(), status, "{id}");
    }
}

/// A picture of somebody is for everybody here, and stays theirs.
#[tokio::test]
async fn an_avatar_is_for_everybody_here() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let id = ada.upload("me.png", "image/png", PNG).await;
    assert_eq!(ben.fails("file.show", json!({"file_id": id})).await.status, 404);
    ada.call("user.update", json!({"avatar": id})).await;
    assert_eq!(ben.call("file.show", json!({"file_id": id})).await["id"], id);
    let url = format!("/files/{id}/me.png");
    assert_eq!(get(&s.bot("bot").await, &url, &[]).await.status(), 200);
    assert_eq!(get(&s.nobody(), &url, &[]).await.status(), 401);
    let e = ada.fails("message.send", json!({"channel": "general", "files": [id]})).await;
    assert_eq!((e.status, e.message.as_str()), (404, GONE));
}

/// contract.md, section 4, `user.update`: only an upload of one's own that is nowhere yet, and only a picture that is not large.
#[tokio::test]
async fn what_can_be_a_picture_of_somebody() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.admin("ben").await);
    let bot = s.bot("bot").await;
    let no = async |client: &Client, id: i64, status: u16, message: &str| {
        let e = client.fails("user.update", json!({"avatar": id})).await;
        assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (status, message, Some("avatar")));
    };
    let mut events = ben.events().await;

    // Somebody else's, one that is on a message, one that is a picture of somebody already, and none at all.
    let hers = ada.upload("me.png", "image/png", PNG).await;
    no(&ben, hers, 404, GONE).await;
    let sent = ada.upload("sent.png", "image/png", PNG).await;
    ada.call("message.send", json!({"channel": "general", "files": [sent]})).await;
    no(&ada, sent, 404, GONE).await;
    let of_the_bot = ben.upload("bot.png", "image/png", PNG).await;
    ben.call("user.update", json!({"user": bot.id, "avatar": of_the_bot})).await;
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
        ada.call("user.update", json!({"avatar": id})).await;
    }
}

/// The one before goes, with its bytes when nobody else needs them.
#[tokio::test]
async fn a_new_picture_takes_the_place_of_the_old_one() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let first = ada.upload("me.png", "image/png", PNG).await;
    let me = ada.call("user.update", json!({"avatar": first})).await;
    assert_eq!(me["user"]["avatar_url"], format!("/files/{first}/me.png"));
    let second = ada.upload("Me now.gif", "image/gif", b"GIF89a").await;
    let me = ada.call("user.update", json!({"avatar": second})).await;
    assert_eq!(me["user"]["avatar_url"], format!("/files/{second}/Me%20now.gif"));
    assert_eq!(get(&ben, &format!("/files/{first}/me.png"), &[]).await.status(), 404);
    assert_eq!(get(&ben, &format!("/files/{second}/x"), &[]).await.bytes().await.unwrap(), &b"GIF89a"[..]);
    assert_eq!((on_disk(&s).len(), rows(&s).await), (1, json!(1)));

    // The same one again changes nothing. Another change leaves it.
    let mut events = ben.events().await;
    assert_eq!(ada.call("user.update", json!({"avatar": second})).await, me);
    assert!(events.up_to_now().await.is_empty());
    ada.call("user.update", json!({"status": "Out"})).await;
    assert_eq!(get(&ben, &format!("/files/{second}/x"), &[]).await.status(), 200);

    // Ben has a file with the same bytes: his stays.
    let his = ben.upload("same.gif", "image/gif", b"GIF89a").await;
    assert_eq!(ada.call("user.update", json!({"remove_avatar": true})).await["user"]["avatar_url"], json!(null));
    assert_eq!(get(&ada, &format!("/files/{second}/x"), &[]).await.status(), 404);
    assert_eq!(get(&ben, &format!("/files/{his}/x"), &[]).await.status(), 200);
    assert_eq!((on_disk(&s).len(), rows(&s).await), (1, json!(1)));
}

#[tokio::test]
async fn a_file_whose_bytes_are_lost_is_gone() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let id = ada.upload("hi.txt", "text/plain", b"hi").await;
    fs::remove_file(s.dir().join("workspaces/1/files").join(HI)).unwrap();
    assert_eq!(refused(get(&ada, &format!("/files/{id}/x"), &[]).await).await, (404, GONE.into()));
    // The same bytes again bring it back.
    ada.upload("hi.txt", "text/plain", b"hi").await;
    assert_eq!(get(&ada, &format!("/files/{id}/x"), &[]).await.status(), 200);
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
    let (_, _, mia) = s.nobody().at("harbour-bikes").sign_in("auth.demo", json!({"handle": "mia"})).await;
    let mia = mia.at("harbour-bikes");
    let id = mia.upload("hi.txt", "text/plain", b"hi").await;
    let res = get(&mia, &format!("/files/{id}/hi.txt"), &[("range", "bytes=1-")]).await;
    assert_eq!((res.status().as_u16(), res.text().await.unwrap().as_str()), (206, "i"));
    let sent = mia.call("message.send", json!({"channel": "general", "files": [id]})).await;
    mia.call("message.delete", json!({"message_id": sent["id"]})).await;
    assert_eq!(get(&mia, &format!("/files/{id}/hi.txt"), &[]).await.status(), 404);
    assert_eq!(fs::read_dir(s.dir()).unwrap().count(), 0);
}
