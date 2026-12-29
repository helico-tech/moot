//! What people upload: the bytes, and the two routes that take them in and hand them out. contract.md, section 7.

mod remote;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::SocketAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::task::{Context, Poll, ready};
use std::time::UNIX_EPOCH;

use axum::Json;
use axum::body::{Body, BodyDataStream, Bytes, HttpBody};
use axum::extract::{ConnectInfo, Query};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use hyper::body::{Frame, SizeHint};
use moot_api::{ApiError, AskedHow, DID_NOT_WORK, ErrorCode, File, Limit, May, Time};
use sha2::{Digest, Sha256};
use tokio::sync::OwnedSemaphorePermit;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::addresses::{self, Addresses, Claim, Coming};
use crate::auth::{self, Address, Browser};
use crate::folder::{make_folder, sync};
use crate::http::{At, Fail, Id, broke_off, frame};
use crate::log::{self, Request, event, via, within};
use crate::ops::file::{find, gone};
use crate::ops::{Cx, invalid};
use crate::store::{self, NewFile, Store};
use crate::uploads::Remote;
use crate::{App, limits, text};

/// How much goes to or from the disk at once.
const PIECE: usize = 256 * 1024;
/// How much of a file that is refused is read all the same, only to be thrown away.
const MAX_WASTE: usize = 10_000_000;
/// How long bytes without a row stay: they may be of an upload that is not done yet.
const KEPT: i64 = 3_600_000;

/// The files of one workspace. On disk: `tmp/` for what is coming in, and `<first two digits>/<all 64>` of the
/// sha256 for what stays locally.
#[derive(Debug, Default)]
pub struct Files {
    /// Whose they are, for the log.
    workspace: i64,
    /// `None`: they are in `memory`, as for the made-up team.
    folder: Option<PathBuf>,
    memory: Mutex<HashMap<String, Bytes>>,
    /// Only for remote downloads do we need to look up an object name by digest.
    remote: Option<(Remote, Weak<Store>)>,
    /// Serializes publishing and retiring bytes. Remote objects still on their way are in the set until publication,
    /// so the sweep can leave them alone without waiting for the network.
    turn: tokio::sync::Mutex<HashSet<String>>,
    /// Who uploads how many of them right now.
    coming: limits::AtOnce,
    /// And who downloads how many.
    going: limits::AtOnce,
    /// Where bytes go in and out without a session or a token.
    pub addresses: Addresses,
}

/// An upload on its way. Dropped, it leaves nothing.
struct Part {
    /// `None`: it all stays in `waiting`.
    file: Option<Temp>,
    /// What is not in the file yet.
    waiting: Vec<u8>,
    hash: Sha256,
    /// The first bytes: they say what it is.
    head: Vec<u8>,
    size: u64,
}

/// A file in `tmp/`, until it is moved.
struct Temp {
    file: fs::File,
    path: PathBuf,
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Part {
    async fn push(mut self, data: &[u8]) -> Result<Self, ApiError> {
        self.size += data.len() as u64;
        self.head.extend(data.iter().take(HEAD - self.head.len()));
        self.waiting.extend_from_slice(data);
        if self.file.is_none() || self.waiting.len() < PIECE {
            return Ok(self);
        }
        Ok(on_disk(move || self.write().map(|()| self)).await?)
    }

    fn write(&mut self) -> io::Result<()> {
        if let Some(Temp { file, .. }) = &mut self.file {
            file.write_all(&self.waiting)?;
            self.hash.update(&self.waiting);
            self.waiting.clear();
        }
        Ok(())
    }

    /// All of it is there: on disk, and with its sha256.
    async fn end(mut self) -> Result<(Self, String), ApiError> {
        let written = on_disk(move || {
            self.write()?;
            if let Some(Temp { file, .. }) = &self.file {
                file.sync_all()?;
            }
            self.hash.update(&self.waiting);
            let sha256 = self.hash.finalize_reset().iter().map(|b| format!("{b:02x}")).collect();
            Ok((self, sha256))
        });
        Ok(written.await?)
    }
}

impl Files {
    pub fn new(workspace: i64, folder: Option<PathBuf>) -> Self {
        Self { workspace, folder, ..Self::default() }
    }

    fn memory(&self) -> MutexGuard<'_, HashMap<String, Bytes>> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn begin(&self) -> Result<Part, ApiError> {
        let file = match &self.folder {
            None => None,
            Some(folder) => {
                let (folder, name) = (folder.join("tmp"), auth::secret()?);
                let open = move || {
                    make_folder(&folder)?;
                    let path = folder.join(name);
                    let file = fs::File::options().write(true).create_new(true).mode(0o600).open(&path)?;
                    Ok(Temp { file, path })
                };
                Some(on_disk(open).await?)
            }
        };
        Ok(Part { file, waiting: Vec::new(), hash: Sha256::new(), head: Vec::new(), size: 0 })
    }

    /// Puts the bytes in their place, and then writes the row.
    async fn keep(&self, app: &App, part: Part, user_id: i64, file: NewFile, now: Time) -> Result<File, ApiError> {
        if let Some((remote, _)) = &self.remote {
            let staged = part.file.ok_or_else(|| store::Error::Other("no staging folder".into()))?;
            return self.keep_remote(app, remote, staged, user_id, file, now).await;
        }
        let (_turn, store) = (self.turn.lock().await, &app.store);
        app.still_open()?;
        let sha256 = file.sha256.clone();
        match (&self.folder, part.file) {
            (Some(folder), Some(temp)) => {
                let (folder, sha256) = (folder.clone(), sha256.clone());
                on_disk(move || place(&folder, &temp, &sha256)).await?;
            }
            _ => drop(self.memory().insert(sha256.clone(), part.waiting.into())),
        }
        let row = store.write(move |tx, _| store::add_file(tx, user_id, &file, now)).await;
        if row.is_err() {
            self.take_away(store, vec![sha256]).await;
        }
        Ok(row?)
    }

    /// Removes these bytes, but for those that a row still names. What cannot be removed now goes with a clean-up.
    pub async fn remove(&self, store: &Arc<Store>, all: Vec<String>) -> (i64, i64) {
        if all.is_empty() {
            return (0, 0);
        }
        if let Some((remote, _)) = &self.remote {
            return self.remove_remote(store, remote, all).await;
        }
        let _turn = self.turn.lock().await;
        self.take_away(store, all).await
    }

    /// The same, for who has the turn.
    async fn take_away(&self, store: &Arc<Store>, mut all: Vec<String>) -> (i64, i64) {
        let unnamed = store.read(move |tx| {
            let mut unnamed = Vec::new();
            for sha256 in all.drain(..) {
                if !store::is_named(tx, &sha256)? {
                    unnamed.push(sha256);
                }
            }
            Ok(unnamed)
        });
        let workspace = self.workspace;
        let failed = |e: &store::Error| {
            event::server::not_cleaned { what: "files", workspace: Some(workspace), cause: e.into() }.log();
            (0, 0)
        };
        let unnamed = match unnamed.await {
            Ok(unnamed) => unnamed,
            Err(e) => return failed(&e),
        };
        let Some(folder) = self.folder.clone() else {
            let mut memory = self.memory();
            let mut removed = (0, 0);
            for id in unnamed {
                if let Some(bytes) = memory.remove(&id) {
                    removed.0 += 1;
                    removed.1 += bytes.len() as i64;
                }
            }
            return removed;
        };
        let removed = on_disk(move || {
            let mut totals = (0, 0);
            for sha256 in unnamed {
                let Some(path) = path(&folder, &sha256) else {
                    event::files::strange_name { workspace }.log();
                    continue;
                };
                remove_file(&path, &mut totals)?;
            }
            Ok(totals)
        });
        removed.await.unwrap_or_else(|e| failed(&e))
    }

    /// Removes what a crash left: parts of uploads, and bytes without a row. `loose`: the clean-up has just removed their rows.
    pub async fn clean_up(&self, store: &Arc<Store>, now: Time, loose: Vec<String>) -> store::Result<(i64, i64)> {
        let removed = self.remove(store, loose).await;
        let Some(folder) = self.folder.clone() else { return Ok(removed) };
        let (before, tmp_only) = (now.0 - KEPT, self.remote.is_some());
        let (old, temp) = on_disk(move || old_bytes(&folder, before, tmp_only)).await?;
        let left = if let Some((remote, _)) = &self.remote {
            self.sweep(store, remote, before).await?
        } else {
            let named = store.read(store::all_named).await?;
            // Looks again whether they have a row, when nobody can write one.
            self.remove(store, old.into_iter().filter(|sha256| !named.contains(sha256)).collect()).await
        };
        Ok((removed.0 + temp.0 + left.0, removed.1 + temp.1 + left.1))
    }

    /// All of a file, in memory. For one that is known to be small.
    pub async fn whole(&self, sha256: &str, file: &File) -> Result<Bytes, ApiError> {
        let body = self.read(file.id, sha256, 0, file.size, None).await.map_err(|e| self.not_read(file.id, e))?;
        // Pieces has already told why it broke off.
        axum::body::to_bytes(body, file.size as usize)
            .await
            .map_err(|_| ApiError::new(ErrorCode::Internal, DID_NOT_WORK))
    }

    /// For the log, and for whoever asked for it.
    fn not_read(&self, id: i64, e: io::Error) -> ApiError {
        event::files::not_read { workspace: self.workspace, file: Some(id), cause: (&e).into() }.log();
        // Nothing brings it back, and trying again does not help.
        if e.kind() == io::ErrorKind::NotFound { gone() } else { store::Error::from(e).answer() }
    }

    /// So many bytes of a file, from this one on. `place`: held until the last one is out.
    async fn read(
        &self,
        id: i64,
        sha256: &str,
        start: u64,
        count: u64,
        place: Option<OwnedSemaphorePermit>,
    ) -> io::Result<Body> {
        let next = if let Some((remote, store)) = &self.remote {
            let key = remote::key(store, sha256).await?;
            let body = remote.read(self.workspace, &key, start, count).await?;
            Reading::Remote(body.into_data_stream())
        } else if let Some(folder) = &self.folder {
            let path = path(folder, sha256).ok_or(io::ErrorKind::NotFound)?;
            let open = move || {
                let mut file = fs::File::open(path)?;
                file.seek(SeekFrom::Start(start))?;
                Ok::<_, io::Error>(file)
            };
            let file = log::on_a_thread(open).await??;
            Reading::Disk(next_piece(file, count))
        } else {
            let all = self.memory().get(sha256).cloned().ok_or(io::ErrorKind::NotFound)?;
            return Ok(all.slice(start as usize..(start + count) as usize).into());
        };
        Ok(Body::new(Pieces {
            workspace: self.workspace,
            id,
            request: log::now().as_deref().cloned(),
            left: count,
            next,
            _place: place,
        }))
    }
}

/// `None`: moot has never given a file this name. The database can have come with somebody else's files, and with `../` or a `/`
/// in front its names would lead to any file of whoever runs moot.
fn path(folder: &Path, sha256: &str) -> Option<PathBuf> {
    valid_digest(sha256).then(|| folder.join(&sha256[..2]).join(sha256))
}

fn valid_digest(sha256: &str) -> bool {
    sha256.len() == 64 && sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Moves an upload to where its bytes stay. After a power cut they are still there: the row comes next.
fn place(files: &Path, temp: &Temp, sha256: &str) -> io::Result<()> {
    let to = path(files, sha256).ok_or(io::ErrorKind::InvalidInput)?;
    let folder = to.parent().unwrap_or(files);
    let new = !folder.exists();
    make_folder(folder)?;
    fs::rename(&temp.path, &to)?;
    sync(folder)?;
    if new {
        sync(files)?;
        // `files/` itself may be new too.
        files.parent().map_or(Ok(()), sync)?;
    }
    Ok(())
}

/// The names of all bytes from before a moment. Parts of uploads from before it go at once.
fn old_bytes(files: &Path, before: i64, tmp_only: bool) -> io::Result<(Vec<String>, (i64, i64))> {
    let mut temp = (0, 0);
    let inside = |folder: &Path| match fs::read_dir(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        all => all?.collect::<io::Result<Vec<_>>>(),
    };
    let is_old = |entry: &fs::DirEntry| {
        // Not there any more: somebody else was first.
        let Ok(changed) = entry.metadata().and_then(|about| about.modified()) else { return false };
        changed.duration_since(UNIX_EPOCH).is_ok_and(|at| at.as_millis() as i64 <= before)
    };
    let mut old = Vec::new();
    for folder in inside(files)? {
        let (name, is_folder) = (folder.file_name(), folder.file_type()?.is_dir());
        if !is_folder || (tmp_only && name != "tmp") {
            continue;
        }
        for entry in inside(&folder.path())?.into_iter().filter(is_old) {
            if name == "tmp" {
                // Only what `begin` made: whoever hosts may have put a link here, and nothing of theirs ever goes.
                if entry.file_name().to_str().is_some_and(auth::is_secret) {
                    remove_file(&entry.path(), &mut temp)?;
                }
            } else if let Ok(sha256) = entry.file_name().into_string()
                && path(files, &sha256) == Some(entry.path())
            {
                old.push(sha256);
            }
        }
    }
    Ok((old, temp))
}

/// Count actual removals, not the rows: several files can share the same bytes.
fn remove_file(path: &Path, totals: &mut (i64, i64)) -> io::Result<()> {
    let size = path.symlink_metadata().map_or(0, |m| m.len() as i64);
    match fs::remove_file(path) {
        Ok(()) => {
            totals.0 += 1;
            totals.1 += size;
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Runs something that waits for the disk.
async fn on_disk<T: Send + 'static>(work: impl FnOnce() -> io::Result<T> + Send + 'static) -> store::Result<T> {
    Ok(log::on_a_thread(work).await??)
}

/// A part of a file on its way out. It reads one piece ahead, and no thread waits for a client that is slow.
struct Pieces {
    workspace: i64,
    id: i64,
    /// A download goes on after the request has its answer.
    request: Option<Request>,
    left: u64,
    next: Reading,
    /// One of those that this person can have at once.
    _place: Option<OwnedSemaphorePermit>,
}

enum Reading {
    Disk(JoinHandle<io::Result<(fs::File, Bytes)>>),
    Remote(BodyDataStream),
}

fn next_piece(mut file: fs::File, left: u64) -> JoinHandle<io::Result<(fs::File, Bytes)>> {
    log::on_a_thread(move || {
        let mut piece = vec![0; left.min(PIECE as u64) as usize];
        file.read_exact(&mut piece)?;
        Ok((file, piece.into()))
    })
}

impl HttpBody for Pieces {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<io::Result<Frame<Bytes>>>> {
        let left = self.left;
        if left == 0 {
            return Poll::Ready(None);
        }
        let read = match &mut self.next {
            Reading::Disk(next) => {
                let read = ready!(Pin::new(&mut *next).poll(cx)).unwrap_or_else(|e| Err(e.into()));
                read.map(|(file, piece)| {
                    let remaining = left - piece.len() as u64;
                    if remaining > 0 {
                        *next = next_piece(file, remaining);
                    }
                    piece
                })
            }
            Reading::Remote(stream) => match ready!(stream.poll_next_unpin(cx)) {
                Some(Ok(piece)) if piece.len() as u64 <= left => Ok(piece),
                Some(Ok(_)) => Err(io::ErrorKind::InvalidData.into()),
                Some(Err(e)) => Err(remote::stream_error(e)),
                None => Err(io::ErrorKind::UnexpectedEof.into()),
            },
        };
        if let Err(e) = &read {
            self.left = 0;
            let line = event::files::not_read { workspace: self.workspace, file: Some(self.id), cause: e.into() };
            match self.request.take() {
                Some(request) => log::inside(request, || line.log()),
                None => line.log(),
            }
        }
        Poll::Ready(Some(read.map(|piece| {
            self.left -= piece.len() as u64;
            Frame::data(piece)
        })))
    }

    fn is_end_stream(&self) -> bool {
        self.left == 0
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left)
    }
}

/// What a browser shows in place. Everything else is a download.
const SHOWN: [&str; 13] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/avif",
    "video/mp4",
    "video/quicktime",
    "audio/mp4",
    "video/webm",
    "audio/mpeg",
    "audio/ogg",
    "audio/wav",
    "application/pdf",
];
/// How many bytes `found` looks at.
const HEAD: usize = 12;

/// The one of [`SHOWN`] that these first bytes are.
fn found(head: &[u8]) -> Option<&'static str> {
    let at = |from: usize| head.get(from..).unwrap_or_default();
    Some(match head {
        _ if head.starts_with(b"\x89PNG\r\n\x1a\n") => "image/png",
        _ if head.starts_with(b"\xff\xd8\xff") => "image/jpeg",
        _ if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") => "image/gif",
        _ if head.starts_with(b"RIFF") && at(8).starts_with(b"WEBP") => "image/webp",
        _ if head.starts_with(b"RIFF") && at(8).starts_with(b"WAVE") => "audio/wav",
        _ if at(4).starts_with(b"ftyp") => match at(8) {
            b"avif" => "image/avif",
            b"qt  " => "video/quicktime",
            b"M4A " => "audio/mp4",
            b"isom" | b"iso2" | b"mp41" | b"mp42" | b"avc1" | b"M4V " => "video/mp4",
            _ => return None,
        },
        _ if head.starts_with(b"\x1a\x45\xdf\xa3") => "video/webm",
        _ if [&b"ID3"[..], b"\xff\xfb", b"\xff\xf3", b"\xff\xf2"].iter().any(|b| head.starts_with(b)) => "audio/mpeg",
        _ if head.starts_with(b"OggS") => "audio/ogg",
        _ if head.starts_with(b"%PDF-") => "application/pdf",
        _ => return None,
    })
}

/// What a client says of the type of a file: `text/plain`, when it has the form of one. What `curl` says of all that it sends is none.
pub fn said(text: &str) -> Option<String> {
    let said = text.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    let token =
        |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b));
    let fine = said.len() <= 127 && said.split_once('/').is_some_and(|(kind, sub)| token(kind) && token(sub));
    (fine && said != "application/x-www-form-urlencoded").then_some(said)
}

/// The type of a file: what its first bytes are, and else what the client says, as long as nothing is shown because of that.
fn kind(head: &[u8], said: Option<&str>) -> String {
    match (found(head), said.and_then(self::said)) {
        (Some(kind), _) => kind.into(),
        (None, Some(said)) if !SHOWN.contains(&said.as_str()) && said != "text/html" => said,
        _ => "application/octet-stream".into(),
    }
}

/// `50 MB`
pub fn size(bytes: u64) -> String {
    let (count, unit) = match bytes {
        1_000_000.. => (bytes as f64 / 1e6, "MB"),
        1_000.. => (bytes as f64 / 1e3, "KB"),
        _ => (bytes as f64, "bytes"),
    };
    format!("{} {unit}", (count * 10.0).round() / 10.0)
}

/// The word for the log. Whoever has an address from `file.upload` or `file.download` is a program, and sends no token.
fn over(asked: &HashMap<String, String>, browser: &Browser) -> &'static str {
    via(if asked.contains_key("key") { AskedHow::Http } else { browser.how })
}

impl App {
    /// A file has to fit on its own before it can be sent with a message.
    pub(crate) fn upload_limit(&self) -> u64 {
        self.max_upload.min(store::MAX_LOOSE_BYTES)
    }
}

/// `POST /<workspace>/api/v1/files?name=plan.pdf`: the bytes are the body. With `?key=…` it is an address of `file.upload`: who sends it
/// and what they say of the file is known then, and what the request says of either does not count.
pub async fn upload(
    At(app): At,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Query(asked): Query<HashMap<String, String>>,
    uri: Uri,
    headers: HeaderMap,
    mut body: Body,
) -> Result<Response, Fail> {
    let (address, browser) = (auth::address(&app, &headers, peer.ip()), Browser::of(&app, &headers));
    let over = over(&asked, &browser);
    let request = |user| Request::for_app("file.upload", over, Some(&app)).by(user, None);
    let taken = match asked.get("key") {
        Some(key) => match within(request(None), Claim::of(&app, key)).await {
            Err(e) => Err(e),
            Ok(claim) => {
                let cx = Cx { asks: claim.asks.clone(), address, browser };
                let request = request(cx.asks.caller.as_ref().map(|user| user.id));
                let file = within(request, take(&app, &cx, Some(claim), &asked, &headers, &mut body)).await;
                file.map(|file| (file, HeaderMap::new()))
            }
        },
        None => match within(request(None), auth::identify(&app, Some(&app), &headers, address)).await {
            Err(e) => Err(e),
            Ok(asks) => {
                let cx = Cx { asks, address, browser };
                let request = request(cx.asks.caller.as_ref().map(|user| user.id));
                let file = within(request, take(&app, &cx, None, &asked, &headers, &mut body)).await;
                auth::touch(&app, Some(&app), &cx).await;
                file.map(|file| (file, cx.browser.headers()))
            }
        },
    };
    match taken {
        Ok((file, more)) => Ok(([(header::CACHE_CONTROL, "no-store")], more, Json(file)).into_response()),
        Err(e) => {
            // The answer goes out at once. A client that is still sending when the connection closes would not see it.
            let most = app.times.body;
            tokio::spawn(timeout(most, async move {
                let mut wasted = 0;
                while let Ok(Some(data)) = frame(&mut body).await
                    && wasted < MAX_WASTE
                {
                    wasted += data.len();
                }
            }));
            Err(auth::with_way_in(e, &app, &headers, uri.path()).into())
        }
    }
}

/// Whoever came with a key that does not work hears that, and slows down after many of them.
fn nobody(app: &App, browser: &Browser, from: Address, e: ApiError) -> ApiError {
    match browser.key() {
        Some(kind) if e.code == ErrorCode::Unauthorized => auth::wrong_key(app, kind, from, e),
        _ => e,
    }
}

async fn take(
    app: &App,
    cx: &Cx,
    claim: Option<Claim>,
    asked: &HashMap<String, String>,
    headers: &HeaderMap,
    body: &mut Body,
) -> Result<File, ApiError> {
    // In the order of an operation: contract.md, section 1, "Errors".
    if cx.asks.caller.is_none() {
        cx.account().map_err(|e| nobody(app, &cx.browser, cx.address, e))?;
    }
    if app.limits {
        app.buckets.check(cx, Limit::Uploads)?;
    }
    let caller = cx.caller()?;
    app.used(caller);
    if caller.may < May::Write {
        return Err(caller.token_may_not());
    }
    let me = caller.id;
    let place = if app.limits { Some(app.files.coming.enter(me, limits::UPLOADS)?) } else { None };
    let header = |name| headers.get(name).and_then(|v: &HeaderValue| v.to_str().ok());
    let kind = header(header::CONTENT_TYPE).unwrap_or_default();
    // Not every `multipart/`: a browser says `multipart/related` of a web page that was saved as one file.
    if said(kind).as_deref() == Some("multipart/form-data") {
        let text = "Send the bytes of the file as the body, not as a form: curl --data-binary @plan.pdf";
        return Err(invalid(text));
    }
    let Coming { name, said, shown } = match &claim {
        Some(claim) => claim.coming.clone(),
        None => {
            let name = asked.get("name");
            let name = name.ok_or_else(|| invalid("Say what the file is called: ?name=plan.pdf.").at("name"))?;
            let side = |name: &str| asked.get(name)?.parse::<u16>().ok().filter(|side| *side > 0);
            Coming { name: text::file_name(name), said: said(kind), shown: side("width").zip(side("height")) }
        }
    };
    let limit = app.upload_limit();
    let too_big = || too_big(&name, limit);
    if header(header::CONTENT_LENGTH).and_then(|v| v.parse().ok()).is_some_and(|length: u64| length > limit) {
        return Err(too_big());
    }

    let mut part = app.files.begin().await?;
    // A large file takes its time on a slow line: it is between two pieces that nobody waits for long.
    loop {
        let next = tokio::select! {
            next = log::apart(timeout(app.times.body, frame(body))) => next.unwrap_or_else(|_| Err(broke_off()))?,
            () = app.closed() => return Err(auth::no_workspace()),
        };
        let Some(data) = next else { break };
        if part.size + data.len() as u64 > limit {
            return Err(too_big());
        }
        part = part.push(&data).await?;
    }
    if part.size == 0 {
        return Err(empty());
    }
    let app = app.clone();
    // From here on it does not matter whether the client is still there.
    let to_the_end = auth::to_the_end(async move {
        let _place = place;
        let mut claim = claim;
        let file = keep(&app, me, part, name, said.as_deref(), shown).await?;
        if let Some(claim) = &mut claim {
            claim.used_up();
        }
        Ok(file)
    });
    to_the_end.await
}

fn too_big(name: &str, limit: u64) -> ApiError {
    ApiError::new(ErrorCode::TooLarge, format!("{name} is too big. The limit is {}.", size(limit)))
}

fn empty() -> ApiError {
    invalid("This file is empty.")
}

/// All of it has come in. `said`: its type, as the client has it.
async fn keep(
    app: &App,
    me: i64,
    part: Part,
    name: String,
    said: Option<&str>,
    shown: Option<(u16, u16)>,
) -> Result<File, ApiError> {
    let (kind, size) = (kind(&part.head, said), part.size);
    let shown = shown.filter(|_| kind.starts_with("image/"));
    let (part, sha256) = part.end().await?;
    let file = NewFile { name, kind, size, sha256, shown };
    app.files.keep(app, part, me, file, app.clock.now()).await
}

/// The same for a file that is in memory already: one that came with a call, or that somebody in the made-up team has.
pub async fn add(
    app: &App,
    me: i64,
    name: &str,
    bytes: &[u8],
    said: Option<&str>,
    shown: Option<(u16, u16)>,
) -> Result<File, ApiError> {
    let name = text::file_name(name);
    if bytes.is_empty() {
        return Err(empty());
    }
    let limit = app.upload_limit();
    if bytes.len() as u64 > limit {
        return Err(too_big(&name, limit));
    }
    // Inline uploads are already in the detached task. They share the remote transfer limit with streamed uploads.
    let _place = if app.limits && app.files.remote.is_some() {
        Some(app.files.coming.enter(me, limits::UPLOADS)?)
    } else {
        None
    };
    let part = app.files.begin().await?.push(bytes).await?;
    keep(app, me, part, name, said, shown).await
}

/// `GET /<workspace>/files/{id}/{name}`: any name gives the file. With `?key=…` it is an address of `file.download`.
pub async fn download(
    At(app): At,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    id: Id,
    Query(asked): Query<HashMap<String, String>>,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Response, Fail> {
    let (browser, address) = (Browser::of(&app, &headers), auth::address(&app, &headers, peer.ip()));
    let request = Request::for_app("file.download", over(&asked, &browser), Some(&app));
    within(request, give(app, id, asked, uri, headers, (browser, address))).await
}

async fn give(
    app: App,
    id: Id,
    asked: HashMap<String, String>,
    uri: Uri,
    headers: HeaderMap,
    (browser, address): (Browser, Address),
) -> Result<Response, Fail> {
    let id = id.ok().and_then(|path| path.get("id")?.parse().ok());
    let me = match asked.get("key") {
        // No file has this number.
        Some(key) => addresses::downloads(&app, key, id.unwrap_or_default()).await?.caller()?.id,
        None => {
            // Not whether it comes from our own pages: on plain HTTP a browser does not say that of an image, and this changes nothing.
            let asks = auth::who(&app, Some(&app), &headers).await?;
            let caller = asks.caller().map_err(|e| nobody(&app, &browser, address, e));
            let caller = caller.map_err(|e| auth::with_way_in(e, &app, &headers, uri.path()))?;
            app.used(caller);
            auth::use_token(&app, caller, caller.used_at).await;
            caller.id
        }
    };
    let id = id.ok_or_else(gone)?;
    let (file, sha256) = find(&app, me, id).await?;

    let tag = format!("\"{sha256}\"");
    let has = |given: &HeaderValue| {
        let given = given.to_str().unwrap_or_default();
        given.trim() == "*" || given.split(',').any(|one| one.trim().trim_start_matches("W/") == tag)
    };
    if headers.get_all(header::IF_NONE_MATCH).iter().any(has) {
        let mut res = StatusCode::NOT_MODIFIED.into_response();
        describe(res.headers_mut(), &file, &tag);
        return Ok(res);
    }

    // With `If-Range` a client goes on with what it has, when that is of this file.
    let goes_on = headers.get(header::IF_RANGE).is_none_or(|has| has.as_bytes() == tag.as_bytes());
    let part = match headers.get(header::RANGE).filter(|_| goes_on) {
        Some(asked) => range(asked.to_str().unwrap_or_default(), file.size),
        None => Range::Whole,
    };
    let (status, start, count) = match part {
        Range::Whole => (StatusCode::OK, 0, file.size),
        Range::Part { start, count } => (StatusCode::PARTIAL_CONTENT, start, count),
        Range::Bad => {
            let mut res = Fail::from(invalid("This file has no such part.")).into_response();
            *res.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            put(res.headers_mut(), header::CONTENT_RANGE, &format!("bytes */{}", file.size));
            return Ok(res);
        }
    };
    let place = match app.limits {
        true => Some(tokio::select! {
            place = log::apart(app.files.going.wait(me, limits::DOWNLOADS, app.times.body)) => place?,
            () = app.closed() => return Err(auth::no_workspace().into()),
        }),
        false => None,
    };
    let body = app.files.read(id, &sha256, start, count, place).await.map_err(|e| app.files.not_read(id, e))?;
    let mut res = (status, body).into_response();
    describe(res.headers_mut(), &file, &tag);
    put(res.headers_mut(), header::CONTENT_LENGTH, &count.to_string());
    if status == StatusCode::PARTIAL_CONTENT {
        let range = format!("bytes {start}-{}/{}", start + count - 1, file.size);
        put(res.headers_mut(), header::CONTENT_RANGE, &range);
    }
    Ok(res)
}

fn put(headers: &mut HeaderMap, name: HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        headers.insert(name, value);
    }
}

/// What a browser is told about a file. Whatever is in it, it never runs as a page of moot.
fn describe(headers: &mut HeaderMap, file: &File, tag: &str) {
    let shown = SHOWN.contains(&file.r#type.as_str());
    let plain = |c: char| if c.is_ascii() && !matches!(c, '"' | '\\') { c } else { '_' };
    let (way, name) = (if shown { "inline" } else { "attachment" }, file.name.chars().map(plain).collect::<String>());
    let name = format!("{way}; filename=\"{name}\"; filename*=UTF-8''{}", text::percent_encoded(&file.name));
    let policy = "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox";
    for (header, value) in [
        (header::CONTENT_TYPE, if shown { &file.r#type } else { "application/octet-stream" }),
        (header::CONTENT_DISPOSITION, &name),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CONTENT_SECURITY_POLICY, policy),
        (HeaderName::from_static("cross-origin-resource-policy"), "same-origin"),
        // The browser asks each time, so whoever leaves the channel has no more access.
        (header::CACHE_CONTROL, "private, no-cache"),
        (header::ETAG, tag),
        (header::ACCEPT_RANGES, "bytes"),
    ] {
        put(headers, header, value);
    }
}

#[derive(Debug, PartialEq)]
enum Range {
    Whole,
    Part { start: u64, count: u64 },
    Bad,
}

/// `bytes=0-499`, `bytes=500-` or `bytes=-500`: the last 500. In another unit it asks for nothing that moot knows, so it gets all of it.
fn range(asked: &str, size: u64) -> Range {
    // More than one part: the whole file is a right answer too.
    if asked.contains(',') {
        return Range::Whole;
    }
    let number = |text: &str| if text.bytes().all(|b| b.is_ascii_digit()) { text.parse::<u64>().ok() } else { None };
    let Some(part) = asked.trim().strip_prefix("bytes=") else { return Range::Whole };
    let Some((from, to)) = part.split_once('-') else { return Range::Bad };
    let (start, end) = match (number(from), number(to)) {
        (Some(start), Some(last)) if start <= last => (start, size.min(last.saturating_add(1))),
        (Some(start), None) if to.is_empty() => (start, size),
        (None, Some(count)) if from.is_empty() => (size.saturating_sub(count), size),
        _ => return Range::Bad,
    };
    if start < end { Range::Part { start, count: end - start } } else { Range::Bad }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_up_counts_only_bytes_that_were_there() {
        let folder = tempfile::tempdir().unwrap();
        let tmp = folder.path().join("tmp");
        fs::create_dir(&tmp).unwrap();
        let unfinished = tmp.join(auth::secret().unwrap());
        fs::write(&unfinished, b"unfinished").unwrap();
        fs::write(tmp.join("mine"), b"leave this").unwrap();
        let (_, mut totals) = old_bytes(folder.path(), i64::MAX, false).unwrap();
        remove_file(&unfinished, &mut totals).unwrap();
        assert_eq!(totals, (1, 10));
        assert!(tmp.join("mine").is_file());
    }

    #[test]
    fn remote_clean_up_only_looks_in_tmp() {
        let folder = tempfile::tempdir().unwrap();
        let digest = "a".repeat(64);
        fs::create_dir(folder.path().join("aa")).unwrap();
        fs::create_dir(folder.path().join("tmp")).unwrap();
        fs::write(folder.path().join("aa").join(&digest), b"local").unwrap();
        fs::write(folder.path().join("tmp").join(auth::secret().unwrap()), b"unfinished").unwrap();
        assert_eq!(old_bytes(folder.path(), i64::MAX, true).unwrap(), (vec![], (1, 10)));
        assert_eq!(old_bytes(folder.path(), i64::MAX, false).unwrap(), (vec![digest], (0, 0)));
    }

    async fn workspace(server: &crate::Server) -> (App, i64) {
        let store = Store::in_memory(store::Kind::Workspace, crate::Clock::default()).unwrap();
        let app = server.app(1, "team", store);
        let me = app
            .store
            .write(|tx, _| {
                store::set_place(tx, 1, "team")?;
                let user = store::NewUser { account: None, handle: "ada", name: "Ada", role: moot_api::Role::Member };
                store::add_user(tx, &user, Time(0))
            })
            .await
            .unwrap();
        (app, me)
    }

    #[tokio::test]
    async fn rejected_uploads_in_memory_leave_only_shared_bytes() {
        let server = crate::Server::demo(crate::Settings::default()).unwrap();
        let (app, me) = workspace(&server).await;
        // Stand in for a full allowance without allocating the gigabyte.
        let mut part = app.files.begin().await.unwrap().push(b"keep").await.unwrap();
        part.size = 1_000_000_000;
        keep(&app, me, part, "first".into(), None, None).await.unwrap();
        for bytes in [b"keep", b"drop"] {
            let error = add(&app, me, "next", bytes, None, None).await.unwrap_err();
            assert_eq!(error.code, ErrorCode::TooLarge);
        }
        let memory = app.files.memory();
        assert_eq!(memory.len(), 1);
        assert_eq!(memory.values().next().unwrap(), "keep");
    }

    #[tokio::test]
    async fn a_disconnected_remote_upload_holds_its_place_against_inline_uploads() {
        use std::time::Duration;

        use crate::uploads::Uploads;
        use crate::{Server, Settings};
        use moot_api::{Role, UploadFile};

        let data = tempfile::tempdir().unwrap();
        let server = Server::open_with_uploads(data.path(), Settings::default(), Uploads::in_memory()).await.unwrap();
        let (app, me) = workspace(&server).await;
        let caller = auth::Caller::new(me, app.id, Role::Member, auth::Key::Token(1), May::Write, None);
        let asks = auth::Asks { account: None, caller: Some(caller) };
        let cx = Cx { asks, address: Address::here(), browser: Browser::default() };
        let _busy: Vec<_> =
            (1..limits::UPLOADS).map(|_| app.files.coming.enter(me, limits::UPLOADS).unwrap()).collect();

        // Block publication. Drop the request once its entire body has been consumed in one poll.
        let turn = app.files.turn.lock().await;
        let (sent, received) = tokio::sync::oneshot::channel();
        let mut body = Body::from_stream(futures_util::stream::once(async move {
            sent.send(()).unwrap();
            Ok::<_, io::Error>(Bytes::from_static(b"x"))
        }));
        let asked = HashMap::from([("name".to_string(), "x".to_string())]);
        let headers = HeaderMap::new();
        tokio::select! {
            result = take(&app, &cx, None, &asked, &headers, &mut body) => panic!("not blocked: {result:?}"),
            done = received => done.unwrap(),
        }
        let input =
            UploadFile { name: "y".into(), content: Some("eQ==".into()), r#type: None, width: None, height: None };
        let wait = Duration::from_secs(5);
        let inline = timeout(wait, crate::ops::file::upload(&app, &cx, input)).await.unwrap();
        assert_eq!(inline.unwrap_err().code, ErrorCode::RateLimited);
        drop(turn);
        let _free = app.files.coming.wait(me, limits::UPLOADS, wait).await.unwrap();
        assert_eq!(app.store.read(store::all_named).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_broken_remote_download_keeps_its_place_and_reports_the_error() {
        let places = Arc::new(tokio::sync::Semaphore::new(1));
        let error = io::Error::new(io::ErrorKind::ConnectionReset, "private address");
        let stream = futures_util::stream::iter([Ok(Bytes::from_static(b"one")), Err(error)]);
        let mut pieces = Pieces {
            workspace: 1,
            id: 2,
            request: None,
            left: 6,
            next: Reading::Remote(Body::from_stream(stream).into_data_stream()),
            _place: Some(places.clone().try_acquire_owned().unwrap()),
        };
        let first = std::future::poll_fn(|cx| Pin::new(&mut pieces).poll_frame(cx)).await.unwrap().unwrap();
        assert_eq!(first.into_data().unwrap(), "one");
        assert_eq!(places.available_permits(), 0);
        let error = std::future::poll_fn(|cx| Pin::new(&mut pieces).poll_frame(cx)).await.unwrap().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);
        assert!(error.get_ref().is_none());
        assert!(pieces.is_end_stream());
        drop(pieces);
        assert_eq!(places.available_permits(), 1);
    }

    #[test]
    fn the_first_bytes_say_what_it_is() {
        for (head, said, is) in [
            (&b"\x89PNG\r\n\x1a\nIHDR"[..], Some("text/html"), "image/png"),
            (b"\xff\xd8\xff\xe0", None, "image/jpeg"),
            (b"GIF87a", None, "image/gif"),
            (b"GIF89a=1;/*<script", Some("text/javascript"), "image/gif"),
            (b"RIFF\0\0\0\0WEBP", None, "image/webp"),
            (b"RIFF\0\0\0\0WAVE", None, "audio/wav"),
            (b"RIFF\0\0\0\0AVI ", Some("video/avi"), "video/avi"),
            (b"\0\0\0\x1cftypavif", None, "image/avif"),
            (b"\0\0\0\x1cftypqt  ", None, "video/quicktime"),
            (b"\0\0\0\x1cftypM4A ", None, "audio/mp4"),
            (b"\0\0\0\x1cftypisom", None, "video/mp4"),
            (b"\0\0\0\x1cftypM4V ", None, "video/mp4"),
            (b"\0\0\0\x1cftypheic", Some("image/heic"), "image/heic"),
            (b"\0\0\0\x1cftypheic", Some("video/mp4"), "application/octet-stream"),
            (b"\x1a\x45\xdf\xa3", None, "video/webm"),
            (b"ID3\x04", None, "audio/mpeg"),
            (b"\xff\xfb\x90", None, "audio/mpeg"),
            (b"OggS", None, "audio/ogg"),
            (b"%PDF-1.7", Some("text/plain"), "application/pdf"),
            (b"<html>", Some("image/png"), "application/octet-stream"),
            (b"<html>", Some("Text/HTML; charset=utf-8"), "application/octet-stream"),
            (b"<svg>", Some("image/svg+xml"), "image/svg+xml"),
            (b"hi", Some("Text/Plain; charset=utf-8"), "text/plain"),
            (b"hi", None, "application/octet-stream"),
            (b"hi", Some("text"), "application/octet-stream"),
            (b"hi", Some("text/"), "application/octet-stream"),
            (b"hi", Some("a/b/c"), "application/octet-stream"),
            (b"hi", Some("te xt/plain"), "application/octet-stream"),
            (b"hi", Some("application/x-www-form-urlencoded"), "application/octet-stream"),
            (b"hi", Some(&format!("a/{}", "b".repeat(126))), "application/octet-stream"),
            (b"", None, "application/octet-stream"),
        ] {
            assert_eq!(kind(head, said), is, "{head:?}, {said:?}");
        }
    }

    #[test]
    fn a_part_of_a_file() {
        let part = |start, count| Range::Part { start, count };
        for (asked, is) in [
            ("bytes=0-0", part(0, 1)),
            ("bytes=2-4", part(2, 3)),
            ("bytes=2-", part(2, 8)),
            ("bytes=2-99", part(2, 8)),
            ("bytes=0-18446744073709551615", part(0, 10)),
            ("bytes=-3", part(7, 3)),
            ("bytes=-99", part(0, 10)),
            ("bytes=0-1,4-5", Range::Whole),
            ("bytes=10-", Range::Bad),
            ("bytes=-0", Range::Bad),
            ("bytes=4-2", Range::Bad),
            ("bytes=-", Range::Bad),
            ("bytes=+1-2", Range::Bad),
            ("bytes=a-b", Range::Bad),
            ("bytes=99999999999999999999-", Range::Bad),
            ("bytes=2", Range::Bad),
            ("lines=1-2", Range::Whole),
            ("", Range::Whole),
        ] {
            assert_eq!(range(asked, 10), is, "{asked}");
        }
    }

    #[test]
    fn a_size_in_words() {
        for (bytes, words) in [
            (50_000_000, "50 MB"),
            (1_000_000, "1 MB"),
            (1 << 20, "1 MB"),
            (2_560_000, "2.6 MB"),
            (1_500, "1.5 KB"),
            (9, "9 bytes"),
        ] {
            assert_eq!(size(bytes), words);
        }
    }

    /// The disk cannot be filled in a test. The sentence is that of a full database.
    #[test]
    fn a_full_disk_says_so() {
        let failed = |kind: io::ErrorKind| store::Error::from(io::Error::from(kind)).answer();
        let e = failed(io::ErrorKind::StorageFull);
        assert_eq!((e.code, e.message.contains("disk is full")), (ErrorCode::Unavailable, true));
        assert_eq!(failed(io::ErrorKind::PermissionDenied).code, ErrorCode::Internal);
    }
}
