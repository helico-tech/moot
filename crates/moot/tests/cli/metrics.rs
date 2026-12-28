//! A fresh process for the process counters.

use super::*;

pub(super) fn address() -> String {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string()
}

#[tokio::test]
async fn a_taken_metrics_port_ends_the_start() {
    let home = tempfile::tempdir().unwrap();
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = port.local_addr().unwrap().to_string();
    let data = home.path().join("data");
    let mut serve = moot(home.path());
    let out = must_end(serve.args(["serve", "--addr", "127.0.0.1:0", "--metrics", &addr, "--data"]).arg(&data));
    assert_eq!(out.status.code(), Some(1));
    let log = text(out.stderr);
    assert!(log.contains("reason=port") && !log.contains("server.ready"), "{log}");
    assert!(said_at_last(&log).starts_with(&format!("Cannot listen for metrics on {addr}:")), "{log}");
    // Without the setting there is no second listener, and the chat gives the normal web page.
    let chat = Server::start_ready(home.path(), &["--data", data.to_str().unwrap()], &[]);
    let page = reqwest::get(format!("http://{}/metrics", chat.addr)).await.unwrap();
    assert!(page.text().await.unwrap().contains("<title>moot</title>"));
    assert!(chat.end("-TERM").await.0.success());
}

#[tokio::test]
async fn a_projects_metrics_port_must_be_free_on_localhost() {
    let home = tempfile::tempdir().unwrap();
    let project = Project::with_moot(home.path(), "shop");
    let held = TcpListener::bind("[::1]:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let config = format!("addr = \"127.0.0.1:{}\"\nmetrics = \"127.0.0.1:{port}\"\n", project.port());
    project.write("config.toml", &config);
    let (code, _, why) = project.run(&["start"]);
    assert_eq!(code, Some(1));
    assert!(why.contains(&format!("Another program has port {port}.")), "{why}");
    drop(held);
    project.start_with(&[("MOOT_METRICS", "ignored")]);
    let answer = reqwest::get(format!("http://127.0.0.1:{port}/metrics")).await.unwrap();
    assert!(answer.text().await.unwrap().contains("moot_requests_total"));
    assert_eq!(project.run(&["stop"]).0, Some(0));
}

#[tokio::test]
async fn the_metrics_page_after_four_requests() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let addr = address();
    let args = ["--data", data.to_str().unwrap(), "--demo", "--metrics", &addr, "--log", "error"];
    let chat = Server::start_ready(home.path(), &args, &[]);
    for (op, body, status) in [
        ("server.info", json!({}), 200),
        ("server.info", json!({}), 200),
        ("auth.demo", json!({"handle":"mia"}), 200),
        ("account.show", json!({}), 401),
    ] {
        let response = post(&chat, op, "", body.to_string()).await;
        assert_eq!(response.status(), status);
        response.bytes().await.unwrap();
    }
    let scrape = async || {
        let answer = reqwest::get(format!("http://{addr}/metrics")).await.unwrap();
        assert_eq!(answer.status(), 200);
        assert_eq!(answer.headers()["content-type"], "text/plain; version=0.0.4; charset=utf-8");
        answer.text().await.unwrap()
    };
    // A scrape is not itself a request in the numbers. The time it took, the machine and the
    // number of transactions used to make the demo can vary. Every other character is fixed.
    let expected = include_str!("metrics.txt").replace("VERSION", moot_server::VERSION);
    let expected = if cfg!(target_os = "linux") {
        expected
    } else {
        expected
            .split_inclusive('\n')
            .filter(|line| {
                !line.contains("process_resident_memory_bytes") && !line.contains("process_cpu_seconds_total")
            })
            .collect()
    };
    for _ in 0..2 {
        let page = scrape().await;
        let mut lines = page.split_inclusive('\n');
        for want in expected.split_inclusive('\n') {
            let line = lines.next().unwrap();
            if let Some(key) = want.strip_suffix(" *\n") {
                let (name, value) = line.strip_suffix('\n').unwrap().split_once(' ').unwrap();
                assert_eq!(name, key);
                let n = value.parse::<f64>().unwrap();
                assert!(n.is_finite() && n >= 0.0, "{line}");
                if key.starts_with("moot_db_wait_seconds_count") || key.starts_with("process_") && !key.contains("cpu")
                {
                    assert!(n > 0.0, "{line}");
                }
            } else {
                assert_eq!(line, want);
            }
        }
        assert_eq!(lines.next(), None);
    }
    // Keep an HTTP connection open, without depending on the client's idle pool.
    let mut keep = TcpStream::connect(&chat.addr).unwrap();
    keep.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    keep.write_all(b"GET /metrics HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
    let mut web = BufReader::new(keep);
    let mut line = String::new();
    web.read_line(&mut line).unwrap();
    assert!(line.starts_with("HTTP/1.1 200"), "{line}");
    let headers: Vec<_> = web.by_ref().lines().map(Result::unwrap).take_while(|line| !line.is_empty()).collect();
    assert!(headers.iter().any(|line| line.to_lowercase().starts_with("content-type: text/html")), "{headers:?}");
    let page = scrape().await;
    assert!(page.contains("\nmoot_connections 1\n"), "{page}");
    drop(web);
    assert!(chat.end("-TERM").await.0.success());
    assert!(TcpStream::connect(&addr).is_err());
}
