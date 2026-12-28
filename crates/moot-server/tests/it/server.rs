//! A real server on a port of its own with a temporary data folder, and what tests drive it with.

use std::env;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::ops::Deref;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use axum::http::{HeaderMap, HeaderName, HeaderValue, Method};
use axum::serve::Listener;
use futures_util::{SinkExt, StreamExt};
use moot_api::{ChannelKind, ErrorCode, May, OPS, Role, STEPS, Scope, Time, Who};
use moot_server::events::Times;
use moot_server::provider::Provider;
use moot_server::store::{self, NewAccount, NewToken, NewUser, Store, Uid};
use moot_server::uploads::Uploads;
use moot_server::{App, Clock, Server, Settings, auth, demo, http};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

/// How long a test waits for a thing that should happen.
const SOON: Duration = Duration::from_secs(2);
#[derive(Clone, Default)]
pub struct Options {
    /// Where the clock stands. Without it: at the time of the start. Either way it moves only when told.
    pub now: Option<i64>,
    pub limits: bool,
    /// The address that everybody seems to come from. Without it: 127.0.0.1.
    pub from: Option<IpAddr>,
    pub times: Times,
    /// `MOOT_URL`
    pub url: Option<String>,
    /// `MOOT_OIDC_…`
    pub provider: Option<Provider>,
    /// Nobody has set it up: no account and no workspace.
    pub empty: bool,
    /// It starts on a copy of these two, a `server.db` and a `workspace.db`, instead of empty, and nobody sets it up again.
    pub data: Option<PathBuf>,
    /// The made-up team, in memory.
    pub demo: bool,
    /// `MOOT_MAX_UPLOAD`. 0: as without it.
    pub max_upload: u64,
    /// Local unless a test explicitly selects an object store. A restart keeps the same store.
    pub uploads: Uploads,
    /// A disposable database from scripts/test-postgres.sh only.
    pub postgres: bool,
    /// Set on first start. Keep it to reopen the same database with a different data folder.
    pub postgres_id: Option<u64>,
    /// Pushes go to the makers of browsers and nowhere else, as they do outside of a test.
    pub real_pushes: bool,
    /// Where the names of outgoing webhooks lead. Without it only `localhost` leads anywhere: no test asks the internet.
    pub names: Option<Names>,
    /// From which address the machine sends to that of a webhook. Without it: as the machine says.
    pub sends_from: Option<SendsFrom>,
}

type Names = Arc<dyn Fn(&str) -> Vec<IpAddr> + Send + Sync>;
type SendsFrom = Arc<dyn Fn(IpAddr) -> Option<IpAddr> + Send + Sync>;

/// A running server, and its workspace at `/test`.
pub struct TestServer {
    pub server: Server,
    pub addr: SocketAddr,
    test: Workspace,
    pub options: Options,
    dir: tempfile::TempDir,
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl Deref for TestServer {
    type Target = Workspace;

    fn deref(&self) -> &Workspace {
        &self.test
    }
}

impl TestServer {
    pub async fn start() -> Self {
        Self::with(Options::default()).await
    }

    pub async fn with(options: Options) -> Self {
        let dir = tempfile::tempdir().unwrap();
        if let Some(data) = &options.data {
            fs::create_dir_all(dir.path().join("workspaces/1")).unwrap();
            fs::copy(data.join("server.db"), dir.path().join("server.db")).unwrap();
            fs::copy(data.join("workspace.db"), dir.path().join("workspaces/1/moot.db")).unwrap();
        }
        Self::on(dir, options).await
    }

    /// On what is in this folder.
    pub async fn on(dir: tempfile::TempDir, mut options: Options) -> Self {
        let clock = Clock::stopped_at(options.now.map_or_else(|| Clock::default().now(), Time));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (server, stop, task) = run(listener, &dir, clock, &mut options).await;
        let test = match server.workspaces().is_empty() && !options.empty {
            true => Workspace::make(&server, addr, "test", "Test").await,
            false => Workspace::there(&server, addr, "test").await,
        };
        Self { server, addr, test, options, dir, stop, task }
    }

    /// Another workspace on the same server, with an owner of its own who is not the server admin.
    pub async fn workspace(&self, address: &str) -> Workspace {
        Workspace::make(&self.server, self.addr, address, address).await
    }

    /// Somebody who has an account and is in no workspace.
    pub async fn outside(&self, handle: &str, server_admin: bool) -> Client {
        let (id, _) = account(&self.server, handle).await;
        let sql = "UPDATE accounts SET server_admin = ?1 WHERE id = ?2";
        self.server.accounts.write(move |tx, _| Ok(tx.execute(sql, (server_admin, id))?)).await.unwrap();
        Client::new(&self.server, self.addr, &self.address, 0, id).with_session().await
    }

    /// An admin of the workspace who runs the server too.
    pub async fn host(&self, handle: &str) -> Client {
        let client = self.admin(handle).await;
        self.runs_the_server(&client, true).await;
        client
    }

    pub async fn runs_the_server(&self, client: &Client, yes: bool) {
        let id = client.account;
        self.server.accounts.write(move |tx, _| store::set_server_admin(tx, id, yes)).await.unwrap();
    }

    /// The token of a new setup link.
    pub async fn setup_token(&self) -> String {
        let token = auth::secret().unwrap();
        let (hash, now) = (auth::hash(&token), self.clock().now());
        self.server.accounts.write(move |tx, _| store::add_setup_link(tx, &hash, now)).await.unwrap();
        token
    }

    /// The token of a new sign-in link for somebody.
    pub async fn sign_in_token(&self, client: &Client) -> String {
        let token = auth::secret().unwrap();
        let (id, hash, now) = (client.account, auth::hash(&token), self.clock().now());
        self.server
            .accounts
            .write(move |tx, _| store::add_sign_in_link(tx, id, None, false, &hash, now))
            .await
            .unwrap();
        token
    }

    /// The answer to a question in SQL to the server's database: for what no operation tells.
    pub async fn ask_server(&self, sql: &'static str) -> Value {
        ask(&self.server.accounts, sql).await
    }

    pub fn clock(&self) -> &Clock {
        &self.server.clock
    }

    /// The data folder.
    pub fn dir(&self) -> &std::path::Path {
        self.dir.path()
    }

    /// Ends the server as SIGTERM does, and hands over its folder. Its databases can still be open: see [`TestServer::close`].
    pub async fn stop(self) -> tempfile::TempDir {
        self.stop.send(()).unwrap();
        self.task.await.unwrap();
        self.dir
    }

    /// The same, and its databases are closed, as they are once the process has ended: all that was written is in them and
    /// nothing in a `-wal`. What nobody waits for, such as looking up whom a message goes to, can hold them a little longer than
    /// the server runs, and so does every [`Client`]: drop those first.
    pub async fn close(self) -> tempfile::TempDir {
        // The last one of each is here, so it closes here.
        let mut stores = vec![self.server.accounts.clone(), self.server.at("").store];
        stores.extend(self.server.workspaces().into_iter().map(|app| app.store));
        let dir = self.stop().await;
        let free = async {
            while stores.iter().any(|store| Arc::strong_count(store) > 1) {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(SOON, free).await.expect("something still holds the databases open");
        dir
    }

    /// The same folder, port and clock.
    pub async fn restart(self) -> Self {
        self.restart_with(|_| {}).await
    }

    /// The same, after the host has changed its settings.
    pub async fn restart_with(self, change: impl FnOnce(&mut Options)) -> Self {
        let Self { server, addr, test, mut options, dir, stop, task } = self;
        change(&mut options);
        stop.send(()).unwrap();
        task.await.unwrap();
        let clock = server.clock.clone();
        let (address, name) = (test.address.clone(), test.owner.clone());
        drop((server, test));
        let listener = TcpListener::bind(addr).await.unwrap();
        let (server, stop, task) = run(listener, &dir, clock, &mut options).await;
        let test = Workspace { owner: name, ..Workspace::there(&server, addr, &address).await };
        Self { server, addr, test, options, dir, stop, task }
    }
}

/// One workspace of a [`TestServer`].
pub struct Workspace {
    pub app: App,
    pub address: String,
    pub general: i64,
    server: Server,
    addr: SocketAddr,
    owner: Client,
}

impl Workspace {
    /// With an owner `olga` in the first one, who is the server admin. In another she is `olga-<address>`.
    async fn make(server: &Server, addr: SocketAddr, address: &str, name: &str) -> Self {
        let handle = if server.workspaces().is_empty() { "olga".into() } else { format!("olga-{address}") };
        let account = account(server, &handle).await;
        let me = server.accounts.read(move |tx| Ok((store::account(tx, account.0)?, account.1)));
        let (one, uid) = me.await.unwrap();
        let owner = moot_server::folder::Owner::of(&one, uid);
        let app = server.make(owner, name.into(), address.into(), |_| Ok(None)).await.unwrap();
        // The tests count from 1.
        app.store.write(|tx, _| Ok(tx.execute_batch("DELETE FROM events")?)).await.unwrap();
        let general = app.store.read(|tx| Ok(store::workspace(tx)?.general_channel_id)).await.unwrap();
        let owner = Client::new(server, addr, address, 1, one.id).with_session().await;
        Self { app, address: address.into(), general, server: server.clone(), addr, owner }
    }

    /// One that is there already, or an address where there is none.
    async fn there(server: &Server, addr: SocketAddr, address: &str) -> Self {
        let app = server.at(address);
        let general = app
            .store
            .read(|tx| Ok(tx.query_row("SELECT coalesce(max(general_id), 0) FROM workspace", [], |r| r.get(0))?));
        let general = general.await.unwrap();
        let owner = Client::new(server, addr, address, 0, 0);
        Self { app, address: address.into(), general, server: server.clone(), addr, owner }
    }

    /// A person in `general`, with a session. Who has this handle in another workspace is the same person here.
    pub async fn member(&self, handle: &str) -> Client {
        self.person(handle, Role::Member).await
    }

    pub async fn admin(&self, handle: &str) -> Client {
        self.person(handle, Role::Admin).await
    }

    /// Writes someone straight into the two stores.
    pub async fn person(&self, handle: &str, role: Role) -> Client {
        let (account, uid) = account(&self.server, handle).await;
        let (id, now, general, name) = (self.app.id, self.app.clock.now(), self.general, handle.to_string());
        let join = self.server.accounts.write(move |tx, _| store::add_membership(tx, account, id));
        join.await.unwrap();
        let user = self.app.store.write(move |tx, _| {
            let id = store::add_user(tx, &NewUser { account: Some(uid), handle: &name, name: &name, role }, now)?;
            store::add_member(tx, general, id, now)?;
            Ok(id)
        });
        Client::new(&self.server, self.addr, &self.address, user.await.unwrap(), account).with_session().await
    }

    /// A bot, which is in no channel, with a token.
    pub async fn bot(&self, handle: &str) -> Client {
        let (now, handle) = (self.app.clock.now(), handle.to_string());
        let bot = self.app.store.write(move |tx, _| {
            store::add_user(tx, &NewUser { account: None, handle: &handle, name: &handle, role: Role::Member }, now)
        });
        self.user(bot.await.unwrap()).await
    }

    pub fn owner(&self) -> Client {
        self.owner.clone()
    }

    /// Someone who is in the database already, with a token.
    pub async fn user(&self, id: i64) -> Client {
        Client::new(&self.server, self.addr, &self.address, id, 0).with_token().await
    }

    /// Someone who was deactivated, with the session they had.
    pub async fn gone(&self, handle: &str) -> Client {
        let client = self.member(handle).await;
        let (id, now) = (client.id, self.app.clock.now());
        self.app.store.write(move |tx, _| store::deactivate(tx, id, now)).await.unwrap();
        client
    }

    /// A private channel with these people in it. The first one made it.
    pub async fn private(&self, name: &str, people: &[i64]) -> i64 {
        self.channel(ChannelKind::Private, name, people).await
    }

    /// The same, of any kind but a direct message.
    pub async fn channel(&self, kind: ChannelKind, name: &str, people: &[i64]) -> i64 {
        let (name, people, now) = (name.to_string(), people.to_vec(), self.app.clock.now());
        let add = self.app.store.write(move |tx, _| {
            let id = store::add_channel(tx, kind, &name, "", people[0], now)?;
            for user in people {
                store::add_member(tx, id, user, now)?;
            }
            Ok(id)
        });
        add.await.unwrap()
    }

    /// The answer to a question in SQL that has one: for what no operation tells.
    pub async fn ask(&self, sql: &'static str) -> Value {
        ask(&self.app.store, sql).await
    }

    /// What `invite.show` and `invite.join` take, for the secret of an invite here.
    pub fn link(&self, secret: &str) -> Value {
        json!({"url": format!("http://localhost:{}/{}/invite#{secret}", self.addr.port(), self.address)})
    }

    /// No session, no token.
    pub fn nobody(&self) -> Client {
        Client::new(&self.server, self.addr, &self.address, 0, 0)
    }
}

async fn ask(store: &std::sync::Arc<Store>, sql: &'static str) -> Value {
    let text = store
        .read(move |tx| {
            let pg = matches!(tx, store::Transaction::Postgres(_)).then(|| postgres_ask(sql));
            Ok(tx.query_row(pg.as_deref().unwrap_or(sql), [], |r| r.get::<_, String>(0))?)
        })
        .await
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Only the literal questions in these tests. Return JSON as text, as SQLite does.
fn postgres_ask(sql: &str) -> String {
    let sql = if let Some(array) = sql.strip_prefix("SELECT json_group_array(") {
        let (item, from) = array.split_once(") FROM ").unwrap();
        // Postgres need not scan in key order, particularly after an update.
        let item = match item {
            "reason" => "reason ORDER BY message_id",
            "json_array(message_id, reason)" => "json_array(message_id, reason) ORDER BY message_id",
            "message_id" => "message_id ORDER BY seq",
            "json_array(account_id, workspace_id)" => {
                "json_array(account_id, workspace_id) ORDER BY account_id, workspace_id"
            }
            "workspace_id" => "workspace_id ORDER BY workspace_id",
            "revoked_at" => "revoked_at ORDER BY id",
            "uses" => "uses ORDER BY id",
            "deleted_at IS NOT NULL" => "(deleted_at IS NOT NULL)::int ORDER BY id",
            "DISTINCT may || ifnull(manage_until, '')" => "DISTINCT may || coalesce(manage_until::text, '')",
            _ => item,
        };
        format!("SELECT coalesce(json_agg({item}), '[]')::text FROM {from}")
    } else if let Some(object) = sql.strip_prefix("SELECT json_group_object(") {
        let (pair, from) = object.split_once(") FROM ").unwrap();
        format!("SELECT coalesce(json_object_agg({pair}), '{{}}')::text FROM {from}")
    } else {
        format!("SELECT answer::text FROM ({sql}) AS question(answer)")
    };
    sql.replace("SELECT json(", "SELECT to_json(")
        .replace("json_array(", "json_build_array(")
        .replace("json_object(", "json_build_object(")
        .replace("hex(hash)", "upper(encode(hash, 'hex'))")
        .replace("hex(credential_id)", "upper(encode(credential_id, 'hex'))")
        .replace("ifnull(json(last_used_at), 'null')", "coalesce(last_used_at::text, 'null')")
        .replace("off = 0", "NOT off")
        .replace("issuer, subject, server_admin", "issuer, subject, server_admin::int")
        .replace(
            "max(cursor_seq) = (SELECT max(seq) FROM events)",
            "(max(cursor_seq) = (SELECT max(seq) FROM events))::int",
        )
        .replace("payload ->> '$.message.text'", "payload::json #>> '{message,text}'")
        .replace("json(payload)", "payload::json")
        .replace("json((SELECT json_group_array(seq) FROM events))", "ARRAY(SELECT seq FROM events ORDER BY seq)")
        .replace(
            "json((SELECT json_group_array(id) FROM (SELECT id FROM invites ORDER BY id)))",
            "ARRAY(SELECT id FROM invites ORDER BY id)",
        )
}

/// The account with this handle, a new one when there is none. The first one is the server admin.
async fn account(server: &Server, handle: &str) -> (i64, Uid) {
    let (handle, now) = (handle.to_string(), server.clock.now());
    let account = server.accounts.write(move |tx, _| {
        if let Some((&uid, _)) = store::handles(tx, now)?.of.iter().find(|(_, name)| **name == handle) {
            return Ok((tx.query_row("SELECT id FROM accounts WHERE uid = ?1", [&uid[..]], |r| r.get(0))?, uid));
        }
        let (uid, server_admin) = (auth::uid()?, !store::has_accounts(tx)?);
        let person = NewAccount { uid, handle: &handle, name: &handle, server_admin };
        Ok((store::add_account(tx, &person, now)?, uid))
    });
    account.await.unwrap()
}

/// scripts/test-postgres.sh env MOOT_TEST_POSTGRES=1 selects Postgres for ordinary tests too.
fn postgres(dir: &Path, o: &mut Options) -> Option<(store::Database, bool)> {
    if !o.postgres && o.postgres_id.is_none() {
        if env::var("MOOT_TEST_POSTGRES").as_deref() != Ok("1") || o.data.is_some() {
            return None;
        }
        if dir.join("server.db").exists() || dir.join("moot.db").exists() {
            return None;
        }
    }
    assert!(env::var_os("MOOT_UPLOADS").is_none_or(|v| v == "local"), "No cloud uploads in Postgres tests");
    let host = env::var("PGHOST").expect("run with scripts/test-postgres.sh");
    let suffix = host.strip_prefix("/tmp/moot-pg.").expect("not the helper's socket folder");
    assert!(suffix.len() == 10 && suffix.bytes().all(|b| b.is_ascii_alphanumeric()));
    let folder = fs::symlink_metadata(&host).unwrap();
    assert!(folder.is_dir() && folder.mode() & 0o077 == 0);

    // TestServer::on can also reopen the original folder with fresh options.
    let initialize = o.postgres_id.is_none() && !dir.join("postgres.instance").try_exists().unwrap();
    let id = o.postgres_id.get_or_insert_with(|| {
        let mut hash = DefaultHasher::new();
        dir.hash(&mut hash);
        hash.finish()
    });
    let name = format!("moot_{id:016x}");
    if initialize {
        let status = Command::new("createdb")
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap())
            .args(["-w", "-h", &host, "-p", "5432", "-U", "postgres", "-T", "template0", &name])
            .status()
            .unwrap();
        assert!(status.success(), "createdb failed: {status}");
    }
    let url = format!("postgresql:///{name}?user=postgres&host={host}&port=5432&sslmode=disable");
    Some((store::Database::parse(&url).unwrap(), initialize))
}

#[tokio::test]
#[ignore = "needs scripts/test-postgres.sh"]
async fn postgres_servers_are_separate_and_can_reopen_with_a_new_folder() {
    let first = TestServer::with(Options { postgres: true, uploads: Uploads::in_memory(), ..Default::default() }).await;
    first.workspace("extra").await;
    let second = TestServer::with(Options { postgres: true, ..Default::default() }).await;
    assert_eq!(second.server.workspaces().len(), 1);

    let saved = first.options.clone();
    drop(first.stop().await);
    let reopened = TestServer::with(saved).await;
    assert_eq!(reopened.server.workspaces().len(), 2);
}

async fn run(
    listener: TcpListener,
    dir: &tempfile::TempDir,
    clock: Clock,
    o: &mut Options,
) -> (Server, oneshot::Sender<()>, JoinHandle<()>) {
    let mut settings = Settings {
        clock,
        limits: o.limits,
        asset: |path| (path == "/assets/index-example1.js").then_some("/assets/index-example1.js"),
        times: o.times,
        any_push_service: !o.real_pushes,
        url: o.url.clone(),
        provider: o.provider.clone(),
        from: o.sends_from.clone(),
        names: Some(o.names.clone().unwrap_or_else(|| {
            Arc::new(|name| if name == "localhost" { vec![Ipv4Addr::LOCALHOST.into()] } else { Vec::new() })
        })),
        ..Default::default()
    };
    if o.max_upload > 0 {
        settings.max_upload = o.max_upload;
    }
    let server = if o.demo {
        demo::server(settings).await.unwrap()
    } else if let Some((db, initialize)) = postgres(dir.path(), o) {
        Server::open_postgres(dir.path(), settings, o.uploads.clone(), db, initialize).await.unwrap()
    } else {
        Server::open_with_uploads(dir.path(), settings, o.uploads.clone()).await.unwrap()
    };
    server.check_health().await;
    let (stop, stopped) = oneshot::channel();
    let listener = From { tcp: listener, from: o.from };
    let serve = http::serve(listener, server.clone(), http::router(server.clone()), async {
        let _ = stopped.await;
    });
    (server, stop, tokio::spawn(serve))
}

/// Says of every connection that it is from this address.
struct From {
    tcp: TcpListener,
    from: Option<IpAddr>,
}

impl Listener for From {
    type Io = TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        let (io, peer) = Listener::accept(&mut self.tcp).await;
        (io, SocketAddr::new(self.from.unwrap_or(peer.ip()), peer.port()))
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.tcp.local_addr()
    }
}

/// The input with a yes in it, for an operation that wants one, unless it says something about that itself.
pub fn sure(id: &str, mut input: Value) -> Value {
    static ASK: LazyLock<Vec<&str>> = LazyLock::new(|| {
        let has = |op: &&moot_api::Op| op.input_schema().get("properties").is_some_and(|all| all.get("sure").is_some());
        OPS.iter().filter(has).map(|op| op.id).collect()
    });
    if ASK.contains(&id) && input.get("sure").is_none() {
        input["sure"] = json!(true);
    }
    input
}

/// The same with one number in place of that of each request, so that two answers can be compared. It checks that they are numbers.
pub fn numberless(text: &str) -> String {
    let mut parts = text.split("\"request");
    let mut whole = parts.next().unwrap().to_string();
    for part in parts {
        whole += "\"request";
        // With a `\` before each `"`, where the answer stands as a text in another one.
        let start = part.find(|sign: char| !"\\\":".contains(sign)).unwrap();
        if !part[..start].contains(':') {
            whole += part;
            continue;
        }
        let number = part.get(start..start + 8).and_then(moot_api::Number::read);
        assert!(number.is_some(), "no number: {part}");
        whole += &format!("{}7k2m9xqd{}", &part[..start], &part[start + 8..]);
    }
    whole
}

/// The same for what has been read already.
pub fn without_number(value: Value) -> Value {
    serde_json::from_str(&numberless(&value.to_string())).unwrap()
}

/// Whether an operation may answer this: its row names the code with `!`, or it follows from the rest of the row. Two codes that follow can
/// also be of its own, so there the words tell.
fn is_named(id: &str, code: &str, message: &str) -> bool {
    let Some(op) = OPS.iter().find(|op| op.id == id) else { return true };
    // It is about the address, and not about this row.
    if code == "no_operation" {
        return true;
    }
    let Some(code) = ErrorCode::named(code) else { return false };
    let is_own = op.own_errors().any(|(own, _)| own == code);
    is_own
        || op.errors().contains(&code)
            && match code {
                ErrorCode::NotFound => message == "There is no workspace here, or you are not in it.",
                ErrorCode::Forbidden => {
                    matches!(
                        (op.who, message),
                        (Who::Admin, "Only an admin can do this.") | (Who::ServerAdmin, "Only a server admin can do this.")
                    ) || ["This token may not do that. ", "A bot cannot do this.", "Somebody said no to this", NO_WAY_IN, OTHER_SITE]
                        .iter()
                        .any(|start| message.starts_with(start))
                }
                ErrorCode::Gone => message.starts_with("This question is over."),
                _ => true,
            }
        // Of a browser with a page of somebody else in it: `start.md` says it once for all.
        || message == OTHER_SITE
}
const OTHER_SITE: &str = "This request came from another site.";
/// Of whoever has nothing to show for a row that asks for a passkey.
const NO_WAY_IN: &str = "Ask a server admin for a sign-in link to do this.";

/// Someone who talks to the server over HTTP.
#[derive(Clone)]
pub struct Client {
    /// In the workspace.
    pub id: i64,
    /// Of their account on the server. A bot has none: 0.
    pub account: i64,
    pub addr: SocketAddr,
    /// Of the workspace that they ask.
    pub address: String,
    server: Server,
    headers: HeaderMap,
    /// Keeps its connections, for `keeping`.
    kept: Option<reqwest::Client>,
}

#[derive(Debug, PartialEq)]
pub struct ApiError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub field: Option<String>,
    pub retry_after: Option<u64>,
    /// What a browser has to show first.
    pub prove: Option<String>,
}

impl Client {
    /// Not signed in. It asks at the address on which passkeys work without a `MOOT_URL`.
    fn new(server: &Server, addr: SocketAddr, address: &str, id: i64, account: i64) -> Self {
        Self {
            id,
            account,
            addr,
            address: address.into(),
            server: server.clone(),
            headers: HeaderMap::new(),
            kept: None,
        }
        .with("host", &format!("localhost:{}", addr.port()))
    }

    fn store(&self) -> std::sync::Arc<Store> {
        self.server.at(&self.address).store
    }

    /// Of a client that was made `with_token`.
    pub fn token(&self) -> &str {
        self.headers["authorization"].to_str().unwrap().strip_prefix("Bearer ").unwrap()
    }

    /// The same person with a token instead of a cookie. It may write.
    pub async fn with_token(&self) -> Self {
        self.with_token_that(May::Write).await
    }

    /// The same with one that may do this. To manage it has 7 days.
    pub async fn with_token_that(&self, may: May) -> Self {
        let token = format!("moot_{}", auth::secret().unwrap());
        let (id, hash, now) = (self.id, auth::hash(&token), self.server.clock.now());
        // That of a bot was made by the owner.
        let by = if self.account == 0 { 1 } else { id };
        let manage_until = (may == May::Manage).then_some(Time(now.0 + 7 * 86_400_000));
        let add = move |tx: &store::Transaction, _: &mut store::Out| {
            let new = NewToken { user_id: id, name: "a test", hash: &hash, may, manage_until, created_by: by };
            store::add_token(tx, &new, now)
        };
        self.store().write(add).await.unwrap();
        self.clone().without("cookie").without("sec-fetch-site").with("authorization", &format!("Bearer {token}"))
    }

    /// The same person with a token of the server that may do this. To manage it has 7 days.
    pub async fn with_server_token(&self, may: May) -> Self {
        let token = format!("moot_server_{}", auth::secret().unwrap());
        let (account_id, hash, now) = (self.account, auth::hash(&token), self.server.clock.now());
        let manage_until = (may == May::Manage).then_some(Time(now.0 + 7 * 86_400_000));
        let add = move |tx: &store::Transaction, _: &mut store::Out| {
            let new = store::NewAccountToken { account_id, name: "a test", hash: &hash, may, manage_until };
            store::add_account_token(tx, &new, now)
        };
        self.server.accounts.write(add).await.unwrap();
        self.clone().without("cookie").without("sec-fetch-site").with("authorization", &format!("Bearer {token}"))
    }

    /// The same person in another browser: with a session of its own.
    pub async fn with_session(&self) -> Self {
        let cookie = auth::secret().unwrap();
        let (id, hash, now) = (self.account, auth::hash(&cookie), self.server.clock.now());
        self.server.accounts.write(move |tx, _| store::add_session(tx, id, &hash, None, "a test", now)).await.unwrap();
        self.clone().without("authorization").in_browser(&cookie)
    }

    fn in_browser(self, secret: &str) -> Self {
        self.with_cookie(secret).with("sec-fetch-site", "same-origin")
    }

    /// The same client with this secret in its cookie, under the name that fits a request on plain HTTP to its `Host`.
    pub fn with_cookie(self, secret: &str) -> Self {
        let port = self.header("host").rsplit_once(':').map_or(String::new(), |(_, port)| format!("_{port}"));
        self.with("cookie", &format!("moot_session{port}={secret}"))
    }

    /// The same on HTTPS.
    pub fn with_secure_cookie(self, secret: &str) -> Self {
        self.with("cookie", &format!("__Host-moot_session={secret}"))
    }

    /// What is in its cookie.
    pub fn secret(&self) -> String {
        self.header("cookie").split_once('=').unwrap().1.to_string()
    }

    /// The same client, asking the workspace at this address. They need not be in it, and it need not be there.
    pub fn at(&self, address: &str) -> Self {
        Self { address: address.into(), ..self.clone() }
    }

    /// The same browser, where they are another user.
    pub fn with_id(self, id: i64) -> Self {
        Self { id, ..self }
    }

    /// The same client with another header, in the place of an earlier one of that name.
    pub fn with(mut self, name: &'static str, value: &str) -> Self {
        self.headers.insert(HeaderName::from_static(name), HeaderValue::from_bytes(value.as_bytes()).unwrap());
        self
    }

    /// The same client on a connection that it keeps. For who asks hundreds of times: each connection takes one of the
    /// machine's ports, for half a minute.
    pub fn keeping(self) -> Self {
        Self { kept: Some(reqwest::Client::new()), ..self }
    }

    pub fn without(mut self, name: &str) -> Self {
        self.headers.remove(name);
        self
    }

    pub fn has(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|value| value.to_str().unwrap())
    }

    pub fn header(&self, name: &str) -> &str {
        self.headers[name].to_str().unwrap()
    }

    /// Where an operation is: under the address of the workspace, or not.
    pub fn path(&self, id: &str) -> String {
        let op = OPS.iter().find(|op| op.id == id).map(|op| op.scope);
        match op.or_else(|| STEPS.iter().find(|step| step.id == id).map(|step| step.scope)) {
            Some(Scope::Server) => format!("/api/v1/{id}"),
            _ => format!("/{}/api/v1/{id}", self.address),
        }
    }

    /// Calls an operation that must work. It says that it is sure where that is asked: see [`sure`].
    pub async fn call(&self, id: &str, input: Value) -> Value {
        let input = sure(id, input);
        let res = self.raw(self.request(Method::POST, &self.path(id)).json(&input)).await;
        let status = res.status();
        let body = res.text().await.unwrap();
        assert_eq!(status, 200, "{id}: {body}");
        serde_json::from_str(&body).unwrap()
    }

    /// Calls an operation that must not work.
    pub async fn fails(&self, id: &str, input: Value) -> ApiError {
        let input = sure(id, input);
        let res = self.raw(self.request(Method::POST, &self.path(id)).json(&input)).await;
        let status = res.status().as_u16();
        let wait = res.headers().get("retry-after").map(|v| v.to_str().unwrap().parse::<u64>().unwrap());
        let number = res.headers()["x-request-id"].to_str().unwrap().to_string();
        let body: Value = res.json().await.unwrap();
        assert_ne!(status, 200, "{id}: {body}");
        assert_eq!(body["error"]["request"], number, "{id}: {body}");
        let retry_after = body["error"]["retry_after"].as_u64();
        assert_eq!((wait, retry_after.is_some()), (retry_after, status == 429), "{id}: {body}");
        let text = |name: &str| body["error"][name].as_str().unwrap().to_string();
        let maybe = |name: &str| body["error"][name].as_str().map(str::to_string);
        let (field, prove) = (maybe("field"), maybe("prove"));
        assert!(
            is_named(id, &text("code"), &text("message")),
            "{id} answers {}, and its row does not name it. Give it a line: `! {}: <a command that causes it in the demo>`",
            body["error"],
            text("code")
        );
        ApiError { status, code: text("code"), message: text("message"), field, retry_after, prove }
    }

    /// Calls an operation that a person has to say yes to first: the error, with where they can, and the secret for the same call after it.
    pub async fn needs_a_yes(&self, id: &str, input: Value) -> Value {
        let res = self.raw(self.request(Method::POST, &self.path(id)).json(&input)).await;
        let (status, mut body) = (res.status().as_u16(), res.json::<Value>().await.unwrap());
        let error = body["error"].take();
        assert_eq!(
            (status, &error["code"], &error["prove"]),
            (403, &json!("needs_person"), &json!(null)),
            "{id}: {error}"
        );
        assert!(error["open_url"].as_str().is_some_and(|url| url.contains("/account/allow#")), "{id}: {error}");
        assert!(error["question"].is_string() && error["expires_at"].is_i64(), "{id}: {error}");
        without_number(error)
    }

    /// Calls an operation that destroys something without saying that it is sure. It must ask first: this is what it would hit.
    pub async fn asks(&self, id: &str, input: Value) -> Value {
        let res = self.raw(self.request(Method::POST, &self.path(id)).json(&input)).await;
        let (status, body) = (res.status().as_u16(), res.json::<Value>().await.unwrap());
        let error = &body["error"];
        assert_eq!((status, &error["code"], &error["field"]), (400, &json!("invalid"), &json!("sure")), "{id}: {body}");
        error["about"].clone()
    }

    /// Calls an operation that signs a browser in: the answer, its `Set-Cookie`, and the client with that cookie.
    pub async fn sign_in(&self, id: &str, input: Value) -> (Value, String, Self) {
        let res = self.raw(self.request(Method::POST, &self.path(id)).json(&input)).await;
        let cookie = res.headers().get("set-cookie").map(|v| v.to_str().unwrap().to_string());
        let body: Value = res.json().await.unwrap();
        let cookie = cookie.unwrap_or_else(|| panic!("{id} gave no cookie: {body}"));
        let mut client = self.clone().with("cookie", cookie.split(';').next().unwrap());
        // The answer to these is not who is signed in.
        if !["passkey.finish", "allow.answer"].contains(&id) {
            let account = body.get("account").unwrap_or(&body);
            client.account = account["id"].as_i64().unwrap_or_else(|| panic!("{id}: {body}"));
        }
        if let Some(address) = body["workspace"]["address"].as_str() {
            client.address = address.into();
        }
        client.id = client.user().await;
        (body, cookie, client.with("sec-fetch-site", "same-origin"))
    }

    /// Who has this account in the workspace. 0: nobody.
    async fn user(&self) -> i64 {
        let (account, sql) = (self.account, "SELECT uid FROM accounts WHERE id = ?1");
        let uid = self.server.accounts.read(move |tx| Ok(tx.query_row(sql, [account], |r| r.get::<_, Uid>(0))?));
        let uid = uid.await.unwrap();
        let user = self.store().read(move |tx| store::user_of_account(tx, &uid)).await.unwrap();
        user.map_or(0, |(id, _)| id)
    }

    /// Makes an invite, and tells the token of its link.
    pub async fn invite(&self, input: Value) -> String {
        let made = self.call("invite.create", input).await;
        made["url"].as_str().unwrap().split_once("/invite#").unwrap().1.to_string()
    }

    /// A channel as a list or an event has it: `channel.show` says how many messages it has too.
    pub async fn channel(&self, channel: Value) -> Value {
        let mut channel = self.call("channel.show", json!({"channel": channel})).await;
        assert!(channel.as_object_mut().unwrap().remove("message_count").is_some());
        channel
    }

    /// Uploads a file that must be taken: its id.
    pub async fn upload(&self, name: &str, kind: &str, bytes: &[u8]) -> i64 {
        let path = format!("/{}/api/v1/files?{}", self.address, name_query(name));
        let request = self.request(Method::POST, &path);
        let res = self.raw(request.header("content-type", kind).body(bytes.to_vec())).await;
        let (status, body) = (res.status(), res.json::<Value>().await.unwrap());
        assert_eq!(status, 200, "{name}: {body}");
        body["id"].as_i64().unwrap()
    }

    /// The start of any request, with this client's headers.
    pub fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        // Else no connection is kept: it would not live through a restart of the server.
        let once = || reqwest::Client::builder().pool_max_idle_per_host(0).build().unwrap();
        let http = self.kept.clone().unwrap_or_else(once);
        http.request(method, format!("http://{}{path}", self.addr)).headers(self.headers.clone())
    }

    pub async fn raw(&self, request: reqwest::RequestBuilder) -> reqwest::Response {
        request.send().await.unwrap()
    }

    /// Opens the stream without a `since`, and waits until it is up to date.
    pub async fn events(&self) -> Events {
        let mut events = self.stream("").await;
        events.next("ping").await;
        events
    }

    pub async fn events_since(&self, seq: i64) -> Events {
        self.stream(&format!("?since={seq}")).await
    }

    pub async fn stream(&self, query: &str) -> Events {
        let mut request =
            format!("ws://{}/{}/api/v1/events{query}", self.addr, self.address).into_client_request().unwrap();
        request.headers_mut().extend(self.headers.clone());
        let (socket, response) = connect_async(request).await.unwrap();
        let number = response.headers()["x-request-id"].to_str().unwrap().to_string();
        Events { socket, reader: self.clone(), number }
    }

    /// The first owner of the same workspace, signed in anew.
    async fn owner(&self) -> Self {
        let owner = "SELECT id, account FROM users WHERE role = 'owner' ORDER BY id LIMIT 1";
        let store = self.store();
        let of_one = store.read(move |tx| Ok(tx.query_row(owner, [], |r| Ok((r.get(0)?, r.get::<_, Uid>(1)?)))?));
        let (id, uid) = of_one.await.unwrap();
        let account = "SELECT id FROM accounts WHERE uid = ?1";
        let account = self.server.accounts.read(move |tx| Ok(tx.query_row(account, [uid], |r| r.get(0))?)).await;
        // With a cookie for plain HTTP, wherever this one asks.
        Self::new(&self.server, self.addr, &self.address, id, account.unwrap()).with_session().await
    }
}

/// The real WebSocket. It answers the server's pings while a test reads from it, and only then.
pub struct Events {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    /// Of the request that opened the stream.
    pub number: String,
    /// Whose it is.
    reader: Client,
}

impl Events {
    /// The next frame: an event, or the code and the reason of the close.
    pub async fn frame(&mut self) -> Result<Value, (u16, String)> {
        loop {
            let got = timeout(SOON, self.socket.next()).await.expect("nothing came for 2 s");
            match got {
                Some(Ok(Message::Text(text))) => return Ok(serde_json::from_str(&text).unwrap()),
                Some(Ok(Message::Close(Some(why)))) => {
                    // Sends the answer to the close.
                    while let Some(Ok(_)) = self.socket.next().await {}
                    return Err((why.code.into(), why.reason.to_string()));
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                other => panic!("the connection broke: {other:?}"),
            }
        }
    }

    /// The next event of this type, whatever comes before it.
    pub async fn next(&mut self, kind: &str) -> Value {
        let next = timeout(SOON, self.until(|e| e["type"] == kind)).await;
        next.unwrap_or_else(|_| panic!("no {kind} for 2 s")).pop().unwrap()
    }

    /// Every event up to the first one that fits, which is the last of them.
    pub async fn until(&mut self, fits: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut all = Vec::new();
        loop {
            all.push(self.frame().await.unwrap_or_else(|why| panic!("closed with {why:?} after {all:?}")));
            if all.last().is_some_and(&fits) {
                return all;
            }
        }
    }

    /// Every event so far. The owner renames the workspace, of which everyone is told: what has not come before that was not
    /// for this reader. Names that come from here for other readers are left out.
    pub async fn up_to_now(&mut self) -> Vec<Value> {
        const NAME: &str = "Up to now, ";
        // Another one each time. The same one again would change nothing, and tell nobody.
        static TIMES: AtomicU32 = AtomicU32::new(1);
        let name = format!("{NAME}{}", TIMES.fetch_add(1, Ordering::Relaxed));
        self.reader.owner().await.call("workspace.update", json!({"name": name})).await;
        let all = timeout(SOON, self.until(|e| e["data"]["workspace"]["name"] == name.as_str()));
        let mut all = all.await.expect("the new name did not come for 2 s");
        let ours = |e: &Value| e["data"]["workspace"]["name"].as_str().is_some_and(|name| name.starts_with(NAME));
        all.retain(|e| e["type"] != "ping" && !ours(e));
        all
    }

    /// Reads on until the server closes: the code and the reason.
    pub async fn closed(&mut self) -> (u16, String) {
        let closed = async {
            loop {
                if let Err(why) = self.frame().await {
                    return why;
                }
            }
        };
        timeout(SOON, closed).await.expect("still open after 2 s")
    }

    pub async fn say(&mut self, text: String) {
        self.socket.send(Message::Text(text.into())).await.unwrap();
    }

    /// Closes the stream from this side. The answer is still to be read.
    pub async fn leave(&mut self) {
        self.socket.close(None).await.unwrap();
    }

    /// Whether the connection ended without a word.
    pub async fn broke(&mut self) -> bool {
        timeout(SOON, async {
            loop {
                match self.socket.next().await {
                    Some(Ok(Message::Close(_))) => return false,
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => return true,
                }
            }
        })
        .await
        .expect("still open after 2 s")
    }
}

/// What a test tells apart events by.
pub fn names(events: &[Value]) -> Vec<&str> {
    events.iter().filter_map(|e| e["data"]["workspace"]["name"].as_str()).collect()
}

/// An empty input.
pub fn nothing() -> Value {
    json!({})
}

/// `name=…` of an upload, as a browser writes it.
pub fn name_query(name: &str) -> String {
    let url = reqwest::Url::parse_with_params("http://x/", [("name", name)]).unwrap();
    url.query().unwrap().to_string()
}
