use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::channel;

use serde_json::Value as Json;

use super::request::inside;
use super::table::EVENTS;
use super::*;

/// What a log wrote.
#[derive(Clone, Default)]
struct Page(Arc<Mutex<Vec<u8>>>);

impl Write for Page {
    fn write(&mut self, some: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(some);
        Ok(some.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Page {
    fn lines(&self) -> Vec<String> {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap().lines().map(str::to_string).collect()
    }
}

const MINUTE: Duration = Duration::from_secs(60);

fn open(levels: &str, json: bool, minute: Duration) -> (Arc<Log>, Page) {
    let page = Page::default();
    let settings = Settings { levels: Levels::read(levels).unwrap(), json, ..Settings::default() };
    let form = Form { colour: false, journal: false, minute };
    (Log::new(settings, form, Output::new(Box::new(page.clone()), None, false)).unwrap(), page)
}

#[test]
fn log_files_keep_whole_lines_from_eight_threads() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("moot.log");
    let form = Form { colour: false, journal: false, minute: MINUTE };
    let output = Output::new(Box::new(io::sink()), Some(LogFile { path: path.clone(), size: 25_000 }), false);
    let settings = Settings { json: true, levels: Levels::read("debug").unwrap(), ..Settings::default() };
    let log = Log::new(settings, form, output).unwrap();
    thread::scope(|scope| {
        for worker in 0..8 {
            let log = &log;
            scope.spawn(move || {
                for n in 0..100 {
                    event::stream::closed { reason: "done", seconds: 1, sent: worker * 100 + n }.to(log);
                }
            });
        }
    });
    log.flush(MINUTE);
    let mut last = [None; 8];
    for suffix in [".4", ".3", ".2", ".1", ""] {
        let file = home.path().join(format!("moot.log{suffix}"));
        let text = std::fs::read_to_string(file).unwrap();
        assert!(text.len() <= 5_000 && text.ends_with('\n'));
        for line in text.lines() {
            let row = serde_json::from_str::<Json>(line).unwrap();
            let n = row["sent"].as_u64().unwrap() as usize;
            let previous = last[n / 100].replace(n);
            assert!(previous.is_none_or(|p| p + 1 == n));
        }
    }
    for n in last.into_iter().flatten() {
        assert_eq!(n % 100, 99);
    }
    assert!(!home.path().join("moot.log.5").exists());
}

#[test]
fn a_log_that_goes_away_and_comes_back() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("moot.log");
    let (log, stderr) = open("info", true, MINUTE);
    let mut out = Output::new(Box::new(stderr.clone()), Some(LogFile { path: path.clone(), size: 50_000 }), false);
    let now = SystemTime::now();
    out.check(&log, now);
    out.put(&log, "before\n");
    std::fs::remove_file(&path).unwrap();
    out.check(&log, now);
    out.put(&log, "after\n");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "after\n");
    // A folder in its place fails even when the test runs as root.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    out.check(&log, now);
    assert!(log.not_written.load(Relaxed));
    for n in 0..205 {
        out.put(&log, &format!("{n}\n"));
    }
    out.check(&log, now);
    assert_eq!(stderr.lines().len(), 206);
    std::fs::remove_dir(&path).unwrap();
    out.check(&log, now);
    assert!(!log.not_written.load(Relaxed));
    assert_eq!(log.problems()[0].event, "server.log_away");
    out.put(&log, "back\n");
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    let note: Json = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(note["event"], "server.log_away");
    assert_eq!(note["since"], Stamp(now, false).to_string());
    for n in 5..205 {
        assert_eq!(lines.next().unwrap(), n.to_string());
    }
    assert_eq!(lines.collect::<Vec<_>>(), ["back"]);
}

fn of(workspace: i64, user: i64) -> Request {
    Request::new("message.search", "web", Some(workspace)).by(Some(user), None)
}

fn slow(ms: f64) -> event::http::slow {
    event::http::slow { ms, db_ms: Some(212.0), waited_ms: Some(0.0), held_by: None }
}

fn failed(cause: &'static str) -> event::http::failed {
    event::http::failed { ms: Some(3.07), db_ms: Some(1.0), waited_ms: Some(0.0), held_by: None, cause: cause.into() }
}

/// Runs one of the tests here that are ignored, in a process of its own: what it wrote to stderr.
fn alone(name: &str) -> String {
    let mut test = Command::new(std::env::current_exe().unwrap());
    let (_, module) = module_path!().split_once("::").unwrap();
    test.args(["--exact", &format!("{module}::{name}"), "--ignored", "--nocapture"]);
    let done = test.env_remove("JOURNAL_STREAM").output().unwrap();
    let said = String::from_utf8(done.stderr).unwrap();
    assert!(done.status.success(), "{said}{}", String::from_utf8_lossy(&done.stdout));
    said
}

#[test]
fn a_line_in_both_forms() {
    let write = |json| {
        let (log, page) = open("debug", json, MINUTE);
        inside(of(1, 4), || {
            failed("no such column").to(&log);
            // What it says itself counts, and not that of the request.
            let (webhook, seq, cause) = (3, Some(812), None);
            let (reason, status, tries, again_seconds) = ("status", Some(502), 1, 5);
            event::hook::failed { workspace: 2, webhook, seq, reason, status, cause, tries, again_seconds }.to(&log);
            // Below `warn` nobody hears who it was.
            event::http::refused { code: "invalid", field: Some("text") }.to(&log);
        });
        // Never a person beside an address.
        let ip = "2001:db8::1".parse::<IpAddr>().unwrap();
        inside(of(1, 4), || event::auth::guessing { ip, tries: 20 }.to(&log));
        log.flush(MINUTE);
        page.lines()
    };
    let text = write(false);
    let without_time: Vec<_> = text.iter().map(|line| line.split_at(25).1).collect();
    assert_eq!(
        without_time,
        [
            "ERROR http.failed      Failed. This is a bug. ms=3.1 db_ms=1.0 waited_ms=0.0 cause=\"no such column\" op=message.search workspace=1 via=web \
             user=4",
            "WARN  hook.failed      A webhook did not arrive. moot goes on trying. workspace=2 webhook=3 seq=812 reason=status \
             status=502 tries=1 again_seconds=5 op=message.search via=web user=4",
            "DEBUG http.refused     Refused. code=invalid field=text op=message.search workspace=1 via=web",
            "WARN  auth.guessing    Many wrong keys come from one address. Often a script with an old one. ip=2001:db8::1 \
             tries=20 op=message.search workspace=1 via=web",
        ]
    );
    assert!(text.iter().all(|line| line.as_bytes()[10] == b' ' && &line[23..25] == "Z "), "{text:?}");

    let json: Vec<Json> = write(true).iter().map(|line| serde_json::from_str(line).unwrap()).collect();
    let mut first = json[0].clone();
    let time = first["time"].take();
    assert!(time.as_str().unwrap().contains('T') && time.as_str().unwrap().len() == 24, "{time}");
    let is = serde_json::json!({
        "time": null, "level": "error", "event": "http.failed", "message": "Failed. This is a bug.", "ms": 3.1, "db_ms": 1.0,
        "waited_ms": 0.0,        "cause": "no such column", "op": "message.search", "workspace": 1, "via": "web", "user": 4
    });
    assert_eq!(first, is);
    assert_eq!((&json[1]["workspace"], &json[1]["cause"]), (&2.into(), &Json::Null));
}

#[test]
fn every_kind_of_field() {
    let own = |text: &str| Value::from(Own::folder(Path::new(text)));
    let all = [
        (Value::from(-7), "-7", "-7"),
        (0.04.into(), "0.0", "0.0"),
        (f64::NAN.into(), "0.0", "0.0"),
        (f64::INFINITY.into(), "0.0", "0.0"),
        ("word".into(), "word", r#""word""#),
        ("".into(), r#""""#, r#""""#),
        ("a word".into(), r#""a word""#, r#""a word""#),
        // It would look like two fields.
        ("a=b".into(), r#""a=b""#, r#""a=b""#),
        (own(r#"/a "b" \c"#), r#""/a \"b\" \\c""#, r#""/a \"b\" \\c""#),
        (own("/a\r\n2026-12-27"), r#""/a\u000d\u000a2026-12-27""#, r#""/a\u000d\u000a2026-12-27""#),
        (own("/\u{1b}[2J\u{9b}\u{7f}"), r#""/\u001b[2J\u009b\u007f""#, r#""/\u001b[2J\u009b\u007f""#),
        (own("/\u{202e}\u{2028}é😀"), r#""/\u202e\u2028\u00e9\ud83d\ude00""#, r#""/\u202e\u2028\u00e9\ud83d\ude00""#),
        (Host::of("evil\n<b>.example:80").into(), "evilb.example:80", r#""evilb.example:80""#),
        (Cause::from("no row").into(), r#""no row""#, r#""no row""#),
        (IpAddr::from([127, 0, 0, 1]).into(), "127.0.0.1", r#""127.0.0.1""#),
        (Some(3).into(), "3", "3"),
    ];
    for (value, text, json) in all {
        let shown = |json| {
            let mut line = String::new();
            put(&mut line, json, "field", &value);
            line
        };
        assert_eq!(shown(false), format!(" field={text}"));
        assert_eq!(shown(true), format!(r#","field":{json}"#));
        serde_json::from_str::<Json>(&format!("{{\"a\":1{}}}", shown(true))).unwrap();
    }
    for (who, text) in [
        (Who::User(4), " user=4"),
        (Who::Account(9), " account=9"),
        (Who::Token(5), " token=5"),
        (Who::Webhook(6), " webhook=6"),
        (Who::Ip([10, 0, 0, 1].into()), " ip=10.0.0.1"),
    ] {
        let mut line = String::new();
        put(&mut line, false, "who", &who.into());
        assert_eq!(line, text);
    }
    let mut none = String::new();
    put(&mut none, false, "field", &None::<i64>.into());
    assert_eq!(none, "");
    // 10,000 letters, also of those that take the most room.
    for letter in ["a", "é", "😀"] {
        let mut line = String::new();
        put(&mut line, true, "field", &own(&format!("/{}", letter.repeat(10_000))));
        let read: Json = serde_json::from_str(&format!("{{{}}}", &line[1..])).unwrap();
        let shown = read["field"].as_str().unwrap();
        assert!(shown.ends_with(&format!("{letter}...")) && shown.chars().count() == LONGEST + 3, "{}", shown.len());
    }
}

#[test]
fn levels() {
    let names = |levels: &str| {
        let (log, page) = open(levels, false, MINUTE);
        event::server::panic { at: Own::place("a", 1), said: None }.to(&log);
        event::push::failed { workspace: 1, service: None, reason: "timeout", status: None, cause: None }.to(&log);
        event::server::stopping { reason: "signal" }.to(&log);
        event::push::skipped { reason: "looking" }.to(&log);
        event::http::refused { code: "invalid", field: None }.to(&log);
        log.flush(MINUTE);
        let kept: Vec<_> = log.problems().iter().map(|one| one.event).collect();
        assert_eq!(kept.len(), 2, "a problem is kept whatever the level is: {kept:?}");
        page.lines().iter().map(|line| line.split_whitespace().nth(3).unwrap().to_string()).collect::<Vec<_>>()
    };
    assert_eq!(names("error"), ["server.panic"]);
    assert_eq!(names("warn"), ["server.panic", "push.failed"]);
    assert_eq!(names("info"), ["server.panic", "push.failed", "server.stopping"]);
    assert_eq!(names("info,push=debug"), ["server.panic", "push.failed", "server.stopping", "push.skipped"]);
    assert_eq!(names("error,http=debug"), ["server.panic", "http.refused"]);
    assert_eq!(names("debug").len(), 5);
}

#[test]
fn colour_and_the_journal() {
    let line = |colour, journal, json| {
        let page = Page::default();
        let settings = Settings { json, ..Settings::default() };
        let form = Form { colour, journal, minute: MINUTE };
        let log = Log::new(settings, form, Output::new(Box::new(page.clone()), None, false)).unwrap();
        event::server::lines_lost { lines: 2 }.to(&log);
        log.flush(MINUTE);
        page.lines().concat()
    };
    assert!(line(true, false, false).contains(" \u{1b}[33mWARN \u{1b}[0m server.lines_lost "));
    // The journal has the time, and takes the sign off.
    assert!(line(false, true, false).starts_with("<4>WARN  server.lines_lost "));
    assert!(line(false, true, true).starts_with(r#"<4>{"time":""#));
    assert_eq!(Level::ALL.map(Level::number), [3, 4, 6, 7]);
}

#[test]
fn the_same_again_is_counted() {
    let (log, page) = open("info", false, Duration::from_millis(600));
    for n in 0..500 {
        inside(of(2, n), || slow(1000.0 + n as f64).to(&log));
    }
    thread::sleep(Duration::from_millis(900));
    let lines = page.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].ends_with(" op=message.search workspace=2 via=web user=0"), "{lines:?}");
    // With the numbers of the last one, the place that all of them share, and nobody's name.
    let (before, since) = lines[1].split_once(" since=").unwrap();
    assert!(
        before.ends_with(" ms=1499.0 db_ms=212.0 waited_ms=0.0 op=message.search workspace=2 count=499"),
        "{lines:?}"
    );
    assert!(since.starts_with("\"20") && since.ends_with("Z\"") && !lines[1].contains("user"), "{lines:?}");
    // What came after it waits ten times as long, or for the end.
    inside(of(2, 4), || slow(1.0).to(&log));
    thread::sleep(Duration::from_millis(900));
    assert_eq!(page.lines().len(), 2);
    log.flush(MINUTE);
    assert!(page.lines()[2].contains(" count=1 since="), "{:?}", page.lines());
    let problems = log.problems();
    assert_eq!((problems.len(), problems[0].count), (1, 501));
    assert!(problems[0].fields.contains("ms=1.0"), "{problems:?}");
}

#[test]
fn a_count_of_app_failures_names_no_page_or_request() {
    let (log, page) = open("info", false, MINUTE);
    for (number, page) in [(1, "/"), (2, "/c/:channel"), (3, "/server/people")] {
        event::app::failed {
            kind: "answer",
            page,
            error: "SyntaxError",
            at: Some(Own::asset("/assets/index-example1.js", 1, 2)),
            version: "this",
            answer_request: Some(Number::of(number)),
        }
        .to(&log);
    }
    log.flush(MINUTE);
    let lines = page.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains(" page=/ ") && lines[0].contains(" answer_request="));
    assert!(lines[1].contains(" kind=answer ") && lines[1].contains(" at=/assets/index-example1.js:1:2 "));
    assert!(
        lines[1].contains(" count=2 ") && !lines[1].contains("page=") && !lines[1].contains("request="),
        "{lines:?}"
    );
}

/// Somebody can ask for more lines for a while, and never for fewer than the host did.
#[test]
fn what_the_host_says_of_slow_stays() {
    let of = |ms: Option<u64>| Policy { levels: Levels::default(), slow: ms.map(Duration::from_millis) };
    for (host, wish, then) in [
        (Some(1000), Some(2000), Some(1000)),
        (Some(1000), Some(200), Some(200)),
        (Some(1000), None, Some(1000)),
        (None, Some(200), Some(200)),
    ] {
        assert_eq!(of(host).raised(of(wish)).slow, of(then).slow);
    }
}

/// One that is slow does not hide behind another one, and what is not in the key is not in the line that counts.
#[test]
fn what_says_where_it_was_is_in_the_key() {
    let (log, page) = open("info", false, MINUTE);
    for n in 0..10 {
        inside(of(1 + n % 2, 4), || slow(1.0).to(&log));
        event::stream::cut { reason: "too_many", workspace: 1 + n % 2, user: 4, cause: None }.to(&log);
        let (what, workspace) = ("files", Some(n));
        event::server::not_cleaned { what, workspace, cause: "no row".into() }.to(&log);
    }
    log.flush(MINUTE);
    let lines = page.lines();
    let of = |event: &str| lines.iter().filter(|line| line.contains(event)).collect::<Vec<_>>();
    let slow = of("http.slow");
    assert_eq!(slow.len(), 4, "{lines:?}");
    for workspace in [1, 2] {
        assert!(slow[2..].iter().any(|line| line.contains(&format!(" workspace={workspace} count=4 "))), "{lines:?}");
    }
    let cut = of("stream.cut");
    assert_eq!(cut.len(), 4, "{lines:?}");
    for workspace in [1, 2] {
        assert!(cut[2..].iter().any(|line| line.contains(&format!(" workspace={workspace} count=4 "))), "{lines:?}");
    }
    let cleaned = of("not_cleaned");
    assert!(cleaned.len() == 2 && cleaned[1].contains(" what=files cause=\"no row\" count=9 "), "{lines:?}");
}

#[test]
fn sixty_lines_a_minute() {
    let (log, page) = open("info", false, MINUTE);
    let up = |n| event::server::stopped { ms: 1.0, up_seconds: n };
    // One without a key too.
    (0..100).for_each(|n| up(n).to(&log));
    // And one of which somebody may quote the number.
    (0..100).for_each(|_| failed("no row").to(&log));
    log.flush(MINUTE);
    let lines = page.lines();
    let of = |event: &str| lines.iter().filter(|line| line.contains(event)).collect::<Vec<_>>();
    for event in ["server.stopped", "http.failed"] {
        let lines = of(event);
        assert_eq!(lines.len(), 61, "{event}");
        // It is of many, so it has none of their fields.
        let (_, rest) = lines[60].split_once(". others=40 since=").unwrap();
        assert!(!rest.contains('='), "{}", lines[60]);
    }
    assert_eq!(log.problems()[0].count, 100);

    // But for who did what: else whoever does much hides what is done beside it.
    let (log, page) = open("info", false, MINUTE);
    let done =
        |id| event::action::done { op: "workspace.update", by: Some(id), token: None, on: "workspace", id: None };
    (0..100).for_each(|n| done(n).to(&log));
    log.flush(MINUTE);
    assert_eq!(page.lines().len(), 100);

    // The host asked for each of these.
    let (log, page) = open("debug", false, MINUTE);
    (0..200).for_each(|_| event::push::skipped { reason: "looking" }.to(&log));
    log.flush(MINUTE);
    assert_eq!(page.lines().len(), 200);
}

/// On a server where nothing else happens, what was left out is told by the clock, and not with the next line.
#[test]
fn what_was_left_out_is_told_in_time() {
    let (log, page) = open("info", false, Duration::from_secs(2));
    let until = |lines: usize| {
        let began = Instant::now();
        while page.lines().len() < lines {
            assert!(began.elapsed() < Duration::from_secs(20), "{} lines", page.lines().len());
            thread::sleep(Duration::from_millis(5));
        }
    };
    (0..60).for_each(|_| failed("no row").to(&log));
    until(60);
    // The thread sleeps now.
    thread::sleep(Duration::from_millis(100));
    failed("no row").to(&log);
    until(61);
    assert!(page.lines()[60].contains(". others=1 since="), "{:?}", page.lines()[60]);
}

/// Seen from outside: how much memory this process has.
fn memory() -> u64 {
    let id = std::process::id().to_string();
    let said = Command::new("ps").args(["-o", "rss=", "-p", &id]).output().unwrap().stdout;
    String::from_utf8(said).unwrap().trim().parse::<u64>().unwrap() * 1024
}

/// A stranger who has a new host and a new address each time.
fn flood(log: &Log, between: impl Fn()) {
    const LINES: u32 = 100_000;
    for n in 0..LINES / 2 {
        let host = Host::of(&format!("{n}.example"));
        event::auth::wrong_site { host, origin: Some(Host::of("chat.example.com")) }.to(log);
        let who = Who::Ip(std::net::Ipv4Addr::from(0x0a00_0000 + n).into());
        event::http::limited { limit: "others", who, behind_proxy: None }.to(log);
        if n % (LINES / 100) == 0 {
            between();
        }
    }
}

#[test]
fn a_flood() {
    alone("a_flood_in_a_process_of_its_own");
}

#[test]
#[ignore = "a_flood runs it, alone: it looks at the memory of the process"]
fn a_flood_in_a_process_of_its_own() {
    let (log, page) = open("info", false, MINUTE);
    // What the first of all lines needs is no growth.
    flood(&log, || {});
    log.flush(MINUTE);
    page.0.lock().unwrap().clear();
    let (log, page) = open("info", false, MINUTE);
    let before = memory();
    flood(&log, || failed("disk I/O error").to(&log));
    log.flush(MINUTE);
    let grew = memory().saturating_sub(before);
    let lines = page.lines();
    assert_eq!(lines.iter().filter(|line| line.contains(" http.failed ")).count(), 50);
    let size: usize = lines.iter().map(|line| line.len() + 1).sum();
    assert!(size < 100_000 && grew < 2_000_000, "{size} bytes in the log, {grew} more in memory");
    // Every one of them is told: in a line of its own, or as one of a number.
    let told = |event: &str| -> u64 {
        let lines = lines.iter().filter(|line| line.contains(event));
        lines.map(|line| ["count=", "others="].iter().find_map(|name| after(line, name)).unwrap_or(1)).sum()
    };
    assert_eq!((told(" auth.wrong_site "), told(" http.limited ")), (50_000, 50_000));
}

fn after(line: &str, name: &str) -> Option<u64> {
    line.split_once(name)?.1.split_whitespace().next()?.parse().ok()
}

/// One that takes nothing until somebody lets it.
struct Shut(Page, Receiver<()>);

impl Write for Shut {
    fn write(&mut self, some: &[u8]) -> io::Result<usize> {
        // With nobody there any more it is open.
        let _ = self.1.recv();
        self.0.write(some)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Whoever reads the log is slow, and `debug` has filled the queue: an error gets in all the same, and nobody waited.
#[test]
fn a_full_queue() {
    let (page, (let_go, wait)) = (Page::default(), channel());
    let settings = Settings { levels: Levels::read("debug").unwrap(), ..Settings::default() };
    let form = Form { colour: false, journal: false, minute: MINUTE };
    let log = Log::new(settings, form, Output::new(Box::new(Shut(page.clone(), wait)), None, false)).unwrap();
    let began = Instant::now();
    let more = 20_000;
    (0..more).for_each(|_| event::push::skipped { reason: "looking" }.to(&log));
    flood(&log, || failed("disk I/O error").to(&log));
    assert!(began.elapsed() < Duration::from_secs(20));
    // It gives up on time, also when there is no place for its question.
    let began = Instant::now();
    log.flush(Duration::from_millis(50));
    assert!(began.elapsed() < Duration::from_secs(2));

    drop(let_go);
    log.flush(MINUTE);
    let lines = page.lines();
    let count = |event: &str| lines.iter().filter(|line| line.contains(event)).count();
    assert_eq!(count(" http.failed "), 50);
    let lost: u64 =
        lines.iter().filter(|line| line.contains(" server.lines_lost ")).filter_map(|line| after(line, "lines=")).sum();
    assert_eq!(count(" push.skipped ") as u64 + lost, more, "what did not fit is told");
    assert!(lost > 0);
    assert_eq!(log.lost_total.load(Relaxed), lost);
    assert_eq!(log.lines[Level::Debug as usize].load(Relaxed), more - lost);
    assert_eq!(log.lines.iter().map(|n| n.load(Relaxed)).sum::<u64>(), lines.len() as u64);
}

/// With the hook and the ear of the real one.
#[test]
fn a_panic_and_a_library() {
    let said = alone("a_panic_in_a_process_of_its_own");
    let lines: Vec<_> = said.lines().filter(|line| line.contains(" server.")).collect();
    let line = |event: &str, field: &str| {
        let mut of = lines.iter().filter(|line| line.contains(event) && line.contains(field));
        let line = of.next().unwrap_or_else(|| panic!("no {event} with {field}: {said}"));
        assert!(of.next().is_none(), "{said}");
        line.to_string()
    };
    assert!(line(" server.panic ", " said=").ends_with(" said=\"a word of ours\""));
    let put_together = lines.iter().find(|line| line.contains(" server.panic ") && !line.contains(" said="));
    let put_together = put_together.unwrap_or_else(|| panic!("{said}"));
    assert!(put_together.contains(" at=") && put_together.contains("src/log/tests.rs:"), "{said}");
    assert!(line(" server.library ", " library=").contains(&format!(" library={} line=", module_path!())));
    let builder = Path::new(env!("CARGO_MANIFEST_DIR")).to_str().unwrap();
    assert!(!said.contains("private words") && !said.contains(builder), "{said}");
}

fn a_library_speaks() {
    tracing::warn!(text = "private words", "private words");
    tracing::info!("private words");
}

#[test]
#[ignore = "a_panic_and_a_library runs it, alone: it takes over what a panic does"]
fn a_panic_in_a_process_of_its_own() {
    start(Settings::default(), None).unwrap();
    // A second one changes nothing.
    start(Settings { json: true, ..Settings::default() }, None).unwrap();
    let text = String::from("private words");
    assert!(thread::spawn(|| panic!("a word of ours")).join().is_err());
    assert!(thread::spawn(move || panic!("cannot read {text}")).join().is_err());
    a_library_speaks();
    flush(MINUTE);
}

#[tokio::test]
async fn a_request_goes_along() {
    let (log, page) = open("info", false, MINUTE);
    let (one, two) = (log.clone(), log.clone());
    let three = log.clone();
    let work = async move {
        on_a_thread(move || failed("no row").to(&one)).await.unwrap();
        spawn(async move { failed("another error of SQLite").to(&two) }).await.unwrap();
        // What nobody waits for says itself what it is of, and has the number.
        let behind = Request::behind("pushes", Some(7));
        assert!(behind.is_behind && behind.number().is_some());
        let push = event::push::failed { workspace: 7, service: None, reason: "timeout", status: None, cause: None };
        within(behind, async { push.to(&three) }).await;
        assert!(now().is_some());
    };
    let ((), number) = whole("/mcp", "mcp", async { within(of(7, 1), work).await }).await;
    assert!(now().is_none());
    // One thread for both: the second work is of nobody.
    let after = thread::spawn(|| {
        let runtime = tokio::runtime::Builder::new_current_thread().max_blocking_threads(1).build().unwrap();
        runtime.block_on(async {
            let first = within(of(7, 1), async { on_a_thread(now).await.unwrap() }).await;
            (first.is_some(), on_a_thread(now).await.unwrap().is_some())
        })
    });
    assert_eq!(after.join().unwrap(), (true, false));
    log.flush(MINUTE);
    let lines = page.lines();
    assert!(lines.len() == 3 && lines.iter().all(|line| line.contains(" workspace=7 ")), "{lines:?}");
    assert!(lines.iter().all(|line| line.ends_with(&format!(" request={number}"))), "{lines:?}");
    assert!(lines[1].contains(" via=web user=1 ") && !lines[2].contains(" op="), "{lines:?}");
    let requests: Vec<_> = log.problems().iter().flat_map(|one| one.requests.clone()).collect();
    assert_eq!(requests, [number; 3]);
}

#[test]
fn what_is_a_line() {
    for json in [false, true] {
        let (log, page) = open("debug", json, MINUTE);
        failed("no row").to(&log);
        event::push::skipped { reason: "looking" }.to(&log);
        log.flush(MINUTE);
        assert!(page.lines().iter().all(|line| is_line(line)), "{:?}", page.lines());
    }
    for sentence in [
        "",
        "Cannot listen on 127.0.0.1:80: Permission denied (os error 13)",
        "2026-12-27 is no address",
        "2026-12-27 14:50:46.945Z ERROR at.all: this is a sentence",
        "/srv/moot/config.toml, line 3: \"ur1\" is no setting. Did you mean url?",
    ] {
        assert!(!is_line(sentence), "{sentence}");
    }
}

#[test]
fn a_time_as_people_read_it() {
    let at = |ms: u64| Stamp(UNIX_EPOCH + Duration::from_millis(ms), false).to_string();
    assert_eq!(at(0), "1970-01-01 00:00:00.000Z");
    assert_eq!(at(1_798_383_046_945), "2026-12-27 14:50:46.945Z");
    assert_eq!(at(1_709_164_800_001), "2024-02-29 00:00:00.001Z");
    assert_eq!(Own::moment(moot_api::Time(-1)).to_string(), at(0));
}

/// Names, levels and sentences, both ways.
#[test]
fn the_page_has_each_event() {
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design/log.md");
    let page = std::fs::read_to_string(page).unwrap();
    let mut there = BTreeMap::new();
    for line in page.lines().filter(|line| line.starts_with("| `")) {
        let cells: Vec<_> = line.split(" | ").map(|cell| cell.trim_matches(['|', ' ', '`'])).collect();
        if let [event, level @ ("error" | "warn" | "info" | "debug"), says, _, to_do, ..] = cells[..] {
            assert!(!to_do.is_empty(), "{event} says nothing about what to do");
            assert!(there.insert(event, (level, says)).is_none(), "{event} is there twice");
        }
    }
    let table: BTreeMap<_, _> =
        EVENTS.iter().map(|(event, level, says)| (*event, (level.word(), says.trim()))).collect();
    assert_eq!(table.len(), EVENTS.len());
    for (event, says) in &table {
        assert_eq!(there.get(event), Some(says), "{event} in docs/design/log.md");
        assert!(says.1.ends_with('.') && !says.1.contains(['"', '\\']), "{event}");
    }
    let lost: Vec<_> = there.keys().filter(|event| !table.contains_key(*event)).collect();
    assert!(lost.is_empty(), "docs/design/log.md has events that are not in the table: {lost:?}");
}

/// Of a kind that comes a thousand times somebody finds the last ones by their number, and of a quiet one too.
#[tokio::test]
async fn a_problem_has_its_last_numbers() {
    let (log, page) = open("info", false, MINUTE);
    let mut all = Vec::new();
    for _ in 0..30 {
        let work = async { within(of(1, 4), async { slow(1.0).to(&log) }).await };
        all.push(whole("/", "web", work).await.1);
    }
    log.flush(MINUTE);
    assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), 30);
    assert_eq!(log.problems()[0].requests, &all[10..]);
    // The first has its line. The one that counts is of many.
    let lines = page.lines();
    assert!(lines[0].ends_with(&format!(" request={}", all[0])), "{lines:?}");
    assert!(lines.len() == 2 && !lines[1].contains("request="), "{lines:?}");
    // An address leads to nobody, also not through another line of the same request.
    let work = async { event::auth::guessing { ip: IpAddr::from([10, 0, 0, 1]), tries: 20 }.to(&log) };
    whole("/", "web", async { within(of(1, 4), work).await }).await;
    log.flush(MINUTE);
    assert!(page.lines().iter().any(|line| line.contains(" ip=10.0.0.1 ") && !line.contains("request=")));
}

#[test]
fn a_temporary_log_wish_is_canonical_and_round_trips_the_longest_duration() {
    let change = crate::LogChange::of(&moot_api::SetLog {
        log: Some(" HTTP=DEBUG , push=warn, app=warn ".into()),
        slow: Some("18446744073709551615ms".into()),
        r#for: None,
    })
    .unwrap();
    assert_eq!(change.minutes(), 15);
    let words = change.extra.show(None);
    assert_eq!(words.log, "error,http=debug,push=warn,app=warn");
    assert_eq!(words.slow, "18446744073709551615ms");
    assert_eq!(Policy::wish(&words.log, &words.slow).unwrap(), change.extra);
}

#[test]
fn a_temporary_level_only_adds_to_the_settings() {
    let (log, page) = open("error,http=warn,push=debug", false, MINUTE);
    let clock = crate::Clock::stopped_at(Time(10_000));
    let change = |text, slow| log.control.change(&clock, 7, Policy { levels: Levels::extra(text).unwrap(), slow }, 15);
    let raised = change("push=warn,http=debug", Some(Duration::from_secs(2)));
    assert_eq!(raised.log, "error,http=debug,push=debug");
    assert_eq!(raised.slow, "1s");
    assert_eq!(raised.expires_at, Some(Time(910_000)));
    assert_eq!(raised.by_id, Some(7));
    let request = || event::http::refused { code: "invalid", field: None }.to(&log);
    request();
    clock.advance(MINUTE * 15);
    request();
    assert_eq!(log.effective().levels, Levels::read("error,http=warn,push=debug").unwrap());
    assert!(log.control.current().1.is_none());
    let raised = change("debug", Some(Duration::from_millis(100)));
    assert_eq!((raised.log.as_str(), raised.slow.as_str()), ("debug", "100ms"));
    assert_eq!(log.effective().slow, Some(Duration::from_millis(100)));
    let (restarted, _) = open("error,http=warn,push=debug", false, MINUTE);
    assert_eq!(restarted.effective().levels, Levels::read("error,http=warn,push=debug").unwrap());
    assert_eq!(restarted.effective().slow, Some(Duration::from_secs(1)));
    log.flush(MINUTE);
    assert_eq!(page.lines().len(), 1);
}

#[test]
fn problems_keep_causes_but_not_paths_settings_or_addresses() {
    let (log, _) = open("error", false, MINUTE);
    let folder = Own::folder(Path::new("/private-mark/data"));
    event::server::setting { what: Own::says("settings in {}", std::slice::from_ref(&folder)) }.to(&log);
    event::server::strange_folder { folder }.to(&log);
    event::server::panic { at: Own::place("private-mark/file.rs", 1), said: Some("private-mark") }.to(&log);
    event::auth::wrong_site { host: Host::of("private-mark"), origin: Some(Host::of("private-mark")) }.to(&log);
    let ip = IpAddr::from([192, 0, 2, 1]);
    event::auth::guessing { ip, tries: 22 }.to(&log);
    event::http::limited { limit: "others", who: Who::Ip(ip), behind_proxy: None }.to(&log);
    failed("no such column").to(&log);
    let problems = log.problems().into_iter().map(moot_api::Problem::from).collect::<Vec<_>>();
    assert_eq!(problems.len(), 7);
    assert!(problems[0].line.contains("no such column"));
    let text = serde_json::to_string(&problems).unwrap();
    assert!(!text.contains("private-mark") && !text.contains("192.0.2.1"), "{text}");
}
