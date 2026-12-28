//! Webhooks at work: what another tool posts, and the events that go out. The rules are in contract.md, section 8.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::http::{StatusCode, header::CONTENT_TYPE};
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use moot_api::{ApiError, ChannelRef, Delivered, ErrorCode, May, Role, SendMessage, SentFrom, Time};
use reqwest::Url;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::net::lookup_host;
use tokio::sync::Semaphore;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::{sleep, timeout};

use crate::auth::{self, Address, Asks, Browser, Caller, Key};
use crate::log::{Cause, Request, event, ms, no_answer, within};
use crate::ops::{self, Cx, invalid};
use crate::store::{self, Delivery, Due};
use crate::{App, Server, VERSION, text};

/// Says in the channel of an incoming webhook what was posted to it, as its bot.
pub async fn take_in(
    app: &App,
    token: &str,
    body: Result<Vec<u8>, ApiError>,
    address: Address,
) -> Result<(), ApiError> {
    let hash = auth::hash(token);
    let hook = app.store.read(move |tx| store::webhook_behind(tx, &hash)).await?;
    let hook = hook.ok_or_else(|| auth::wrong_key(app, "webhook", address, auth::nothing_here()))?;
    // message.send commits even when the caller disconnects. Its accounting must follow it to the end too.
    let app = app.clone();
    auth::to_the_end(async move { receive(&app, hook, body, address).await }).await
}

async fn receive(
    app: &App,
    hook: store::Hook,
    body: Result<Vec<u8>, ApiError>,
    address: Address,
) -> Result<(), ApiError> {
    let webhook = hook.id;
    let result = post(app, hook, body, address).await;
    record(app, webhook, "incoming", result.is_ok());
    let at = app.clock.now();
    let noted = match &result {
        Ok(()) => app.store.note(move |tx, _| store::delivered(tx, webhook, at, None)).await,
        Err(e) => {
            // Failures of the server already have the one line with the number of the request.
            if e.code.status() < 500 {
                event::hook::refused { workspace: app.id, webhook, code: e.code.word() }.log();
            }
            // A flood must not get a turn at the writer after the limit has stopped it.
            if e.code == ErrorCode::RateLimited {
                return result;
            }
            let code = e.code.word();
            app.store.note(move |tx, _| store::webhook_failed(tx, webhook, at, code)).await.map(|()| None)
        }
    };
    match noted {
        Ok(Some((tries, waiting))) => event::hook::works_again { workspace: app.id, webhook, tries, waiting }.log(),
        Ok(None) => (),
        Err(e) => event::db::not_noted { what: "webhook", workspace: Some(app.id), cause: (&e).into() }.log(),
    }
    result
}

async fn post(app: &App, hook: store::Hook, body: Result<Vec<u8>, ApiError>, address: Address) -> Result<(), ApiError> {
    if app.limits {
        app.buckets.check_hook(app.id, hook.id, address)?;
    }
    let posted: Value = serde_json::from_slice(&body?).unwrap_or_default();
    let said = posted.get("text").and_then(Value::as_str);
    let said = said.ok_or_else(|| invalid(r#"Send JSON with a text: {"text": "Hello"}."#).at("text"))?;
    if !hook.is_in {
        // Without its name: the bot may know it no more.
        return Err(ApiError::new(ErrorCode::Forbidden, "The bot of this webhook is not in its channel any more."));
    }
    let bot = Caller::new(hook.user_id, app.id, Role::Member, Key::Token(0), May::Write, None);
    let caller = Caller { is_bot: true, ..bot };
    let cx = Cx { asks: Asks { account: None, caller: Some(caller) }, address, browser: Browser::default() };
    let input = SendMessage {
        channel: ChannelRef::Id(hook.channel_id),
        text: text::cut(&markdown(said)),
        thread_id: None,
        // For a second try. The senders of Slack send what they like, so one that is no text is none.
        nonce: posted.get("nonce").and_then(Value::as_str).map(str::to_string),
        file_ids: Vec::new(),
    };
    let request = Request::new("message.send", "hook", Some(app.id)).by(Some(hook.user_id), None);
    within(request, ops::send_message(app, &cx, input)).await.map(drop)
}

/// One way or the other, a tool that posts what it hears can run in circles.
const MINUTES: usize = 10;
const MANY: u32 = 200;

pub(crate) fn busy(app: &App, webhook: i64, now: Time) -> bool {
    app.arrivals.in_the_last((app.id, webhook), now, MINUTES) > MANY
}

fn record(app: &App, webhook: i64, way: &'static str, sent: bool) {
    let workspace = app.id;
    crate::hour::webhook(sent);
    app.deliveries.webhook(workspace, webhook, way, sent);
    if sent {
        let deliveries = app.arrivals.add((workspace, webhook), app.clock.now(), MINUTES);
        if deliveries > MANY {
            event::hook::busy { workspace, webhook, way, deliveries: deliveries.into(), minutes: MINUTES as i64 }.log();
        }
    }
}

/// The backlog of the whole workspace, for the line of the hour.
pub(crate) async fn waiting(app: &App) -> store::Result<i64> {
    app.store.read(|tx| store::outgoing(tx)?.into_iter().map(|id| store::waiting_for(tx, id)).sum()).await
}

/// Slack's links and escapes as Markdown.
fn markdown(text: &str) -> String {
    let (mut made, mut rest) = (String::with_capacity(text.len()), text);
    while let Some((before, behind)) = rest.split_once('<') {
        made.push_str(before);
        rest = behind;
        match link(behind) {
            Some((url, label, after)) => {
                made.push_str(&format!("[{label}]({url})"));
                rest = after;
            }
            None => made.push('<'),
        }
    }
    made.push_str(rest);
    made.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// The address and the name of a link that starts here, behind its `<`, and what stands after it.
fn link(text: &str) -> Option<(&str, &str, &str)> {
    let (inside, after) = text.split_once('>')?;
    let (url, label) = inside.split_once('|')?;
    let is_url = url.starts_with("https://") || url.starts_with("http://");
    (is_url && !label.is_empty() && !inside.contains('<') && !url.contains(char::is_whitespace))
        .then_some((url, label, after))
}

/// A task for each outgoing webhook, by the workspace and the webhook in it: a slow receiver delays nothing else.
#[derive(Debug, Default)]
pub struct Senders(Mutex<HashMap<(i64, i64), JoinHandle<()>>>);

impl Senders {
    /// Those that are there when the server starts.
    pub async fn start_all(&self, server: &Server) {
        for app in server.workspaces() {
            self.start_in(&app).await;
        }
    }

    /// Those of one workspace. They go on where they stopped.
    pub async fn start_in(&self, app: &App) {
        match app.store.read(store::outgoing).await {
            Ok(ids) => ids.into_iter().for_each(|id| self.start(app, id)),
            Err(e) => {
                let (reason, cause) = ("database", Some((&e).into()));
                event::hook::stopped { workspace: app.id, webhook: None, reason, cause }.log();
            }
        }
    }

    /// Sends from now on what is due. The made-up team sends nothing to anybody.
    pub fn start(&self, app: &App, id: i64) {
        if app.demo {
            return;
        }
        let (key, app) = ((app.id, id), app.clone());
        // It goes on for as long as the webhook is there, so it has no number of a request.
        let task = tokio::spawn(async move {
            let work = async {
                let sender = crate::supervise("webhook", || send_all(&app, id));
                tokio::select! { () = app.ended() => {}, () = sender => {} }
            };
            within(Request::behind("webhooks", Some(app.id)), work).await;
        });
        self.lock().insert(key, task);
    }

    /// For one that was deleted: also what it is sending now stops.
    pub fn end(&self, app: &App, id: i64) {
        if let Some(task) = self.lock().remove(&(app.id, id)) {
            task.abort();
        }
        app.deliveries.deleted(app.id, id);
    }

    /// Waits until all of them have seen that the server stops.
    pub async fn finished(&self) {
        let all: Vec<_> = self.lock().drain().collect();
        for (_, task) in all {
            let _ = task.await;
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<(i64, i64), JoinHandle<()>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// An event that fails and is older than this is left out, in milliseconds: 3 days.
const KEPT: i64 = 3 * 86_400_000;

/// After a long outage, thousands can expire together. Report a run as one loss, at least once a minute.
struct Losses {
    workspace: i64,
    webhook: i64,
    count: i64,
    since: Instant,
}

impl Losses {
    fn add(&mut self) {
        if self.count == 0 {
            self.since = Instant::now();
        }
        self.count += 1;
        if self.since.elapsed() >= Duration::from_secs(60) {
            self.report();
        }
    }

    fn report(&mut self) {
        if self.count > 0 {
            let events = Some(std::mem::take(&mut self.count));
            event::hook::lost { workspace: self.workspace, webhook: self.webhook, events }.log();
        }
    }
}

impl Drop for Losses {
    fn drop(&mut self) {
        self.report();
    }
}

/// Sends the events one after the other, for as long as the webhook is there.
async fn send_all(app: &App, id: i64) {
    let to = Arc::new(Checked::default());
    let mut http = None;
    let mut live = app.store.subscribe();
    let mut losses = Losses { workspace: app.id, webhook: id, count: 0, since: Instant::now() };
    // Up to where nothing was found, and how often the event that is due has failed.
    let (mut seen, mut failed, mut stopped) = (0, 0, false);
    loop {
        // Before it looks: what is written after that wakes it.
        live = live.resubscribe();
        let due = app.store.read(move |tx| store::next_for(tx, id, seen)).await;
        if !matches!(&due, Ok(Due::Send(event)) if app.clock.now().0.saturating_sub(event.at.0) > KEPT) {
            losses.report();
        }
        let mut which = None;
        let done = match due {
            Ok(Due::Gone) => return,
            Ok(Due::Nothing { seq }) => {
                seen = seq;
                // An error says that there was more than fits, so there is something too.
                let _ = live.recv().await;
                continue;
            }
            Ok(Due::Reset { seq, lost }) => {
                seen = seq;
                let moved = app.store.write(move |tx, _| store::passed_over(tx, id, seq, true)).await;
                if matches!(moved, Ok(true)) && lost {
                    // A reset makes a gap in the sequence. What was in it is no longer known.
                    event::hook::lost { workspace: app.id, webhook: id, events: None }.log();
                }
                moved.map(drop).map_err(NotSent::from)
            }
            Ok(Due::Stopped { seq }) => {
                if !stopped {
                    event::hook::stopped { workspace: app.id, webhook: Some(id), reason: "not_admin", cause: None }
                        .log();
                    stopped = true;
                }
                app.store
                    .write(move |tx, _| store::passed_over(tx, id, seq, false))
                    .await
                    .map(drop)
                    .map_err(NotSent::from)
            }
            Ok(Due::Send(event)) => {
                stopped = false;
                which = Some(event.seq);
                deliver(app, &mut http, &to, id, *event, &mut losses).await
            }
            Err(e) => Err(e.into()),
        };
        let Err(why) = done else {
            failed = 0;
            continue;
        };
        losses.report();
        let tries = app.times.hook_tries;
        let wait = tries[failed.min(tries.len() - 1)];
        failed += 1;
        let NotSent { reason, status, cause } = why;
        let (tries, again_seconds) = (failed as i64, wait.as_secs() as i64);
        event::hook::failed { workspace: app.id, webhook: id, seq: which, reason, status, cause, tries, again_seconds }
            .log();
        sleep(wait).await;
    }
}

/// An old event gets a try too. Leaving it out is not a recovery: only a delivery ends the run of failures.
async fn deliver(
    app: &App,
    http: &mut Option<reqwest::Client>,
    to: &Arc<Checked>,
    webhook: i64,
    event: Delivery,
    losses: &mut Losses,
) -> Result<(), NotSent> {
    let (workspace, seq, at, began) = (app.id, event.seq, event.at, Instant::now());
    let sent = send(app, http, to, webhook, event).await;
    let now = app.clock.now();
    record(app, webhook, "outgoing", sent.is_ok());
    if let Err(why) = sent {
        let expired = now.0.saturating_sub(at.0) > KEPT;
        let reason = why.reason;
        let lost = app
            .store
            .write(move |tx, _| {
                store::webhook_failed(tx, webhook, now, reason)?;
                Ok(expired && store::passed_over(tx, webhook, seq, false)?)
            })
            .await?;
        if !expired {
            return Err(why);
        }
        if lost {
            losses.add();
        }
        return Ok(());
    }
    losses.report();
    event::hook::sent { workspace, webhook, seq, ms: ms(began) }.log();
    let back = app.store.write(move |tx, _| store::delivered(tx, webhook, now, Some(seq))).await?;
    if let Some((tries, waiting)) = back {
        event::hook::works_again { workspace, webhook, tries, waiting }.log();
    }
    Ok(())
}

/// Why something did not go out: a word for the log. Never the address, which can have a secret in it.
#[derive(Debug)]
pub struct NotSent {
    pub reason: &'static str,
    pub status: Option<i64>,
    pub cause: Option<Cause>,
}

impl From<&'static str> for NotSent {
    fn from(reason: &'static str) -> Self {
        Self { reason, status: None, cause: None }
    }
}

impl From<store::Error> for NotSent {
    fn from(e: store::Error) -> Self {
        Self { reason: "database", status: None, cause: Some((&e).into()) }
    }
}

/// With what the other side answered.
impl From<StatusCode> for NotSent {
    fn from(status: StatusCode) -> Self {
        Self { reason: "status", status: Some(status.as_u16().into()), cause: None }
    }
}

/// Posts one event.
async fn send(
    app: &App,
    http: &mut Option<reqwest::Client>,
    to: &Arc<Checked>,
    webhook: i64,
    event: Delivery,
) -> Result<(), NotSent> {
    // Building the client needs the system's certificates. Try again on the same schedule as any other failure.
    let http = match http {
        Some(http) => http,
        None => http.insert(
            reqwest::Client::builder()
                .user_agent(format!("moot/{VERSION}"))
                .timeout(app.times.hook)
                .redirect(Policy::none())
                // A proxy would look the name up by itself, where nobody checks what it finds.
                .no_proxy()
                .dns_resolver(to.clone())
                // Each event goes to an address that was checked for it.
                // shortcut: no connection is kept, keep one and look at its address when somebody has to catch up with thousands of events
                .pool_max_idle_per_host(0)
                .build()
                .map_err(|_| "tls")?,
        ),
    };
    let url = Url::parse(&event.url).map_err(|_| "no_address")?;
    // As it is now: the name can lead somewhere else than yesterday, and its maker can have other rights.
    let inside = match event.maker {
        Some(uid) => app.accounts.read(move |tx| store::is_server_admin(tx, &uid)).await?,
        None => false,
    };
    let found =
        look_up(app, &url).await.map_err(|e| NotSent { cause: Some((&e).into()), ..NotSent::from("no_host") })?;
    to.set(allowed(found, inside, |ip| from(app, ip)).map_err(|_| "not_allowed")?);

    let (id, time, secret) = (format!("{webhook}-{}", event.seq), app.clock.now().0 / 1000, event.secret.clone());
    let body = body(app, event);
    let signature = signature(&secret, &format!("{id}.{time}.{body}"))?;
    let request = http.post(url).header(CONTENT_TYPE, "application/json").header("webhook-id", id);
    let request = request.header("webhook-timestamp", time).header("webhook-signature", signature);
    let answer = request.body(body).send().await.map_err(|e| no_answer(&e))?;
    // Nobody reads what else it says.
    let status = answer.status();
    if status.is_success() { Ok(()) } else { Err(status.into()) }
}

/// The event as the stream has it, and with it where it is from and who it was.
fn body(app: &App, event: Delivery) -> String {
    let Delivery { event, workspace, missed, channel, user, .. } = event;
    let url = format!("{}/{}", app.open_url(), workspace.address);
    let workspace = SentFrom { id: workspace.id, address: workspace.address, name: workspace.name, url };
    let beside = json!(Delivered { workspace, missed, channel, user }).to_string();
    // Two objects become one. The event stays as it was stored.
    format!("{},{}", event.strip_suffix('}').unwrap_or(&event), beside.strip_prefix('{').unwrap_or(&beside))
}

/// Shows whoever knows the secret that something is from moot: the form of Standard Webhooks.
fn signature(secret: &str, signed: &str) -> Result<String, &'static str> {
    let key = secret.strip_prefix(auth::SIGNING_KEY).and_then(|key| STANDARD.decode(key).ok());
    let key = key.ok_or("broken_key")?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).map_err(|_| "broken_key")?;
    mac.update(signed.as_bytes());
    Ok(format!("v1,{}", STANDARD.encode(mac.finalize().into_bytes())))
}

/// Where names lead, in a test.
pub type Names = Arc<dyn Fn(&str) -> Vec<IpAddr> + Send + Sync>;

/// How long a name may take.
const LOOK_UP: Duration = Duration::from_secs(5);

/// How many names one workspace looks up at once. Each holds a thread for as long as the machine waits for an answer, and the
/// databases of all workspaces work on the same threads.
const LOOK_UPS: usize = 8;

/// The turns of a workspace to look a name up.
#[derive(Clone, Debug)]
pub struct LookUps(Arc<Semaphore>);

impl Default for LookUps {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(LOOK_UPS)))
    }
}

/// The addresses of a host, whatever they are. One in numbers is its own.
async fn look_up(app: &App, url: &Url) -> io::Result<Vec<IpAddr>> {
    let host = url.host_str().unwrap_or_default();
    if let Ok(ip) = host.trim_matches(['[', ']']).parse() {
        return Ok(vec![ip]);
    }
    // The made-up team asks nobody.
    if app.demo {
        return Err(io::ErrorKind::NotFound.into());
    }
    let (host, names, turns) = (host.to_string(), app.names.clone(), app.look_ups.0.clone());
    let found = timeout(LOOK_UP, async {
        let turn = turns.acquire_owned().await.map_err(io::Error::other)?;
        // A task of its own, which has the turn until the thread is free again, also when nobody waits for the answer any more.
        let found = tokio::spawn(async move {
            let _turn = turn;
            match names {
                Some(names) => Ok(spawn_blocking(move || names(&host)).await?),
                None => lookup_host((host, 0)).await.map(|found| found.map(|at| at.ip()).collect::<Vec<_>>()),
            }
        });
        found.await?
    });
    let found = found.await.map_err(|_| io::ErrorKind::TimedOut)??;
    if found.is_empty() { Err(io::ErrorKind::NotFound.into()) } else { Ok(found) }
}

/// From which address of its own the machine sends to another one, in a test.
pub type SendsFrom = Arc<dyn Fn(IpAddr) -> Option<IpAddr> + Send + Sync>;

/// From which address of its own the machine sends to this one. `None`: there is no way to it now, so nothing gets there either.
fn from(app: &App, to: IpAddr) -> Option<IpAddr> {
    app.from.as_ref().map_or_else(|| sent_from(to), |from| from(to))
}

/// As the machine says. A UDP socket only chooses the way: nothing is sent, and the port is any but 0.
fn sent_from(to: IpAddr) -> Option<IpAddr> {
    let any = if to.is_ipv4() { Ipv4Addr::UNSPECIFIED.into() } else { IpAddr::from(Ipv6Addr::UNSPECIFIED) };
    let socket = UdpSocket::bind((any, 0)).ok()?;
    socket.connect((to, 9)).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// Whether both can be in one network, with a router that keeps others out: a site gets a /48 at most, and of IPv4 seldom more than a /24.
fn is_near(a: IpAddr, b: IpAddr) -> bool {
    match (meant(a), meant(b)) {
        (IpAddr::V4(a), IpAddr::V4(b)) => a.octets()[..3] == b.octets()[..3],
        (IpAddr::V6(a), IpAddr::V6(b)) => a.segments()[..3] == b.segments()[..3],
        _ => false,
    }
}

/// Those of a host that events may go to: the open internet, and all others only when `inside`. Else why not. `from` says from which
/// address the machine sends to one: with a global address it is itself in the open internet, and so are those beside it.
// shortcut: no list of allowed addresses, upgrade when a host asks for one
fn allowed(
    mut found: Vec<IpAddr>,
    inside: bool,
    from: impl Fn(IpAddr) -> Option<IpAddr>,
) -> Result<Vec<IpAddr>, &'static str> {
    found.retain(|ip| !is_link_local(*ip));
    if found.is_empty() {
        return Err("moot can’t send to an address that starts with 169.254 or fe80. Use another one.");
    }
    let is_beside = |ip| from(ip).is_some_and(|own| is_near(own, ip));
    found.retain(|ip| inside || is_open(*ip) && !is_beside(*ip) && !is_beside(meant(*ip)));
    if found.is_empty() {
        return Err(
            "Only an admin of this workspace who is a server admin too can send to an address in the server’s own network.",
        );
    }
    Ok(found)
}

/// Whether an outgoing webhook can have this address. A name that is not found is no mistake: the receiver may come later.
pub async fn check(app: &App, url: &Url, by_a_server_admin: bool) -> Result<(), ApiError> {
    let Ok(found) = look_up(app, url).await else { return Ok(()) };
    allowed(found, by_a_server_admin, |ip| from(app, ip)).map(drop).map_err(invalid)
}

/// The IPv4 address that is meant, when there is one in it.
fn meant(ip: IpAddr) -> IpAddr {
    let IpAddr::V6(v6) = ip else { return ip };
    let [a, b, c, d, e, f, g, h] = v6.segments();
    let v4 = |high: u16, low: u16| Ipv4Addr::from_bits(u32::from(high) << 16 | u32::from(low)).into();
    match [a, b, c, d, e, f] {
        [0, 0, 0, 0, 0, 0xffff] | [0x64, 0xff9b, 0, 0, 0, 0] => v4(g, h),
        [0x2002, high, low, ..] => v4(high, low),
        _ => ip,
    }
}

/// Where a cloud keeps its keys: nobody sends there.
fn is_link_local(ip: IpAddr) -> bool {
    match meant(ip) {
        IpAddr::V4(ip) => ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_unicast_link_local(),
    }
}

/// Whether it is surely on the open internet: contract.md, section 8, "Where it may send". What is not, counts as inside.
pub(crate) fn is_open(ip: IpAddr) -> bool {
    match meant(ip) {
        IpAddr::V4(ip) => !matches!(
            ip.octets(),
            [0 | 10 | 127 | 224.., ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            a & 0xe000 == 0x2000 && [a, b] != [0x2001, 0xdb8]
        }
    }
}

/// Where the next event goes. The client asks here what a name leads to, and so it reaches nothing but what was looked at. An address in
/// numbers it takes as it is: that is the one that was looked at.
#[derive(Default)]
struct Checked(Mutex<Vec<IpAddr>>);

impl Checked {
    fn set(&self, to: Vec<IpAddr>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = to;
    }
}

impl Resolve for Checked {
    fn resolve(&self, _: Name) -> Resolving {
        let to = self.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        // The port is that of the address of the webhook, and without one that of its scheme.
        let to: Addrs = Box::new(to.into_iter().map(|ip| SocketAddr::new(ip, 0)));
        Box::pin(std::future::ready(Ok(to)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slack_becomes_markdown() {
        for (slack, markdown) in [
            ("Build 212 passed", "Build 212 passed"),
            ("<https://x|label>", "[label](https://x)"),
            (
                "See <http://ci.example/212?a=1&amp;b=2|build 212>, by <https://x|Mia &amp; Tom>.",
                "See [build 212](http://ci.example/212?a=1&b=2), by [Mia & Tom](https://x).",
            ),
            ("1 &lt; 2 &amp;&amp; 3 &gt; 2", "1 < 2 && 3 > 2"),
            // Once, not twice.
            ("&amp;lt;b&amp;gt;", "&lt;b&gt;"),
            // Nothing else is changed.
            ("<https://x> <!channel> <@U123> *bold* &quot;", "<https://x> <!channel> <@U123> *bold* &quot;"),
            ("<javascript:alert(1)|x>", "<javascript:alert(1)|x>"),
            ("<https://x|> <https://x y|z> < <https://x|a> >", "<https://x|> <https://x y|z> < [a](https://x) >"),
            ("<https://x|<https://y|b>", "<https://x|[b](https://y)"),
            ("<https://x|é🚲", "<https://x|é🚲"),
        ] {
            assert_eq!(super::markdown(slack), markdown, "{slack}");
        }
    }

    /// Worked out with `openssl dgst -sha256 -mac HMAC -macopt hexkey:…`, so that it is what a receiver finds.
    #[test]
    fn a_signature() {
        let secret = "whsec_not/a/real/key/not/a/real/key/not/a/real/00=";
        let signed = signature(secret, r#"4-812.1773325800.{"seq":812}"#).unwrap();
        assert_eq!(signed, "v1,MBLWbsi3xa5L/pnNwigTmdY8sIiRZ0XuOFVGu2WaNt8=");
        for wrong in ["", "whsec_no key", "not/a/real/key/not/a/real/key/not/a/real/00="] {
            assert!(signature(wrong, "x").is_err(), "{wrong}");
        }
    }

    /// The first and the last address of each block, and those beside it.
    #[test]
    fn which_addresses_are_open() {
        for open in [
            "1.0.0.0",
            "9.255.255.255",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "126.255.255.255",
            "128.0.0.0",
            "169.253.255.255",
            "169.255.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "191.255.255.255",
            "192.0.1.0",
            "192.0.3.0",
            "192.167.255.255",
            "192.169.0.0",
            "198.17.255.255",
            "198.20.0.0",
            "198.51.99.255",
            "198.51.101.0",
            "203.0.112.255",
            "203.0.114.0",
            "223.255.255.255",
            "2000::",
            "2001:db7:ffff::1",
            "2001:db9::",
            "2606:4700::1111",
            "3fff:ffff::1",
            "::ffff:1.1.1.1",
            "64:ff9b::1.1.1.1",
            "2002:101:101::1",
        ] {
            let ip = open.parse().unwrap();
            assert!(is_open(ip) && !is_link_local(ip), "{open}");
            assert_eq!(allowed(vec![ip], false, |_| None).unwrap(), [ip]);
        }
        for inside in [
            "0.0.0.0",
            "0.255.255.255",
            "10.0.0.1",
            "10.255.255.255",
            "100.64.0.1",
            "100.127.255.255",
            "127.0.0.1",
            "127.255.255.255",
            "172.16.0.0",
            "172.31.255.255",
            "192.0.0.0",
            "192.0.2.255",
            "192.168.0.0",
            "192.168.255.255",
            "198.18.0.0",
            "198.19.255.255",
            "198.51.100.7",
            "203.0.113.7",
            "224.0.0.1",
            "239.255.255.255",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::127.0.0.1",
            "1fff::1",
            "2001:db8::1",
            "4000::",
            "fc00::1",
            "fd00:ec2::254",
            "fec0::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b:1::1",
            "2002:7f00:1::1",
            "2002:a00:1::",
        ] {
            let ip = inside.parse().unwrap();
            assert!(!is_open(ip) && !is_link_local(ip), "{inside}");
            assert!(
                allowed(vec![ip], false, |_| None)
                    .unwrap_err()
                    .starts_with("Only an admin of this workspace who is a server admin")
            );
            assert_eq!(allowed(vec![ip], true, |_| None).unwrap(), [ip]);
        }
        for nobody in [
            "169.254.0.0",
            "169.254.169.254",
            "fe80::1",
            "febf::1",
            "::ffff:169.254.169.254",
            "64:ff9b::a9fe:a9fe",
            "2002:a9fe:a9fe::",
        ] {
            for inside in [false, true] {
                let why = allowed(vec![nobody.parse().unwrap()], inside, |_| None).unwrap_err();
                assert_eq!(
                    why, "moot can’t send to an address that starts with 169.254 or fe80. Use another one.",
                    "{nobody}"
                );
            }
        }
        // Of a name with several, what may be reached.
        let all = ["169.254.169.254", "10.0.0.1", "1.1.1.1"].map(|ip| ip.parse().unwrap());
        assert_eq!(allowed(all.to_vec(), false, |_| None).unwrap(), all[2..]);
        assert_eq!(allowed(all.to_vec(), true, |_| None).unwrap(), all[1..]);
    }

    /// The machine has 2600:db7:1:2::3 and 11.0.7.3 here. To an IPv4 address inside an IPv6 one it says its own in the same way.
    #[test]
    fn the_machine_itself_and_those_beside_it_are_inside() {
        let from = |to: IpAddr| {
            let own = match to {
                IpAddr::V4(_) => "11.0.7.3",
                IpAddr::V6(to) if to.to_ipv4_mapped().is_some() => "::ffff:11.0.7.3",
                IpAddr::V6(_) => "2600:db7:1:2::3",
            };
            Some(own.parse().unwrap())
        };
        for (to, is_inside) in [
            ("2600:db7:1:2::3", true),
            ("2600:db7:1:2:ffff::1", true),
            ("2600:db7:1:ffff::1", true),
            ("2600:db7:2::3", false),
            ("2600:db7:0:2::3", false),
            ("11.0.7.3", true),
            ("11.0.7.255", true),
            ("11.0.8.3", false),
            ("::ffff:11.0.7.3", true),
            ("64:ff9b::11.0.7.3", true),
            ("2002:b00:703::1", true),
            ("::ffff:11.0.8.3", false),
        ] {
            let ip: IpAddr = to.parse().unwrap();
            assert_eq!(allowed(vec![ip], false, from).is_err(), is_inside, "{to}");
            assert_eq!(allowed(vec![ip], true, from).unwrap(), [ip]);
        }
        // What the machine says of an address of its own, the only one that every machine has.
        let own = "127.0.0.1".parse().unwrap();
        assert_eq!(sent_from(own), Some(own));
    }
}
