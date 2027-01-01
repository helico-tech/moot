//! The event stream. Most events here go in through the store: which ones there are, and for whom, is up to the test.

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use axum::http::Method;
use futures_util::future::join_all;
use moot_api::{EventBody, Time, Workspace};
use moot_server::events::Times;
use moot_server::store::{self, Sent, Store};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::numbers;
use crate::server::{Client, Events, Options, TestServer, names, nothing};
use crate::signing_in::{self, another, with_link};

const PING: Duration = Duration::from_millis(50);

/// A server that pings often, and else has the real times.
async fn quick_pings() -> TestServer {
    TestServer::with(Options { times: Times { ping: PING, ..Default::default() }, ..Default::default() }).await
}

fn event(channel_id: Option<i64>, user_id: Option<i64>, name: &str) -> Sent {
    let workspace =
        Workspace { id: 1, address: "test".into(), name: name.into(), general_channel_id: 1, created_at: Time(0) };
    Sent { channel_id, user_id, body: EventBody::WorkspaceUpdated { workspace } }
}

/// Stores events as an operation does.
async fn send(s: &TestServer, events: Vec<Sent>) {
    let write = s.app.store.write(move |_, out| {
        out.events = events;
        Ok(())
    });
    write.await.unwrap();
}

/// An event for everyone.
pub async fn tell(s: &TestServer, name: &str) {
    send(s, vec![event(None, None, name)]).await;
}

/// Changes what no operation can change yet, and has the streams of these users look themselves up again.
async fn sql(s: &TestServer, sql: String, check: Vec<i64>) {
    write(&s.app.store, sql, check).await;
}

/// The same in the server's database, for the streams of these accounts.
async fn server_sql(s: &TestServer, sql: String, check: Vec<i64>) {
    write(&s.server.accounts, sql, check).await;
}

async fn write(store: &Arc<Store>, sql: String, check: Vec<i64>) {
    let change = store.write(move |tx, out| {
        out.check = check;
        Ok(tx.execute_batch(&sql)?)
    });
    change.await.unwrap();
}

/// Keeps one of the four readers of a store until the sender is dropped.
async fn hold_a_reader(store: &Arc<Store>) -> mpsc::Sender<()> {
    let (free, freed) = mpsc::channel();
    let (held, holds) = oneshot::channel();
    let store = store.clone();
    tokio::spawn(async move {
        let hold = store.read(move |_| {
            let _ = held.send(());
            let _ = freed.recv();
            Ok(())
        });
        hold.await
    });
    holds.await.unwrap();
    free
}

/// What a client that comes back with `since` gets until it is up to date, and its new place.
async fn missed(client: &Client, since: i64) -> (Vec<Value>, i64) {
    let mut all = client.events_since(since).await.until(|e| e["type"] == "ping").await;
    let ping = all.pop().unwrap();
    // Who is there comes last, right before the first ping.
    let there = json!({"type": "presence", "at": ping["at"], "data": {"active_user_ids": []}});
    assert_eq!(all.pop().unwrap(), there);
    assert_eq!(ping["data"]["version"], env!("CARGO_PKG_VERSION"));
    (all, ping["seq"].as_i64().unwrap())
}

fn close(code: u16, reason: &str) -> (u16, String) {
    (code, reason.to_string())
}

/// The end of a stream belongs to the upgrade, and only a warning names the reader.
async fn logged_close(events: &Events, reason: &str, sent: i64, cut: Option<i64>) -> Value {
    let lines = numbers::lines_of(&events.number).await;
    let closed: Vec<_> = lines.iter().filter(|line| line["event"] == "stream.closed").collect();
    assert_eq!(closed.len(), 1, "{lines:?}");
    let one = closed[0];
    assert_eq!((&one["reason"], &one["sent"]), (&json!(reason), &json!(sent)));
    assert!(one["seconds"].is_u64() && one["user"].is_null() && one["account"].is_null() && one["token"].is_null());
    let warnings: Vec<_> = lines.iter().filter(|line| line["event"] == "stream.cut").collect();
    assert_eq!(warnings.len(), usize::from(cut.is_some()), "{lines:?}");
    if let Some(user) = cut {
        let line = warnings[0];
        assert_eq!((&line["reason"], &line["user"], &line["workspace"]), (&json!(reason), &json!(user), &json!(1)));
        return line["cause"].clone();
    }
    Value::Null
}

fn seqs(events: &[Value]) -> Vec<i64> {
    events.iter().map(|e| e["seq"].as_i64().unwrap()).collect()
}

/// Reads events 1, 2, 3 and so on until the server closes: the last one, and why.
async fn read_out(events: &mut Events) -> (i64, (u16, String)) {
    let mut last = 0;
    loop {
        match events.frame().await {
            Ok(e) => assert_eq!(e["seq"], last + 1),
            Err(why) => return (last, why),
        }
        last += 1;
    }
}

/// Five events, each for other people. Ada may see 1, 2 and 5, Ben 1, 2, 3 and 4.
async fn five(s: &TestServer, ada: &Client, ben: &Client) {
    let secret = s.private("secret", &[ben.id]).await;
    let events = vec![
        event(None, None, "everyone"),
        event(Some(s.general), None, "general"),
        event(Some(secret), None, "secret"),
        event(None, Some(ben.id), "ben"),
        // As when Ben takes Ada out of the channel: she is not in it any more and still hears it.
        event(Some(secret), Some(ada.id), "secret and ada"),
    ];
    send(s, events).await;
}

#[tokio::test]
async fn resume() {
    let s = TestServer::start().await;
    let (ada, ben, bot) = (s.member("ada").await, s.member("ben").await, s.bot("bot").await);
    five(&s, &ada, &ben).await;

    let (events, place) = missed(&ada, 0).await;
    assert_eq!(names(&events), ["everyone", "general", "secret and ada"]);
    assert_eq!(seqs(&events), [1, 2, 5]);
    assert_eq!(place, 5);
    // The place of a reader moves on past what was for others.
    let (events, place) = missed(&ben, 2).await;
    assert_eq!((names(&events), place), (vec!["secret", "ben", "secret and ada"], 5));
    let (events, place) = missed(&bot, 1).await;
    assert_eq!((names(&events), place), (vec![], 5));

    let s = s.restart().await;
    // More than two pages, and every second one is for someone else.
    let many = (0..2100).map(|i| event(None, (i % 2 == 1).then_some(ben.id), "many")).collect();
    send(&s, many).await;
    let (events, place) = missed(&ada, 5).await;
    assert_eq!(seqs(&events), (6..2106).step_by(2).collect::<Vec<_>>());
    assert_eq!(place, 2105);
    let (events, _) = missed(&ada, 2105).await;
    assert!(events.is_empty());
}

#[tokio::test]
async fn live_events_go_to_those_they_are_for() {
    let s = TestServer::start().await;
    let (ada, ben, bot) = (s.member("ada").await, s.member("ben").await, s.bot("bot").await);
    let mut open = [ada.events().await, ben.events().await, bot.events().await];
    five(&s, &ada, &ben).await;

    let mut got = Vec::new();
    for stream in &mut open {
        got.push(stream.up_to_now().await);
    }
    assert_eq!(names(&got[0]), ["everyone", "general", "secret and ada"]);
    assert_eq!(names(&got[1]), ["everyone", "general", "secret", "ben", "secret and ada"]);
    assert_eq!(names(&got[2]), ["everyone"]);
    // Whoever comes later gets the same frames from the database.
    assert_eq!(missed(&ben, 0).await.0[..5], got[1]);

    let now = s.clock().now().0;
    let first = &got[0][0];
    assert_eq!((&first["seq"], &first["type"], &first["at"]), (&1.into(), &"workspace.updated".into(), &now.into()));
}

#[tokio::test]
async fn the_place_moves_on_past_live_events_for_others() {
    let s = quick_pings().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let mut events = ada.events().await;
    send(&s, vec![event(None, Some(ben.id), "ben")]).await;
    let got = timeout(Duration::from_secs(2), events.until(|e| e["seq"] == 1)).await.expect("her place stays behind");
    assert!(got.iter().all(|e| e["type"] == "ping"), "{got:?}");
}

#[tokio::test]
async fn without_since_the_place_is_the_newest_event() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let mut events = ada.stream("").await;
    assert_eq!(events.next("ping").await["seq"], 0);
    tell(&s, "one").await;
    assert_eq!(names(&[events.frame().await.unwrap()]), ["one"]);
    let mut events = ada.stream("").await;
    assert_eq!(events.next("ping").await["seq"], 1);
}

/// 20 writers at once, and 20 clients that connect meanwhile and have 2 000 older events to read first.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_falls_between_the_stored_and_the_live_events() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    send(&s, (0..2000).map(|_| event(None, None, "older")).collect()).await;
    let write = async || {
        for _ in 0..10 {
            tell(&s, "one of many").await;
        }
    };
    let read = async |start: i64| {
        while s.app.store.read(store::newest_seq).await.unwrap() < start {
            tokio::task::yield_now().await;
        }
        let mut events = ada.events_since(0).await.until(|e| e["type"] != "ping" && e["seq"] == 2200).await;
        events.retain(|e| !["presence", "ping"].contains(&e["type"].as_str().unwrap()));
        assert_eq!(seqs(&events), (1..=2200).collect::<Vec<_>>(), "connected at event {start}");
    };
    tokio::join!(join_all((0..20).map(|_| write())), join_all((0..20).map(|i| read(2000 + i * 9))));
}

/// As the web app starts: `client.boot`, then the stream from its `seq`, then what there was before.
#[tokio::test(flavor = "multi_thread")]
async fn boot_then_stream_misses_nothing() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let write = async || {
        for _ in 0..20 {
            ben.call("message.send", json!({"channel": s.general, "text": "one of many"})).await;
        }
    };
    let read = async |start: i64| {
        while s.app.store.read(store::newest_seq).await.unwrap() < start {
            tokio::task::yield_now().await;
        }
        let boot = ada.call("client.boot", nothing()).await;
        let mut stream = ada.events_since(boot["seq"].as_i64().unwrap()).await;
        let general = &boot["channels"][0];
        let newest = general["last_message_id"].as_i64().unwrap_or(0);
        assert_eq!(general["me"]["counted_to"], newest);
        assert_eq!(general["me"]["unread_count"], newest.min(100));

        let page = ada.call("message.list", json!({"channel": s.general, "before": newest + 1, "limit": 200})).await;
        let mut ids: Vec<_> = page["items"].as_array().unwrap().iter().map(|m| m["id"].as_i64().unwrap()).collect();
        if newest < 200 {
            let live = stream.until(|e| e["data"]["message"]["id"] == 200).await;
            ids.extend(live.iter().filter_map(|e| e["data"]["message"]["id"].as_i64()));
        }
        assert_eq!(ids, (1..=200).collect::<Vec<_>>(), "it started at event {start}");
    };
    tokio::join!(join_all((0..10).map(|_| write())), join_all((0..20).map(|i| read(i * 9))));
}

/// The message is written before its event: an error between the two takes both back.
#[tokio::test]
async fn a_failed_operation_writes_nothing() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let mut events = ada.events().await;
    let hello = json!({"channel": "general", "text": "Hello", "nonce": "1"});
    let breaks = "CREATE TRIGGER breaks BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'on purpose'); END";
    sql(&s, breaks.into(), vec![]).await;
    let e = ada.fails("message.send", hello.clone()).await;
    assert_eq!((e.status, e.message.as_str()), (500, "That didn’t work. Try again."));
    assert_eq!(ada.call("message.list", json!({"channel": "general"})).await["items"], json!([]));

    // The same one again: nothing of the first try is in its way.
    sql(&s, "DROP TRIGGER breaks".into(), vec![]).await;
    let sent = ada.call("message.send", hello).await;
    let heard = events.up_to_now().await;
    assert_eq!((heard.len(), &heard[0]["seq"], &heard[0]["data"]["message"]), (1, &json!(1), &sent));
}

#[tokio::test]
async fn a_restart_replays_only_the_committed_message() {
    let s = TestServer::start().await;
    tell(&s, "before").await;
    let since = s.owner().call("client.boot", nothing()).await["seq"].as_i64().unwrap();
    let sent = s.owner().call("message.send", json!({"channel": "general", "text": "Keep this"})).await;

    // Both rows are in the transaction when it fails.
    let breaks = "CREATE TRIGGER breaks AFTER INSERT ON events BEGIN SELECT RAISE(ABORT, 'on purpose'); END";
    sql(&s, breaks.into(), vec![]).await;
    let failed = s.owner().fails("message.send", json!({"channel": "general", "text": "Not this"})).await;
    assert_eq!(failed.status, 500);

    let s = s.restart().await;
    let listed = s.owner().call("message.list", json!({"channel": "general"})).await;
    assert_eq!(listed["items"], json!([sent]));
    let (events, place) = missed(&s.owner(), since).await;
    assert_eq!((seqs(&events), place), (vec![since + 1], since + 1));
    assert_eq!(events[0]["type"], "message.created");
    assert_eq!(events[0]["data"]["message"], sent);
    assert_eq!(missed(&s.owner(), place).await, (vec![], place));
}

#[tokio::test]
async fn a_failed_write_leaves_no_event() {
    let s = TestServer::start().await;
    let mut events = s.member("ada").await.events().await;
    let failed = s.app.store.write(|tx, out| {
        out.events.push(event(None, None, "failed"));
        tx.execute_batch("UPDATE workspace SET name = 'failed'; UPDATE nothing SET x = 1")?;
        Ok(())
    });
    assert!(failed.await.is_err());
    let broken = s.app.store.write(|tx, _| -> store::Result<()> {
        tx.execute_batch("UPDATE workspace SET name = 'broken'")?;
        panic!("this write breaks on purpose");
    });
    assert!(broken.await.is_err());

    // The store goes on after both, and the first event is number 1.
    tell(&s, "worked").await;
    let e = events.frame().await.unwrap();
    assert_eq!((names(std::slice::from_ref(&e)), &e["seq"]), (vec!["worked"], &1.into()));
    let name = s.app.store.read(|tx| Ok(tx.query_row("SELECT name FROM workspace", [], |r| r.get::<_, String>(0))?));
    assert_eq!(name.await.unwrap(), "Test");
}

#[tokio::test]
async fn closes_with_1000_when_since_is_out_of_range() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    // Nothing has happened yet: only 0 is a place.
    assert_eq!(missed(&ada, 0).await.1, 0);
    for _ in 0..5 {
        tell(&s, "an event").await;
    }
    sql(&s, "DELETE FROM events WHERE seq < 4".into(), vec![]).await;

    assert_eq!(seqs(&missed(&ada, 3).await.0), [4, 5]);
    for since in [2, 0, -1, i64::MIN, 6, i64::MAX] {
        let mut events = ada.events_since(since).await;
        let reset = events.frame().await.unwrap();
        assert_eq!(reset, serde_json::json!({"type": "reset", "at": s.clock().now(), "data": {}}));
        assert_eq!(events.frame().await.unwrap_err(), close(1000, "reset"));
    }
}

const DAY: Duration = Duration::from_secs(86_400);

/// A tab that slept for a month: what it missed is gone, so it is told to start over.
#[tokio::test]
async fn reset() {
    let s = numbers::server().await;
    let ada = s.member("ada").await;
    for text in ["one", "two", "three"] {
        ada.call("message.send", json!({"channel": "general", "text": text})).await;
    }
    s.clock().advance(31 * DAY);
    // Age alone does not lose a place. The restart runs the clean-up with the test clock.
    assert_eq!(seqs(&missed(&ada, 1).await.0), [2, 3]);
    let s = s.restart().await;

    let mut events = ada.events_since(1).await;
    assert_eq!(events.frame().await.unwrap(), json!({"type": "reset", "at": s.clock().now(), "data": {}}));
    assert_eq!(events.frame().await.unwrap_err(), close(1000, "reset"));
    logged_close(&events, "reset", 1, None).await;
    // The newest event stays, so the next one has the next number, and who was up to date still is.
    assert_eq!(seqs(&missed(&ada, 2).await.0), [3]);
    tell(&s, "four").await;
    assert_eq!(seqs(&missed(&ada, 3).await.0), [4]);
}

/// contract.md, section 2, "Clean-up". Without a restart: a server that runs for months cleans up too.
#[tokio::test]
async fn cleans_up_while_it_runs() {
    let times = Times { clean_up: Duration::from_millis(20), ..Default::default() };
    let s = TestServer::with(Options { times, ..Default::default() }).await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    s.setup_token().await;
    let made = async |days: i64, max_uses: i64| {
        ada.call("invite.create", json!({"days": days, "max_uses": max_uses})).await["invite"]["id"].clone()
    };
    let (short, long, revoked) = (made(1, 10).await, made(30, 10).await, made(30, 10).await);
    ada.call("invite.revoke", json!({"invite_id": revoked})).await;
    tell(&s, "old").await;
    /// What is left, as soon as there is something else than before.
    const LEFT: &str = "SELECT json_object(
        'events', json((SELECT json_group_array(seq) FROM events)),
        'invites', json((SELECT json_group_array(id) FROM (SELECT id FROM invites ORDER BY id))))";
    const LEFT_THERE: &str = "SELECT json_object(
        'sessions', (SELECT count(*) FROM sessions),
        'setup', (SELECT count(*) FROM links WHERE kind = 'setup'))";
    let left = async || {
        let (mut left, there) = (s.ask(LEFT).await, s.ask_server(LEFT_THERE).await);
        left.as_object_mut().unwrap().extend(there.as_object().cloned().unwrap());
        left
    };
    let becomes = async |what: Value| {
        let there = async {
            while left().await != what {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let done = timeout(Duration::from_secs(5), there).await.is_ok();
        assert!(done, "{} is left, and not {what}", left().await);
    };

    s.clock().advance(29 * DAY);
    tell(&s, "younger").await;
    ben.call("client.boot", nothing()).await; // a use of his session
    becomes(json!({"events": [1, 2], "sessions": 3, "invites": [short, long, revoked], "setup": 1})).await;
    // 30 days: the first event, and the invite that was cancelled on the first day.
    s.clock().advance(DAY);
    becomes(json!({"events": [2], "sessions": 3, "invites": [short, long], "setup": 1})).await;
    // 31: the one that worked for a day.
    s.clock().advance(DAY);
    becomes(json!({"events": [2], "sessions": 3, "invites": [long], "setup": 1})).await;
    // 90: the sessions that nobody has used since the first day. The newest event stays, however old, and so does the link
    // that never expires.
    s.clock().advance(59 * DAY);
    becomes(json!({"events": [2], "sessions": 1, "invites": [], "setup": 1})).await;
    ben.call("client.boot", nothing()).await;
}

#[test]
fn disk_full() {
    // The disk probe and its once-a-day warning belong to the process, not to one test server.
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "events::disk_full_alone", "--ignored", "--nocapture"])
        .output()
        .unwrap();
    assert!(run.status.success(), "{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
}

#[tokio::test]
#[ignore = "disk_full runs this with its own disk probe"]
async fn disk_full_alone() {
    let s = crate::numbers::server().await;
    moot_server::log::disk::check(s.dir());
    let ada = s.member("ada").await;
    let hello = ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
    let mut events = ada.events().await;
    // Using her session wants to write too: that must not keep her from reading.
    s.clock().advance(Duration::from_secs(2 * 3600));
    // No more pages than there are.
    sql(&s, "PRAGMA max_page_count = 1".into(), vec![]).await;
    let long = json!({"channel": "general", "text": "x".repeat(8000)});
    let mut full = 0;
    for _ in 0..3 {
        // The first ones can still find room in a page that is there.
        let send = ada.request(Method::POST, "/test/api/v1/message.send").json(&long);
        let res = ada.raw(send).await;
        if res.status() == 200 {
            assert_eq!(full, 0, "there was room again");
            continue;
        }
        full += 1;
        assert_eq!(res.status(), 503);
        let body: Value = res.json().await.unwrap();
        let text = "The server’s disk is full. Ask the person who runs it to make room.";
        assert_eq!((&body["error"]["code"], &body["error"]["message"]), (&json!("unavailable"), &json!(text)));
    }
    assert!(full > 0, "the database is not full");
    // A file without a row does not stay either.
    let files = s.dir().join("workspaces/1/files");
    let mut uploads = 0;
    let refused = loop {
        let path = format!("/test/api/v1/files?name={}{uploads}", "x".repeat(190));
        let res = ada.raw(ada.request(Method::POST, &path).body(format!("file {uploads}"))).await;
        if res.status() != 200 {
            break res;
        }
        uploads += 1;
        assert!(uploads < 100, "there is always room for a file");
    };
    assert_eq!(refused.status(), 503);
    let body: Value = refused.json().await.unwrap();
    let text = "The server’s disk is full. Ask the person who runs it to make room.";
    assert_eq!((&body["error"]["code"], &body["error"]["message"]), (&json!("unavailable"), &json!(text)));
    let folders = std::fs::read_dir(files).unwrap().map(|folder| folder.unwrap().path());
    assert_eq!(folders.map(|folder| std::fs::read_dir(folder).unwrap().count()).sum::<usize>(), uploads);
    assert_eq!(s.ask("SELECT json(count(*)) FROM files").await, uploads);
    let before = ada.call("message.list", json!({"channel": "general"})).await["items"].as_array().unwrap().len();
    assert_eq!(before, 1 + 3 - full);
    // The failed sends and upload together are one error, with no repeats waiting to be written.
    let lines = crate::numbers::lines(|line| line["event"] == "server.disk_full").await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["level"], "error");
    assert_eq!(lines[0]["what"], "data");
    assert_eq!(lines[0]["free"], moot_server::log::disk::free());
    let problems = moot_server::log::problems();
    let disk = problems.iter().find(|one| one.event == "server.disk_full").unwrap();
    assert_eq!(disk.count, 1);

    sql(&s, "PRAGMA max_page_count = 1000000".into(), vec![]).await;
    let sent = ada.call("message.send", long).await;
    let list = ada.call("message.list", json!({"channel": "general"})).await;
    let items = list["items"].as_array().unwrap();
    assert_eq!((items.len(), &items[0], items.last().unwrap()), (before + 1, &hello, &sent));
    // Of those that failed nobody is told.
    assert_eq!(events.up_to_now().await.len(), items.len() - 1);
}

#[tokio::test]
async fn closes_with_1001_when_the_server_stops() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let (mut one, mut two) = (ada.events().await, ada.with_token().await.events().await);
    let (_dir, one, two) = tokio::join!(s.stop(), one.closed(), two.closed());
    assert_eq!((one, two), (close(1001, "restarting"), close(1001, "restarting")));
}

/// Else the process ends before all of many clients have their close, and the rest see a broken connection.
#[tokio::test]
async fn a_stop_waits_for_the_answer_to_a_close() {
    let stop = Duration::from_millis(300);
    let s = TestServer::with(Options { times: Times { stop, ..Default::default() }, ..Default::default() }).await;
    let ada = s.member("ada").await.with_token().await;
    let _stream = mute(&s, &ada).await;
    let start = Instant::now();
    s.stop().await;
    assert!(start.elapsed() >= stop, "it stopped after {:?}", start.elapsed());
}

#[tokio::test]
async fn a_stop_does_not_wait_for_ever() {
    let times = Times { stop: Duration::from_millis(200), ..Default::default() };
    let s = TestServer::with(Options { times, ..Default::default() }).await;
    let ada = s.member("ada").await.with_token().await;
    // One never answers the close of its stream, the other never ends its request.
    let _stream = mute(&s, &ada).await;
    let mut half = TcpStream::connect(s.addr).await.unwrap();
    half.write_all(b"POST /api/v1/x HTTP/1.1\r\nhost: x\r\n").await.unwrap();
    timeout(Duration::from_secs(2), s.stop()).await.expect("the server still runs");
}

#[tokio::test]
async fn closes_with_1001_when_the_database_fails() {
    numbers::listen();
    let s = quick_pings().await;
    let ada = s.member("ada").await;
    let mut open = ada.events().await;

    sql(&s, "ALTER TABLE events RENAME TO away".into(), vec![]).await;
    let mut broken = ada.events_since(0).await;
    assert_eq!(broken.closed().await, close(1001, "restarting"));
    let cause = logged_close(&broken, "read_failed", 0, Some(ada.id)).await;
    assert!(cause.as_str().unwrap().contains("no such table"), "{cause}");
    assert_eq!(ada.stream("").await.closed().await, close(1001, "restarting"));
    server_sql(&s, "ALTER TABLE sessions RENAME TO gone".into(), vec![ada.account]).await;
    assert_eq!(ada.stream("").await.closed().await, close(1001, "restarting"));

    // Not being able to look is no sign-out.
    for _ in 0..3 {
        open.next("ping").await;
    }
}

#[tokio::test]
async fn closes_with_4400_when_since_is_not_a_number() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    for query in ["?since=", "?since=x", "?since=1.5", "?since=9223372036854775808", "?since=1&since=2", "?since=%ff"] {
        assert_eq!(ada.stream(query).await.closed().await, close(4400, "bad since"), "{query}");
    }
}

#[tokio::test]
async fn closes_with_4401_when_nobody_is_signed_in() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let bot = s.bot("bot").await;
    let out = close(4401, "signed out");
    assert_eq!(s.nobody().events_since(0).await.closed().await, out);

    // A cookie's value is no token, and a token no cookie. With a token the cookie does not count.
    let secret = ada.secret();
    let token = bot.header("authorization").split_once(' ').unwrap().1.to_string();
    let wrong = [
        ada.clone().without("cookie").with("authorization", &format!("Bearer {secret}")),
        ada.clone().with("authorization", &format!("Bearer {secret}")),
        ada.clone().with("authorization", "Bearer "),
        ada.clone().with_cookie(&token),
        // The name on another port, and the one from before 0.5.0.
        ada.clone().with("cookie", &format!("moot_session_1={secret}")),
        ada.clone().with("cookie", &format!("moot_session={secret}")),
        ada.clone().with_cookie(""),
        ada.clone().with("cookie", &format!("other={secret}")),
        bot.clone().with("authorization", &format!("Basic {token}")),
    ];
    for (i, client) in wrong.iter().enumerate() {
        assert_eq!(client.stream("").await.closed().await, out, "case {i}");
    }
    // What a proxy in front asks for does not hide the cookie, nor do other cookies.
    let cookies = format!("a=1; {}; b=2", ada.header("cookie"));
    ada.clone().with("authorization", "Basic YTpi").with("cookie", &cookies).events().await;
}

#[tokio::test]
async fn a_session_ends_90_days_after_its_last_use() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    s.clock().advance(Duration::from_secs(90 * 86_400 - 1));
    ada.events().await;
    s.clock().advance(Duration::from_secs(1));
    assert_eq!(ada.stream("").await.closed().await, close(4401, "signed out"));
}

#[tokio::test]
async fn closes_with_4401_at_once_when_the_session_or_token_ends() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let (mut session, mut token) = (ada.events().await, ada.with_token().await.events().await);
    let mut other = ben.events().await;

    server_sql(&s, format!("DELETE FROM sessions WHERE account_id = {}", ada.account), vec![ada.account]).await;
    assert_eq!(session.closed().await, close(4401, "signed out"));
    tell(&s, "after the session").await;
    assert_eq!(names(&[token.frame().await.unwrap()]), ["after the session"]);

    sql(&s, format!("DELETE FROM tokens WHERE user_id = {}", ada.id), vec![ada.id]).await;
    assert_eq!(token.closed().await, close(4401, "signed out"));

    // Somebody else's stays.
    assert_eq!(names(&[other.frame().await.unwrap()]), ["after the session"]);
}

/// The operations that end a session or a token, one case for each: contract.md, section 5.
#[tokio::test]
async fn ends_with_its_session() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let sign_in = async || {
        s.clock().advance(Duration::from_secs(1));
        with_link(&s, &s.nobody(), &ada).await
    };

    // `auth.use_link`, for the 51st: the one used longest ago ends.
    let (mut oldest, mut token) = (ada.events().await, ada.with_token().await.events().await);
    let mut next = sign_in().await.events().await;
    for _ in 0..48 {
        sign_in().await;
    }
    tell(&s, "all 50 work").await;
    assert_eq!(names(&[oldest.frame().await.unwrap()]), ["all 50 work"]);
    sign_in().await;
    assert_eq!(oldest.closed().await, close(4401, "signed out"));
    tell(&s, "the others stay").await;
    for stream in [&mut next, &mut token] {
        assert_eq!(names(&stream.until(|e| e["seq"] == 2).await), ["all 50 work", "the others stay"]);
    }

    // `auth.logout`: all streams of this browser, and no other.
    let other = s.workspace("other").await;
    other.member("ben").await;
    let ada_there = other.member("ada").await;
    let browser = ada.with_session().await;
    let (mut tab, mut other_tab) = (browser.events().await, browser.events().await);
    // The one of another workspace too, where she is somebody else by number.
    let mut there = browser.at("other").events().await;
    let mut there_too = ada_there.events().await;
    assert_ne!(ada_there.account, ada_there.id);
    browser.call("auth.logout", nothing()).await;
    for stream in [&mut tab, &mut other_tab, &mut there] {
        assert_eq!(stream.closed().await, close(4401, "signed out"));
    }
    assert_eq!(browser.stream("").await.closed().await, close(4401, "signed out"));
    tell(&s, "nor does this").await;
    for stream in [&mut next, &mut token] {
        assert_eq!(names(&[stream.next("workspace.updated").await]), ["nor does this"]);
    }
    ada_there.call("message.send", json!({"channel": "general", "text": "nor this"})).await;
    there_too.next("message.created").await;

    // `auth.revoke_session`: from another browser, in both workspaces, and no other session.
    let lost = ada.with_session().await;
    let (mut here, mut there) = (lost.events().await, lost.at("other").events().await);
    let all = lost.call("auth.list_sessions", nothing()).await;
    let session = all["items"].as_array().unwrap().iter().find(|one| one["current"] == true).unwrap();
    ada_there.call("auth.revoke_session", json!({"session_id": session["id"]})).await;
    for stream in [&mut here, &mut there] {
        assert_eq!(stream.closed().await, close(4401, "signed out"));
    }
    for stream in [&mut token, &mut there_too] {
        assert!(stream.up_to_now().await.is_empty());
    }

    // `auth.finish` and `auth.use_link` for one more: the same.
    let (key, _, cleo) = another(&s.member("cleo").await, "Phone").await;
    let mut streams = vec![cleo.events().await];
    for i in 0..49 {
        s.clock().advance(Duration::from_secs(1));
        let browser = with_link(&s, &s.nobody(), &cleo).await;
        if i < 2 {
            streams.push(browser.events().await);
        }
    }
    s.clock().advance(Duration::from_secs(1));
    signing_in::sign_in(&s.nobody(), &key).await;
    assert_eq!(streams.remove(0).closed().await, close(4401, "signed out"));
    s.clock().advance(Duration::from_secs(1));
    with_link(&s, &s.nobody(), &cleo).await;
    assert_eq!(streams.remove(0).closed().await, close(4401, "signed out"));
    assert!(streams[0].up_to_now().await.is_empty());

    // `passkey.delete`: all others of the account, in both workspaces, but not the browser that asks. Also one that was opened with
    // it and then used a link: nothing says any more that it was.
    let (dora, eli) = (s.member("dora").await, s.member("eli").await);
    other.member("dora").await;
    let (phone, lost, dora) = another(&dora, "Phone").await;
    let thief = signing_in::sign_in(&s.nobody(), &phone).await;
    let hidden = with_link(&s, &signing_in::sign_in(&s.nobody(), &phone).await, &dora).await;
    let own = signing_in::sign_in(&dora, &phone).await;
    another(&with_link(&s, &s.nobody(), &dora).await, "Laptop").await;
    let mut end = Vec::new();
    for client in [&thief, &hidden] {
        end.extend([client.events().await, client.at("other").events().await]);
    }
    let mut stay = [own.events().await, own.with_token().await.events().await, eli.events().await];
    own.call("passkey.delete", json!({"passkey_id": lost["id"]})).await;
    for stream in &mut end {
        assert_eq!(stream.closed().await, close(4401, "signed out"));
    }
    for stream in &mut stay {
        assert!(stream.up_to_now().await.is_empty());
    }

    // `token.revoke`: the streams of that token, and no other of the same person.
    let made = eli.call("token.create", json!({"name": "laptop"})).await;
    let bearer = format!("Bearer {}", made["secret"].as_str().unwrap());
    let program = eli.clone().without("cookie").with("authorization", &bearer);
    let mut end = [program.events().await, program.events().await];
    stay[1] = eli.with_token().await.events().await;
    eli.call("token.revoke", json!({"token_id": made["token"]["id"]})).await;
    for stream in &mut end {
        assert_eq!(stream.closed().await, close(4401, "signed out"));
    }
    assert_eq!(program.stream("").await.closed().await, close(4401, "signed out"));
    for stream in &mut stay {
        assert!(stream.up_to_now().await.is_empty());
    }
    // `user.set_role`: a member has no bots. What they are signed in with themselves goes on.
    let (gil, crane) = (s.admin("gil").await, s.bot("crane").await);
    let made = gil.call("token.create", json!({"name": "crane", "user": "crane"})).await;
    let bearer = format!("Bearer {}", made["secret"].as_str().unwrap());
    let mut end = crane.clone().with("authorization", &bearer).events().await;
    let mut stay = [crane.events().await, gil.events().await, gil.with_token().await.events().await];
    s.owner().call("user.set_role", json!({"user": "gil", "role": "member"})).await;
    assert_eq!(end.closed().await, close(4401, "signed out"));
    for stream in &mut stay {
        assert_eq!(names(&stream.up_to_now().await), Vec::<String>::new());
    }

    // `user.deactivate`, of somebody without any token.
    let hal = s.member("hal").await;
    let mut end = hal.events().await;
    s.owner().call("user.deactivate", json!({"user": "hal"})).await;
    assert_eq!(end.closed().await, close(4401, "deactivated"));

    // All of theirs in this workspace, and of the bots whose tokens they made. Those in the other one stay.
    let (fay, bot, own) = (s.admin("fay").await, s.bot("bot").await, s.bot("own").await);
    let fay_there = other.member("fay").await;
    let mut there = fay_there.events().await;
    s.app.store.write(|tx, _| Ok(tx.execute("UPDATE tokens SET created_by = 1", [])?)).await.unwrap();
    let by_fay = "UPDATE tokens SET created_by = (SELECT id FROM users WHERE handle = 'fay')
                  WHERE user_id = (SELECT id FROM users WHERE handle = 'bot')";
    s.app.store.write(move |tx, _| Ok(tx.execute(by_fay, [])?)).await.unwrap();
    let mut end = [fay.events().await, fay.with_session().await.events().await, fay.with_token().await.events().await];
    let (mut bots, mut stays) = (bot.events().await, own.events().await);
    s.owner().call("user.deactivate", json!({"user": "fay"})).await;
    for stream in &mut end {
        assert_eq!(stream.closed().await, close(4401, "deactivated"));
    }
    assert_eq!(bots.closed().await, close(4401, "signed out"));
    stays.next("user.deactivated").await;
    assert!(stays.up_to_now().await.is_empty());
    fay_there.call("message.send", json!({"channel": "general", "text": "still here"})).await;
    there.next("message.created").await;
}

#[tokio::test]
async fn closes_with_4401_when_somebody_is_deactivated() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let there = s.workspace("other").await.member("ada").await;
    let mut stays = there.events().await;
    let (mut session, mut token) = (ada.events().await, ada.with_token().await.events().await);
    sql(&s, format!("UPDATE users SET deactivated_at = 1 WHERE id = {}", ada.id), vec![ada.id]).await;
    assert_eq!(session.closed().await, close(4401, "deactivated"));
    assert_eq!(token.closed().await, close(4401, "deactivated"));
    // Again: not that it is the session, which still works, and in the other workspace nothing happened.
    assert_eq!(ada.stream("").await.closed().await, close(4401, "deactivated"));
    there.call("message.send", json!({"channel": "general", "text": "still here"})).await;
    stays.next("message.created").await;
}

#[tokio::test]
async fn closes_with_4401_when_the_session_ends_while_the_stream_opens() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let mut held = Vec::new();
    for _ in 0..4 {
        held.push(hold_a_reader(&s.server.accounts).await);
    }
    // They take turns: the look-up before the upgrade gets the first one, and whatever comes next waits for the second.
    held.remove(0);
    let mut events = ada.stream("").await;
    // Nobody says so: a `Check` would also close it.
    server_sql(&s, "DELETE FROM sessions".into(), vec![]).await;
    drop(held);
    assert_eq!(events.closed().await, close(4401, "signed out"));
}

#[tokio::test]
async fn closes_with_4401_while_it_still_sends_old_events() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    // 24 MB: more than fits between the two, so the server waits in an early page until the client reads.
    let long = "x".repeat(8000);
    send(&s, (0..3000).map(|_| event(None, None, &long)).collect()).await;
    let mut events = ada.events_since(0).await;
    server_sql(&s, "DELETE FROM sessions".into(), vec![ada.account]).await;
    let (last, why) = read_out(&mut events).await;
    assert_eq!(why, close(4401, "signed out"));
    assert!(last < 3000 && last % 500 == 0, "it ended after {last}");
}

/// The stream was behind when its token was revoked, and the token that somebody made next is another one.
#[tokio::test]
async fn closes_with_4401_also_when_there_is_a_new_token() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let made = ada.call("token.create", json!({"name": "agent"})).await;
    let bearer = format!("Bearer {}", made["secret"].as_str().unwrap());
    let long = "x".repeat(8000);
    send(&s, (0..3000).map(|_| event(None, None, &long)).collect()).await;
    let mut events = ada.clone().without("cookie").with("authorization", &bearer).events_since(0).await;
    ada.call("token.revoke", json!({"token_id": made["token"]["id"]})).await;
    ben.with_token().await;
    let (last, why) = read_out(&mut events).await;
    assert_eq!(why, close(4401, "signed out"));
    assert!(last < 3000, "it ended after {last}");
}

#[tokio::test]
async fn closes_with_4401_at_the_next_ping_when_nobody_said_so() {
    let s = quick_pings().await;
    let ada = s.member("ada").await;
    let mut events = ada.events().await;
    server_sql(&s, "DELETE FROM sessions".into(), vec![]).await;
    assert_eq!(events.closed().await, close(4401, "signed out"));
}

/// Closes with 4408.
#[tokio::test]
async fn slow_reader() {
    const EVENTS: i64 = 3000;
    numbers::listen();
    // Only the events it is behind may cut it off. On a busy machine this test takes longer than the 10 s for one write.
    let minute = Duration::from_secs(60);
    let times = Times { ping: minute, write: minute, ..Default::default() };
    let s = TestServer::with(Options { times, ..Default::default() }).await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let (mut slow, mut quick) = (ada.events().await, ben.events().await);

    // 24 MB: more than fits between the server and a client that does not read.
    let long = "x".repeat(8000);
    for last in (100..=EVENTS).step_by(100) {
        send(&s, (0..100).map(|_| event(None, None, &long)).collect()).await;
        // The other one has them all before the next hundred is written.
        assert_eq!(quick.until(|e| e["seq"] == last).await.len(), 100);
    }

    let (last, why) = read_out(&mut slow).await;
    assert_eq!(why, close(4408, "too slow"));
    // Presence and the first ping, then the events the slow reader did get.
    logged_close(&slow, "too_slow", last + 2, Some(ada.id)).await;
    assert!(last < EVENTS - 1024, "it was cut off after {last}");
    let (rest, place) = missed(&ada, last).await;
    assert_eq!(seqs(&rest), (last + 1..=EVENTS).collect::<Vec<_>>());
    assert_eq!(place, EVENTS);
}

#[tokio::test]
async fn closes_with_4429_past_20_streams_of_one_user() {
    let s = numbers::server().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let token = ada.with_token().await;
    let mut open = Vec::new();
    for i in 0..20 {
        open.push(if i % 2 == 0 { &ada } else { &token }.events().await);
    }
    let mut extra = ada.stream("").await;
    assert_eq!(extra.closed().await, close(4429, "too many streams"));
    logged_close(&extra, "too_many", 0, Some(ada.id)).await;
    ben.events().await;

    // One that ends makes room. The server sees it a moment after the client does.
    open.pop();
    let again = async { while ada.stream("").await.frame().await.is_err() {} };
    timeout(Duration::from_secs(2), again).await.expect("the place was not given back");
}

#[tokio::test]
async fn the_close_of_a_client_is_answered() {
    let s = TestServer::start().await;
    let mut events = s.member("ada").await.events().await;
    events.leave().await;
    assert!(!events.broke().await, "it sees a broken connection");
}

/// Opens a stream by hand, for a client that never answers, and reads until it is up to date.
async fn mute(s: &TestServer, client: &Client) -> TcpStream {
    let mut tcp = TcpStream::connect(s.addr).await.unwrap();
    let request = format!(
        "GET /{}/api/v1/events HTTP/1.1\r\nhost: {}\r\nauthorization: {}\r\nconnection: upgrade\r\nupgrade: websocket\r\n\
         sec-websocket-version: 13\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
        client.address,
        s.addr,
        client.header("authorization")
    );
    tcp.write_all(request.as_bytes()).await.unwrap();
    let mut got = Vec::new();
    let ping = async {
        while !String::from_utf8_lossy(&got).contains(r#""type":"ping""#) {
            assert_ne!(tcp.read_buf(&mut got).await.unwrap(), 0, "{}", String::from_utf8_lossy(&got));
        }
    };
    timeout(Duration::from_secs(2), ping).await.expect("no ping for 2 s");
    assert!(got.starts_with(b"HTTP/1.1 101"), "{}", String::from_utf8_lossy(&got));
    tcp
}

/// It closes for everybody at once, also for a client that takes nothing, and its database is let go: else nobody could restore it.
#[tokio::test]
async fn closes_with_4401_when_the_workspace_is_deleted() {
    let s = TestServer::start().await;
    let dock = s.workspace("dock").await;
    let (ada, bot) = (dock.member("ada").await, dock.bot("scout").await);
    let mut open = [ada.events().await, ada.events().await, bot.events().await];
    // This one never answers the close.
    let _mute = mute(&s, &ada.with_token().await).await;
    let mut elsewhere = s.owner().events().await;
    // One that has just gone: nobody hears that they left.
    drop(ada.events().await);
    // A download that has begun, and that nobody reads any further yet.
    let size = 20_000_000;
    let film = ada.upload("film.mp4", "video/mp4", &vec![b'a'; size]).await;
    ada.call("message.send", json!({"channel": "general", "file_ids": [film]})).await;
    let mut film = ada.raw(ada.request(Method::GET, &format!("/dock/files/{film}/film.mp4"))).await;
    let mut got = film.chunk().await.unwrap().unwrap().len();
    drop(dock);
    let start = Instant::now();
    s.owner().call("workspace.delete", json!({"address": "dock"})).await;
    for stream in &mut open {
        assert_eq!(stream.closed().await, (4401, "deactivated".into()));
    }
    s.owner().call("workspace.restore", json!({"address": "dock"})).await;
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    while let Some(piece) = film.chunk().await.unwrap() {
        got += piece.len();
    }
    assert_eq!(got, size, "a download goes on to its end");
    ada.events().await;
    tell(&s, "still here").await;
    elsewhere.next("workspace.updated").await;
}

#[tokio::test]
async fn silent_client() {
    let (silence, write) = (Duration::from_secs(1), Duration::from_millis(100));
    let times = Times { ping: PING, silence, write, ..Default::default() };
    let s = TestServer::with(Options { times, ..Default::default() }).await;
    let ada = s.member("ada").await.with_token().await;
    let mut silent = mute(&s, &ada).await;
    let mut answers = ada.events().await;

    // The second one says nothing either, but its library answers the server's pings: 1.5 s of them.
    let pings = async {
        for _ in 0..30 {
            answers.next("ping").await;
        }
    };
    let mut rest = Vec::new();
    let (dropped, ()) = tokio::join!(timeout(Duration::from_secs(5), silent.read_to_end(&mut rest)), pings);
    assert!(dropped.is_ok(), "still open after 5 s");
    tell(&s, "still here").await;
    answers.next("workspace.updated").await;
}

#[tokio::test]
async fn a_client_that_never_reads_is_dropped() {
    let s = TestServer::with(Options {
        times: Times { write: Duration::from_millis(100), ..Default::default() },
        ..Default::default()
    })
    .await;
    let _events: Events = s.member("ada").await.events().await;
    let long = "x".repeat(4_000_000);
    send(&s, (0..8).map(|_| event(None, None, &long)).collect()).await;
    let gone = async {
        while !s.app.streams.is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(Duration::from_secs(2), gone).await.expect("the server still waits for it");
}

#[tokio::test]
async fn what_a_client_says_is_ignored_up_to_4_kb() {
    let s = TestServer::start().await;
    let mut events = s.member("ada").await.events().await;
    events.say("x".repeat(4096)).await;
    tell(&s, "still here").await;
    events.next("workspace.updated").await;
    events.say("x".repeat(4097)).await;
    assert!(events.broke().await);
}

/// Requests of one person, as a browser sends them from here and from other sites, and whether they are let in.
pub async fn from_sites(person: &Client) -> Vec<(Client, bool)> {
    let (ada, token) = (person.clone().without("sec-fetch-site"), person.with_token().await);
    let (host, other) = (format!("http://{}", person.header("host")), "http://attacker.example");
    let site = "sec-fetch-site";
    vec![
        (ada.clone(), false),
        (ada.clone().with("origin", other), false),
        (ada.clone().with("origin", "http://127.0.0.1:1"), false),
        (ada.clone().with("origin", "null"), false),
        (ada.clone().with("origin", other).with(site, "same-origin"), false),
        (ada.clone().with("origin", &host).with(site, "same-site"), false),
        (ada.clone().with(site, "cross-site"), false),
        (ada.clone().with(site, "none"), false),
        // Browsers leave `Sec-Fetch-Site` out on plain HTTP away from localhost.
        (ada.clone().with("origin", &host), true),
        (ada.clone().with("origin", &host).with(site, "same-origin"), true),
        // TLS ends at the proxy in front, so the scheme may differ.
        (ada.with("origin", &host.replace("http", "https")), true),
        // No page can send a token it does not have.
        (token.clone(), true),
        (token.with("origin", other).with(site, "cross-site"), true),
    ]
}

#[tokio::test]
async fn an_upgrade_from_another_site_is_a_403() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    for (i, (client, ours)) in from_sites(&ada).await.into_iter().enumerate() {
        let status = if ours { 101 } else { 403 };
        let request = client
            .request(Method::GET, "/test/api/v1/events")
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==");
        let res = client.raw(request).await;
        assert_eq!(res.status(), status, "case {i}");
        if status == 403 {
            assert!(res.text().await.unwrap().contains(r#""code":"forbidden""#));
        }
    }
}

#[tokio::test]
async fn only_the_cookie_that_fits_the_address_counts() {
    let s = TestServer::with(Options { url: Some("https://chat.example.com".into()), ..Default::default() }).await;
    let ada = s.member("ada").await;
    let host = ada.clone().with_secure_cookie(&ada.secret());
    let out = close(4401, "signed out");

    // Plain HTTP on the machine itself, beside the public address.
    ada.events().await;
    assert_eq!(host.stream("").await.closed().await, out);
    // HTTPS: a proxy says so, or the request is for the address of MOOT_URL.
    for (name, value) in [("x-forwarded-proto", "https"), ("host", "chat.example.com"), ("host", "Chat.Example.com")] {
        host.clone().with(name, value).events().await;
        assert_eq!(ada.clone().with(name, value).stream("").await.closed().await, out, "{name}: {value}");
    }
}
