//! `moot watch`: what happens in a workspace, one line of JSON per event, and nothing missing after a break. The rules are
//! those of contract.md, section 5, "What a client must do".

use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Arg, ArgAction, ArgMatches, Command};
use futures_util::StreamExt;
use moot_api::{ErrorCode, Scope, Who};
use moot_server::log::tell;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message, protocol::CloseFrame};

use crate::args::whole_number;
use crate::cli::{self, Client, Failure};
use crate::help;
use crate::show::{self, plain};

/// The server sends something every 15 seconds.
const SILENCE: Duration = Duration::from_secs(35);
/// The longest time between two tries. And a connection that has lived for this long was a good one.
const LONG: Duration = Duration::from_secs(30);

pub fn command() -> Command {
    let mentions = Arg::new("mentions")
        .long("mentions")
        .action(ArgAction::SetTrue)
        .help("Only new messages that are for you: a mention, a direct message, or a thread that you are in");
    let since = Arg::new("since")
        .long("since")
        .value_name("seq")
        .value_parser(|s: &str| whole_number(s).and_then(|seq| if seq < 0 { Err("the least is 0") } else { Ok(seq) }))
        .help("First what came after this event [default: from now on]");
    let command = Command::new("watch").about("Print what happens, as it happens");
    let command = command.arg(mentions).arg(since).arg(cli::as_json());
    let details = "One line of JSON for each event, until you press Ctrl+C. After a break it prints what it missed. To go on where \
                   an earlier run stopped, give the seq of its last line.";
    help::page(command, details, &["moot watch --mentions", "moot watch --since 5120"], true)
}

pub fn run(args: &ArgMatches) -> ExitCode {
    match cli::wait_for(watch(args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => failure.print(args.get_flag("json")),
    }
}

/// Ends when nobody reads what it prints, or with what no further try can change.
async fn watch(args: &ArgMatches) -> Result<(), Failure> {
    let client = Client::new(cli::address(Scope::Workspace, Who::Member, args)?, None)?.signed_in()?;
    let boot = client.call("client.boot", &json!({})).await?;
    let (me, name) = (&boot["me"]["user"], |value: &Value| plain(value.as_str().unwrap_or_default()));
    tell(format_args!("Watching {} as @{}. Ctrl+C stops it.", name(&boot["workspace"]["name"]), name(&me["handle"])));
    let since = args.get_one::<i64>("since").copied();
    let mut watch = Watch {
        client: &client,
        only_for: args.get_flag("mentions").then(|| me["id"].as_i64().unwrap_or_default()),
        seq: since.unwrap_or_else(|| seq(&boot)),
        opened: None,
        lost: false,
        silence: SILENCE,
    };
    let mut tries = 0;
    loop {
        let (why, wait) = match watch.follow().await {
            End::Reset(event) => match client.call("client.boot", &json!({})).await {
                Ok(boot) => {
                    tell("Some of what happened is not there any more. It goes on from now.");
                    // It is no mention. But whoever keeps a place has to know that it is gone.
                    if (watch.only_for.is_none() || since.is_some())
                        && let Some(done) = print(&event)
                    {
                        return done;
                    }
                    watch.seq = seq(&boot);
                    continue;
                }
                // Then the next connection says the same once more.
                Err(e) if e.is_for_now() => (e.message().to_string(), None),
                Err(e) => return Err(e),
            },
            End::Stopped(done) => return done,
            End::Lost(why, wait) => (why, wait),
        };
        if watch.opened.is_some_and(|at| at.elapsed() >= LONG) {
            tries = 0;
        }
        // Once, and not for each try.
        if !watch.lost {
            tell(format_args!("Not connected to {}: {}. Trying again.", client.address.url, plain(&why)));
            watch.lost = true;
        }
        sleep(wait.unwrap_or_else(|| backoff(tries, random()))).await;
        tries += 1;
    }
}

fn seq(boot: &Value) -> i64 {
    boot["seq"].as_i64().unwrap_or_default()
}

/// Why a connection ended.
enum End {
    /// It is over, well or not.
    Stopped(Result<(), Failure>),
    /// The server does not have all that came after the place any more. With the event that says so.
    Reset(Value),
    /// And how long to wait, when that is not up to `backoff`.
    Lost(String, Option<Duration>),
}

struct Watch<'a> {
    client: &'a Client,
    /// With `--mentions`: who I am.
    only_for: Option<i64>,
    /// The last event that was read. What is not above it has been printed.
    seq: i64,
    /// Since when this connection is there.
    opened: Option<Instant>,
    /// Whether somebody was told that there is none.
    lost: bool,
    /// How long the server may say nothing.
    silence: Duration,
}

impl Watch<'_> {
    /// One connection, to its end.
    async fn follow(&mut self) -> End {
        self.opened = None;
        let lost = |why| End::Lost(in_words(&why), None);
        let request = match self.request() {
            Ok(request) => request,
            Err(e) => return End::Stopped(Err(e)),
        };
        let direct = |why| End::Lost(format!("{why} (moot watch does not use a proxy)"), None);
        let mut stream = match timeout(self.silence, connect_async(request)).await {
            Ok(Ok((stream, _))) => stream,
            Ok(Err(e)) => return direct(in_words(&e)),
            Err(_) => return direct("no answer".into()),
        };
        self.opened = Some(Instant::now());
        loop {
            let end = match timeout(self.silence, stream.next()).await {
                Ok(Some(Ok(Message::Text(text)))) => self.heard(&text),
                Ok(Some(Ok(Message::Close(why)))) => Some(self.closed(why)),
                // A ping: the library answers it.
                Ok(Some(Ok(_))) => None,
                Ok(Some(Err(e))) => Some(lost(e)),
                Ok(None) => Some(End::Lost("the connection broke".into(), None)),
                Err(_) => Some(End::Lost("the server went silent".into(), None)),
            };
            if let Some(end) = end {
                return end;
            }
        }
    }

    fn request(&self) -> Result<tungstenite::handshake::client::Request, Failure> {
        let Client { address, token, .. } = self.client;
        let wrong =
            |e: &dyn std::fmt::Display| Failure::here(ErrorCode::Internal, format!("Cannot ask {}: {e}", address.url));
        // `http` becomes `ws`, and `https` becomes `wss`.
        let address = format!("{}/api/v1/events?since={}", address.real().replacen("http", "ws", 1), self.seq);
        let mut request = address.into_client_request().map_err(|e| wrong(&e))?;
        let bearer = format!("Bearer {}", token.as_deref().unwrap_or_default());
        request.headers_mut().insert("authorization", bearer.parse().map_err(|_| wrong(&"the token is broken"))?);
        Ok(request)
    }

    /// One frame. Gives the end when it is that.
    fn heard(&mut self, text: &str) -> Option<End> {
        let Ok(event) = serde_json::from_str::<Value>(text) else {
            return Some(End::Lost("what answers there is not moot".into(), None));
        };
        let seq = event["seq"].as_i64();
        match event["type"].as_str() {
            Some("reset") => return Some(End::Reset(event)),
            Some("ping") => {
                self.seq = self.seq.max(seq.unwrap_or_default());
                if std::mem::take(&mut self.lost) {
                    tell("Connected again.");
                }
                return None;
            }
            _ => {}
        }
        // What has no place is not stored: who types, who is there. And one that is not above ours was here before.
        let seq = seq.filter(|seq| *seq > self.seq)?;
        if self.wants(&event)
            && let Some(done) = print(&event)
        {
            return Some(End::Stopped(done));
        }
        self.seq = seq;
        None
    }

    fn wants(&self, event: &Value) -> bool {
        self.only_for.is_none_or(|me| {
            let whose = event["data"]["message"]["for_user_ids"].as_array();
            event["type"] == "message.created" && whose.is_some_and(|all| all.iter().any(|id| *id == me))
        })
    }

    /// The table in contract.md, section 5, "The stream".
    fn closed(&self, why: Option<CloseFrame>) -> End {
        let Some(CloseFrame { code, reason }) = why else { return End::Lost("the connection broke".into(), None) };
        let out = |why: String| End::Stopped(Err(Failure::here(ErrorCode::Unauthorized, why)));
        match (u16::from(code), reason.as_str()) {
            (4401, "deactivated") => out("There is no workspace here, or you are not in it.".into()),
            (4401, _) => out(self.client.ended()),
            (1000, "reset") | (4400, _) => End::Reset(json!({"type": "reset", "data": {}})),
            (4429, why) => End::Lost(why.into(), Some(LONG)),
            (code, "") => End::Lost(format!("the connection was closed with {code}"), None),
            (_, why) => End::Lost(why.into(), None),
        }
    }
}

/// Why there is no connection, for a person. What the library says of a certificate, a status or a refused connection is of use.
fn in_words(why: &tungstenite::Error) -> String {
    use tungstenite::Error::{AlreadyClosed, ConnectionClosed, Protocol};
    match why {
        Protocol(_) | ConnectionClosed | AlreadyClosed => "the connection broke".into(),
        why => why.to_string(),
    }
}

/// Gives the end when it cannot be printed.
fn print(event: &Value) -> Option<Result<(), Failure>> {
    // Not `println!`, which panics when the reader is gone: `moot watch | head -1`.
    let mut out = io::stdout();
    let e = out.write_all((show::json(event) + "\n").as_bytes()).and_then(|()| out.flush()).err()?;
    if e.kind() == io::ErrorKind::BrokenPipe {
        return Some(Ok(()));
    }
    Some(Err(Failure::here(ErrorCode::Internal, format!("Cannot write what happened: {e}"))))
}

/// How long to wait before the next try: 1, 2, 4, 8, 16, then every 30 seconds, each times 0.5 to 1. So after a restart not
/// everybody comes back at one moment.
fn backoff(tries: u32, random: f64) -> Duration {
    Duration::from_secs(1 << tries.min(5)).min(LONG).mul_f64(0.5 + random / 2.0)
}

/// From 0 to 1.
fn random() -> f64 {
    RandomState::new().hash_one(0) as f64 / u64::MAX as f64
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    use super::*;

    const HERE: &str = "http://127.0.0.1:1/harbour-bikes";

    fn client(url: String) -> Client {
        Client::new(url.into(), Some("moot_not-a-real-token".into())).unwrap()
    }

    fn watch(client: &Client) -> Watch<'_> {
        let silence = Duration::from_millis(300);
        Watch { client, only_for: None, seq: 0, opened: None, lost: false, silence }
    }

    /// The table of contract.md, section 5, "The stream".
    #[test]
    fn why_the_server_closes_it() {
        let client = client(HERE.into());
        let closed = |code: u16, reason: &str| {
            watch(&client).closed(Some(CloseFrame { code: code.into(), reason: reason.to_string().into() }))
        };
        for (reason, says) in [
            ("signed out", format!("Your token does not work any more. Sign in again: moot login {HERE}")),
            ("deactivated", "There is no workspace here, or you are not in it.".into()),
        ] {
            let End::Stopped(Err(e)) = closed(4401, reason) else { panic!("{reason}: it goes on") };
            assert_eq!((e.code(), e.message()), (Some(ErrorCode::Unauthorized), &*says));
        }
        for (code, reason) in [(1000, "reset"), (4400, "bad since")] {
            assert!(matches!(closed(code, reason), End::Reset(_)), "{code}");
        }
        for (code, reason, says, wait) in [
            (1001, "restarting", "restarting", None),
            (1006, "", "the connection was closed with 1006", None),
            (4408, "too slow", "too slow", None),
            (4429, "too many connections", "too many connections", Some(LONG)),
        ] {
            let End::Lost(why, waits) = closed(code, reason) else { panic!("{code}: it does not try again") };
            assert_eq!((why.as_str(), waits), (says, wait), "{code}");
        }
        assert!(matches!(watch(&client).closed(None), End::Lost(why, None) if why == "the connection broke"));
    }

    /// One that is open and says nothing: a laptop that slept, or a router that forgot it.
    #[tokio::test]
    async fn a_silent_server_is_given_up() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _first = accept_async(listener.accept().await.unwrap().0).await.unwrap();
            // The second does not even answer the first request, and the third breaks off.
            let _second = listener.accept().await.unwrap();
            drop(accept_async(listener.accept().await.unwrap().0).await.unwrap());
            std::future::pending::<()>().await;
        });
        let client = client(format!("http://{addr}/harbour-bikes"));
        let mut watch = watch(&client);
        for says in ["the server went silent", "no answer (moot watch does not use a proxy)", "the connection broke"] {
            let end = timeout(Duration::from_secs(5), watch.follow()).await.expect("it waits for ever");
            assert!(matches!(&end, End::Lost(why, None) if why == says), "not {says}");
        }
    }

    #[test]
    fn it_waits_longer_each_time() {
        let longest: Vec<_> = (0..8).map(|tries| backoff(tries, 1.0).as_secs()).collect();
        assert_eq!(longest, [1, 2, 4, 8, 16, 30, 30, 30]);
        assert_eq!(backoff(0, 0.0), Duration::from_millis(500));
        let some: Vec<_> = (0..100).map(|_| random()).collect();
        assert!(some.iter().all(|one| (0.0..=1.0).contains(one)));
        assert!(some.iter().any(|one| *one < 0.5) && some.iter().any(|one| *one > 0.5), "{some:?}");
    }
}
