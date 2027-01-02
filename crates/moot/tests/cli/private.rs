//! The fourth lock of docs/design/log.md, section 6: nothing that anybody wrote, chose or holds is in the log.
//!
//! It goes over the whole table, so a new operation is in it without anybody thinking of it. Everything that a person could have typed has
//! `MARK` in it, and no line may. It holds on a release build too, which knows nothing of `MOOT_TEST_*`: there the limits are on.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use moot_server::store::Subscription;
use reqwest::header::HeaderMap;
use reqwest::redirect::Policy;
use reqwest::{Method, Url};

use super::*;
use crate::samples::{Browser, sample};
use crate::small::{SECRET, Small, said};

/// In all that somebody types, uploads or is called. Letters and digits alone stay what they are in an address and in JSON.
const MARK: &str = "zulumark";

/// One who asks: how they show who they are.
#[derive(Clone)]
enum As {
    Browser(String),
    Token(String),
}

struct Site {
    server: Server,
    http: reqwest::Client,
    /// The passkey of Sanne, who owns all there is.
    sanne: passkey::Passkey,
    browser: As,
    /// A second person, so that one of them always stays.
    ben: String,
    marks: AtomicUsize,
    /// What moot made itself, and only one person may know.
    secrets: Vec<String>,
}

type Answer = (u16, HeaderMap, Value);

fn cookies(headers: &HeaderMap) -> String {
    let all = headers.get_all("set-cookie").iter().map(|one| one.to_str().unwrap().split(';').next().unwrap());
    all.collect::<Vec<_>>().join("; ")
}

/// A browser that has all of these cookies.
fn join(all: &[&str]) -> String {
    all.iter().filter(|one| !one.is_empty()).copied().collect::<Vec<_>>().join("; ")
}

/// What only one person may know, of all that an answer has: a token, or the end of a link that has one in it.
fn secrets_of(answer: &Value, all: &mut Vec<String>) {
    match answer {
        Value::Array(items) => items.iter().for_each(|one| secrets_of(one, all)),
        Value::Object(fields) => {
            for (name, value) in fields {
                match (name.as_str(), value.as_str()) {
                    ("secret" | "question" | "attempt" | "challenge", Some(secret)) if secret.len() > 20 => {
                        all.push(secret.into());
                    }
                    ("url" | "open_url" | "post_url" | "upload_url" | "download_url", Some(url)) => {
                        let secret = url.rsplit(['#', '=', '/']).next().unwrap();
                        all.extend((secret.len() > 20).then(|| secret.to_string()));
                    }
                    _ => secrets_of(value, all),
                }
            }
        }
        _ => {}
    }
}

/// The scope of an operation or a step.
fn scope(id: &str) -> Scope {
    let all = OPS.iter().map(|op| (op.id, op.scope)).chain(STEPS.iter().map(|step| (step.id, step.scope)));
    all.into_iter().find(|(one, _)| *one == id).unwrap_or_else(|| panic!("there is no {id}")).1
}

impl Site {
    async fn start(home: &Path, format: &str, provider: &Small, metrics: &str) -> Self {
        let data = home.join("data");
        let env = [
            ("MOOT_LOG", "debug"),
            ("MOOT_METRICS", metrics),
            ("MOOT_LOG_FORMAT", format),
            ("MOOT_TEST_LIMITS", "off"),
            ("MOOT_OIDC_ISSUER", &provider.issuer),
            ("MOOT_OIDC_CLIENT_ID", "moot"),
            ("MOOT_OIDC_CLIENT_SECRET", SECRET),
            ("MOOT_OIDC_NAME", &format!("{MARK} ID")),
        ];
        // Exercise both destinations: JSON on stderr, text in a file. The child gets only this temporary folder.
        let file = home.join("moot.log");
        let mut env = env.to_vec();
        if format == "text" {
            env.push(("MOOT_LOG_FILE", file.to_str().unwrap()));
        }
        let mut server = Server::start(home, &["--data", data.to_str().unwrap()], &env);
        if format == "text" {
            server.log = file;
        }
        let http = reqwest::Client::builder().redirect(Policy::none()).build().unwrap();
        let link = server.setup_link.clone().unwrap().split_once('#').unwrap().1.to_string();
        let start = json!({
            "token": link, "workspace_name": format!("{MARK} Bikes"), "workspace_address": address(),
            "handle": format!("{MARK}-sanne"), "name": format!("Sanne {MARK}"),
        });
        let nobody = As::Browser(String::new());
        // Only to have something to ask with before Sanne is there.
        let (none, _) = passkey::Passkey::make(
            &json!({"options": {"publicKey": {
            "user": {"id": ""}, "rp": {"id": ""}, "challenge": ""}}}),
            "",
        );
        let mut site = Self {
            server,
            http,
            sanne: none,
            browser: nobody.clone(),
            ben: String::new(),
            marks: 0.into(),
            secrets: vec![link, SECRET.into()],
        };
        // Once somebody has come in with it, there is no other.
        let mut wrong = start.clone();
        wrong["token"] = json!(site.mark());
        let (status, _, answer) = site.ask(&nobody, "setup.start", &wrong).await;
        assert!(status >= 400, "{answer}");
        (site.sanne, site.browser) = site.come_in("setup", start).await;
        let invite = site.good("invite.create", json!({})).await["url"].take();
        let token = invite.as_str().unwrap().split_once('#').unwrap().1.to_string();
        site.ben = format!("{MARK}-ben");
        site.come_in("invite", json!({"token": token, "handle": site.ben, "name": format!("Ben {MARK}")})).await;
        site
    }

    /// A text that nobody else has.
    fn mark(&self) -> String {
        format!("{MARK}{:04}", self.marks.fetch_add(1, Relaxed))
    }

    async fn send(&mut self, by: &As, method: Method, path: &str, body: String) -> Answer {
        let host = self.server.url();
        let request = self.http.request(method, format!("http://{}{path}", self.server.addr())).body(body);
        let request = request.header("host", host.trim_start_matches("http://"));
        // What every browser and script sends along, and is about somebody too.
        let request = request.header("user-agent", format!("Browser {}", self.mark())).header("referer", self.mark());
        let request = request.header("x-request-id", self.mark()).header("content-type", "application/json");
        let request = request.header("accept", "application/json, text/event-stream");
        let request = match by {
            As::Browser(cookie) => request.header("cookie", cookie).header("sec-fetch-site", "same-origin"),
            As::Token(token) => request.header("authorization", format!("Bearer {token}")),
        };
        let res = request.send().await.unwrap();
        let (status, headers) = (res.status().as_u16(), res.headers().clone());
        for cookie in headers.get_all("set-cookie") {
            let value = cookie.to_str().unwrap().split(';').next().unwrap().split_once('=').unwrap().1;
            if value.len() > 10 {
                self.secrets.push(value.into());
            }
        }
        let text = res.text().await.unwrap();
        let answer = serde_json::from_str(&text).unwrap_or(Value::String(text));
        secrets_of(&answer, &mut self.secrets);
        (status, headers, answer)
    }

    /// Asks for an operation, and waits where a limit says so.
    async fn ask(&mut self, by: &As, id: &str, input: &Value) -> Answer {
        let workspace = if scope(id) == Scope::Server { String::new() } else { format!("/{}", address()) };
        let path = format!("{workspace}/api/v1/{id}");
        for _ in 0..3 {
            let answer = self.send(by, Method::POST, &path, input.to_string()).await;
            let wait = answer.2["error"]["retry_after"].as_u64().unwrap_or(0);
            // A limit that takes minutes to fill is one to live with: a refusal is a line too.
            if answer.0 != 429 || wait > 2 {
                return answer;
            }
            tokio::time::sleep(Duration::from_secs(wait)).await;
        }
        self.send(by, Method::POST, &path, input.to_string()).await
    }

    /// Sanne does it in her browser, and it works.
    async fn good(&mut self, id: &str, input: Value) -> Value {
        let by = self.browser.clone();
        let (status, _, answer) = self.ask(&by, id, &input).await;
        assert_eq!(status, 200, "{id} with {input}: {answer}");
        answer
    }

    /// Both halves of `setup` or `invite`.
    async fn come_in(&mut self, noun: &str, input: Value) -> (passkey::Passkey, As) {
        let nobody = As::Browser(String::new());
        let (status, _, start) = self.ask(&nobody, &format!("{noun}.start"), &input).await;
        assert_eq!(status, 200, "{start}");
        let (key, credential) = passkey::Passkey::make(&start, &self.server.url());
        let input = json!({"attempt": start["attempt"], "credential": credential});
        let (status, headers, answer) = self.ask(&nobody, &format!("{noun}.finish"), &input).await;
        assert_eq!(status, 200, "{answer}");
        (key, As::Browser(cookies(&headers)))
    }

    /// Sanne signs in with her passkey: a session of its own, which has all of its limits left.
    async fn sign_in(&mut self) -> As {
        let nobody = As::Browser(String::new());
        let (_, _, start) = self.ask(&nobody, "auth.start", &json!({})).await;
        let credential = self.sanne.show(&start, &self.server.url());
        let input = json!({"attempt": start["attempt"], "credential": credential});
        let (status, headers, answer) = self.ask(&nobody, "auth.finish", &input).await;
        assert_eq!(status, 200, "{answer}");
        As::Browser(cookies(&headers))
    }

    async fn new_token(&mut self, id: &str) -> As {
        let made = self.good(id, json!({"name": self.mark(), "may": "manage"})).await;
        As::Token(made["secret"].as_str().unwrap().into())
    }

    /// An input that works, with a mark in the place of each name that `samples.rs` has, and what it asks for there.
    async fn sample(&mut self, id: &str) -> Value {
        let channel = format!("#{MARK}-plans");
        let ben = format!("@{}", self.ben);
        let mut input = sample(id);
        for (field, value) in input.as_object_mut().unwrap() {
            let new = match (field.as_str(), value.as_str()) {
                ("error", _) if id == "client.report" => json!(self.mark()),
                ("channel", _) => json!(channel),
                ("user", _) => json!(ben),
                ("account", _) => json!(self.ben),
                ("users", _) => json!([ben]),
                // It would go out on its own, and `workspace.delete` needs the one that is there.
                ("address", Some(_)) => json!(format!("{MARK}-dock")),
                ("message_id", _) => {
                    self.good("message.send", json!({"channel": channel, "text": self.mark()})).await["id"].take()
                }
                ("file_id", _) => self.file().await,
                ("invite_id", _) => self.good("invite.create", json!({})).await["invite"]["id"].take(),
                ("token_id", _) => {
                    let op = if scope(id) == Scope::Server { "account.create_token" } else { "token.create" };
                    self.good(op, json!({"name": self.mark()})).await["token"]["id"].take()
                }
                ("webhook_id", _) => {
                    let input = json!({"kind": "incoming", "name": self.mark(), "channel": channel});
                    self.good("webhook.create", input).await["webhook"]["id"].take()
                }
                _ => continue,
            };
            *value = new;
        }
        input
    }

    async fn file(&mut self) -> Value {
        let content = STANDARD.encode(self.mark());
        let input = json!({"name": format!("{}.txt", self.mark()), "content": content});
        self.good("file.upload", input).await["file"]["id"].take()
    }

    /// What one call can have taken away.
    async fn put_back(&mut self) {
        let by = self.browser.clone();
        if self.ask(&by, "client.boot", &json!({})).await.0 != 200 {
            self.browser = self.sign_in().await;
        }
        let by = self.browser.clone();
        let (channel, ben) = (format!("#{MARK}-plans"), format!("@{}", self.ben));
        for (id, input) in [
            ("user.reactivate", json!({"user": ben})),
            ("channel.create", json!({"name": format!("{MARK}-plans")})),
            ("channel.unarchive", json!({"channel": channel})),
            ("channel.join", json!({"channel": channel})),
            ("channel.add_member", json!({"channel": channel, "user": ben, "sure": true})),
            ("workspace.create", json!({"name": format!("{MARK} dock"), "address": format!("{MARK}-dock")})),
            ("workspace.restore", json!({"address": format!("{MARK}-dock")})),
        ] {
            self.ask(&by, id, &input).await;
        }
    }
}

/// Of the workspace.
fn address() -> String {
    format!("{MARK}-bikes")
}

/// The name of an operation or a step, and what it takes.
type Row = (&'static str, serde_json::Map<String, Value>);

fn table() -> Vec<Row> {
    let steps = STEPS.iter().map(|step| (step.id, step.input_schema()));
    OPS.iter().map(|op| (op.id, op.input_schema())).chain(steps).collect()
}

fn fields((_, schema): &Row) -> Vec<String> {
    let known = schema.get("properties").and_then(Value::as_object);
    known.into_iter().flat_map(|all| all.keys().cloned()).collect()
}

/// Each operation once as it should be, then with a mark in each field: a good one where it takes any text, else a broken one. Gives which
/// of them worked.
async fn over_the_table(site: &mut Site) -> Vec<&'static str> {
    let mut good = Vec::new();
    for row in table() {
        let id = row.0;
        site.put_back().await;
        let mut input = site.sample(id).await;
        let fields = fields(&row);
        if fields.iter().any(|field| field == "sure") {
            input["sure"] = json!(true);
        }
        // This one would end the session with which the rest goes on.
        let by = if id == "auth.logout" { site.sign_in().await } else { site.browser.clone() };
        // No push goes out to a service: `other_ways` has one of its own.
        if site.ask(&by, id, &input).await.0 == 200 {
            good.push(id);
        }
        if id == "push.keep" {
            site.good("push.unsubscribe", json!({"endpoint": input["endpoint"]})).await;
        }
        for field in fields.iter().map(String::as_str).chain([MARK]) {
            let mut input = input.clone();
            input[field] = json!(site.mark());
            let by = site.browser.clone();
            site.ask(&by, id, &input).await;
            if id == "account.update" {
                site.good(id, json!({"handle": format!("{MARK}-sanne")})).await;
            }
        }
        let by = site.browser.clone();
        let path = format!("/{}/api/v1/{id}", address());
        site.send(&by, Method::POST, &path, format!("{{\"{}\": ", site.mark())).await;
    }
    good
}

/// The same over MCP, by a token.
async fn over_mcp(site: &mut Site) {
    let (here, server) = (site.new_token("token.create").await, site.new_token("account.create_token").await);
    for row in table().iter().filter(|(id, _)| OPS.iter().any(|op| op.id == *id)) {
        let is_server = scope(row.0) == Scope::Server;
        let by = if is_server { server.clone() } else { here.clone() };
        let path = if is_server { "/mcp".to_string() } else { format!("/{}/mcp", address()) };
        let input = sample(row.0);
        let mut all = vec![input.clone()];
        for field in fields(row) {
            let mut input = input.clone();
            input[field] = json!(site.mark());
            all.push(input);
        }
        for arguments in all {
            let params = json!({"name": row.0.replace('.', "_"), "arguments": arguments});
            let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params});
            site.send(&by, Method::POST, &path, call.to_string()).await;
        }
    }
    for (method, name) in [(site.mark(), site.mark()), ("tools/call".into(), site.mark())] {
        let call = json!({"jsonrpc": "2.0", "id": site.mark(), "method": method, "params": {"name": name}});
        site.send(&here, Method::POST, &format!("/{}/mcp", address()), call.to_string()).await;
    }
}

/// Every way in and out that is no operation.
async fn other_ways(site: &mut Site, data: &Path, provider: &Small) {
    site.put_back().await;
    let (by, nobody) = (site.browser.clone(), As::Browser(String::new()));
    let (get, post, at) = (Method::GET, Method::POST, address());
    let channel = format!("#{MARK}-plans");

    // Addresses, of pages too: the names in them are of people.
    for path in ["", "/c", "/files/1", "/api/v1", "/api/v1/events", "/mcp"] {
        for start in [format!("/{at}"), String::new()] {
            let path = format!("{start}{path}/{}?{}={}", site.mark(), site.mark(), site.mark());
            for method in [&get, &post] {
                site.send(&by, method.clone(), &path, site.mark()).await;
            }
        }
    }

    // A file, there and back.
    let name = format!("{}.txt", site.mark());
    let up = site.good("file.upload", json!({"name": name})).await["upload_url"].as_str().unwrap().to_string();
    let path =
        |url: &str| url.split_once("://").unwrap().1.split_once('/').map(|(_, path)| format!("/{path}")).unwrap();
    let (_, _, file) = site.send(&nobody, post.clone(), &path(&up), site.mark()).await;
    let down = site.good("file.download", json!({"file_id": file["id"]})).await["download_url"].take();
    let down = path(down.as_str().unwrap());
    assert_eq!(site.send(&nobody, get.clone(), &down, String::new()).await.0, 200, "{down}");
    let path = format!("/{at}/api/v1/files?name={}", site.mark());
    assert_eq!(site.send(&by, post.clone(), &path, site.mark()).await.0, 200);
    // One that breaks off halfway.
    let As::Browser(cookie) = &by else { unreachable!() };
    let mut tcp = TcpStream::connect(site.server.addr()).unwrap();
    let host = site.server.url().replace("http://", "");
    write!(
        tcp,
        "POST {path} HTTP/1.1\r\nhost: {host}\r\ncookie: {cookie}\r\nsec-fetch-site: same-origin\r\ncontent-length: 9999\r\n\r\n{}",
        site.mark()
    )
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(tcp);

    // Another site, and an address where no passkey works.
    let from = |site: &Site, name: &'static str, value: &str, id: &str| {
        let request = site.http.post(format!("http://{}/api/v1/{id}", site.server.addr())).body("{}");
        request.header("host", site.server.url().replace("http://", "")).header("cookie", cookie).header(name, value)
    };
    let away = from(site, "origin", "https://another.example", "auth.logout").send().await.unwrap();
    assert_eq!(away.status(), 403);
    let away = site.http.post(format!("http://{}/api/v1/auth.start", site.server.addr())).body("{}");
    away.header("host", "elsewhere.example")
        .header("content-type", "application/json")
        .header("sec-fetch-site", "same-origin")
        .send()
        .await
        .unwrap();

    // The live events, and what somebody writes into them.
    let mut request =
        format!("ws://{}/{at}/api/v1/events?since={}", site.server.addr(), 0).into_client_request().unwrap();
    let As::Token(token) = site.new_token("token.create").await else { unreachable!() };
    request.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    let (mut stream, _) = connect_async(request).await.unwrap();
    stream.next().await.unwrap().unwrap();
    futures_util::SinkExt::send(&mut stream, Message::text(site.mark())).await.unwrap();
    drop(stream);

    // Webhooks, both ways: what comes in, what is wrong with it, and somebody who answers with a page about it.
    let made = site.good("webhook.create", json!({"kind": "incoming", "name": site.mark(), "channel": channel})).await;
    let hook = made["post_url"].as_str().unwrap().split_once(&at).unwrap().1.to_string();
    let text = json!({"text": site.mark(), "username": site.mark()}).to_string();
    for (body, status) in [(text, 200), (site.mark(), 400), (json!({"text": 1, MARK: 1}).to_string(), 400)] {
        assert_eq!(site.send(&nobody, post.clone(), &format!("/{at}{hook}"), body).await.0, status);
    }
    let says = site.mark();
    let there = stand_in(move |_| answer("500 Internal Server Error", &format!("{{\"error\": \"{says}\"}}")));
    let there = there.trim_start_matches("http://").to_string();
    for host in [there.as_str(), "127.0.0.1:1", &format!("{MARK}.invalid")] {
        let url = format!("http://{0}:{0}@{host}/{0}?{0}={0}", site.mark());
        site.good("webhook.create", json!({"kind": "outgoing", "url": url})).await;
    }

    // A push. `push.keep` takes only the services that there are, so this browser goes straight into the database.
    let says = site.mark();
    let service = stand_in(move |_| answer("403 Forbidden", &says));
    let browser = Browser::at(&format!("{service}/{}", site.mark()));
    let As::Browser(cookie) = &by else { unreachable!() };
    let hash = auth::hash(cookie.split_once('=').unwrap().1);
    let accounts = Store::open(&data.join("server.db"), Kind::Server, Clock::default()).unwrap();
    let now = Clock::default().now();
    let session = accounts.read(move |tx| store::session(tx, &hash, now)).await.unwrap().unwrap().session_id().unwrap();
    let workspace = Store::open(&data.join("workspaces/1/moot.db"), Kind::Workspace, Clock::default()).unwrap();
    let input = browser.input();
    let text = |name: &str| input[name].as_str().unwrap().to_string();
    let new = Subscription {
        user_id: 1,
        session_id: session,
        endpoint: text("endpoint"),
        p256dh: text("p256dh"),
        auth: text("auth"),
    };
    workspace.write(move |tx, _| store::add_subscription(tx, &new, now)).await.unwrap();
    // She is away, and wants to hear of all there is.
    for (id, input) in [
        ("presence.set", json!({"state": "away"})),
        ("user.update", json!({"notify": "all"})),
        ("channel.set_notify", json!({"channel": channel, "notify": "all"})),
    ] {
        site.good(id, input).await;
    }
    let to_sanne = json!({"text": format!("@{MARK}-sanne {}", site.mark())}).to_string();
    assert_eq!(site.send(&nobody, post.clone(), &format!("/{at}{hook}"), to_sanne).await.0, 200);
    site.has_lines(&["hook.failed", "push.failed", "stream.closed"]).await;

    // The login provider: Sanne connects it and signs in with it, a stranger tries to, and then what comes back is wrong.
    let (person, stranger) = (site.mark(), site.mark());
    for (id, by, who) in [
        ("provider.start", &by, Some(&person)),
        ("auth.use_provider", &nobody, Some(&person)),
        ("auth.use_provider", &nobody, Some(&stranger)),
        ("auth.use_provider", &nobody, None),
    ] {
        let input = json!({"to": format!("/{at}/c/{}", site.mark())});
        let (status, headers, start) = site.ask(by, id, &input).await;
        assert_eq!(status, 200, "{id}: {start}");
        let As::Browser(own) = by else { unreachable!() };
        let own = As::Browser(join(&[own, &cookies(&headers)]));
        let (status, more, _) = site.send(&own, get.clone(), start["url"].as_str().unwrap(), String::new()).await;
        assert_eq!(status, 303, "{id}: {start}");
        let asked = Url::parse(more["location"].to_str().unwrap()).unwrap();
        let As::Browser(own) = own else { unreachable!() };
        let own = As::Browser(join(&[&own, &cookies(&more)]));
        let back = match who {
            Some(who) => provider.sign_in(&asked, who),
            None => {
                format!("/oidc/callback?error={0}&error_description={0}&state={1}", site.mark(), said(&asked, "state"))
            }
        };
        // The second time it is used up.
        for _ in 0..2 {
            site.send(&own, get.clone(), &back, String::new()).await;
        }
    }
    let back = format!("/oidc/callback?code={0}&state={0}", site.mark());
    site.send(&nobody, get.clone(), &back, String::new()).await;

    // Who does not wait for the answer: something else has the database.
    let mut request = site.http.post(format!("http://{}/{at}/api/v1/message.send", site.server.addr()));
    request = request.header("host", site.server.url().replace("http://", "")).header("cookie", cookie);
    request = request.header("sec-fetch-site", "same-origin").json(&json!({"channel": channel, "text": site.mark()}));
    let (begun, has_it) = tokio::sync::oneshot::channel();
    let (gone, is_gone) = std::sync::mpsc::channel::<()>();
    let held = workspace.write(move |_, _| {
        let _ = begun.send(());
        let _ = is_gone.recv();
        thread::sleep(Duration::from_millis(400)); // for the server to see that nobody waits
        Ok(())
    });
    let (held, gone) = tokio::join!(held, async {
        has_it.await.unwrap();
        let answer = request.timeout(Duration::from_millis(100)).send().await;
        drop(gone);
        answer
    });
    held.unwrap();
    assert!(gone.unwrap_err().is_timeout());

    // Names in a displayed sentence are from today's tables. No text somebody typed is in the actions themselves.
    for db in [&accounts, &workspace] {
        let saved = db
            .read(|tx| {
                let mut list = tx.prepare("SELECT * FROM actions")?;
                let columns = list.column_count();
                let mut rows = list.query([])?;
                let mut words = String::new();
                while let Some(row) = rows.next()? {
                    for i in 0..columns {
                        if let Ok(word) = row.get_ref(i)?.as_str() {
                            words.push_str(word);
                            words.push('\n');
                        }
                    }
                }
                Ok(words)
            })
            .await
            .unwrap();
        assert!(!saved.is_empty());
        has_nothing_private(&saved, &site.secrets, data.parent().unwrap());
    }

    // The host can copy the check and search through problems, not the settings or addresses behind them.
    let check = site.good("server.check", json!({})).await;
    assert!(check["report"].as_str().unwrap().contains("Settings file:"));
    has_nothing_private(&check.to_string(), &site.secrets, data.parent().unwrap());
    let problems = site.good("server.list_problems", json!({})).await;
    assert!(!problems["items"].as_array().unwrap().is_empty());
    has_nothing_private(&problems.to_string(), &site.secrets, data.parent().unwrap());

    // Databases that are not what moot left there: a column that is gone, a text where a number belongs, a table that is gone.
    let one = json!({"channel": channel});
    let new = json!({"channel": channel, "text": site.mark()});
    for (broken, op, input) in [
        ("RENAME COLUMN text TO words", "message.send", &new),
        ("RENAME COLUMN words TO text", "message.show", &json!({"message_id": 0})),
        ("RENAME COLUMN created_at TO was", "message.list", &one),
        ("ADD COLUMN created_at TEXT DEFAULT 'zulumark'", "message.list", &one),
        ("RENAME TO zulumark", "message.list", &one),
    ] {
        let sql = format!("ALTER TABLE messages {broken}");
        workspace.write(move |tx, _| Ok(tx.execute_batch(&sql)?)).await.unwrap();
        let status = if op == "message.show" { 404 } else { 500 };
        assert_eq!(site.ask(&by, op, input).await.0, status, "{op} after {broken}");
        site.send(&nobody, post.clone(), &format!("/{at}{hook}"), json!({"text": site.mark()}).to_string()).await;
    }
    // And JSON that has another word than it should.
    let sql = "UPDATE passkeys SET data = '{\"cred\": \"zulumark\"}'";
    accounts.write(move |tx, _| Ok(tx.execute_batch(sql)?)).await.unwrap();
    let (_, _, start) = site.ask(&nobody, "auth.start", &json!({})).await;
    let input = json!({"attempt": start["attempt"], "credential": site.sanne.show(&start, &site.server.url())});
    assert_eq!(site.ask(&nobody, "auth.finish", &input).await.0, 500);
}

/// Keys of each kind that do not work, and then more of them than a person mistypes.
async fn wrong_keys(site: &mut Site) {
    let nobody = As::Browser(String::new());
    let at = address();
    for (id, input) in [
        ("invite.start", json!({"token": site.mark(), "handle": "cara", "name": "Cara"})),
        ("auth.use_link", json!({"token": site.mark()})),
    ] {
        site.ask(&nobody, id, &input).await;
    }
    let As::Browser(cookie) = &site.browser else { unreachable!() };
    let session = As::Browser(format!("{}={}", cookie.split_once('=').unwrap().0, site.mark()));
    site.ask(&session, "client.boot", &json!({})).await;
    for _ in 0..if cfg!(debug_assertions) { 30 } else { 400 } {
        site.send(&As::Token(site.mark()), Method::POST, &format!("/{at}/mcp"), "{}".into()).await;
        site.send(&nobody, Method::POST, &format!("/{at}/hooks/{}", site.mark()), "{}".into()).await;
    }
}

impl Site {
    /// Some lines come after the answer.
    async fn has_lines(&self, events: &[&str]) {
        let start = Instant::now();
        for event in events {
            while !fs::read_to_string(&self.server.log).unwrap().contains(event) {
                assert!(start.elapsed() < Duration::from_secs(20), "the log has no {event}");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }
}

/// How a text can stand in a line: as it is, in an address, in JSON, and in base64 at each of its three places.
fn forms(text: &str) -> Vec<String> {
    let address: String = text
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).into() } else { format!("%{b:02X}") })
        .collect();
    let quoted = json!(text).to_string();
    let mut all = vec![text.to_string(), address, quoted[1..quoted.len() - 1].to_string()];
    for before in 0..3 {
        let bytes = [&b"xx"[..before], text.as_bytes()].concat();
        for whole in [STANDARD.encode(&bytes), URL_SAFE_NO_PAD.encode(&bytes)] {
            // What stands at its two ends is mixed with what is around it.
            let end = (bytes.len() / 3) * 4;
            all.push(whole[(before * 8).div_ceil(6)..end].to_string());
        }
    }
    all.sort();
    all.dedup();
    all
}

/// Fails with the lines that have something in them that is private.
fn has_nothing_private(log: &str, secrets: &[String], home: &Path) {
    let home = home.to_str().unwrap();
    let mut private: Vec<String> = [MARK, home, "SELECT ", "INSERT INTO"].iter().flat_map(|text| forms(text)).collect();
    // On GitHub it is a word that says nothing.
    private.extend(std::env::var("USER").ok().filter(|user| user.len() > 6));
    private.extend(secrets.iter().flat_map(|secret| forms(secret)));
    let found: Vec<_> = log
        .lines()
        .filter_map(|line| {
            private
                .iter()
                .find(|text| line.contains(*text) || line.to_lowercase().contains(*text))
                .map(|text| (text, line))
        })
        .take(5)
        .collect();
    assert!(found.is_empty(), "the log has something private: {found:#?}");
}

#[tokio::test]
async fn nothing_private_is_logged() {
    tokio::join!(nothing_private("text"), nothing_private("json"));
}

async fn nothing_private(format: &str) {
    let home = tempfile::Builder::new().prefix(MARK).tempdir().unwrap();
    let provider = Small::start().await;
    *provider.clock.lock().unwrap() = Some(Clock::default());
    let addr = metrics::address();
    let mut site = Site::start(home.path(), format, &provider, &addr).await;

    let good = over_the_table(&mut site).await;
    over_mcp(&mut site).await;
    other_ways(&mut site, &home.path().join("data"), &provider).await;
    wrong_keys(&mut site).await;

    let metrics = site.http.get(format!("http://{addr}/metrics")).send().await.unwrap().text().await.unwrap();
    has_nothing_private(&metrics, &site.secrets, home.path());
    let counted = |name: &str| {
        metrics
            .lines()
            .any(|line| line.strip_prefix(name).is_some_and(|n| n.trim().parse::<u64>().is_ok_and(|n| n > 0)))
    };
    for name in [
        r#"moot_requests_total{op="message.send",code="internal"}"#,
        r#"moot_sign_in_total{with="passkey",result="signed_in"}"#,
        r#"moot_sign_in_total{with="provider",result="signed_in"}"#,
        r#"moot_sign_in_total{with="provider",result="not_signed_in"}"#,
        r#"moot_sign_in_total{with="provider",result="provider_failed"}"#,
        r#"moot_log_lines_total{level="debug"}"#,
    ] {
        assert!(counted(name), "missing {name} in metrics");
    }
    let Site { server, secrets, .. } = site;
    let (_, stdout, log) = server.end("-TERM").await;
    assert_eq!(stdout, "");
    has_nothing_private(&log, &secrets, home.path());
    let snapshot = fs::read_to_string(home.path().join("data/server.state")).unwrap();
    assert!(snapshot.contains("Settings file:"));
    has_nothing_private(&snapshot, &secrets, home.path());
    if format == "text" {
        let stderr = fs::read_to_string(home.path().join("log")).unwrap();
        has_nothing_private(&stderr, &secrets, home.path());
        assert!(!stderr.contains("server.ready"), "the log was written twice");
    }

    // A log that says nothing would pass too. So each thing that happened has its line, and nearly every operation did what it is for:
    // the others need a link of their own, or come first in `put_back`.
    let not: Vec<_> = OPS.iter().map(|op| op.id).filter(|id| !good.contains(id)).collect();
    assert!(not.len() * 5 < OPS.len(), "these did not work: {not:?}");
    let line = |event: &str, field: &str| {
        let as_json = field.split_once('=').map(|(name, value)| format!("\"{name}\":\"{value}\""));
        log.lines().any(|line| {
            let has = |text: &str| line.contains(text);
            match format {
                "json" => has(&format!("\"event\":\"{event}\"")) && as_json.as_deref().is_none_or(has),
                _ => has(&format!(" {event} ")) && (field.is_empty() || has(&format!(" {field}"))),
            }
        })
    };
    let kinds = ["token", "session", "invite", "sign_in_link", "setup_link", "webhook"];
    for kind in kinds {
        assert!(counted(&format!(r#"moot_wrong_keys_total{{kind="{kind}"}}"#)), "no {kind} in metrics");
    }
    let keys = kinds.map(|kind| ("auth.bad_key", format!("kind={kind}")));
    let known = [
        ("server.ready", ""),
        ("http.request", "code=ok"),
        ("http.request", "code=broke_off"),
        ("http.request", "via=mcp"),
        ("http.refused", "field=text"),
        ("http.failed", "op=message.send"),
        ("http.failed", "op=message.list"),
        ("http.failed", "op=auth.finish"),
        ("http.failed", "via=hook"),
        ("auth.signed_in", "with=passkey"),
        ("auth.signed_in", "with=provider"),
        ("auth.not_signed_in", "reason=unknown"),
        ("auth.provider_failed", ""),
        ("auth.guessing", "ip=127.0.0.1"),
        ("auth.wrong_site", ""),
        ("auth.wrong_address", ""),
        ("stream.closed", ""),
        ("hook.refused", ""),
        ("hook.failed", "reason=status"),
        ("hook.failed", "reason=connect"),
        ("push.failed", "reason=not_allowed"),
        ("app.failed", "error=other"),
        ("action.done", "op=workspace.delete"),
    ];
    let known = known.map(|(event, field)| (event, field.to_string()));
    let limited = (!cfg!(debug_assertions)).then(|| ("http.limited", "limit=others".to_string()));
    let missing: Vec<_> =
        known.into_iter().chain(keys).chain(limited).filter(|(event, field)| !line(event, field)).collect();
    assert!(missing.is_empty(), "no line for {missing:?} in {log}");

    // The host can follow a stored event from the request through both kinds of delivery.
    for event in ["push.failed", "hook.failed"] {
        let seq = if format == "json" { "\"seq\":" } else { " seq=" };
        assert!(log.lines().any(|line| line.contains(event) && line.contains(seq)), "no seq on {event}");
    }

    // Who reads what, all day, is nobody's business.
    for line in log.lines() {
        let (debug, names) = match format {
            "json" => (line.contains("\"level\":\"debug\""), ["\"user\":", "\"account\":", "\"token\":"]),
            _ => (line.contains(" DEBUG "), [" user=", " account=", " token="]),
        };
        let has_name = names.iter().any(|name| line.contains(name));
        assert!(!(debug && has_name), "it names somebody: {line}");
        // Where somebody is stands in two events, and never beside who it is.
        let has_ip = line.contains("127.0.0.1") && !line.contains("server.ready");
        let may = ["auth.guessing", "http.limited"].iter().any(|event| line.contains(event));
        assert!(!has_ip || (may && !has_name), "it says where somebody is: {line}");
    }
}
