//! The scrape port does not share the chat's router or connection budget.

use std::io::ErrorKind;
use std::time::{Duration, Instant};

use moot_server::events::Times;
use moot_server::metrics;
use reqwest::{Client, Method};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use crate::server::{Options, TestServer};

#[tokio::test]
async fn a_wildcard_listener_still_checks_local_requests() {
    // Simulate the wildcard address and remote peer without exposing a port on the network.
    use std::net::SocketAddr;
    struct Wildcard(TcpListener, SocketAddr);
    impl axum::serve::Listener for Wildcard {
        type Io = TcpStream;
        type Addr = SocketAddr;

        async fn accept(&mut self) -> (TcpStream, SocketAddr) {
            (self.0.accept().await.unwrap().0, self.1)
        }

        fn local_addr(&self) -> std::io::Result<SocketAddr> {
            Ok("0.0.0.0:9464".parse().unwrap())
        }
    }
    let chat = TestServer::start().await;
    for (peer, status) in [("127.0.0.1:42", 403), ("[::ffff:127.0.0.1]:42", 403), ("192.0.2.1:42", 200)] {
        let port = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = port.local_addr().unwrap();
        let listener = Wildcard(port, peer.parse().unwrap());
        let task = tokio::spawn(metrics::start(Instant::now()).serve(listener, chat.server.clone()));
        let answer =
            Client::new().get(format!("http://{addr}/metrics")).header("host", "metrics.example").send().await.unwrap();
        assert_eq!(answer.status(), status, "{peer}");
        task.abort();
    }
}

#[tokio::test]
async fn only_get_with_a_local_host_and_room_for_eight() {
    let times = Times { head: Duration::from_millis(500), ..Default::default() };
    let chat = TestServer::with(Options { times, ..Default::default() }).await;
    let port = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = port.local_addr().unwrap();
    let task = tokio::spawn(metrics::start(Instant::now()).serve(port, chat.server.clone()));
    let url = format!("http://{addr}/metrics");
    let http = Client::builder().timeout(Duration::from_secs(3)).build().unwrap();
    for (method, host, status) in [
        (Method::GET, "evil.example", 403),
        (Method::GET, "localhost.evil.example:9464", 403),
        (Method::GET, "evil.example@localhost", 403),
        (Method::GET, "localhost:bad", 403),
        (Method::POST, "localhost", 405),
        (Method::HEAD, "localhost", 405),
        (Method::GET, "LOCALHOST:9464", 200),
        (Method::GET, "[::1]:9464", 200),
        (Method::GET, "127.0.0.1", 200),
    ] {
        let answer = http.request(method, &url).header("host", host).send().await.unwrap();
        assert_eq!(answer.status(), status, "{host}");
        assert_eq!(answer.text().await.unwrap().contains("moot_requests_total"), status == 200);
    }
    for path in ["/", "/metrics/", "/healthz", "/api/v1/server.info"] {
        assert_eq!(http.get(format!("http://{addr}{path}")).send().await.unwrap().status(), 404);
    }
    for host in ["", "Host: localhost\r\nHost: evil.example\r\n"] {
        let mut tcp = TcpStream::connect(addr).await.unwrap();
        tcp.write_all(format!("GET /metrics HTTP/1.1\r\n{host}\r\n").as_bytes()).await.unwrap();
        let mut response = String::new();
        tcp.read_to_string(&mut response).await.unwrap();
        assert!(response.starts_with("HTTP/1.1 4"), "{response}");
    }

    let mut slow = Vec::new();
    for _ in 0..8 {
        let mut tcp = TcpStream::connect(addr).await.unwrap();
        tcp.write_all(b"GET /metrics HTTP/1.1\r\nHost: localhost\r\n").await.unwrap();
        slow.push(tcp);
    }
    let mut ninth = TcpStream::connect(addr).await.unwrap();
    let mut byte = [0];
    let end = timeout(times.head / 2, ninth.read(&mut byte)).await.expect("the ninth got in");
    assert!(matches!(end, Ok(0)) || end.unwrap_err().kind() == ErrorKind::ConnectionReset);
    let ok = http.get(format!("http://{}/healthz", chat.addr)).send().await.unwrap();
    assert_eq!(ok.text().await.unwrap(), "ok");
    for mut tcp in slow {
        let end = timeout(times.head * 4, tcp.read(&mut byte)).await.expect("a slow head was kept");
        assert_eq!(end.unwrap(), 0);
    }
    assert_eq!(http.get(&url).send().await.unwrap().status(), 200);
    chat.stop().await;
    timeout(Duration::from_secs(2), task).await.unwrap().unwrap();
    assert!(TcpStream::connect(addr).await.is_err());
}
