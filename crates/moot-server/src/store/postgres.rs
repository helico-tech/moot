//! One Postgres database per instance. The session that owns the lock is never used for ordinary work.

use std::future::poll_fn;
use std::os::unix::fs::MetadataExt;
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tokio_postgres::config::{Host, SslMode};
use tokio_postgres::tls::TlsStream;
use tokio_postgres::{Client, Config, Connection, NoTls, Socket};
use tokio_postgres_rustls::MakeRustlsConnect;

const BAD_URL: &str = "Give a Postgres URL with one host, a database and a user.";
const PRIVATE_SOCKET: &str = "Use a private folder for the Postgres socket.";
const CONNECT: &str = "Could not connect to Postgres.";
const LOCK: &str = "Could not lock the Postgres database.";
const IN_USE: &str = "Another moot server is using this Postgres database.";
const DEADLINE: Duration = Duration::from_secs(15);
const INSTANCE: i64 = i64::from_be_bytes(*b"mootlock");

#[derive(Clone)]
pub struct Database {
    config: Config,
    uncertain: watch::Sender<bool>,
}

impl Database {
    /// Use the driver's URL syntax. On TCP, omitted sslmode and sslmode=require both verify the host and certificate.
    pub fn parse(url: &str) -> Result<Self, &'static str> {
        let rest = url.strip_prefix("postgresql://").or_else(|| url.strip_prefix("postgres://")).ok_or(BAD_URL)?;
        // The driver treats the first raw @ anywhere in the URL as the end of credentials.
        if rest.contains('#') || rest.split_once(['/', '?']).is_some_and(|(_, tail)| tail.contains('@')) {
            return Err(BAD_URL);
        }
        // The driver otherwise cannot distinguish an omitted sslmode from an explicit request for fallback.
        let mut explicit_ssl = false;
        if let Some((_, query)) = url.split_once('?') {
            for field in query.split('&') {
                let (key, _) = field.split_once('=').ok_or(BAD_URL)?;
                if key.contains('%') || (key == "sslmode" && explicit_ssl) {
                    return Err(BAD_URL);
                }
                explicit_ssl |= key == "sslmode";
            }
        }
        let mut config = url.parse::<Config>().map_err(|_| BAD_URL)?;
        let missing = |s: &str| s.trim().is_empty() || s.contains('\0');
        if config.get_user().is_none_or(missing)
            || config.get_dbname().is_none_or(missing)
            || config.get_options().is_some()
            || !config.get_hostaddrs().is_empty()
            || config.get_ports().len() > 1
            || config.get_ports().contains(&0)
        {
            return Err(BAD_URL);
        }
        let mode = match config.get_hosts() {
            [Host::Tcp(host)]
                if !missing(host) && !host.contains([',', '/', '\\', '@']) && host != "." && host != ".." =>
            {
                SslMode::Require
            }
            [Host::Unix(path)]
                if path.is_absolute() && !path.as_os_str().as_encoded_bytes().iter().any(|&b| b == b',' || b == 0) =>
            {
                SslMode::Disable
            }
            _ => return Err(BAD_URL),
        };
        if explicit_ssl && config.get_ssl_mode() != mode {
            return Err("Use sslmode=require for Postgres over the network and sslmode=disable for a private socket.");
        }
        // Never inherit a role's search path. Transactions select their own schema.
        config.ssl_mode(mode).options(
            "-c search_path=pg_catalog -c synchronous_commit=on -c default_transaction_isolation=read\\ committed",
        );
        Ok(Self { config, uncertain: watch::Sender::new(false) })
    }

    async fn open(&self) -> Result<(Client, JoinHandle<()>), &'static str> {
        timeout(DEADLINE, self.dial()).await.map_err(|_| CONNECT)?
    }

    async fn dial(&self) -> Result<(Client, JoinHandle<()>), &'static str> {
        if let [Host::Unix(path)] = self.config.get_hosts() {
            let about = path.symlink_metadata().map_err(|_| PRIVATE_SOCKET)?;
            if !about.is_dir() || about.mode() & 0o077 != 0 {
                return Err(PRIVATE_SOCKET);
            }
            let (client, connection) = self.config.connect(NoTls).await.map_err(|_| CONNECT)?;
            Ok((client, drive(connection)))
        } else {
            let (tls, _) = tokio::task::spawn_blocking(MakeRustlsConnect::with_native_certs)
                .await
                .map_err(|_| CONNECT)?
                .map_err(|_| "Could not load trusted certificates for Postgres.")?;
            let (client, connection) = self.config.connect(tls).await.map_err(|_| CONNECT)?;
            Ok((client, drive(connection)))
        }
    }

    pub(crate) async fn connect(&self) -> Result<Client, &'static str> {
        let (client, _) = self.open().await?;
        Ok(client)
    }

    /// A lost commit reply can mean a committed event never reached the live streams.
    /// Reject new work and wake the same fail-stop path as a lost advisory lock.
    pub(super) fn commit_unknown(&self) {
        self.uncertain.send_replace(true);
    }

    pub(super) fn uncertain(&self) -> bool {
        *self.uncertain.borrow()
    }

    pub async fn lock(&self) -> Result<Lock, &'static str> {
        let (client, driver) = self.open().await?;
        let sql = "SELECT pg_catalog.pg_try_advisory_lock($1::bigint)";
        let row = timeout(DEADLINE, client.query_one(sql, &[&INSTANCE])).await.map_err(|_| LOCK)?.map_err(|_| LOCK)?;
        if !row.try_get::<_, bool>(0).map_err(|_| LOCK)? {
            return Err(IN_USE);
        }
        Ok(Lock { client, driver, uncertain: self.uncertain.subscribe() })
    }
}

fn drive<T: TlsStream + Unpin + Send + 'static>(mut connection: Connection<Socket, T>) -> JoinHandle<()> {
    tokio::spawn(async move {
        // Awaiting Connection directly logs server notices, which can include data.
        while let Some(Ok(_)) = poll_fn(|cx| connection.poll_message(cx)).await {}
    })
}

pub struct Lock {
    client: Client,
    driver: JoinHandle<()>,
    uncertain: watch::Receiver<bool>,
}

impl Lock {
    /// Dropping the client closes the session and releases its lock. A lost session cannot be replaced.
    pub async fn lost(&mut self) {
        while !self.client.is_closed() && !*self.uncertain.borrow() {
            tokio::select! {
                Ok(()) = self.uncertain.changed() => return,
                _ = &mut self.driver => return,
                _ = sleep(Duration::from_secs(5)) => {}
            }
            // A silent network failure may never close the socket. Stop rather than
            // keep serving when we cannot confirm that this session is still alive.
            if !matches!(timeout(DEADLINE, self.client.simple_query("SELECT 1")).await, Ok(Ok(_))) {
                return;
            }
        }
    }
}

#[cfg(test)]
pub(super) fn test_database() -> Database {
    let host = std::env::var("PGHOST").unwrap();
    let suffix = host.strip_prefix("/tmp/moot-pg.").unwrap();
    assert!(suffix.len() == 10 && suffix.bytes().all(|b| b.is_ascii_alphanumeric()));
    Database::parse(&format!("postgresql:///postgres?user=postgres&host={host}&sslmode=disable")).unwrap()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    #[test]
    fn tcp_always_verifies_tls_and_sockets_do_not_use_it() {
        for url in ["postgres://moot@db.example/chat", "postgresql://moot@db.example:5432/chat?sslmode=require"] {
            let db = Database::parse(url).unwrap();
            assert_eq!(db.config.get_ssl_mode(), SslMode::Require);
            assert!(db.config.get_options().unwrap().contains("-c search_path=pg_catalog"));
        }
        for url in
            ["postgresql:///chat?user=moot&host=/private/pg&sslmode=disable", "postgres://moot@%2Fprivate%2Fpg/chat"]
        {
            let db = Database::parse(url).unwrap();
            assert_eq!(db.config.get_ssl_mode(), SslMode::Disable);
            assert_eq!(db.config.get_hosts(), &[Host::Unix("/private/pg".into())]);
        }
    }

    #[test]
    fn no_defaults_fallback_or_session_overrides() {
        for url in [
            "host=db dbname=chat user=moot",
            "postgres://db/chat",
            "postgres://@db/chat",
            "postgres://moot@/chat",
            "postgres://moot@db/",
            "postgres:///chat?user=moot@db/chat",
            "postgres:///chat?user=moot&host=%2Fprivate%00pg",
            "postgres://moot@db,other/chat",
            "postgres://moot@db/chat?host=/private/pg",
            "postgres:///chat?user=moot&host=db,other",
            "postgres:///chat?user=moot&host=./relative",
            "postgres://moot@db/chat?hostaddr=127.0.0.1",
            "postgres://moot@db/chat?options=-c%20search_path=other",
            "postgres://moot@db/chat?search_path=other",
            "postgres://moot@localhost/chat?sslmode=disable",
            "postgres://moot@db/chat?sslmode=prefer",
            "postgres://moot@db/chat?sslmode=disable&sslmode=require",
            "postgres://moot@db/chat?%73slmode=prefer",
            "postgres://moot@%2Fprivate%2Fpg/chat?sslmode=require",
        ] {
            assert!(Database::parse(url).is_err());
        }
    }

    #[tokio::test]
    async fn refuses_a_shared_socket_folder_before_connecting() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        let db = Database::parse(&format!("postgres:///chat?user=moot&host={}", dir.path().display())).unwrap();
        assert_eq!(db.connect().await.err(), Some(PRIVATE_SOCKET));
    }

    #[tokio::test]
    #[ignore = "scripts/test-postgres.sh cargo test -p moot-server --lib -- --ignored store::postgres"]
    async fn competing_starts_and_loss_of_the_lock_session() {
        let db = test_database();
        let mut first = db.lock().await.unwrap();
        let other = test_database();
        assert_eq!(other.lock().await.err(), Some(IN_USE));

        let pid: i32 = first.client.query_one("SELECT pg_catalog.pg_backend_pid()", &[]).await.unwrap().get(0);
        let admin = other.connect().await.unwrap();
        let stopped = admin.query_one("SELECT pg_catalog.pg_terminate_backend($1, 5000)", &[&pid]).await.unwrap();
        assert!(stopped.get::<_, bool>(0));
        timeout(Duration::from_secs(5), first.lost()).await.unwrap();

        let mut next = other.lock().await.unwrap();
        let settings = next
            .client
            .query_one("SELECT current_setting('transaction_isolation'), current_setting('synchronous_commit')", &[])
            .await
            .unwrap();
        assert_eq!(settings.get::<_, String>(0), "read committed");
        assert_eq!(settings.get::<_, String>(1), "on");
        let writer = other.clone();
        writer.commit_unknown();
        timeout(Duration::from_secs(1), next.lost()).await.unwrap();
        assert!(other.uncertain());
        drop(next);
        timeout(
            Duration::from_secs(5),
            admin.query_one("SELECT pg_catalog.pg_advisory_lock($1::bigint)", &[&INSTANCE]),
        )
        .await
        .unwrap()
        .unwrap();
    }
}
