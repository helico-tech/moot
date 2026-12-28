# As a Homebrew service moot can have 256 open files

**Found in** the review of M0 (R1-57), and left open by M1-01. **Pick up with** M5.3-04, which raises the limit on files. The number of workspaces
waits for M6-03.

macOS gives a service 256 open files. Every browser tab that is open holds one for its event stream, and so does every `moot watch`.
From 0.4.0 on each workspace holds about a dozen more (its database, the `-wal`, five connections), and the server's own database
as many: ten workspaces are 130.
Past about 240 of them moot takes no new connection, and nobody new gets in. A team of twenty with three tabs and a phone each is at 80.
What is new since M1-01: a request that is never finished holds its file for 10 seconds (headers) or 30 (body), and not for ever.
From 0.5.0 on a download holds two: the connection and the file. An upload too: the connection and its part in `tmp/`. An upload goes on
for as long as a byte comes every 30 seconds, and a download for as long as its client takes something every 60. So one person has at
most 10 uploads and 20 downloads at the same time in a workspace, and with the 20 streams that is 80 files. Four members who mean it,
or one who opens connection after connection and asks for little on each, still keep the others out.

Since M5-14 a server has at most 10 open workspaces (`MOST` in `crates/moot-server/src/ops/workspace.rs`), so that this does not happen by itself. M6-03
raises that, once the limit on files is higher.

**Do:** raise the limit. moot can do it itself at the start, up to the hard limit, with `setrlimit`: that is `unsafe`, so it needs a
library: rustix, with [ADR 0009](../logging.md#the-adr). Or the formula does it: a service in Homebrew takes no such setting today, so look again. On Linux and in Docker the limit
is far higher.

**Test:** `moot serve` under `ulimit -n 256`, 300 streams, and `/healthz` still answers. The same with 100 downloads that nobody reads,
and with 100 uploads that send one byte every 20 seconds, both from one member and from four.
