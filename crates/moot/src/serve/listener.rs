//! Files include sockets: each browser tab holds one for its stream.

use std::io::{self, ErrorKind};
use std::net::SocketAddr;
use std::time::Duration;

use axum::serve::Listener;
use moot_server::log::event;
use moot_server::metrics::{max_fds, open_fds};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use tokio::net::{TcpListener, TcpStream};

/// Raise the soft limit only. On a Mac the kernel can refuse a value below an unlimited hard limit.
pub(super) fn raise_limit() {
    let limit = getrlimit(Resource::Nofile);
    let Some(mut current) = limit.current else { return };
    let mut high = limit.maximum.unwrap_or(u64::MAX).min(65_536);
    let mut next = high;
    while current < high {
        let raised = Rlimit { current: Some(next), ..limit };
        match setrlimit(Resource::Nofile, raised) {
            Ok(()) => current = next,
            Err(rustix::io::Errno::INVAL) => high = next - 1,
            Err(_) => break,
        }
        next = (current + high).div_ceil(2);
    }
    let most = max_fds();
    if most < 1024 {
        event::server::few_files { most }.log();
    }
}

/// Like axum's listener, but says when nobody can get in, and why.
pub(super) struct Incoming(pub TcpListener);

impl Listener for Incoming {
    type Io = TcpStream;
    type Addr = SocketAddr;

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }

    async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        loop {
            match self.0.accept().await {
                Ok((tcp, peer)) => {
                    // A small frame goes out at once and does not wait for the answer to the one before.
                    let _ = tcp.set_nodelay(true);
                    return (tcp, peer);
                }
                // The caller went away. Take the next one at once.
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::ConnectionAborted
                            | ErrorKind::ConnectionRefused
                            | ErrorKind::ConnectionReset
                            | ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(e) => {
                    let most = max_fds();
                    // At the limit we cannot even open the folder to count them.
                    let open = if e.raw_os_error() == Some(rustix::io::Errno::MFILE.raw_os_error()) {
                        most
                    } else {
                        open_fds().unwrap_or(0)
                    };
                    event::http::not_accepted { cause: (&e).into(), open, most }.log();
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    }
}
