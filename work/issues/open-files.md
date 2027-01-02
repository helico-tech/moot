# More than ten open workspaces

**Found in** the review of M0 (R1-57). **Pick up with** M6-03.

A Homebrew service can start with a limit of 256 open files. Each workspace holds about a dozen open for its database.
Every tab or `moot watch` holds one for its stream, and each upload or download needs both a connection and a file.

**M5.3-04.** At startup `moot serve` tries to raise the limit to 65,536 or as high as the system allows. It warns with
`server.few_files` if the limit stays below 1,024. `http.not_accepted` gives the cause when a connection cannot be accepted.

`open_files` in `crates/moot/tests/cli/system.rs` starts with a soft limit of 256 and checks `/healthz` with 300 streams.
It adds 100 download and 100 upload requests from one member, then as many from four others. It leaves the downloads unread
and the uploads unfinished. `not_accepted` sets a hard limit of 64 and checks both log lines and recovery.

**Seen on 2 January 2027.** With no file left, macOS throws away one waiting connection each time `accept` fails, and Linux keeps them all (tried with a small program on both).
moot tries once a second then, so on a Mac at its limit at most one caller a second sees a broken connection. The test had asked in that moment, in 2 of 144 runs on a busy Mac.
It now waits on a Mac until the server answers again.

**Still to do in M6-03:** raise `MOST` in `crates/moot-server/src/ops/workspace.rs` and check that more than ten workspaces can open.
