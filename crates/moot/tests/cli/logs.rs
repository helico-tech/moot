//! `moot logs`, docs/design/log.md, section 2.

use super::*;

const TEXT: &str = "2026-03-12 14:30:00.001Z WARN  push.failed      A push did not go out. workspace=1 reason=timeout";
const JSON: &str = r#"{"time":"2026-03-12T14:30:00.001Z","level":"warn","event":"push.failed","message":"A push did not go out.","workspace":1,"reason":"timeout"}"#;

#[test]
fn filters_before_taking_the_last_lines() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    for line in [TEXT, JSON] {
        let earlier = line.replace("2026-03-12", "2026-03-11");
        let info = line.replace("WARN", "INFO").replace("warn", "info");
        let other = line.replace("workspace=1", "workspace=10").replace("\"workspace\":1", "\"workspace\":10");
        let bad = "not a line: push.failed workspace=1\n{\"time\":\"broken\n2026-02-30 14:30:00.001Z WARN  push.failed workspace=1";
        let all = format!("{earlier}\n{info}\n{line}\n{other}\n{bad}");
        fs::write(home.join("another.log"), &all).unwrap();
        for file in ["another.log", "-"] {
            let read = |args: &[&str]| run_with(home, &[["logs", "--file", file].as_slice(), args].concat(), &all);
            let fits = |args: &[&str], want: &str| {
                assert_eq!(read(args), (Some(0), format!("{want}\n"), String::new()), "{file} {args:?}");
            };
            fits(&[], &all);
            fits(&["--level", "warn"], &format!("{earlier}\n{line}\n{other}"));
            fits(&["--since", "2026-03-12"], &format!("{info}\n{line}\n{other}"));
            fits(&["push.failed", "workspace=1", "reason=timeout", "-n", "1"], line);
            fits(&["--since", "1773325800001", "--level", "warn", "workspace=1"], line);
            for args in [["--level", "error"], ["--since", "1773325800002"], ["push.failed", "unknown"]] {
                assert_eq!(read(&args), (Some(0), String::new(), "No line fits.\n".into()));
            }
        }
    }
}

#[test]
fn counted_lines_and_a_number() {
    let home = tempfile::tempdir().unwrap();
    let text = format!("{TEXT} count=4 since=\"2026-03-10 14:30:00.000Z\"");
    let json = JSON.replace('}', r#", "count":4, "since":"2026-03-10T14:30:00.000Z"}"#);
    let counted = format!("{text}\n{json}\n");
    let pipe =
        |args: &[&str], input| run_with(home.path(), &[["logs", "--file", "-"].as_slice(), args].concat(), input);
    assert_eq!(pipe(&["--since", "2026-03-11"], &counted).1, counted);
    // The clock moved back before the count was written.
    let back = counted.replace("2026-03-12", "2026-03-08");
    assert_eq!(pipe(&["--since", "2026-03-09"], &back).1, back);
    let failed = "2026-03-12 14:30:00.001Z ERROR http.failed      Failed. This is a bug. request=7k2m9xqd\n";
    assert_eq!(pipe(&["7k2m9xqd", "--level", "warn"], failed).1, failed);
    let now = moot_server::log::Own::moment(Clock::default().now()).to_string();
    let fresh = failed.replace("2026-03-12 14:30:00.001Z", &now);
    assert_eq!(pipe(&["--since", "2h"], &fresh).1, fresh);
    for args in [["--level", "trace"], ["--since", "soon"], ["-n", "all"]] {
        assert_eq!(pipe(&args, "").0, Some(2));
    }
}

#[test]
fn files_of_a_project_and_of_a_server() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let shop = Project::with_moot(home, "shop");
    for n in 1..=4 {
        shop.write(&format!("moot.log.{n}"), &format!("older {n}\n"));
    }
    shop.write("moot.log", "now\n");
    shop.says(&["logs"], "older 4\nolder 3\nolder 2\nolder 1\nnow");
    shop.says(&["logs", "-n", "2"], "older 1\nnow");
    let config = home.join(".config/moot");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("config.toml"), "log_file = \"~/host\"\n").unwrap();
    fs::write(home.join("host.2"), "before\n").unwrap();
    fs::write(home.join("host"), "now\n").unwrap();
    assert_eq!(run(home, &["logs"]), (Some(0), "before\nnow\n".into(), String::new()));
    shop.says(&["logs", "--file", home.join("host").to_str().unwrap()], "before\nnow");
    fs::write(home.join("host"), "one\n".repeat(200)).unwrap();
    assert_eq!(run(home, &["logs"]).1, "one\n".repeat(200));
}

#[test]
fn safe_in_a_terminal_and_help_when_there_is_no_file() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (code, out, hint) = run_in(moot(home).arg("logs"), &[("MOOT_TEST_ETC", "no-config")]);
    let page = run(home, &["logs", "--help"]).1;
    assert_eq!((code, out), (Some(0), String::new()));
    assert!(!hint.is_empty() && page.contains(hint.trim()), "{hint}\n{page}");
    for place in ["brew --prefix", "journalctl", "docker compose", "kubectl logs", "--previous", "--file -"] {
        assert!(page.contains(place), "{page}");
    }
    let unsafe_text = "\x1b[2Jnew\r\u{202e}end\n";
    let escaped = "\\u{1b}[2Jnew\\u{d}\\u{202e}end\n";
    fs::write(home.join("other"), unsafe_text).unwrap();
    assert_eq!(run(home, &["logs", "--file", "other"]).1, escaped);
    assert_eq!(run_with(home, &["logs", "--file", "-"], unsafe_text).1, escaped);
}

#[test]
fn follow_never_reads_a_link_or_waits_for_a_pipe() {
    let home = tempfile::tempdir().unwrap();
    let shop = Project::with_moot(home.path(), "shop");
    let log = shop.file("moot.log");
    let elsewhere = home.path().join("elsewhere");
    fs::write(&elsewhere, "not the log\n").unwrap();
    for link in [true, false] {
        shop.write("moot.log", "ready\n");
        let mut follow = shop.moot(&["logs", "-f"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut first = String::new();
        BufReader::new(follow.stdout.as_mut().unwrap()).read_line(&mut first).unwrap();
        assert_eq!(first, "ready\n");
        fs::remove_file(&log).unwrap();
        if link {
            std::os::unix::fs::symlink(&elsewhere, &log).unwrap();
        } else {
            assert!(Command::new("mkfifo").arg(&log).status().unwrap().success());
        }
        let start = Instant::now();
        while follow.try_wait().unwrap().is_none() && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(20));
        }
        let _ = follow.kill();
        let out = follow.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        fs::remove_file(&log).unwrap();
    }
}

#[test]
fn follow_over_a_turn_and_a_restart() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let log = home.join("file");
    fs::write(&log, format!("old\n{TEXT}\n")).unwrap();
    let mut follow = moot(home)
        .args(["logs", "-f", "--file", "file", "--level", "warn", "-n", "1"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (send, lines) = mpsc::channel();
    let output = follow.stdout.take().unwrap();
    thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            if send.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    let next = || lines.recv_timeout(Duration::from_secs(5));
    let first = next();
    let mut old = File::options().append(true).open(&log).unwrap();
    writeln!(old, "{JSON}").unwrap();
    fs::rename(&log, home.join("file.1")).unwrap();
    fs::write(&log, format!("other\n{TEXT}\n")).unwrap();
    let last = next();
    let new = next();
    let mut restarted = File::options().append(true).open(&log).unwrap();
    write!(restarted, "{{").unwrap();
    thread::sleep(Duration::from_millis(300));
    writeln!(restarted, "{}", &JSON[1..]).unwrap();
    let again = next();
    // If someone removes the active file, file.1 still belongs to the previous run.
    fs::remove_file(&log).unwrap();
    fs::write(&log, format!("{JSON}\n")).unwrap();
    let replaced = next();
    follow.kill().unwrap();
    follow.wait().unwrap();
    assert_eq!([first, last, new, again, replaced].map(Result::unwrap), [TEXT, JSON, TEXT, JSON, JSON]);
}
