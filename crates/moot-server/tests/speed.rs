//! The budgets of docs/design/testing.md, section 10, that need no browser, on the release binary: `just speed`. All rows are
//! measured before any can fail, so the table is always whole. Times are for an Apple silicon laptop.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // clippy.toml covers `#[test]` functions, not their helpers
#![allow(clippy::disallowed_macros)] // It prints a table.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use futures_util::future::join_all;
use moot_api::{ChannelKind, May, Role, Time};
use moot_server::folder::Owner;
use moot_server::store::{self, NewAccount, NewFile, NewToken, NewUser, Uid};
use moot_server::{Settings, auth};
use serde_json::{Value, json};
use tokio::time::{interval, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

// "large".
const PEOPLE: usize = 30;
const CHANNELS: i64 = 60;
const MESSAGES: i64 = 200_000;
/// Only their rows.
const FILES: i64 = 5_000;

const STREAMS: usize = 50;
/// 20 a second, for 30 seconds.
const SENT: usize = 600;
const EVERY: Duration = Duration::from_millis(50);

/// A running `moot serve` on a free port.
struct Server(Child, String);

impl Server {
    fn start(args: &[&str]) -> Self {
        let moot = std::env::var("MOOT_BIN").expect("MOOT_BIN is the release binary: run `just speed`");
        let mut serve = Command::new(moot);
        // Nothing of the person at this machine: not the settings of their server.
        for (name, _) in std::env::vars().filter(|(name, _)| name.starts_with("MOOT_")) {
            serve.env_remove(name);
        }
        serve.args(["serve", "--addr", "127.0.0.1:0", "--metrics", "127.0.0.1:0"]).args(args);
        let mut child = serve.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let url = line.trim().strip_prefix("Listening on ").unwrap_or_else(|| panic!("{line:?}")).to_string();
        Self(child, url)
    }

    /// In MB.
    fn memory(&self) -> f64 {
        let ps = Command::new("ps").args(["-o", "rss=", "-p", &self.0.id().to_string()]).output().unwrap();
        String::from_utf8(ps.stdout).unwrap().trim().parse::<f64>().unwrap() * 1024.0 / 1e6
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn millis(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

fn p95(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    all[(all.len() * 95).div_ceil(100) - 1]
}

/// The slowest of 5 starts, up to an answer. One before them does not count: macOS looks through a new binary.
async fn starts(args: &[&str]) -> f64 {
    let mut slowest = 0.0_f64;
    for i in 0..6 {
        let begin = Instant::now();
        let server = Server::start(args);
        assert_eq!(reqwest::get(format!("{}/healthz", server.1)).await.unwrap().status(), 200);
        if i > 0 {
            slowest = slowest.max(millis(begin));
        }
    }
    slowest
}

/// Somebody with a connection of their own, and a header that says who they are.
struct Client {
    http: reqwest::Client,
    url: String,
    who: (&'static str, String),
}

impl Client {
    fn new(url: &str, who: (&'static str, String)) -> Self {
        Self { http: reqwest::Client::new(), url: url.into(), who }
    }

    async fn call(&self, op: &str, input: Value) -> Value {
        let request = self.http.post(format!("{}/api/v1/{op}", self.url)).json(&input);
        let request = request.header(self.who.0, &self.who.1).header("sec-fetch-site", "same-origin");
        let res = request.send().await.unwrap();
        let (status, body) = (res.status(), res.bytes().await.unwrap());
        assert_eq!(status, 200, "{op}: {}", String::from_utf8_lossy(&body));
        serde_json::from_slice(&body).unwrap()
    }

    /// The 95th percentile of so many calls.
    async fn p95(&self, times: usize, op: &str, input: Value) -> f64 {
        self.call(op, input.clone()).await; // opens the connection
        let mut all = Vec::new();
        for _ in 0..times {
            let begin = Instant::now();
            self.call(op, input.clone()).await;
            all.push(millis(begin));
        }
        p95(all)
    }
}

/// Fills an empty folder with a workspace at `/large`, and gives a token for each of the people. Everybody is in every channel,
/// and has read nothing.
async fn fill(data: &Path) -> Vec<String> {
    let server = moot_server::Server::open(data, Settings::default()).await.unwrap();
    let tokens: Vec<_> = (0..PEOPLE).map(|_| format!("moot_{}", auth::secret().unwrap())).collect();
    let hashes: Vec<_> = tokens.iter().map(|token| auth::hash(token)).collect();
    let now = server.clock.now();
    let uid = |i: usize| -> Uid { [i as u8; 16] };
    let accounts = server.accounts.write(move |tx, _| {
        for i in 0..PEOPLE {
            let (handle, name) = (format!("person-{i}"), format!("Person {i}"));
            let (handle, name, server_admin) = (&handle, &name, i == 0);
            store::add_account(tx, &NewAccount { uid: uid(i), handle, name, server_admin }, now)?;
        }
        store::account(tx, 1)
    });
    let owner = Owner::of(&accounts.await.unwrap(), uid(0));
    let app = server.make(owner, "Large".into(), "large".into(), |_| Ok(None)).await.unwrap();
    let filled = app.store.write(move |tx, _| {
        let mut people = Vec::new();
        for (i, hash) in hashes.iter().enumerate() {
            let (handle, name) = (format!("person-{i}"), format!("Person {i}"));
            let user = NewUser { account: Some(uid(i)), handle: &handle, name: &name, role: Role::Member };
            let id = if i == 0 { 1 } else { store::add_user(tx, &user, now)? };
            let may = May::Write;
            let new = NewToken { user_id: id, name: "speed", hash, may, manage_until: None, created_by: id };
            store::add_token(tx, &new, now)?;
            people.push(id);
        }
        let mut channels = Vec::new();
        for i in 0..CHANNELS {
            let about = "What this one is for";
            let id = match i {
                0 => store::workspace(tx)?.general_channel_id,
                _ => store::add_channel(tx, ChannelKind::Public, &format!("channel-{i}"), about, people[0], now)?,
            };
            for person in &people[usize::from(i == 0)..] {
                store::add_member(tx, id, *person, now)?;
            }
            channels.push(id);
        }
        for n in 0..MESSAGES {
            let text = format!("Message {n}: the van leaves at eight, and there is **room** for two more people.");
            let (channel, person) = (channels[(n % CHANNELS) as usize], people[(n % 29) as usize]);
            // One every ten seconds.
            let at = Time(now.0 - (MESSAGES - n) * 10_000);
            let id = store::add_message(tx, channel, person, &text, None, None, at)?;
            if n % (MESSAGES / FILES) == 0 {
                let (name, kind, sha256) = (format!("Plan {n}.pdf"), "application/pdf".into(), format!("{n:064}"));
                let file = NewFile { name, kind, size: 1_000, sha256, shown: None };
                let file = store::add_file(tx, person, &file, at)?;
                store::attach(tx, id, person, &[file.id])?;
            }
        }
        Ok(())
    });
    filled.await.unwrap();
    tokens
}

/// Everybody writes in turn, and every stream hears all of it: how long each message takes to the last stream, in ms.
async fn streams(url: &str, tokens: &[String], clients: &[Client]) -> Vec<f64> {
    let open = (0..STREAMS).map(async |i| {
        let mut request = format!("{}/api/v1/events", url.replace("http", "ws")).into_client_request().unwrap();
        let token = format!("Bearer {}", tokens[i % tokens.len()]);
        request.headers_mut().insert("authorization", token.parse().unwrap());
        let mut socket = connect_async(request).await.unwrap().0;
        for first in ["presence", "ping"] {
            let Some(Ok(Message::Text(text))) = socket.next().await else { panic!("no {first}") };
            assert!(text.contains(&format!(r#""type":"{first}""#)), "{text}");
        }
        socket
    });
    let hear = join_all(open).await.into_iter().map(|mut socket| {
        tokio::spawn(async move {
            let mut heard = Vec::new();
            while heard.len() < SENT {
                let Message::Text(text) = socket.next().await.unwrap().unwrap() else { continue };
                let (event, at): (Value, _) = (serde_json::from_str(&text).unwrap(), Instant::now());
                if event["type"] == "message.created" {
                    let text = event["data"]["message"]["text"].as_str().unwrap();
                    heard.push((text.parse::<usize>().unwrap(), at));
                }
            }
            heard
        })
    });
    let hear: Vec<_> = hear.collect();

    let mut tick = interval(EVERY);
    let send = (0..SENT).map(async |n| {
        let begin = Instant::now();
        let channel = n as i64 % CHANNELS + 1;
        clients[n % clients.len()].call("message.send", json!({"channel": channel, "text": n.to_string()})).await;
        begin
    });
    let mut sending = futures_util::stream::FuturesUnordered::new();
    let mut begun = BTreeMap::new();
    for (n, one) in send.enumerate() {
        // Those that are on their way go on meanwhile.
        loop {
            tokio::select! {
                _ = tick.tick() => break,
                Some((n, begin)) = sending.next() => { begun.insert(n, begin); }
            }
        }
        sending.push(async move { (n, one.await) });
    }
    while let Some((n, begin)) = sending.next().await {
        begun.insert(n, begin);
    }

    let mut last = begun.clone();
    for (i, hear) in hear.into_iter().enumerate() {
        let heard = timeout(Duration::from_secs(5), hear).await;
        let heard = heard.unwrap_or_else(|_| panic!("stream {i} did not get all of them")).unwrap();
        let mut numbers: Vec<_> = heard.iter().map(|(n, _)| *n).collect();
        numbers.sort_unstable();
        assert_eq!(numbers, (0..SENT).collect::<Vec<_>>(), "stream {i} lost one, or got one twice");
        for (n, at) in heard {
            let latest = last.get_mut(&n).unwrap();
            *latest = at.max(*latest);
        }
    }
    begun.iter().map(|(n, begin)| (last[n] - *begin).as_secs_f64() * 1000.0).collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "just speed: it needs the release binary, and a quiet machine"]
async fn the_budgets_hold() {
    let mut rows: Vec<(&str, f64, f64, &str)> = Vec::new();

    {
        let home = tempfile::tempdir().unwrap();
        let args = ["--demo", "--data", home.path().to_str().unwrap()];
        rows.push(("start to /healthz, demo, slowest of 5", starts(&args).await, 300.0, "ms"));
        let demo = Server::start(&args);
        let sign_in = json!({"handle": "sanne"});
        let request = reqwest::Client::new().post(format!("{}/api/v1/auth.demo", demo.1)).json(&sign_in);
        let res = request.header("sec-fetch-site", "same-origin").send().await.unwrap();
        let cookie = res.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
        let sanne = Client::new(&format!("{}/stroopwafel", demo.1), ("cookie", cookie));
        rows.push(("client.boot, demo, p95 of 100", sanne.p95(100, "client.boot", json!({})).await, 20.0, "ms"));
    }

    let dir = tempfile::tempdir().unwrap();
    let begin = Instant::now();
    let tokens = fill(dir.path()).await;
    println!("\nlarge: {PEOPLE} people, {CHANNELS} channels, {MESSAGES} messages, made in {:.1?}", begin.elapsed());
    let folder = ["--data", dir.path().to_str().unwrap()];
    rows.push(("start to /healthz, large, slowest of 5", starts(&folder).await, 500.0, "ms"));

    let server = Server::start(&folder);
    let url = format!("{}/large", server.1);
    let clients: Vec<_> = tokens.iter().map(|t| Client::new(&url, ("authorization", format!("Bearer {t}")))).collect();
    let ada = &clients[0];
    let boot = ada.call("client.boot", json!({})).await;
    assert_eq!(boot["channels"].as_array().unwrap().len(), CHANNELS as usize);
    rows.push(("client.boot, large, p95 of 100", ada.p95(100, "client.boot", json!({})).await, 50.0, "ms"));

    let newest = json!({"channel": "general", "limit": 50});
    let middle = json!({"channel": "general", "limit": 50, "around": MESSAGES / 2});
    for (what, input) in [("message.list, newest 50, p95 of 100", newest), ("the same in the middle", middle)] {
        assert_eq!(clients[1].call("message.list", input.clone()).await["count"], 50);
        rows.push((what, clients[1].p95(100, "message.list", input).await, 10.0, "ms"));
    }

    // Four each: a search has a small bucket of its own.
    let common = ("message.search, a common word, p95 of 100", "van", 20);
    let rare = ("message.search, a rare word, p95 of 100", "123456", 1);
    for (what, query, count) in [common, rare] {
        let mut searches = Vec::new();
        for n in 0..100 {
            let begin = Instant::now();
            let found = clients[n % PEOPLE].call("message.search", json!({"query": query})).await;
            searches.push(millis(begin));
            assert_eq!(found["count"], count);
        }
        rows.push((what, p95(searches), 50.0, "ms"));
    }

    // Ten each, which leaves room in everybody's bucket for what comes next.
    let mut sends = Vec::new();
    for n in 0..PEOPLE * 10 {
        let begin = Instant::now();
        clients[n % PEOPLE].call("message.send", json!({"channel": "general", "text": "On my way."})).await;
        sends.push(millis(begin));
    }
    rows.push(("message.send, p95 of 300", p95(sends), 10.0, "ms"));

    let heard = streams(&url, &tokens, &clients).await;
    rows.push(("sent to heard on the last of 50 streams, p95", p95(heard), 200.0, "ms"));
    rows.push(("the server’s memory after that", server.memory(), 150.0, "MB"));

    println!("{:<50}{:>12}{:>12}", "", "measured", "budget");
    for (what, measured, budget, unit) in &rows {
        let over = if measured > budget { "  too much" } else { "" };
        println!("{what:<50}{:>12}{:>12}{over}", format!("{measured:.1} {unit}"), format!("{budget} {unit}"));
    }
    let over: Vec<_> = rows.iter().filter(|(_, measured, budget, _)| measured > budget).map(|row| row.0).collect();
    assert!(over.is_empty(), "past the budget: {over:?}");
}
