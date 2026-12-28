//! One request: its number, what it took, and the one line with which it ends. docs/design/log.md, sections 1 and 3.

use std::cell::RefCell;
use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use moot_api::{AskedHow, ErrorCode, Number};
use tokio::task::{JoinHandle, spawn_blocking};

use super::{Cause, LOG, event, ms, ms_of};

/// What is asked, over what, and by whom.
#[derive(Clone, Copy)]
pub(super) struct What {
    /// The operation, `message.send`. For what is no operation the pattern of the route.
    pub op: &'static str,
    /// `web`, `cli`, `mcp`, `api` or `hook`.
    pub via: &'static str,
    pub workspace: Option<i64>,
    /// In a workspace the user, at the server the account.
    pub user: Option<i64>,
    pub account: Option<i64>,
}

/// One request, or something that moot does by itself: what its lines have in common.
#[derive(Clone)]
pub struct Request {
    pub(super) what: What,
    run: Arc<Run>,
    /// It is work that nobody waits for. Its lines have the number of the request that it comes from, if any, and nothing else of it.
    pub(super) is_behind: bool,
}

/// What all that belongs to one request has together, whatever thread it is on.
struct Run {
    /// `None`: nobody asked for it.
    number: Option<Number>,
    began: Instant,
    so_far: Mutex<SoFar>,
}

#[derive(Default)]
struct SoFar {
    /// Whether an answer is still to come. The end then writes the line, and before it nobody writes one of a failure.
    is_open: bool,
    /// What it turned out to be: the operation, once that is known.
    about: Option<What>,
    timings: Option<(Arc<crate::health::Timings>, crate::Clock)>,
    /// In the database, and waiting for a turn there.
    db: Duration,
    waited: Duration,
    /// Waiting for whoever asks, which is not moot's time.
    apart: Duration,
    /// The longest wait, and who had the database then.
    longest: Duration,
    held_by: Option<&'static str>,
    /// The number of the last event that it wrote.
    seq: Option<i64>,
    failed: Option<(What, ErrorCode, Cause)>,
    refused: Option<(&'static str, Option<&'static str>)>,
}

impl Run {
    fn new(number: Option<Number>, is_open: bool) -> Arc<Self> {
        let so_far = Mutex::new(SoFar { is_open, ..SoFar::default() });
        Arc::new(Self { number, began: Instant::now(), so_far })
    }

    fn so_far(&self) -> MutexGuard<'_, SoFar> {
        self.so_far.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The first operation is what somebody asked for. One that it runs in turn, as `allow.answer` does, is not.
    fn is_about(&self, what: What) {
        let mut so_far = self.so_far();
        if so_far.about.is_none_or(|about| about.op.starts_with('/') || about.op == what.op) {
            so_far.about = Some(what);
        }
    }
}

impl Request {
    /// As long as nobody knows who asks. Inside of a request it is a part of that one, and has its number.
    pub fn new(op: &'static str, via: &'static str, workspace: Option<i64>) -> Self {
        let run = now().map_or_else(|| Run::new(None, false), |one| one.run.clone());
        Self { what: What { op, via, workspace, user: None, account: None }, run, is_behind: false }
    }

    /// Keep a workspace's timings with the workspace, never keyed by somebody's address.
    pub(crate) fn for_app(op: &'static str, via: &'static str, app: Option<&crate::App>) -> Self {
        let request = Self::new(op, via, app.map(|a| a.id));
        if let Some(app) = app {
            request.run.so_far().timings.get_or_insert_with(|| (app.timings.clone(), app.clock.clone()));
        }
        request
    }

    /// The same, once that is known.
    pub fn by(mut self, user: Option<i64>, account: Option<i64>) -> Self {
        (self.what.user, self.what.account) = (user, account);
        self
    }

    /// Work that nobody waits for, with a fixed name: `pushes`. It can come from a request, which has its answer by then.
    pub fn behind(name: &'static str, workspace: Option<i64>) -> Self {
        let what = What { op: name, via: "", workspace, user: None, account: None };
        let run = Run::new(number(), false);
        // Unlike the answer, a push may go out long after End takes the parent's counters.
        run.so_far().seq = now().and_then(|parent| parent.seq());
        Self { what, run, is_behind: true }
    }

    pub(crate) fn workspace(&self) -> Option<i64> {
        self.what.workspace
    }

    pub(super) fn seq(&self) -> Option<i64> {
        self.run.so_far().seq
    }

    pub(super) fn number(&self) -> Option<Number> {
        self.run.number
    }
}

/// The word for how somebody asked.
pub fn via(how: AskedHow) -> &'static str {
    match how {
        AskedHow::Cli => "cli",
        AskedHow::Mcp => "mcp",
        AskedHow::Http => "api",
        AskedHow::Web => "web",
    }
}

tokio::task_local! {
    static REQUEST: Option<Arc<Request>>;
}

thread_local! {
    /// The same for a thread that `on_a_thread` uses.
    static ON_THREAD: RefCell<Option<Arc<Request>>> = const { RefCell::new(None) };
}

/// The one that this work belongs to, to take it along to where a task or a thread does not.
pub fn now() -> Option<Arc<Request>> {
    let of_the_task = REQUEST.try_with(Clone::clone).ok().flatten();
    of_the_task.or_else(|| ON_THREAD.with_borrow(Clone::clone))
}

pub fn number() -> Option<Number> {
    now()?.number()
}

/// From here on every line of this work is of this request.
pub async fn within<T>(request: Request, work: impl Future<Output = T>) -> T {
    request.run.is_about(request.what);
    again(Some(Arc::new(request)), work).await
}

/// The same with one that was taken along: see [`now`].
pub async fn again<T>(request: Option<Arc<Request>>, work: impl Future<Output = T>) -> T {
    REQUEST.scope(request, work).await
}

/// As within a request, for work that does not wait.
pub(crate) fn inside<T>(request: Request, work: impl FnOnce() -> T) -> T {
    REQUEST.sync_scope(Some(Arc::new(request)), work)
}

/// A request from its beginning to its end, with a new number. It writes the one line that is of it as a whole.
pub async fn whole<T>(op: &'static str, via: &'static str, work: impl Future<Output = T>) -> (T, Number) {
    let number = Number::of(RandomState::new().hash_one(()));
    let what = What { op, via, workspace: None, user: None, account: None };
    let run = Run::new(Some(number), true);
    let request = Request { what, run: run.clone(), is_behind: false };
    let answer = within(request, async move {
        let mut end = End { run, is_answered: false };
        let answer = work.await;
        end.is_answered = true;
        answer
    });
    (answer.await, number)
}

/// Writes that line, also when whoever asked has gone and nobody goes on with it.
struct End {
    run: Arc<Run>,
    is_answered: bool,
}

impl Drop for End {
    fn drop(&mut self) {
        let took = self.run.began.elapsed();
        let SoFar { about, db, waited, apart, longest, held_by, seq, failed, refused, timings, .. } =
            std::mem::take(&mut *self.run.so_far());
        let took = took.saturating_sub(apart);
        let Some(what) = failed.as_ref().map(|(what, ..)| *what).or(about) else { return };
        // The one that waits is not the one to blame.
        let held_by = held_by.filter(|_| waited * 2 > took);
        let (ms, db_ms, waited_ms) = (ms_of(took), ms_of(db), ms_of(waited));
        let failure = failed.is_some() || refused.is_some_and(|(code, _)| matches!(code, "internal" | "unavailable"));
        crate::hour::request(what.op, ms, waited_ms, failure, refused.is_some());
        if let Some((timings, clock)) = timings {
            timings.add(clock.now(), what.op, took, longest);
        }
        let is_slow = slow().is_some_and(|most| took >= most);
        let is_answered = self.is_answered;
        let code = match (&failed, refused) {
            (Some((_, code, _)), _) => code.word(),
            (None, Some((code, _))) => code,
            _ if is_answered => "ok",
            _ => "broke_off",
        };
        crate::metrics::request(what.op, code, took);
        let line = || match (failed, refused) {
            (Some((_, code, cause)), _) => {
                write_failed(code, cause, (Some(ms), Some(db_ms), Some(waited_ms), held_by));
            }
            _ if is_slow => event::http::slow { ms, db_ms, waited_ms, held_by }.log(),
            // What went wrong has a line of its own, such as `files.not_read`.
            (None, Some((code, field))) if !["internal", "unavailable"].contains(&code) => {
                event::http::refused { code, field }.log();
            }
            (None, _) => event::http::request { code, ms, db_ms, waited_ms, seq }.log(),
        };
        inside(Request { what, run: self.run.clone(), is_behind: false }, line);
    }
}

type Took = (Option<f64>, Option<f64>, Option<f64>, Option<&'static str>);

fn write_failed(code: ErrorCode, cause: Cause, (ms, db_ms, waited_ms, held_by): Took) {
    match code {
        ErrorCode::Unavailable => event::http::unavailable { ms, db_ms, waited_ms, held_by, cause }.log(),
        _ => event::http::failed { ms, db_ms, waited_ms, held_by, cause }.log(),
    }
}

/// Something went wrong, and `code` is what whoever asked hears of it. One line: that of the request, or one of its own when nobody
/// waits for an answer.
pub fn failed(code: ErrorCode, cause: Cause) {
    if let Some(one) = now() {
        let mut so_far = one.run.so_far();
        if so_far.is_open {
            so_far.failed = Some((one.what, code, cause));
            return;
        }
    }
    write_failed(code, cause, (None, None, None, None));
}

/// The answer is a refusal. The first word counts: what is around it only sees a status. Gives whether this was the first.
pub fn refused(code: &'static str, field: Option<&'static str>) -> bool {
    let Some(one) = now() else { return false };
    let mut so_far = one.run.so_far();
    let is_first = so_far.refused.is_none();
    so_far.refused.get_or_insert((code, field));
    is_first
}

/// Waits for whoever asks, or for somebody whom they made wait: that is no slow answer.
pub async fn apart<T>(work: impl Future<Output = T>) -> T {
    let _apart = Apart { one: now(), began: Instant::now() };
    work.await
}

/// Counts that time at its end, also when whoever asked has gone and nobody waits any more.
struct Apart {
    one: Option<Arc<Request>>,
    began: Instant,
}

impl Drop for Apart {
    fn drop(&mut self) {
        if let Some(one) = &self.one {
            one.run.so_far().apart += self.began.elapsed();
        }
    }
}

/// A new task forgets the request, so this takes it along.
pub fn spawn<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> JoinHandle<T> {
    tokio::spawn(again(now(), work))
}

/// Takes the request off the thread again, also after a panic: other work comes to it.
struct Off;

impl Drop for Off {
    fn drop(&mut self) {
        ON_THREAD.set(None);
    }
}

/// The same for work that waits, on a thread for that. Each query of the store has a copy of this in the program, so it is small:
/// with `sync_scope` of tokio, and another way for work of no request, the program was 2 MB larger.
pub fn on_a_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    let one = now();
    spawn_blocking(move || {
        ON_THREAD.set(one);
        let _off = Off;
        work()
    })
}

/// From when on something is slow. `None`: never.
fn slow() -> Option<Duration> {
    LOG.get()?.effective().slow
}

/// Who had a connection last. It stands beside it, behind the same lock.
pub type HeldBy = Option<&'static str>;

pub enum Access {
    Read,
    Write,
}

/// One turn at a database: how long it took to get it, and how long it lasted. No generic one, for the same reason as above.
pub struct Turn {
    asked: Instant,
    got: Option<Instant>,
    began: Option<Instant>,
    before: HeldBy,
    seq: Option<i64>,
}

impl Turn {
    pub fn asks() -> Self {
        Self { asked: Instant::now(), got: None, began: None, before: None, seq: None }
    }

    /// It has the connection. `before`: who had it.
    pub fn gets(&mut self, before: HeldBy) {
        (self.got, self.before) = (Some(Instant::now()), before);
    }

    /// Nothing else is in the way. Before that another program can be writing.
    pub fn begins(&mut self) {
        self.began = Some(Instant::now());
    }

    /// The last event that is written now.
    pub fn wrote(&mut self, seq: Option<i64>) {
        self.seq = seq;
    }

    /// Counts it for the request. Gives who had it, for the next one: whoever waited for longer than they worked says for whom.
    pub fn ends(self, access: Access) -> HeldBy {
        let Self { asked, got, began, before, seq } = self;
        let end = Instant::now();
        let (got, began) = (got.unwrap_or(end), began.unwrap_or(end));
        let (waited, db) = (began - asked, end - began);
        crate::metrics::waited(access, waited);
        let by = if began - got > got - asked { Some("another_program") } else { before };
        let one = now();
        let own = one.as_ref().map(|one| one.what.op);
        let is_counted = one.as_ref().is_some_and(|one| {
            let mut so_far = one.run.so_far();
            if so_far.is_open {
                so_far.db += db;
                so_far.waited += waited;
                so_far.seq = seq.or(so_far.seq);
                if waited >= so_far.longest {
                    (so_far.longest, so_far.held_by) = (waited, by);
                }
            }
            so_far.is_open
        });
        if !is_counted && slow().is_some_and(|most| waited + db >= most) {
            let workspace = one.and_then(|one| one.what.workspace);
            let held_by = by.filter(|_| waited > db);
            let (what, ms, waited_ms) = (own.unwrap_or("other"), ms(asked), ms_of(waited));
            event::db::slow { what, workspace, ms, waited_ms, held_by }.log();
        }
        if waited > db { by.or(own) } else { own }
    }
}
