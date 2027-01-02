//! Types every example of the table at the demo, as Sanne, and keeps what came of it in `docs/api-examples.json`: work/api-docs.md, section 2.
//! So what the help shows is what happens.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use moot_api::{Right, Time};
use moot_server::provider::{Identity, Provider};
use moot_server::{Clock, Server, Settings, demo, http, store};
use reqwest::header::{COOKIE, HOST, ORIGIN, SET_COOKIE, USER_AGENT};
use tokio::net::TcpListener;
use tokio::task::AbortHandle;

use super::tests::{read, tree};
use super::*;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/api-examples.json");
/// 2026-03-12 14:30 UTC, as for the screenshots.
const NOW: i64 = 1_773_325_800_000;
const URL: &str = "https://chat.example.com";
const TEAM: &str = "stroopwafel";
const ISSUER: &str = "https://id.example.com";
/// What `-` reads: `git log -1`.
const STDIN: &str = "commit 5f2c1e9\nAuthor: Sanne de Vries\n\n    Say what the export costs on the price page\n";
/// In an example this stands for a secret that works.
const MADE_UP: &str = "not-a-real-invite";

/// In the demo a deleted workspace cannot come back. The example shows the call.
const NOT_SHOWN: &str = "workspace.restore";
/// Of these only a browser can do the last part, so the example shows the answer with the link.
const IN_A_BROWSER: [&str; 3] = ["passkey.create", "provider.connect", "push.subscribe"];

/// A made-up team of its own, and Sanne: in a browser, and with a token for the workspace and one for the server.
struct Demo {
    server: Server,
    at: String,
    browser: reqwest::Client,
    cookie: String,
    team: Client,
    accounts: Client,
    /// The secret of an invite that works.
    invite: String,
    folder: tempfile::TempDir,
    serves: AbortHandle,
}

impl Drop for Demo {
    fn drop(&mut self) {
        self.serves.abort();
    }
}

impl Demo {
    async fn new(noun: &str) -> Self {
        let provider = Provider::new(ISSUER, "moot", "not-a-real-secret", "Stroopwafel ID").unwrap();
        let settings = Settings {
            clock: Clock::stopped_at(Time(NOW)),
            url: Some(URL.into()),
            limits: false,
            provider: Some(provider),
            ..Default::default()
        };
        let server = demo::server(settings).await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let serve = http::serve(listener, server.clone(), http::router(server.clone()), std::future::pending());
        let serves = tokio::spawn(serve).abort_handle();

        let client = |url: String, token| Client::new(url.into(), token).unwrap();
        let mut demo = Self {
            team: client(format!("{at}/{TEAM}"), None),
            accounts: client(at.clone(), None),
            browser: reqwest::Client::new(),
            cookie: String::new(),
            invite: String::new(),
            folder: tempfile::tempdir().unwrap(),
            server,
            at,
            serves,
        };
        let signed_in = demo.ask("/api/v1/auth.demo", json!({"handle": "sanne"})).await;
        let cookie = signed_in.headers()[SET_COOKIE].to_str().unwrap();
        demo.cookie = cookie.split(';').next().unwrap().to_string();
        let manage = json!({"name": "examples", "may": "manage"});
        let token = async |path| demo.answer(path, manage.clone()).await["secret"].as_str().map(str::to_string);
        // Leave the workspaces quiet for server.check: even making a token would put a real time in its report.
        let team = if noun == "server" { None } else { token("/stroopwafel/api/v1/token.create").await };
        let accounts = token("/api/v1/account.create_token").await;
        (demo.team.token, demo.accounts.token) = (team, accounts);
        // Only there somebody looks at the list of them.
        if noun == "invite" {
            let made = demo.answer("/stroopwafel/api/v1/invite.create", json!({})).await;
            demo.invite = made["url"].as_str().unwrap().split_once('#').unwrap().1.to_string();
        }
        demo
    }

    /// Sanne, in the browser.
    async fn ask(&self, path: &str, input: Value) -> reqwest::Response {
        let request = self.browser.post(format!("{}{path}", self.at)).json(&input);
        let request = request.header(HOST, "chat.example.com").header(ORIGIN, URL).header(COOKIE, &self.cookie);
        request.header(USER_AGENT, "Mozilla/5.0 (Macintosh) Firefox/140.0").send().await.unwrap()
    }

    async fn answer(&self, path: &str, input: Value) -> Value {
        let answer = self.ask(path, input).await;
        let (status, body) = (answer.status(), answer.json().await.unwrap());
        assert_eq!(status, 200, "{path}: {body}");
        body
    }

    /// She opens the link, and says yes.
    async fn says_yes(&self, link: &str) {
        let secret = link.split_once('#').unwrap().1;
        self.answer("/api/v1/allow.show", json!({"secret": secret})).await;
        let done = self.answer("/api/v1/allow.answer", json!({"secret": secret, "allow": true})).await;
        assert_eq!(done["outcome"], "done", "{done}");
    }

    /// A program, with the token of the workspace or of the server. The answer as it came, and not as the command line says it.
    async fn call(&self, op: &Op, input: &Value) -> Result<Value, Value> {
        let client = if op.scope == Scope::Server { &self.accounts } else { &self.team };
        let request = self.browser.post(format!("{}/api/v1/{}", client.address.real(), op.id)).json(input);
        let answer = request.bearer_auth(client.token.as_ref().unwrap()).send().await.unwrap();
        let is_done = answer.status() == 200;
        let mut body: Value = answer.json().await.unwrap();
        if is_done { Ok(body) } else { Err(body["error"].take()) }
    }

    /// The newest event of each workspace, by address.
    async fn newest(&self) -> BTreeMap<String, i64> {
        let mut all = BTreeMap::new();
        for app in self.server.workspaces() {
            all.insert(app.address.to_string(), app.store.read(store::newest_seq).await.unwrap());
        }
        all
    }

    /// What was written since, whoever hears of it.
    async fn events(&self, before: &BTreeMap<String, i64>) -> Map<String, Value> {
        let mut all = Map::new();
        for app in self.server.workspaces() {
            // One that it made has none before.
            let since = before.get(&*app.address).copied().unwrap_or(0);
            let events = app.store.read(move |tx| {
                let mut events = BTreeMap::new();
                for user in store::users(tx, 0, u32::MAX)? {
                    let page = store::events_after(tx, user.id, since, 1000)?;
                    events.extend(page.into_iter().flat_map(|page| page.frames));
                }
                Ok(events)
            });
            let events: Vec<Value> =
                events.await.unwrap().into_values().map(|text| serde_json::from_str(&text).unwrap()).collect();
            if !events.is_empty() {
                all.insert(app.address.to_string(), events.into());
            }
        }
        all
    }

    /// Types a line, and tells what came of it.
    async fn types(&self, api: &Api, line: &str) -> (&'static Op, Map<String, Value>) {
        let args = read(&api.root, line);
        let (name, args) = args.subcommand().unwrap();
        let (op, args) = super::meant(name, args).unwrap();
        let mut input = args::to_input(&op.input_schema(), op.positional, args);
        if input["text"] == "-" {
            input["text"] = STDIN.into();
        }
        // Whoever reads the file sees the id that the command puts in place of the path.
        let files = input.get_mut("file_ids").and_then(Value::as_array_mut);
        for file in files.into_iter().flatten().filter(|file| file.is_string()) {
            let path = self.folder.path().join(file.as_str().unwrap());
            fs::write(&path, include_bytes!("../../../moot-server/demo/invoices.pdf")).unwrap();
            *file = path.to_str().unwrap().into();
        }
        if let Err(e) = files::send_paths(&self.team, op, &mut input).await {
            panic!("{line}: {}", e.message());
        }
        let mut record = Map::new();
        for (name, value) in [("command", line.into()), ("operation", op.id.into()), ("input", input.clone())] {
            record.insert(name.into(), value);
        }
        if op.id == NOT_SHOWN && line.contains(" canal-rowing") {
            return (op, record);
        }
        if let Some(link) = input["url"].as_str() {
            input["url"] = link.replace(MADE_UP, &self.invite).into();
        }
        let before = self.newest().await;
        let mut answer = self.call(op, &input).await;
        // The row asks first. A person in a terminal is asked there, so the example has no `--sure`.
        if let Err(e) = &answer {
            let needs_person = e["code"] == "needs_person";
            let is_sure = e["code"] == "invalid" && e["field"] == "sure";
            if needs_person || is_sure {
                record.insert("asks".into(), api.shown(&api.error, e.clone()));
            }
            if needs_person && op.right != Right::Browser {
                self.says_yes(e["open_url"].as_str().unwrap()).await;
                input["question"] = e["question"].clone();
                answer = self.call(op, &input).await;
            } else if is_sure {
                input["sure"] = true.into();
                answer = self.call(op, &input).await;
            }
        }
        match answer {
            Ok(output) => drop(record.insert("output".into(), api.shown(&api.output(op), output))),
            Err(e) if e["code"] == "needs_person" && op.right == Right::Browser => {}
            Err(e) => drop(record.insert("error".into(), api.shown(&api.error, e))),
        }
        let events = self.events(&before).await;
        if !events.is_empty() {
            record.insert("events".into(), events.into());
        }
        (op, record)
    }
}

/// The document, which says what is a secret.
struct Api {
    root: Command,
    document: Value,
    error: Value,
}

impl Api {
    fn new() -> Self {
        let document: Value = serde_json::from_str(&moot_api::openapi()).unwrap();
        Self { root: tree(), document, error: json!({"$ref": "#/components/schemas/ApiError"}) }
    }

    fn output(&self, op: &Op) -> Value {
        let path = if op.scope == Scope::Server { "" } else { "/{workspace}" };
        let post = &self.document["paths"][format!("{path}/api/v1/{}", op.id)]["post"];
        let schema = &post["responses"]["200"]["content"]["application/json"]["schema"];
        assert!(schema.is_object(), "{}", op.id);
        schema.clone()
    }

    /// The types of the events that are kept. The others are passed on, and only a stream has them.
    fn stored_events(&self) -> BTreeSet<String> {
        let all = self.document["components"]["schemas"]["Event"]["discriminator"]["mapping"].as_object().unwrap();
        let passed = ["typing", "presence", "ping", "reset"];
        all.keys().filter(|name| !passed.contains(&name.as_str())).cloned().collect()
    }

    /// An answer with a made-up one in place of each secret and of the number of the request, and nothing else changed.
    fn shown(&self, schema: &Value, mut value: Value) -> Value {
        self.hide(schema, &mut value);
        value
    }

    fn hide(&self, schema: &Value, value: &mut Value) {
        if let Some(to) = schema["$ref"].as_str() {
            self.hide(self.document.pointer(to.trim_start_matches('#')).unwrap(), value);
        }
        if let ("secret", Some(text)) = (schema["format"].as_str().unwrap_or_default(), value.as_str()) {
            *value = made_up(text).into();
        }
        if schema["format"] == "request-number" && value.is_string() {
            *value = "7k2m9xqd".into();
        }
        for one in ["anyOf", "oneOf", "allOf"].iter().filter_map(|kind| schema[*kind].as_array()).flatten() {
            self.hide(one, value);
        }
        for (name, field) in schema["properties"].as_object().into_iter().flatten() {
            if let Some(value) = value.get_mut(name) {
                self.hide(field, value);
            }
        }
        for one in value.as_array_mut().into_iter().flatten().filter(|_| schema["items"].is_object()) {
            self.hide(&schema["items"], one);
        }
    }
}

/// What stands before the secret stays: it says what it is, or where it goes. An address without one is the page to sign in.
fn made_up(secret: &str) -> String {
    let starts = ["#", "?key=", "/hooks/", "moot_server_", "moot_", "whsec_"];
    let start = starts.iter().find_map(|start| Some(&secret[..secret.find(start)? + start.len()])).unwrap_or("");
    if start.is_empty() && secret.starts_with(URL) {
        return secret.into();
    }
    format!("{start}{}", if start.ends_with("/invite#") { MADE_UP } else { "not-a-real-token" })
}

/// Every noun on a demo of its own, with its rows in their order, and what is wrong with the examples.
async fn all_of_them() -> (String, Vec<String>) {
    let (api, mut wrong, mut done) = (Api::new(), Vec::new(), BTreeMap::new());
    let nouns: BTreeSet<_> = OPS.iter().map(|op| op.parts().0).collect();
    for noun in nouns {
        let demo = Demo::new(noun).await;
        let mut rows: Vec<_> = OPS.iter().filter(|op| op.parts().0 == noun).collect();
        // What the others show, change and delete is the message that this one sends.
        rows.sort_by_key(|op| op.id != "message.send");
        let (mut sent, mut errors) = (Value::Null, BTreeMap::new());
        // All errors first, which change nothing: what the examples do could be in the way of one.
        for op in &rows {
            let mut of_it = Vec::new();
            for (code, line) in op.own_errors() {
                let Some(line) = line else { continue };
                let (meant, record) = demo.types(&api, line).await;
                let is_so = record.get("error").is_some_and(|error| error["code"] == json!(code));
                if meant.id != op.id || !is_so || ["asks", "events"].iter().any(|key| record.contains_key(*key)) {
                    let came = record.get("error").or(record.get("output")).or(record.get("asks"));
                    wrong.push(format!("{}: `{line}` does not cause {}: {came:?}", op.id, json!(code)));
                }
                of_it.push(Value::Object(record));
            }
            errors.insert(op.id, of_it);
        }
        for op in rows {
            if op.id == "provider.disconnect" {
                let sanne =
                    Identity { issuer: demo.server.provider.as_ref().unwrap().issuer(), subject: "sanne".into() };
                demo.server.accounts.write(move |tx, _| store::connect_to_provider(tx, 1, &sanne)).await.unwrap();
            }
            let mut examples = Vec::new();
            for line in op.examples() {
                let (meant, record) = demo.types(&api, line).await;
                if let Some(error) = record.get("error") {
                    wrong.push(format!("{}: `{line}` does not work: {error}", op.id));
                }
                if sent.is_null() && op.id == "message.send" {
                    sent = record.get("output").map(|message| message["id"].clone()).unwrap_or_default();
                }
                let input = &record["input"];
                let ids = [&input["message_id"], &input["thread_id"]].into_iter().filter(|id| !id.is_null());
                for id in ids.filter(|id| **id != sent) {
                    wrong.push(format!("{}: `{line}`: the example of message.send makes {sent}, not {id}", op.id));
                }
                if input["since"].is_number()
                    && (record["output"]["reset"] == true || record["output"]["items"] == json!([]))
                {
                    let newest = demo.newest().await[TEAM];
                    wrong.push(format!("{}: `{line}` has no events: the newest is {newest}", op.id));
                }
                if op.id == "message.search" && record["output"]["items"] == json!([]) {
                    wrong.push(format!("{}: `{line}` finds nothing", op.id));
                }
                if meant.id != op.id && record.get("output").is_none() {
                    wrong.push(format!("{}: `{line}` has no answer", op.id));
                }
                examples.push(record);
            }
            wrong.extend(misses(op, &examples));
            done.insert(op.id, json!({"examples": examples, "errors": errors[op.id]}));
        }
        if noun == "message" {
            wrong.extend(hint(&demo).await.filter(|_| wrong.iter().any(|one| one.starts_with("message."))));
        }
        if noun == "server" {
            // The log belongs to this process. Leave it as it was for the next run of the examples.
            demo.answer("/api/v1/server.set_log", json!({})).await;
        }
    }
    let mut events = BTreeSet::new();
    for record in done.values().flat_map(|row| row["examples"].as_array().unwrap()) {
        let of_all = record["events"].as_object().into_iter().flat_map(|all| all.values()).filter_map(Value::as_array);
        events.extend(of_all.flatten().map(|event| event["type"].as_str().unwrap().to_string()));
    }
    let never: Vec<_> = api.stored_events().difference(&events).cloned().collect();
    if !never.is_empty() {
        wrong.push(format!("no example writes {never:?}"));
    }
    // In the order of the table.
    let rows: Map<_, _> = OPS.iter().filter_map(|op| Some((op.id.to_string(), done.remove(op.id)?))).collect();
    let text = serde_json::to_string_pretty(&json!({"now": NOW, "url": URL, "operations": rows})).unwrap();
    (text + "\n", wrong)
}

/// What the examples of a row do not show.
fn misses(op: &Op, examples: &[Map<String, Value>]) -> Vec<String> {
    let of_it: Vec<_> = examples.iter().filter(|record| record["operation"] == op.id).collect();
    let every = |key: &str| of_it.iter().all(|record| record.contains_key(key));
    let mut wrong = Vec::new();
    let mut must = |is_so: bool, text: &str| {
        if !is_so {
            wrong.push(format!("{}: {text}", op.id));
        }
    };
    let has_sure = op.input_schema().get("properties").is_some_and(|all| all["sure"].is_object());
    let asks = of_it.iter().any(|record| record.contains_key("asks"));
    must(!has_sure || asks, "it has sure, and no example asked");
    must(op.right != Right::Passkey || every("asks"), "an example did not ask a person");
    let shows_a_link = every("asks") && !of_it.iter().any(|record| record.contains_key("output"));
    let is_one = IN_A_BROWSER.contains(&op.id);
    must(is_one == (op.right == Right::Browser), "IN_A_BROWSER has the rows with the right `browser`, and no other");
    must(!is_one || shows_a_link, "the answer has no link");
    must(is_one || op.id == NOT_SHOWN || every("output"), "an example has no answer");
    wrong
}

/// The numbers that move when the demo gets another message.
async fn hint(demo: &Demo) -> Option<String> {
    let newest = async |channel: &str, is_hers: bool| {
        let page = demo.team.call("message.list", &json!({"channel": channel})).await.ok()?;
        let mut all = page["items"].as_array()?.iter().rev();
        all.find(|one| !is_hers || one["user_id"] == 1).map(|one| one["id"].clone())
    };
    let (other, mine) = (newest("design", false).await?, newest("hackathon-2025", true).await?);
    Some(format!("message: one in #design is {other}, and one of Sanne in #hackathon-2025 is {mine}"))
}

/// `UPDATE_EXAMPLES=1` writes the file, as `just gen` does.
#[tokio::test]
async fn every_example_works() {
    let (now, wrong) = all_of_them().await;
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    if std::env::var_os("UPDATE_EXAMPLES").is_some() {
        let (again, _) = all_of_them().await;
        let first = differs(&now, &again);
        assert!(first.is_none(), "it is another one each time. Is it a secret without `format`? {}", first.unwrap());
        fs::write(FILE, &now).unwrap();
    }
    let old = fs::read_to_string(FILE).unwrap_or_default();
    let first = differs(&old, &now);
    assert!(first.is_none(), "docs/api-examples.json is not what happens: run just gen. {}", first.unwrap());
}

/// The first line that is not the same, and of which row.
fn differs(old: &str, new: &str) -> Option<String> {
    let mut row = "";
    let (mut old, mut lines) = (old.split('\n'), new.split('\n'));
    loop {
        let (old, new) = (old.next(), lines.next());
        if old.is_none() && new.is_none() {
            return None;
        }
        row = new.filter(|line| line.starts_with("    \"")).unwrap_or(row);
        if old != new {
            return Some(format!("{}\n- {}\n+ {}", row.trim(), old.unwrap_or(""), new.unwrap_or("")));
        }
    }
}

/// The short forms too, one after the other.
#[tokio::test]
async fn every_short_example_works() {
    let (api, demo) = (Api::new(), Demo::new("short").await);
    let mut all: Vec<_> =
        SHORT.iter().flat_map(|(name, _, lines)| lines.iter().map(move |line| (name, line))).collect();
    all.sort_by_key(|(name, _)| **name != "send");
    let mut sent = Value::Null;
    for (_, line) in all {
        let (_, record) = demo.types(&api, line).await;
        let output =
            record.get("output").unwrap_or_else(|| panic!("`{line}` does not work: {:?}", record.get("error")));
        if sent.is_null() {
            sent = output["id"].clone();
        }
        let thread = &record["input"]["thread_id"];
        assert!(thread.is_null() || *thread == sent, "`{line}`: the message that `moot send` makes is {sent}");
    }
}
