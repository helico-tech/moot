//! The long-lived server started by `moot serve`.

pub(crate) mod addresses;
pub mod auth;
pub(crate) mod clock;
pub(crate) mod counts;
pub(crate) mod deliveries;
pub mod demo;
pub mod events;
pub mod files;
pub mod folder;
pub(crate) mod health;
pub(crate) mod hooks;
pub(crate) mod hour;
pub mod http;
pub(crate) mod limits;
pub mod log;
pub(crate) mod mcp;
pub mod metrics;
pub(crate) mod ops;
pub(crate) mod passkeys;
pub mod provider;
pub(crate) mod push;
pub(crate) mod questions;
pub mod settings;
pub mod state;
pub mod store;
pub(crate) mod turns;
pub mod uploads;

use std::collections::{BTreeMap, HashMap};
use std::ops::Deref;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, PoisonError, RwLock, Weak};
use std::time::Duration;

use futures_util::FutureExt;
use moot_api::{ApiError, Time};
use tokio::sync::{Mutex, OwnedMutexGuard, watch};
use tokio::time::{Instant, sleep};

use auth::Caller;
pub use clock::Clock;
use clock::Running;
use counts::Counts;
use files::Files;
use passkeys::{Attempts, Site};
use provider::Provider;
use questions::Questions;
use store::{Kind, Store};

pub(crate) fn no_random() -> ApiError {
    store::Error::Other("no random bytes".into()).into()
}

/// A client going away must not stop work between two committed steps.
pub async fn to_the_end<T: Send + 'static>(
    work: impl Future<Output = Result<T, ApiError>> + Send + 'static,
) -> Result<T, ApiError> {
    log::spawn(work).await.map_err(store::Error::from)?
}

/// How a server is started.
#[derive(Clone)]
pub struct Settings {
    pub clock: Clock,
    /// Finds the static path of a file built into this web app, for client.report.
    pub asset: fn(&str) -> Option<&'static str>,
    /// The setting `url`: the address people open, without a slash at the end.
    pub url: Option<String>,
    /// Whether rate limits count. Only a test switches them off.
    pub limits: bool,
    pub times: events::Times,
    /// Whether pushes go to any address, and not only to the makers of browsers. Only a test switches it on.
    pub any_push_service: bool,
    /// Where the names of the outgoing webhooks lead. `None`: as the machine says. Only a test has its own.
    pub names: Option<hooks::Names>,
    /// From which address the machine sends to that of an outgoing webhook. `None`: as the machine says. Only a test has its own.
    pub from: Option<hooks::SendsFrom>,
    /// The setting `max_upload`: the most bytes in one file.
    pub max_upload: u64,
    /// The settings `oidc_…`: where people can sign in too.
    pub provider: Option<Provider>,
    /// A known file label and the sources of non-default settings. Never their values.
    pub config_file: Option<String>,
    pub sources: Vec<(String, String)>,
    pub log_path: Option<PathBuf>,
    pub last_stop_unclean: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            clock: Clock::default(),
            asset: |_| None,
            url: None,
            limits: true,
            times: Default::default(),
            any_push_service: false,
            names: None,
            from: None,
            max_upload: 50_000_000,
            provider: None,
            config_file: None,
            sources: Vec::new(),
            log_path: None,
            last_stop_unclean: false,
        }
    }
}

/// What the server and all its workspaces have together. `Server` and `App` both have it inside.
#[derive(Clone)]
pub struct Shared {
    /// `server.db`: accounts, sessions, links, and which workspaces there are.
    pub accounts: Arc<Store>,
    pub settings: Settings,
    pub buckets: Arc<limits::Limits>,
    /// The calls of each token, and the messages that it wrote.
    calls: Arc<Counts>,
    messages: Arc<Counts>,
    /// Where passkeys work. Known once it listens, because the port is in one of them: until then nowhere.
    sites: Arc<OnceLock<Vec<Site>>>,
    /// What browsers are asked for a passkey right now.
    attempts: Arc<Attempts>,
    /// What programs asked for and a person has to say yes to.
    questions: Arc<Questions>,
    /// Whether this is the made-up team. Only the function that makes that says so.
    demo: bool,
    /// Held by whatever writes somebody's handle into a workspace, and by whatever makes one: the handles of the accounts and
    /// the numbers of the folders stand still meanwhile.
    pub turn: Arc<Mutex<()>>,
    /// The outgoing webhooks of all workspaces at work.
    senders: Arc<hooks::Senders>,
    /// Successful posts and deliveries in the last hour, in either direction.
    arrivals: Arc<Counts>,
    pub(crate) deliveries: Arc<deliveries::Deliveries>,
    pub(crate) health: Arc<health::Health>,
    /// After how many steps a test stops: see [`Shared::step`]. 0: never.
    pub stop_after: Arc<AtomicUsize>,
    /// What sends the pushes.
    post: Arc<push::Post>,
    /// For how long this server runs.
    running: Arc<Running>,
    /// True once the server stops: every stream then closes.
    pub stopping: watch::Sender<bool>,
}

impl Deref for Shared {
    type Target = Settings;

    fn deref(&self) -> &Settings {
        &self.settings
    }
}

impl Shared {
    pub fn new(accounts: Arc<Store>, settings: Settings) -> Self {
        let health = Arc::new(health::Health::new(settings.clock.now()));
        Self {
            accounts,
            running: Arc::new(Running::new(&settings.clock)),
            settings,
            buckets: Default::default(),
            calls: Default::default(),
            messages: Default::default(),
            sites: Default::default(),
            attempts: Default::default(),
            questions: Default::default(),
            demo: false,
            turn: Default::default(),
            senders: Default::default(),
            arrivals: Default::default(),
            deliveries: Default::default(),
            health,
            stop_after: Default::default(),
            post: Default::default(),
            stopping: watch::Sender::new(false),
        }
    }

    /// See [`passkeys::sites`]. The first one is where people open moot.
    fn sites(&self) -> &[Site] {
        self.sites.get().map_or(&[], Vec::as_slice)
    }

    /// Where people open moot, for what nobody asked for with a request: `MOOT_URL`, or else on this machine.
    fn open_url(&self) -> String {
        self.url.clone().or_else(|| Some(self.sites().first()?.address())).unwrap_or_default()
    }

    /// Waits until the server stops.
    async fn stopped(&self) {
        let _ = self.stopping.subscribe().wait_for(|stopping| *stopping).await;
    }

    /// Before this moment no deleted workspace goes for good: contract.md, section 2, "A deleted workspace".
    fn soonest(&self) -> Time {
        self.running.a_day_over()
    }

    /// Stands between two steps of a write that needs both databases, or a folder too. A test can let it wait here for ever:
    /// what is on disk then is what a process that died here leaves behind.
    async fn step(&self) {
        let last = |left: usize| left.checked_sub(1);
        if cfg!(debug_assertions) && self.stop_after.try_update(Ordering::SeqCst, Ordering::SeqCst, last) == Ok(1) {
            std::future::pending().await
        }
    }
}

/// A permanent task returns only on shutdown. A panic must not turn it off until the next start.
/// Keep it in the caller's task so cancellation also stops the work it supervises.
pub(crate) async fn supervise<F: Future<Output = ()>>(what: &'static str, mut run: impl FnMut() -> F) {
    while AssertUnwindSafe(async { run().await }).catch_unwind().await.is_err() {
        sleep(Duration::from_secs(1)).await;
        log::event::server::restarted { what, workspace: log::now().and_then(|r| r.workspace()) }.log();
    }
}

/// The server: what is about accounts, and the way to its workspaces.
#[derive(Clone)]
pub struct Server {
    shared: Shared,
    /// By address. More can come while it runs.
    // shortcut: every workspace is open from the start, upgrade when a server has hundreds
    workspaces: Arc<RwLock<BTreeMap<String, App>>>,
    /// The databases of those that were deleted since the start, by the id: as long as somebody holds one it is open.
    closing: Arc<std::sync::Mutex<HashMap<i64, Weak<Store>>>>,
    /// Stands at every address that nobody has. Nobody is in it and it has no invite, so all that it answers is what a workspace
    /// answers to somebody who is not in it. Its database is of the same kind as theirs, a file too: else the time that an answer
    /// takes would say which addresses there are.
    nowhere: Arc<App>,
    /// `<data>/workspaces`. `None`: everything is in memory.
    folder: Option<PathBuf>,
    remote: Option<uploads::Remote>,
    postgres: Option<Arc<store::Instance>>,
}

impl Deref for Server {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.shared
    }
}

impl Server {
    fn new(shared: Shared, folder: Option<PathBuf>, store: Arc<Store>) -> Self {
        let nowhere = App {
            id: 0,
            address: "".into(),
            store,
            streams: Default::default(),
            timings: Default::default(),
            files: Default::default(),
            look_ups: Default::default(),
            closed: watch::Sender::new(false),
            shared: shared.clone(),
        };
        Self {
            shared,
            workspaces: Default::default(),
            closing: Default::default(),
            nowhere: Arc::new(nowhere),
            folder,
            remote: None,
            postgres: None,
        }
    }

    /// A server that is gone when it stops, for the made-up team. Nothing else makes one of those.
    fn demo(settings: Settings) -> store::Result<Self> {
        let accounts = Store::in_memory(Kind::Server, settings.clock.clone())?;
        let nowhere = Store::in_memory(Kind::Workspace, settings.clock.clone())?;
        Ok(Self::new(Shared { demo: true, ..Shared::new(accounts, settings) }, None, nowhere))
    }

    /// The workspace at this address, or [`Server::nowhere`].
    pub fn at(&self, address: &str) -> App {
        let all = self.workspaces.read().unwrap_or_else(PoisonError::into_inner);
        all.get(&address.to_ascii_lowercase()).unwrap_or(&self.nowhere).clone()
    }

    pub fn workspaces(&self) -> Vec<App> {
        let all = self.workspaces.read().unwrap_or_else(PoisonError::into_inner);
        all.values().cloned().collect()
    }

    /// From now on it is at its address.
    fn add(&self, app: App) {
        self.post.add_workspace(app.id, &app.store);
        let mut all = self.workspaces.write().unwrap_or_else(PoisonError::into_inner);
        all.insert(app.address.to_string(), app);
    }

    /// From now on nobody has it. Whoever is at work in it hears that it is closed, and its files are closed once the last one let go.
    fn remove(&self, address: &str) {
        let mut all = self.workspaces.write().unwrap_or_else(PoisonError::into_inner);
        let Some(app) = all.remove(address) else { return };
        self.closing.lock().unwrap_or_else(PoisonError::into_inner).insert(app.id, Arc::downgrade(&app.store));
        app.closed.send_replace(true);
        push::forget_all(&app);
    }

    /// Whether nobody holds the workspace with this id any more, once it was deleted.
    fn is_let_go(&self, id: i64) -> bool {
        let mut closing = self.closing.lock().unwrap_or_else(PoisonError::into_inner);
        closing.retain(|_, store| store.strong_count() > 0);
        !closing.contains_key(&id)
    }

    /// The same, when that is so within a while.
    async fn let_go(&self, id: i64) -> bool {
        let start = Instant::now();
        while !self.is_let_go(id) {
            if start.elapsed() >= self.times.close {
                return false;
            }
            sleep(Duration::from_millis(20)).await;
        }
        true
    }

    fn app(&self, id: i64, address: &str, store: Arc<Store>) -> App {
        let folder = self.folder.as_ref().map(|all| all.join(id.to_string()).join("files"));
        let files = Files::new(id, folder).with_remote(self.remote.clone(), &store);
        App {
            id,
            address: address.into(),
            store,
            streams: Default::default(),
            timings: Default::default(),
            files: Arc::new(files),
            look_ups: Default::default(),
            closed: watch::Sender::new(false),
            shared: self.shared.clone(),
        }
    }
}

/// One workspace: what every request to it needs.
#[derive(Clone)]
pub struct App {
    /// Of the workspace, on the server.
    pub id: i64,
    pub address: Arc<str>,
    pub store: Arc<Store>,
    pub streams: Arc<events::Streams>,
    timings: Arc<health::Timings>,
    /// The bytes that people uploaded.
    pub files: Arc<Files>,
    pub look_ups: hooks::LookUps,
    /// True once it was deleted. One that comes back is another `App`.
    closed: watch::Sender<bool>,
    pub shared: Shared,
}

impl Deref for App {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.shared
    }
}

impl App {
    /// Whether it was deleted since whoever asks has it.
    fn is_closed(&self) -> bool {
        *self.closed.borrow()
    }

    /// Fails when it was deleted: for whoever waited, before they write.
    fn still_open(&self) -> Result<(), ApiError> {
        if self.is_closed() { Err(auth::no_workspace()) } else { Ok(()) }
    }

    /// Counts one more call of a token, for `last_hour` of `token.list`. The bot of a webhook has none.
    fn used(&self, caller: &Caller) {
        if let Some(token) = caller.token().filter(|id| *id > 0) {
            self.calls.add((self.id, token), self.clock.now(), 1);
        }
    }

    /// Counts one more message that a token wrote. Two programs that answer each other do not stop by themselves.
    fn wrote(&self, caller: &Caller) {
        const MINUTES: usize = 10;
        const MANY: u32 = 200;
        let Some(token) = caller.token().filter(|id| *id > 0) else { return };
        let messages = self.messages.add((self.id, token), self.clock.now(), MINUTES);
        if messages > MANY {
            let (messages, minutes) = (messages.into(), MINUTES as i64);
            log::event::http::busy { workspace: self.id, token, messages, minutes }.log();
        }
    }

    /// Waits until it is deleted.
    async fn closed(&self) {
        let _ = self.closed.subscribe().wait_for(|closed| *closed).await;
    }

    /// Waits until it is deleted or the server stops.
    async fn ended(&self) {
        tokio::select! { () = self.closed() => {}, () = self.stopped() => {} }
    }

    /// The `turn`, for what is written in this workspace. It can have been deleted meanwhile.
    async fn my_turn(&self) -> Result<OwnedMutexGuard<()>, ApiError> {
        let turn = self.turn.clone().lock_owned().await;
        self.still_open().map(|()| turn)
    }

    /// Charge for a new channel, bot or direct message after the other checks, inside its write.
    fn maker(&self, user: i64) -> impl FnOnce(&store::Transaction, &mut store::Out) -> store::Result<()> + use<> {
        let workspace = self.id;
        let buckets = self.limits.then(|| self.buckets.clone());
        move |_, out| {
            if let Some(buckets) = buckets {
                out.maker = Some(buckets.check_makes(workspace, user)?);
            }
            Ok(())
        }
    }
}
