# Talk to Postgres with tokio-postgres

Status: accepted. Implements the database choice in [ADR 0011](0011-configurable-storage.md).

Use `tokio-postgres` and `tokio-postgres-rustls` with the native certificate roots. Both work with the Tokio and rustls already in the binary. There is no system client library to install. Keep `rusqlite` for SQLite. Do not copy records into SQLite to run queries against Postgres.

The driver gives us a connection task separate from the client. Keep one connection for the instance advisory lock. If its task ends, stop serving. Reconnecting cannot recover ownership. Require verified TLS for network connections; a private Unix socket needs no TLS. Build the connection from the chosen settings, not the operator's default database, password file or shell profile. Never print a connection string or a database error containing queries or data.

Keep the existing transaction closures and ordered writer in `store`. Only blocking workers may wait synchronously for driver calls. Bind values, use explicit queries where the dialects differ and keep schema selection inside each transaction. An unsuccessful commit never publishes events. Do not replay a closure when a lost reply leaves the commit in doubt.

The synchronous `postgres` client would add a second runtime and make it harder to watch the lock connection. Moving both databases to SQLx would also change the default storage engine's integration, without removing the need for separate search queries and migrations.
