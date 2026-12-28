//! Files on this computer: what a command sends to moot, and what it saves. contract.md, section 1, "On the command line". The bytes go
//! to an address that `file.upload` or `file.download` gives, so no token goes with them.

use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Bytes, HttpBody};
use hyper::body::{Frame, SizeHint};
use moot_api::{ErrorCode, Op};
use moot_server::unseen;
use reqwest::header::CONTENT_TYPE;
use reqwest::{Body, Response, Url};
use serde_json::{Map, Value};
use tokio::task::yield_now;
use tokio::time::{Instant, sleep_until, timeout};

use crate::args;
use crate::cli::{Client, Failure};

/// How much of a file goes out at once.
const PIECE: usize = 64 * 1024;
/// The longest name that a file gets here, in bytes. File systems take 255.
const NAME: usize = 200;

/// The types by the ending of a name. The first bytes of a file come before what is said, so this is for those that have none.
const TYPES: &[(&str, &str)] = &[
    ("avif", "image/avif"),
    ("csv", "text/csv"),
    ("css", "text/css"),
    ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    ("epub", "application/epub+zip"),
    ("gif", "image/gif"),
    ("gz", "application/gzip"),
    ("heic", "image/heic"),
    ("ics", "text/calendar"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("js", "text/javascript"),
    ("json", "application/json"),
    ("log", "text/plain"),
    ("m4a", "audio/mp4"),
    ("md", "text/markdown"),
    ("mov", "video/quicktime"),
    ("mp3", "audio/mpeg"),
    ("mp4", "video/mp4"),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("ogg", "audio/ogg"),
    ("pdf", "application/pdf"),
    ("png", "image/png"),
    ("pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
    ("svg", "image/svg+xml"),
    ("tar", "application/x-tar"),
    ("toml", "application/toml"),
    ("txt", "text/plain"),
    ("wav", "audio/wav"),
    ("webm", "video/webm"),
    ("webp", "image/webp"),
    ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
    ("xml", "application/xml"),
    ("yaml", "application/yaml"),
    ("yml", "application/yaml"),
    ("zip", "application/zip"),
];

fn type_of(path: &str) -> Option<&'static str> {
    let ending = Path::new(path).extension()?.to_str()?.to_lowercase();
    TYPES.iter().find(|(known, _)| *known == ending).map(|(_, kind)| *kind)
}

/// How long it waits when nothing moves. There is no clock on the whole of a file.
fn stall() -> Duration {
    // Only a debug build lets a test choose.
    #[cfg(debug_assertions)]
    if let Some(most) = std::env::var("MOOT_TEST_STALL").ok().and_then(|most| most.parse().ok()) {
        return Duration::from_millis(most);
    }
    Duration::from_secs(30)
}

fn wrong(text: impl Into<String>) -> Failure {
    Failure::here(ErrorCode::Invalid, text)
}

/// A file that is about to be sent.
struct Here {
    path: String,
    file: fs::File,
    size: u64,
}

impl Here {
    fn open(path: &str) -> Result<Self, Failure> {
        let cannot = |e: io::Error| match e.kind() {
            ErrorKind::NotFound => wrong(format!("Cannot read {path}: there is no such file.")),
            _ => wrong(format!("Cannot read {path}: {e}")),
        };
        // Before it is opened: a named pipe would wait for somebody to write.
        let about = fs::metadata(path).map_err(cannot)?;
        if about.is_dir() {
            return Err(wrong(format!("{path} is a folder. Send a file.")));
        }
        if !about.is_file() {
            return Err(wrong(format!("{path} is not a file.")));
        }
        Ok(Self { path: path.into(), file: fs::File::open(path).map_err(cannot)?, size: about.len() })
    }
}

/// Puts an id in the place of each path in a field that takes an upload, and uploads what is there. First it looks whether it can read every
/// one of them. Gives all ids of such a field when a path was among them, for whoever has to try again.
pub async fn send_paths(client: &Client, op: &Op, input: &mut Value) -> Result<Vec<i64>, Failure> {
    let mut all = Vec::new();
    let fields = args::uploads(&op.input_schema());
    for (field, value) in input.as_object_mut().into_iter().flatten().filter(|(field, _)| fields.contains(field)) {
        let of_one = match value {
            Value::Array(many) => many.iter_mut().collect(),
            one => vec![one],
        };
        for one in of_one {
            let file = one.as_str().map(Here::open).transpose().map_err(|e| e.at(field))?;
            all.push((one, file));
        }
    }
    let has_path = all.iter().any(|(_, file)| file.is_some());
    let mut ids = Vec::new();
    for (one, file) in all {
        if let Some(file) = file {
            *one = send(client, file, Map::new()).await?["id"].take();
        }
        ids.extend(one.as_i64());
    }
    Ok(if has_path { ids } else { Vec::new() })
}

/// `moot file upload plan.pdf`: the answer is that of the operation, once the file is there.
pub async fn upload(client: &Client, input: Value) -> Result<Value, Failure> {
    let Value::Object(mut input) = input else { return Err(wrong("Say which file.")) };
    let path = input.remove("name");
    let file = Here::open(path.as_ref().and_then(Value::as_str).unwrap_or_default()).map_err(|e| e.at("name"))?;
    let file = send(client, file, input).await?;
    Ok(serde_json::json!({"file": file, "upload_url": null, "expires_at": null}))
}

/// Asks for an address, and sends the bytes there. `more`: what somebody said of the file.
async fn send(
    client: &Client,
    Here { path, file, size }: Here,
    mut more: Map<String, Value>,
) -> Result<Value, Failure> {
    let name = Path::new(&path).file_name().and_then(|name| name.to_str()).unwrap_or(&path);
    more.insert("name".into(), name.into());
    if let Some(kind) = type_of(name) {
        more.entry("type").or_insert(kind.into());
    }
    let made = client.call("file.upload", &Value::Object(more)).await?;
    let to = client.behind_the_same(&made["upload_url"])?;
    let moved = Arc::new(Mutex::new(Moved { at: Instant::now(), left: size }));
    let body = Body::wrap(Pieces { file, moved: Arc::clone(&moved), looked: false });
    let request = client.without_a_clock()?.post(to).header(CONTENT_TYPE, "application/octet-stream").body(body);
    let mut sent = pin!(async { client.read(request.send().await.map_err(|e| client.away(&e))?).await });
    loop {
        let until = seen(&moved).ends(size);
        tokio::select! {
            answer = &mut sent => return answer,
            () = sleep_until(until) => {
                if seen(&moved).ends(size) <= Instant::now() {
                    return Err(stuck(client));
                }
            }
        }
    }
}

fn stuck(client: &Client) -> Failure {
    let text =
        format!("The line to moot at {} stopped: nothing moved for {} seconds.", client.address.url, stall().as_secs());
    Failure::here(ErrorCode::Unavailable, text)
}

/// When something of a file last went out, and how much of it is left.
struct Moved {
    at: Instant,
    left: u64,
}

impl Moved {
    /// When it has been still for too long. The system takes the last pieces before they are on the line, up to a few MB of them, and says
    /// nothing of how far it is. So the wait for the answer is longer after a large file: 2.5 minutes at most.
    fn ends(&self, size: u64) -> Instant {
        const MB: u64 = 1_000_000;
        let more = if self.left == 0 { size.min(4 * MB) as f64 / MB as f64 } else { 0.0 };
        self.at + stall().mul_f64(1.0 + more)
    }
}

fn seen(moved: &Mutex<Moved>) -> MutexGuard<'_, Moved> {
    moved.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A file on its way out, as long as it was when it was opened. It is asked for the next piece once there is room on the line.
struct Pieces {
    file: fs::File,
    moved: Arc<Mutex<Moved>>,
    /// Whether the line was looked at since the last piece.
    looked: bool,
}

impl HttpBody for Pieces {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<io::Result<Frame<Bytes>>>> {
        let left = seen(&self.moved).left;
        if left == 0 {
            return Poll::Ready(None);
        }
        // A line that takes everything would never be read before the end of the file. A server that refuses it has said so by then, and
        // closed the line. After this the runtime looks at what came in, and wakes us.
        self.looked = !self.looked;
        if self.looked && pin!(yield_now()).poll(cx).is_pending() {
            return Poll::Pending;
        }
        let mut piece = vec![0; left.min(PIECE as u64) as usize];
        // Nothing else runs in this program that would have to wait for the disk.
        let read = self.file.read(&mut piece).and_then(|size| match size {
            0 => Err(io::Error::new(ErrorKind::UnexpectedEof, "the file got shorter meanwhile")),
            size => Ok(size),
        });
        Poll::Ready(Some(read.map(|size| {
            piece.truncate(size);
            *seen(&self.moved) = Moved { at: Instant::now(), left: left - size as u64 };
            Frame::data(piece.into())
        })))
    }

    fn is_end_stream(&self) -> bool {
        seen(&self.moved).left == 0
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(seen(&self.moved).left)
    }
}

/// `moot file download 12 plan.pdf`: the answer of the operation, and where the file is now. `None`: it was printed.
pub async fn download(client: &Client, op: &Op, input: Value, path: Option<&str>) -> Result<Option<Value>, Failure> {
    if path.is_none() && input["inline"] == true {
        return client.call(op.id, &input).await.map(Some);
    }
    let folder = path.filter(|path| *path != "-" && Path::new(path).is_dir());
    // Before anything is asked: a file that is there stays, also when it is a link that leads nowhere.
    if let Some(path) = path.filter(|path| *path != "-" && folder.is_none())
        && fs::symlink_metadata(path).is_ok()
    {
        return Err(taken(path));
    }
    let mut output = client.call(op.id, &input).await?;
    let from = client.behind_the_same(&output["download_url"])?;
    if path == Some("-") {
        let print = |piece: &[u8]| io::stdout().write_all(piece);
        let printed = save(client, from, print).await;
        let _ = io::stdout().flush();
        return printed.map(|()| None);
    }
    let own = own_name(output["file"]["name"].as_str().unwrap_or_default());
    let to = match (path, folder) {
        (_, Some(folder)) => Path::new(folder).join(&own),
        (Some(path), None) => path.into(),
        (None, None) => own.clone().into(),
    };
    let shown = to.display().to_string();
    let file = fs::File::options().write(true).create_new(true).open(&to).map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists if path.is_none() => {
            let id = &input["file_id"];
            let text = format!("There is already a {own} here. Say where to save it: moot download {id} <path>");
            Failure::here(ErrorCode::Conflict, text)
        }
        ErrorKind::AlreadyExists => taken(&shown),
        ErrorKind::NotFound => wrong(format!("Cannot save {shown}: there is no such folder.")),
        _ => wrong(format!("Cannot save {shown}: {e}")),
    })?;
    let mut half = Half { file, path: Some(to) };
    let written = save(client, from, |piece| half.file.write_all(piece));
    tokio::select! {
        written = written => written?,
        _ = tokio::signal::ctrl_c() => return Err(Failure::here(ErrorCode::Internal, "Stopped. Nothing was saved.")),
    }
    half.path = None;
    output["path"] = shown.into();
    Ok(Some(output))
}

/// Nobody looks at the name before it is there: `CLAUDE.md` and `GNUmakefile` do something in the folder of a project.
pub fn say_where(id: &Value) -> Failure {
    let text = format!(
        "Say where to save it, and under which name: moot download {id} <folder>/<name>. Its own name was given by somebody \
         else, and a program could run a file with that name, or obey it."
    );
    Failure::here(ErrorCode::Invalid, text).at("path")
}

fn taken(path: &str) -> Failure {
    let text = format!("There is already a {path}, and moot never writes over a file. Say another path.");
    Failure::here(ErrorCode::Conflict, text)
}

/// A file that is not all there yet. Dropped, it goes.
struct Half {
    file: fs::File,
    path: Option<PathBuf>,
}

impl Drop for Half {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            let _ = fs::remove_file(path);
        }
    }
}

/// The bytes at this address, one piece after the other.
async fn save(client: &Client, from: Url, mut write: impl FnMut(&[u8]) -> io::Result<()>) -> Result<(), Failure> {
    let asked = client.without_a_clock()?.get(from).send();
    let mut answer: Response =
        timeout(stall(), asked).await.map_err(|_| stuck(client))?.map_err(|e| client.away(&e))?;
    if answer.status() != 200 {
        return client.read(answer).await.map(drop);
    }
    while let Some(piece) =
        timeout(stall(), answer.chunk()).await.map_err(|_| stuck(client))?.map_err(|e| client.away(&e))?
    {
        match write(&piece) {
            // Whoever reads has enough: `moot download 12 - | head`.
            Err(e) if e.kind() == ErrorKind::BrokenPipe => return Ok(()),
            done => done.map_err(|e| Failure::here(ErrorCode::Internal, format!("Cannot save the file: {e}")))?,
        }
    }
    Ok(())
}

/// What a file is called here. Somebody else gave it the name: so it is never a path, never hidden, and nothing in it does something to a
/// terminal or to the order of the letters. A sign that nobody sees would hide the dot in front of it, and some disks pass over it.
fn own_name(given: &str) -> String {
    let last = given.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = last.chars().filter(|c| !c.is_control() && !unseen(*c)).collect();
    let name = name.trim_start_matches(|c: char| c == '.' || c.is_whitespace()).trim_end();
    if name.is_empty() {
        return "file".into();
    }
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    let ending = if ending.len() <= 20 && !ending.is_empty() { format!(".{ending}") } else { String::new() };
    let start = &name[..name.len() - ending.len()];
    let most = start.floor_char_boundary(NAME - ending.len());
    format!("{}{ending}", &start[..most])
}

#[cfg(test)]
mod tests {
    use std::future::poll_fn;

    use super::*;

    #[test]
    fn a_name_of_others_stays_in_the_folder() {
        let long = format!("{}.pdf", "é".repeat(200));
        let cut = format!("{}.pdf", "é".repeat(98));
        for (given, name) in [
            ("plan.pdf", "plan.pdf"),
            ("Frame plan (2).pdf", "Frame plan (2).pdf"),
            ("漬物.txt", "漬物.txt"),
            ("../x", "x"),
            ("../../etc/passwd", "passwd"),
            ("C:\\Windows\\x.exe", "x.exe"),
            (".zshrc", "zshrc"),
            (". .zshrc", "zshrc"),
            ("..", "file"),
            ("...", "file"),
            ("", "file"),
            ("a/", "file"),
            (" \t", "file"),
            ("a\0b\u{1b}[2J.txt", "ab[2J.txt"),
            ("\u{202e}gnp.exe", "gnp.exe"),
            ("\u{202e}.zshrc", "zshrc"),
            ("\u{200c}.zshrc", "zshrc"),
            ("\u{200d}.git", "git"),
            (".\u{ad}\u{e0001}.\u{3164}env", "env"),
            ("12", "12"),
            ("x.", "x."),
            (long.as_str(), cut.as_str()),
        ] {
            assert_eq!(own_name(given), name, "{given:?}");
            assert!(own_name(given).len() <= NAME);
        }
    }

    /// What a server says while a file goes to it is seen before the next piece goes, also when the line takes all of them at once.
    #[tokio::test]
    async fn the_line_is_looked_at_between_two_pieces() {
        let whole = 10 * PIECE as u64;
        let file = tempfile::tempfile().unwrap();
        file.set_len(whole).unwrap();
        let moved = Arc::new(Mutex::new(Moved { at: Instant::now(), left: whole }));
        let mut body = pin!(Pieces { file, moved: Arc::clone(&moved), looked: false });
        let (mut server, line) = std::os::unix::net::UnixStream::pair().unwrap();
        server.write_all(b"HTTP/1.1 413").unwrap();
        line.set_nonblocking(true).unwrap();
        let line = tokio::net::UnixStream::from_std(line).unwrap();
        tokio::select! {
            biased;
            seen = line.readable() => seen.unwrap(),
            () = async { while poll_fn(|cx| body.as_mut().poll_frame(cx)).await.is_some() {} } => {}
        }
        let left = seen(&moved).left;
        assert!(left >= whole - PIECE as u64, "{left} of {whole} left");
    }

    #[test]
    fn the_ending_says_the_type() {
        for (path, kind) in [
            ("plans/plan.PDF", Some("application/pdf")),
            ("notes.md", Some("text/markdown")),
            ("a.tar.gz", Some("application/gzip")),
            ("Makefile", None),
            (".zshrc", None),
            ("a.xyz", None),
        ] {
            assert_eq!(type_of(path), kind, "{path}");
        }
    }
}
