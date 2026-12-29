# ADR 0005: where moot runs, and Cloudflare as a second home

Status: accepted, 26 December 2026. The trial on Cloudflare itself was that day too, and the owner said go
([M5.5-01](../../work/epics/M5.5-hosting.md#m55-01-the-trial-on-cloudflare-itself)).
[ADR 0011](0011-configurable-storage.md) replaces the storage exclusions, the choice of database interface, and the requirement to ship Cloudflare with M5.5. [ADR 0015](0015-native-cloudflare.md) supersedes the Cloudflare database shim and export plans. [ADR 0017](0017-worker-bindings.md) replaces the proposed `worker` SDK with direct Wasm bindings. The original decision and trial are recorded below.

## Context

Whoever wants moot today needs a machine, Docker or Homebrew, and HTTPS in front. The owner wants it to be as quick as possible to
host, on as many kinds of host as make sense. moot needs one process, a disk that stays, a socket that stays open, and from 0.4.0
HTTPS with a name. Many hosts give all four. Cloudflare gives them in another shape: a Durable Object is one process with an SQLite
database of its own, and there is no disk and no operating system.

A trial ran moot 0.2.0 in `workerd`, the program that Cloudflare runs, on a Mac (branch `spike/cloudflare`). Setup, sign in,
sending, live events, going on after a gap, a restart and full-text search worked. No SQL and no operation changed; seven files of
`moot-server` did. The libraries for passkeys and pushes compile for it too. Then it ran on Cloudflare itself, at a public address: a message was
seen by the other person within 41 ms, half of the time.

## Decision

- **One server, two homes.** The binary stays what moot is: on a Mac, on a server, in Docker, in Kubernetes.
  Beside it moot runs on Cloudflare: one Durable Object for `server.db`, one per workspace, R2 for the uploads. That is the split
  of [ADR 0003](0003-workspaces.md), so nothing about the data changes.
- **Four things differ between the two homes, and nothing else:** the database, the files, the live streams, and the clock with
  its timers and outgoing HTTP. Operations, SQL, migrations, access rules and the web app are the same code.
- **The database is swapped below rusqlite, not above it.** On Cloudflare a small crate of our own answers the part of rusqlite
  that `store` uses. A trait with a method for each query would be the whole of `store` twice.
- **Not a trait where a compile target will do.** One binary never has both. A trait is only for what a test also swaps.
- **`crates/moot-cloudflare` depends on `worker`**, Cloudflare's own Rust crate. Nothing in the binary does.
- **R2 only on Cloudflare.** Everywhere else uploads are in a folder.
- **A chart for Kubernetes** with one replica, and **programs to download** for Linux and Mac on each GitHub release.
- **No transaction covers two databases**, and no `ATTACH`. ADR 0003 says it already; on Cloudflare it is not possible at all.

Not chosen:

- **A button for Railway or Render** for now. The image should run there, but nobody on the project has an account to try it, and what
  nobody tried is not offered. Cloudflare is the way for whoever has no server.
- **Postgres**, to run where there is no disk. All SQL and the search twice, and a second service for whoever hosts.
- **S3 as storage for the binary.** Every host on the list has a disk. Revisit when somebody has more uploads than disk.
- **Cloudflare Containers.** Their disk is empty after each sleep.
- **Litestream or a network disk under SQLite**, for hosts without a disk of their own. It can lose the newest messages without
  saying so.
- **More than one process** for one workspace, and with it a chart that scales. Not needed for a small team.
- **Cloudflare earlier**, right after files. Then each story of M4 and M5 has to work in two homes while it is made. After M5
  there is one port to do.

## What follows

- From 0.9.0 on a change to files, streams, timers or outgoing HTTP is made for both homes. CI builds and tests both.
- What Cloudflare cannot do is in one list ([hosting.md](../design/hosting.md#5-cloudflare)), and the deploy page says it too.
- Data can move from Cloudflare to the binary. The other way is not built.
- When something shows up that cannot be solved with one code for both homes, stories 02 to 05 of M5.5 stop, this page says why, and
  moot stays a binary. The rest stands.
