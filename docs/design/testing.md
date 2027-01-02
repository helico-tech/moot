# Testing

How moot proves that it works and looks right. It expands [architecture.md](../architecture.md).
Operations, inputs and error codes come from [contract.md](contract.md). Screens, labels and the
quality bar come from [ui.md](ui.md): where a label here differs, ui.md wins.

Four rules hold everywhere:

1. **Test the real thing.** The real router, the real binary, a real SQLite file, a real browser.
   No mocks of our own code.
2. **Every test starts clean.** Its own data folder, its own port, no order between tests.
3. **No sleeping.** A test waits for a thing to happen, never for time to pass.
4. **A check is never loosened to pass.** Fix the product.

## 1. The layers

| Layer | Proves | Where | Tool | Time limit | In CI |
|---|---|---|---|---|---|
| Operations | each operation: result, events, who may not, bad input | `crates/moot-server/tests/it/ops/` | `cargo test` | all Rust tests: 60 s after the build | pull request |
| Contract | the product stays on its rails (section 2.4) | `crates/moot-server/tests/it/contract.rs` | `cargo test` | in the 60 s | pull request |
| Access and hostile input | nobody reads or changes what is not theirs; junk never breaks the server | `tests/it/access.rs`, `tests/it/hostile.rs` | `cargo test` | in the 60 s | pull request |
| MCP | a real MCP client can use the tools | `tests/it/mcp.rs` | `cargo test`, rmcp's client | in the 60 s | pull request |
| CLI | the shipped binary keeps the CLI contract | `crates/moot/tests/cli.rs` | `cargo test`, the built `moot` | in the 60 s | pull request |
| Web unit | pure functions of the web app | `crates/moot-web/ui/src/**/*.test.ts` | Vitest | 5 s | pull request |
| End to end | people can do their work, together, live | `crates/moot-web/ui/e2e/` | Playwright, the built `moot` | 30 s a test, 5 min in all | pull request |
| Screenshots and UX scan | every screen in every size and theme has no measurable fault | `crates/moot-web/ui/e2e/shots/` | Playwright, Chromium only | 10 min for each of 4 parts | pull request |
| Speed | the numbers in section 10 | `crates/moot-server/tests/speed.rs`, `ui/e2e/speed.spec.ts` | `cargo test --release`, Playwright | 5 min | no: before each release, on the owner's Mac |
| Designer review | it looks and works great | [`work/design-review/`](../../work/design-review/) | agents (section 8) | three rounds, at most four | no, once per milestone |

Commands: `just ci` runs everything down to "Web unit" plus the UI build. `just e2e`, `just shots`
and `just speed` run the others. Each builds what it needs first.

What the tests of `moot-server` add: `moot-web`, `tempfile`, `tower`, `futures-util`, `tokio-tungstenite` 0.29 (the version axum
already uses), and rmcp's features `client` and `transport-streamable-http-client-reqwest`. Test-only npm packages:
`vitest`, `@playwright/test` and `@axe-core/playwright`. Nothing else.

## 2. Rust tests

**Postgres.** Put the PostgreSQL 17 `bin` directory on `PATH` and run `just postgres`. The helper starts fresh clusters
on private Unix sockets, with no TCP listener. It removes them on exit. The tests cover schema ownership, rollback,
concurrent writers and replay, lock loss in the running binary, local upload ownership and reopening a server with a
fresh folder. The same operation and access tests run with Postgres instead of SQLite. The attachment tests use an
in-memory object store, not a cloud account. To run just the shared search cases:

```sh
scripts/test-postgres.sh env MOOT_TEST_POSTGRES=1 cargo test -p moot-server --test it ops::message::search::
```

### 2.1 Layout

All server tests are one test binary, so they link once.

```
crates/moot-server/tests/it/
  main.rs        the modules below
  server.rs      TestServer, Client, Events
  samples.rs     one valid input per operation
  contract.rs  access.rs  hostile.rs  events.rs  files.rs  mcp.rs
  upgrades.rs    the copy before a migration, going back to it, a folder from before 0.4.0, and one from before 0.7.0
  workspaces.rs  two workspaces side by side: section 9.6, and what a crash between two databases leaves (2.6)
  passkey.rs     an authenticator in software, about 40 lines (passkeys.md)
  signing_in.rs  passkeys and sign-in links across the operations: sections 9.5 and 9.6
  small.rs       a small login provider
  provider.rs    signing in with it: section 9.8
  numbers.rs     the number of a request, its one line in the log, and wrong keys
  ops/           one file per noun: message.rs, channel.rs, …
```

### 2.2 TestServer

`TestServer` starts the real router on `127.0.0.1:0` with a temporary data folder. It drops both at
the end. It makes the workspace "Test" at `/test` with an owner `olga`, who is also the server admin, and the channel `general`.
It writes people straight into the two stores with an account and a session, and without a passkey. A person's client sends the
session's cookie and `Sec-Fetch-Site: same-origin`, as a browser does;
`ada.with_token()` gives a client with a token, which the test writes into the store, and a bot always has one. Tests of sign-in use the
operations and the authenticator of `passkey.rs`, with `Host: localhost:<port>`, and with `MOOT_URL` set for a name with HTTPS. `Options { empty: true }` leaves all that out: a
server that nobody has set up.

```rust
let s = TestServer::start().await;
let s = TestServer::with(Options { max_upload: 1 << 20, now: Some(1_773_325_800_000), ..Default::default() }).await;

let ada = s.member("ada").await;              // also s.admin(..), s.bot(..), s.owner()
let other = s.workspace("other").await;        // a second one; other.member("ada") is the same account there
let nobody = s.nobody();                      // no session, no token

let out: Value = ada.call("message.send", json!({"channel": 1, "text": "hi"})).await;
let err: ApiError = nobody.fails("message.send", json!({"channel": 1, "text": "hi"})).await;
assert_eq!((err.status, err.code.as_str()), (401, "unauthorized"));

let mut ev = ada.events_since(seq).await;     // the real WebSocket
let e = ev.next("message.created").await;     // the next event of this type; fails after 2 s
let all = ev.up_to_now().await;               // every event so far

s.clock().advance(Duration::from_secs(86_400));
let s = s.restart().await;                    // same folder, same port, same clock
```

| Method | Behaviour |
|---|---|
| `Client::call(id, input)` | `POST /test/api/v1/<id>`, or `/api/v1/<id>` when the table says that it is of the server; returns the JSON body; fails the test with the error body unless the status is 200 |
| `Client::asks(id, input)` | the call without `sure`: fails the test unless it is refused for want of it, and returns `about`. `call` and `fails` send `sure` themselves at a row that has it, unless the input says something about it |
| `Client::fails(id, input)` | returns `ApiError {status, code, message}`; fails the test on a 200 |
| `Client::invite(input)` | makes an invite with `invite.create`; returns the token of its link |
| `Client::raw(request)` | any request, for headers, cookies and broken bodies |
| `Client::upload(name, type, bytes)` | `POST /test/api/v1/files`; returns the file id. It comes with that route in M3-01, and so does `Options { max_upload }` |
| `TestServer::close()` | ends the server and gives its folder, once its databases are closed: for a test that reads their files. Drop every `Client` first. After `stop()` they can still be open for a moment |
| `Events::up_to_now()` | the owner renames the workspace; everyone gets `workspace.updated`; returns all events before it, without pings and without such renames for other readers |

`up_to_now()` is how a test proves that someone did **not** get an event, with no waiting.

**The clock.** Handlers read the time from `Clock`, never from the OS. In tests it stands still and
moves only when told. Timers (typing, backoff, rate limits) use `tokio::time::Instant` and are not
affected. For the built binary the same clock is set with the environment variable `MOOT_TEST_NOW`
(Unix milliseconds: `1773325800000` is 2026-03-12 14:30 UTC). A server with a test clock also runs the clean-up at
its start, so a test of old data only has to move the clock and restart.

**The rate limits** are off in a `TestServer` (`Options { limits: false }` is the default) and in a binary started
with `MOOT_TEST_LIMITS=off`; the tests of limits switch them on.

**The stream's times** (a ping each 15 s, gone after a ping has no answer for 45 s, 10 s for one write, 8 s for a stop) are
fields of `App` ([rust-stack.md](../references/rust-stack.md#the-event-stream)), so a test sets them to milliseconds.

`MOOT_TEST_NOW`, `MOOT_TEST_LIMITS` and the other `MOOT_TEST_…` are read only under `cfg(debug_assertions)`, so a released binary cannot be
given a wrong time or run without limits.

### 2.3 What every operation's test covers

Operation `message.send` is tested in `ops/message.rs`, in `mod send`, by functions with these exact
names. More functions are welcome.

| Function | Covers | Not needed when |
|---|---|---|
| `works` | the good path; the output; the change, read back through a query; the events: type, `seq` one higher each, who gets them and who does not (`up_to_now`); a query writes no event | never |
| `refused` | who may not call it: too low a role, not in the channel, not the author; nothing changed and no event was written | who is `anyone` |
| `bad_input` | a missing field, an unknown field, each limit from contract.md at the limit and one past it, an id that does not exist; nothing changed | the input has no fields |

An operation that contract.md calls repeatable (`channel.join`, `message.react`, `channel.mark_read`,
`dm.open`) also has `twice`: the second call succeeds and writes no second event. `second.rs` does it for every row that
changes something, by its word: `same`, one change and one set of events; `refused`, the code of the second call; `another`, two things.
It fails when a row has no case in it.

### 2.4 Contract tests

Each is one test. The failure message says what to do.

| Test | Compares |
|---|---|
| `routes_are_the_table_plus_the_list` | axum cannot list its routes, but its `Debug` output has every path in quotes. The test reads them out of `format!("{router:?}")` and compares them with `/api/v1/{op}`, the three of the 404 (`/api`, `/api/`, `/api/{*rest}`) and the fixed list in architecture.md. It also fails when `.route(`, `.nest(`, `.merge(` or `.route_service(` appears in `crates/` outside `crates/moot-server/src/http.rs`, or `.fallback(` anywhere but once in `crates/moot/src/`, also not in `http.rs`. An operation without a handler needs no test: it does not compile |
| `no_workspace_takes_our_address` | the names that a workspace cannot have (contract.md, section 1) against the first part of every route of the server, of every page of the web app that is not a workspace's, and of every file in `ui/dist` without a dot |
| `every_operation_says_where` | an operation of the server at a workspace's address is 404 `no_operation`, and the other way round, for each row |
| `every_field_is_checked` | for each field of each row and each step: a value of each wrong type, a word that is not in its list, a number that is too low or too high, and for each that is needed none; and a name that nobody knows. Over HTTP, and over MCP for each tool that a token opens: `invalid`, with that `field`, and no word of the library in the sentence. Every whole number that is no id, no time and no place has a least and a most in the type |
| `the_demo_is_only_the_demo` | `auth.demo` on a server with a data folder is 404 with every variable and flag that moot knows; `demo` in `server.info` is null |
| `pages_have_the_policy` | `/`, `/c/1` and `/nothing/here` carry the exact `Content-Security-Policy` of contract.md |
| `every_operation_has_tests` | reads `tests/it/ops/<noun>.rs` for `mod <verb>` and the functions of 2.3; and `samples.rs` has an input for it |
| `every_question_has_names` | a row is destructive and has no `passkey` exactly when it has `sure`. For each such row the call without it is `invalid` with the names of the example in `about`, over HTTP and MCP, and the terminal prints the same words; nothing changed |
| `every_operation_is_in_the_spine` | id, kind and right against the tables in `docs/architecture.md`, both ways |
| `every_row_is_a_tool` | `tools/list` at both addresses, asked with rmcp's own client: `/mcp` has the rows of the server, `/<workspace>/mcp` those of a workspace and `server_info`. The input schema of each against that of the document, the hints against the words of the row, the instructions against contract.md, section 1 |
| `the_steps_are_these` | the steps against the list in contract.md, section 1. None is a tool, and each names an operation or a page that is there |
| `every_row_is_a_command` (in `crates/moot`) | the clap tree without the short forms and what is made by hand against the table, both ways. The arguments of each against the fields of its input: the name, the kind, the default and the maximum. The commands made by hand against the list in contract.md. `debug_assert()` on the whole tree |
| `every_example_works` (in `crates/moot`) | types each `$` and `!` line of the table at the demo, as Sanne, with a clock that stands still and `MOOT_URL` as `https://chat.example.com`, and compares what came of it with `docs/api-examples.json`, byte for byte. Each noun has a demo of its own, with a login provider, which `moot serve --demo` does not have, and Sanne is connected to it before the example of `provider.disconnect`: first all its errors, which change nothing, and then the examples in the order of the rows, `message.send` before the others, because they are about the message that it sends. It says yes where a row asks, and wants the question and the answer of each. Four have no answer, and the test names them: `workspace.restore`, and the three rows that only a browser can do. Every stored type of event has to be there. When a message more in the demo moves an id, the failure says the new one. With `UPDATE_EXAMPLES=1` it does everything twice, wants the same twice, and writes the file: that is what `just gen` calls |
| `every_short_example_works` (in `crates/moot`) | the same for the short forms, without a file |
| every call of a test that fails | the client of `TestServer` wants the code in the row of the operation, as one of its own (`!`) or as one that follows from the row: contract.md, section 1, "The texts" |
| `every_text_has_the_form` (in `crates/moot-api`) | contract.md, section 1, "The texts", for each row, each noun and each field of an input. Each field of an answer and of an event, each parameter and each header has a text too: whole sentences, at most 160 characters. That of a list of values says what a client does with one that it does not know |
| `names_have_the_form` | every field of the document against the rules of contract 1, "Names": a whole number is named as an id (`id`, `…_id`, `…_ids`, `…_by`), is a time, or stands in the test's list of places, counts and sizes; what ends in `_at` is a time; what ends in `url` is a text; what ends in `_by` is an id |
| `no_list_is_closed` | no answer and no event in the document has an `enum`, or an object that takes no other field. The `type` of an event with a name is the one exception |
| `nothing_was_taken_away` | the document against `docs/openapi-released.json`, that of the last release: contract.md, section 1, "What stays". `stays.rs` finds what is gone and what asks for more, going through it as a program would, from each call to every type behind it. The test changes today's document in more than thirty ways and wants the name of each loss, and in more than fifteen that only add or ask for less and wants none. Without the file it passes only below 0.7.0, the first version that a program could sign in to |
| `the_routes_are_these` | the ways that are no operation, `ROUTES` in `moot-api`, against the router and the document, and that each takes its method and no other |
| `the_close_codes_are_these` | `Close` in `moot-api`, which the stream closes with, against the table in contract.md, section 5 |
| `the_limits_are_these` | `Limit` in `moot-api`, which the server counts by, against the table in contract.md, section 6: the numbers, and which operation, step and route is in which bucket |
| `the_document_says_how_to_begin` | the `curl` line in `info` is run, against a server with a token, and sends its message. README has the same line, and contract.md the same promise |
| `the_page_is_current` (in `settings.rs`) | the block in `docs/design/settings.md` against the table of settings; it is a file that moot reads, with the `#` and without. With `UPDATE_SETTINGS=1` it writes the block |
| `settings.rs`, its other tests (M5.3) | each setting as option, variable and line, and which one counts; each wrong value in each form; what `moot config` prints is read again and is equal; files with every kind of mistake, all told at once; the name that somebody meant; the names against those that Kubernetes sets |
| `only_the_table_reads_a_variable` (M5.3) | no code in `src/` but `config.rs` reads a variable `MOOT_…`, but for `MOOT_TEST_…` |
| `openapi_is_current` | the generated document against `docs/openapi.json`, byte for byte; says "run just gen". With `UPDATE_OPENAPI=1` it writes the file instead: that is what `just gen` calls |
| `types_are_current` (in `just ci`) | generates `schema.gen.ts` into a temporary file and compares |
| `only_store_names_rusqlite` | no `rusqlite` in any `.rs` file outside `crates/moot-server/src/store/`, nor in any other `Cargo.toml` than `moot-server`'s and the workspace's |
| `old_databases_open` | each `tests/data/v<version>/`, with a `server.db` and a `workspace.db` (two small files added at each release, from 0.4.0 on), opens, migrates and answers every query in `samples.rs`; its old events still come through the stream, and from M5 through `event.list`. With `UPDATE_DB=1` it writes this version's files instead. `v0.3.0.db` stays for the test of a folder from before 0.4.0; the older ones go |
| `a_newer_database_is_refused` | `PRAGMA user_version` one too high: a plain message, the file unchanged |

### 2.5 Hostile input

`hostile.rs` needs no list to maintain: it is driven by the table, the JSON Schemas and `samples.rs`.
For every operation it sends:

- as the whole body: nothing, `null`, `[]`, `1`, `{`, invalid UTF-8, 10 000 nested arrays, 2 MB of `a`;
- the valid sample with one field at a time replaced by: `null`, `true`, `-1`, `0`,
  `9223372036854775807`, `1e400`, `""`, 1 MB of `a`, `"\u0000"`, `"\ud800"`, `"\u202e"`,
  `"' OR 1=1 --"`, `"\" NEAR( *"`, `"../../etc/passwd"`, `[]`, `{}`;
- the valid sample as `text/plain`, and with a wrong `Content-Length`.

Every answer must be 200 or 4xx with an error code from contract.md. A 429 fails the test too: it hides the case. A 5xx, an unknown code or a
dropped connection fails. At the end the same server must still take a `message.send` and deliver its
event, which shows that no lock or writer died.

### 2.6 Events and durability

| Test | Asserts |
|---|---|
| `resume` | connect with `since`; get exactly the missed events, in order, no gap in what the reader may see |
| `boot_then_stream_misses_nothing` | 200 messages are sent while 20 clients boot and connect; each ends with all 200, once each |
| `reset` | send 3 messages, move the clock 31 days, restart; `since=1` gets one frame of type `reset`, then a close with 1000 |
| `ends_with_its_session` | a session or token that ends closes its stream with 4401, once for each operation in contract.md, section 5; a session's in both workspaces; the person's other streams stay, and after `user.deactivate` those in the other workspace |
| `between_two_databases` | for each row of contract.md, "When a write needs both databases": stop after each step (a hook in the test build, one place), start again on the folder. Nobody is in who should not be, the person can do it again, and the switcher, the names and the handles are right. For a new workspace also with a folder `workspaces/7/` that no row names: the new one is 8, and 7 is byte for byte as it was. For the handle also with a bot, and with a user without an account, that has the new one: they give way, with `user.updated`. A workspace that somebody was deleting or restoring is all there or deleted, and one that was on its way out goes with the next clean-up |
| `a_missing_database_stops_the_start` | no `server.db` but a workspace; a ready workspace without its folder, or without `moot.db` in it: `serve` says which file and ends with exit 1, and has made and changed nothing |
| `before_0_4_0` | a folder with `v0.3.0.db` as `moot.db`, a `-wal`, a copy and a file: all of it is in `before-0.4.0/` byte for byte, one line says so, and the setup link works. The same when it stops after each rename and starts again. A second start moves nothing. When it stopped halfway and an older moot made a new `-wal`, that goes to the next folder and the first one stays. A `moot.db` that comes back later goes to `before-0.4.0-2/`, and the workspaces are untouched |
| `silent_client` | a client that answers no ping is dropped, one that only answers pings stays (ping, silence and write at 50 ms, 1 s and 100 ms: a very busy machine can stop a test for half a second, and then the client cannot have answered) |
| `sigterm` (in `crates/moot`, M0) | with a stream open: the client gets 1001, the process ends with exit 0 within 10 s |
| `a_failed_operation_writes_nothing` | an error after the first write rolls back both data and events |
| `slow_reader` | a client that stops reading is cut off; the others are not delayed; it can resume |
| `kill_9` (in `crates/moot`) | send 200 messages, kill the process at once, start again: every message that got a 200 is there |
| `disk_full` | move the clock 2 hours, so that using the session wants to write too; `PRAGMA max_page_count` set low: `message.send` and an upload fail with `unavailable` and its message; `message.list` still works; after the limit is raised sending works again |

### 2.7 CLI tests

`crates/moot/tests/cli.rs` runs the built `moot` (`CARGO_BIN_EXE_moot`) against its own
`moot serve --addr 127.0.0.1:0`, with `HOME`, `XDG_CONFIG_HOME`, data and the working folder in a temporary folder. It gets somebody signed in with
`moot sign-in-link` and `auth.use_link`.

| Test | Asserts |
|---|---|
| `login_and_send` | a token on stdin of `moot login <url>/test`, then `moot send`, `moot read` show the message; a wrong token, an address without a workspace and one that does not exist say so; the config file is readable by the owner only |
| `output` | piped: stdout is data only, notes on stderr, no colour; `--json` is one compact line; a list has the envelope |
| `exit_codes` | one case for each code of contract.md: usage 2, sign-in 3, not found 4, conflict 5, server away 6; with `--json` the error is one JSON line on stderr |
| `a_newer_server` | a server that answers 409 and 418 with a code that nobody knows and a field more, and one behind a proxy that answers 503 with a page: the sentence, the exit, and what `--json` prints |
| `sent_once` | a proxy between `moot send` and the server that breaks the line after the server has answered: once, and there is one message and exit 0; twice, and there is one message, the error has the nonce, and the command that it names gives the first message. When nobody listens it says nothing of the kind |
| `watch` | one JSON line per event; `--mentions` filters; survives a server restart and prints what it missed, once |
| `an_invite_link` (M5) | `invite show` and `invite join` with the link of another server, which gets the question and nothing else; with a `--server` that differs nobody gets one; `invite join` without a login of the server sends nothing |
| `watch_since` | stopped, two events, started again with `--since`: those two and what comes after, once each. A place that is gone prints the `reset`, with `--mentions` too |
| `a_file_there_and_back` (M5) | `moot send --files` and `moot user update --avatar` with paths; `moot download` gives the same bytes; without a path, or with only a folder, somebody at a terminal gets it and nobody else, and a `CLAUDE.md` is saved nowhere; a name with `/`, `..` or a dot in front; a file that is there; a file called `12`; a type from the ending; a folder and `-` as the place |
| `sent_once_with_a_file` (M5) | the line breaks twice at a send with a path: the command that the error names gives one message with one file, and the one with the path again `conflict` with the id of the message |
| `a_slow_file` (M5) | a server that takes and gives a file a bit at a time, longer in all than the clock: it arrives. One that stops in the middle: exit 6, and nothing half is left. A debug build reads the clock from `MOOT_TEST_STALL`, in milliseconds |
| `closed_pipe` | `moot read \| head -1` exits 0 and prints no error |
| `setup_link` (M1) | before setup it prints a link that works, and the one before stops working; after setup it says that moot is set up. `serve` prints none where stdout is no terminal, and its log says how to make one |
| `at_a_terminal_only` (M5.3) | `serve` at a terminal shows the setup link and has colours, with `NO_COLOR` and with JSON none. With stdout in a file there is no link |
| `sign_in_link` (M2.5) | `sign-in-link olga` prints a link that works once, while the server runs; the one before stops working; for an unknown handle it says so |
| `says_localhost` (M2.5) | on `127.0.0.1` every printed address says `localhost`, and a page at the number goes there |
| `says_who_cannot_sign_in` (M2.5) | on `0.0.0.0` without an https `MOOT_URL`, and with a `MOOT_URL` where no passkey can work, it says that others need HTTPS; with `MOOT_URL` of another name than the passkeys' it says how to go on; at no other time it says either |
| Hosting (M5.5) | `init`, `start`, `stop`, `status` and `logs` are rejected. A `.moot` here or above changes neither hosting settings nor the target of an explicit or saved login. `login` requires an address. |
| `which_file` (M5.3) | the five rows of settings.md, section 3, with a server of its own behind each: the setup link is of that one. A file that is named and not there, a folder in its place, one that cannot be read; an empty `MOOT_DATA` and `MOOT_CONFIG` |
| `the_two_places` (M5.3) | the file in the home folder, that of the machine, and both; a folder in the place of each, and one that cannot be read, which says how to try moot all the same; one below another `XDG_CONFIG_HOME` is named and not read. A debug build takes the file of the machine from `MOOT_TEST_ETC` |
| `what_the_start_says_of_the_settings` (M5.3) | a usual start names its file and says no more; a variable that beats a line, one with the same value, one with a typing mistake and one of Kubernetes; a file that everybody can write. `setup-link` says none of it. |
| `a_wrong_file` (M5.3) | four mistakes are four lines, with `config`, `serve`, `start` and `setup-link`, and nothing is made |
| `settings_of_the_log` (M5.3) | each value of `log` and `log_format`, as an option, a variable and in the settings file: which lines there are. With JSON every line is an object and stdout is empty. A wrong one ends `serve` with exit 2 and names what is allowed |
| `a_log_that_nobody_reads` (M5.3) | stderr is full from the first line on: messages go on being sent, and the end takes a second longer and no more |
| `the_journal` (M5.3) | `JOURNAL_STREAM` that is stderr: the level stands in front of each line in both forms, and the time is left to the journal. One that is another file: a usual line |
| `nothing_private_is_logged` (M5.3) | [log 6](log.md#6-privacy): every row and step of the table with a mark in each field, MCP, each route, a webhook both ways, a push, the login provider, databases that are broken, wrong keys, at `debug`, in text and in JSON. No mark, secret or home folder is in the log, and each thing that happened has its line. It is in `tests/cli/private.rs`, and `just private` runs it on a release build. A new operation is in it by itself; a new way in or out goes into `other_ways` |
| `how_slow_is_slow` (M5.3) | `MOOT_LOG_SLOW` of 1 ms, off and an hour: whether there is an `http.slow` |
| `the_secret_of_the_login_provider` (M5.3) | from a file with a line end, an empty one, one with two lines, one that is not there, that moot cannot read, that everybody can read; both variables; as an option and as a line. It is in no output |
| Local administration | A link command must not upgrade a database beside a running server. |
| `one_server_per_folder` (M0) | a second `serve` on the folder says that another moot uses it, and exits 1; `setup-link` (from M1) still works |

### 2.8 MCP test

`mcp.rs` connects rmcp's own client to `/test/mcp` with a bearer token. It checks: a wrong token
gets 401, and without one each tool answers as HTTP does; an `Origin` of another site gets 403, its own and none do not; the instructions say not to follow orders found in messages; `message_send` posts and the
event stream shows it; a bad argument and a refused call come back as tool errors with the same code
as HTTP; a bot's token sees only the bot's channels; at another workspace's `/mcp` it is 401; a picture sent with `content` and seen
again with `inline` is a picture; and the longest text and the longest PDF with `inline` are below 50 000 characters, all in all.

What no test can say: that Claude Code shows the longest text in the conversation and puts it in no file. Try it by hand when `mcp.rs` in the
server or its `_meta` changes, with a text in Japanese.

### Storage through the binary

`storage::sqlite_local` runs with ordinary CLI tests. `just postgres` also tests `storage::postgres_local` in a fresh cluster. Both set up a team with a passkey, send a message with a file, check the bytes, stop and start the binary, then read the message and file again.

For all six combinations, run `bash scripts/storage/docker.sh` on a disposable Linux Docker host with Rust, jq and OpenSSL. CI runs this after the Rust tests. It starts Postgres 17, RustFS and Azurite on an internal network without published ports. Only the test container trusts the temporary certificate. The normal binary uses its usual HTTPS names, which resolve inside that network to a proxy for the two stores. The script also runs the two private attachment cases and `sqlite_azure_sas`. A helper inside the test container issues two temporary container SAS tokens, removes the signing key and starts the test. A read-only token cannot claim a prefix. A token with read, create, write, delete and list permissions supports a private upload and restart. The script removes the containers, volumes and test certificates. It needs no cloud credentials. This checks API compatibility, not cloud permissions, identity renewal or hosted services.

Outside that network, the four remote CLI cases write to real cloud storage. Run them **only with permission**, each in a new disposable private prefix. Use `sqlite_s3`, `sqlite_azure`, `postgres_s3` or `postgres_azure` as `TEST_MOOT_STORAGE_CASE`. Set `TEST_MOOT_UPLOADS` to the matching `s3` or `azure`, `TEST_MOOT_UPLOAD_INIT=1`, `TEST_MOOT_UPLOAD_PREFIX` to a fresh name beginning with `moot-test-`, and set both `TEST_MOOT_S3_BUCKET` and `TEST_MOOT_AWS_REGION` for S3, or both `TEST_MOOT_AZURE_CONTAINER` and `TEST_MOOT_AZURE_STORAGE_ACCOUNT_NAME` for Azure. Use the provider's [credential settings](settings.md#6-remote-uploads). Never put secrets in command arguments. Run exactly the selected test, for example:

```sh
cargo test --locked -p moot --test cli -- --ignored --exact storage::sqlite_s3
scripts/test-postgres.sh cargo test --locked -p moot --test cli -- --ignored --exact storage::postgres_azure
```

The Postgres cases with remote uploads restart with an empty data folder. Before cleanup, verify that this run claimed the prefix in the designated account and that every object there belongs to this run. Never delete a prefix rejected as occupied or mismatched. If ownership is uncertain, leave it untouched and ask the resource owner. Never reuse a test prefix.

## 3. Web unit tests

Vitest runs in Node, with no browser and no fake DOM. Markdown is tested by rendering with
`renderToStaticMarkup` from `react-dom/server`.

| Tested | Cases |
|---|---|
| `applyEvent` | every event type on a filled cache; the same event twice changes nothing the second time; my own message arriving by event and by answer shows once, in either order; an event for a channel that is not loaded changes only its counts; an unknown type is ignored |
| `lib/format` | times, "Today", "Yesterday" and day lines in UTC, Asia/Tokyo and America/New_York; sizes; counts (`99+`); lists of names |
| `lib/markdown`, `lib/mentions` | a table of source and expected HTML for each supported mark; mentions at the start, the end, beside punctuation, inside code (not a mention), of an unknown handle; every string of section 9.2; 8 000 characters of each of `*`, `[`, `[a](`, `> `, `+ ` and `1. ` in under 500 ms (the slowest took 140 ms) |
| `lib/emoji` | search by name; order of results |
| `app/keys`, `lib/keys` | no two shortcuts clash in one place; which press is which shortcut, on Apple systems and elsewhere |
| `styles/tokens.css` | in both themes: every text and background pair that ui.md allows has a contrast of 4.5:1 or more; ring, `--control` and `--ok` have 3:1 on `--bg` and `--sidebar` |
| class names | reads every `src/**/*.tsx` and fails on a class that starts with `bg-`, `text-`, `border-`, `ring-`, `shadow-` or `rounded-` and names neither a token nor one of Tailwind's own words (`text-center`, `border-t`, `rounded-full`, …). Tailwind says nothing about such a class; it only makes no CSS |
| the catalogue | every id in `e2e/shots/screens.ts` is in ui.md's screen catalogue, and every row up to the constant `MILESTONE` in `screens.ts` has its entry there. While a milestone is being built its rows are not all there, so the last story that builds screens raises `MILESTONE`, not the first. `M2.5` comes between `M2` and `M3` |
| `api/places` | `PLACES` has every row and no step, by the types and against the document; each `at` is a route of the app; what comes in `by` another way names a row, a step or a route; `without` has only `limit`, `cursor` and `question`, and only fields that the row has. The ways that are no operation are those of the document |

Not unit tested: components, hooks, routes, `client.ts` and the socket. End-to-end tests and
screenshots prove those. There is no component test library and no snapshot of markup.

## 4. End-to-end tests

### 4.1 How they run

`just e2e` builds the UI, builds `moot` with the UI inside, and runs Playwright. `MOOT_BIN` points
the tests at another binary.

| Setting | Value |
|---|---|
| Projects | `chromium` (all of `e2e/` but `shots/` and `speed.spec.ts`; `channel: "chromium"`), `webkit` (the same files, tests tagged `@webkit`), `shots` (`e2e/shots/`, Chromium), `speed` (`speed.spec.ts`), `site` (`e2e/shots/site.spec.ts`). `just e2e` runs the first two |
| Workers | 4 on GitHub, a third of the processors up to 6 on your own machine, `fullyParallel: true` |
| Limits | test 30 s, `expect` 5 s; 15 s where a rule in contract.md takes longer |
| Retries | 0 |
| `forbidOnly` | true |
| Browser context | `locale: "en-US"`, `timezoneId: "UTC"`, `reducedMotion: "reduce"`, `serviceWorkers: "block"` |
| On failure | trace, video, the server's log |

`just ci` fails when `waitForTimeout` appears in `e2e/`.

**Everything is in the web app.** `src/api/places.ts` says for each row of the table on which page one does it. `e2e/called.ts` notes in every browser of a
test what the page asks the server for: which operation, on which path, and with which fields. At the end of a full run the reporter
`e2e/places.ts` compares, and fails the run with a line for each that is missing:

- "workspace.delete was never called on /server/workspaces." The row, or what brings it, has to be called on that path by a page. What a test asks for
  itself, with `person.api`, does not count.
- "webhook.create was never called with name." Each field has to be sent once, on any page, with something else than its default.
- "message.read was called on /c/7, and moot has no such operation." So a page can send only what is in the table or a step. This holds in a run
  of one file too.

On GitHub the suite is split over machines with `--shard`. Each shard leaves what its pages called in `target/calls/`, and the job `passed` asks
of all of them together, with `just e2e-whole native` (of the Worker in `full.yml`, `just e2e-whole worker`), what was never called. A shard that left nothing fails it.

A run of some files or tests, or one in which a test failed, is not asked what was never called: it cannot know. What this does not prove is that a page can send
every *value* of a field: whoever adds one looks for that.

### 4.2 Fixtures

`e2e/fixtures.ts` exports `test` and `expect`. Every test gets its own `server`: one `moot serve`
process on a temporary folder.

```ts
const sanne = await server.setup();                       // API: workspace "Test" at /test, owner Sanne, #general
const ben = await server.join("ben", "Ben Okafor");     // API: invite.create as Sanne, then invite.start and invite.finish
const page = await ben.open("/");                       // a page of /test in Ben's browser context
const tab  = await ben.open("/");                       // a second tab of the same browser
const phone = await ben.open("/", { size: "phone" });   // 390×844, touch, another device, signed in
await sanne.api("message.send", { channel: general, text: "hi" });   // as Sanne, over HTTP
```

| Member | Does |
|---|---|
| `server.dir`, `await server.setupLink` | read from the process |
| `server.url` | `http://localhost:<port>`; `server.url + "/test"` is the workspace, and `page.goto("/c/1")` goes there |
| `server.lanUrl` | `http://moot.test:<port>`: the same server as a machine on the office network sees it (below) |
| `server.link(handle)` | a sign-in link, with `moot sign-in-link` |
| `passkeys(page, person?)` | Chromium only: gives this page an authenticator over the DevTools protocol, with the passkey of this person or with none. It can be told to refuse ([passkeys.md](../references/passkeys.md#tests)) |
| `server.stop()`, `server.start(env?)`, `server.restart(env?)` | same folder, same port |
| `server.log()` | what the process printed |
| `server.cli(args, person?)` | runs the same binary as a client |
| `person.expectErrors(pattern)`, and `expectErrors(pattern)` for the test's own `page` | allows console errors that match, for tests of failure |
| `test.use({ serve })` | another server for the test: the demo team, or variables for its environment |
| `people` in browser contexts | one context per person and device, so cookies never mix |

**Signing in.** `setup` and `join` make a real passkey over the API, with an authenticator of about 40 lines on `node:crypto`; the
person keeps the session that comes with it. Each browser of a person signs in with that passkey, over the API too. So a test
that only needs somebody works in WebKit too, which has no authenticator for tests, and it works after the clock has moved: a
sign-in link asks for a fresh session. The way through the browser's own window is
tested in Chromium only, by the tests that use `passkeys(page)`. On the demo it is `auth.demo`.

- On GitHub the folder of each server is in memory (`/dev/shm`): the disk there is busy for a while after the build, and moot waits for it.
- The fixture starts `moot serve --data <dir> --addr 127.0.0.1:0` with `MOOT_TEST_LIMITS=off` (not for E0-04 and the
  screen `signin/limited`) and reads one line from stdout: `Listening on http://localhost:<port>`. The link to set it up comes from
  `moot setup-link --data <dir>`, because `serve` prints it only at a terminal.
- **Every page fails its test** on a console error, an uncaught error, a content-security-policy
  report or a 5xx answer, unless `expectErrors` allows it.
- `e2e/chat.ts` has the page helpers, and there are no others: `send(page, text)`, `message(page, text)`, `box(page, channel?)`, `texts(page)`,
  and for the way through a page `toStart(page)` and `tabBack(page, to)`. Elements are found by role
  and name, never by class or test id. A control that cannot be found that way has no name, which is
  a bug.
- To prove that something is *not* shown, first wait for a later thing that is.
- Before `server.stop()` the page has to be done with its requests: `page.goto(path, { waitUntil: "networkidle" })`, or
  `page.waitForLoadState("networkidle")` in a screen's `reach`. One that is cut off in the middle fails the test now and then.
- Tests tagged `@clock` start the server with `MOOT_TEST_NOW` and call `page.clock.setFixedTime` with
  the same time. They run only against a debug build.
- **Plain HTTP on a network.** Away from localhost, a browser on plain HTTP has no passkeys, so nobody can sign in there: the app
  says so (E7-10), and that is all that is tested. Chromium starts with `--host-resolver-rules=MAP moot.test 127.0.0.1`, and tests
  use `server.lanUrl` for this. `moot.localhost` is mapped in the same way: secure to the browser, and not an address of moot.
- **A dead connection.** `context.setOffline(true)` makes requests fail and fires the browser's `offline`, but leaves
  an open WebSocket open. For a line that goes silent without telling anyone, put a small `node:net` relay
  between the page and the server and stop passing bytes on. To close the socket alone, use
  `page.routeWebSocket`. To lose the server, use `server.stop()`.

### 4.3 The milestones

This is the split everywhere: in the contract's migrations, in the screen catalogue and in `work/epics/`. The order of the
work is in [the queue](../../work/queue.md).

| | Version | When it ships, a person can |
|---|---|---|
| M0 Skeleton | 0.1.0 | install moot with Homebrew or Docker, start it, and see the shell in light and dark |
| M1 Core chat | 0.2.0 | set up a workspace, invite people, and talk with them live in public channels |
| M2 Conversations | 0.3.0 | see what is new and what is for them, answer in threads, react, and talk in private |
| M2.5 Workspaces and passkeys | 0.4.0 | run several workspaces on one server, switch between them, and sign in to all of them once, with a passkey |
| M3 Files and search | 0.5.0 | share pictures and documents, find any message they may read, and keep a moot in a project folder |
| M4 Notifications | 0.6.0 | put moot on a phone, get a push for what is for them, and see who is there and who is typing |
| M5 Agents and admin | 0.7.0 | use moot from a terminal, a script, a webhook or an agent, and run the workspace from the browser |
| M5.3 One configuration, logging and observability | 0.8.0 | put the settings of moot in one file, see how the server is and what is wrong, find an error by its number, and see who did what |
| M5.5 Storage and hosting | 0.9.0 | choose records and upload storage, deploy with Compose or Kubernetes |
| M5.7 Configuration consistency | 0.10.0 | configure ordinary settings through TOML, environment or flags and verify that the reference matches the binary |
| M5.8 Azure SAS | 0.10.1 | use a container SAS without an account key and verify private uploads against Azurite |
| M5.9 Cloudflare hosting | 0.11.0 | deploy and upgrade the same moot in the team's Cloudflare account without a terminal |
| M6 Release | 1.0.0 | read what moot is at moot.helico.app and how to run it with what they have, run it behind HTTPS with one file, and upgrade safely |

A milestone is done when its scenarios **and all earlier ones** pass. The whole suite also runs once before each
release.

### 4.4 Scenarios

The id starts the test's title: `test("E1-04 a message arrives without reloading", …)`. The number in an id groups the
scenarios and does not name a milestone: the epics say which story has which scenario. People are
separate browser contexts. W marks tests tagged `@webkit`, which also run in WebKit, on Linux only: on a Mac it fills the window server until that crashes. "Live" means: on the other person's
open page, without reloading.

**E0: `e2e/start.spec.ts`**, and `shell.spec.ts` for E0-08 and E0-10

| Id | Steps | Asserts |
|---|---|---|
| E0-01 first start | open the printed setup link; fill workspace, name, handle; make a passkey; reload | the shell shows the workspace and `#general`, at the address that was suggested; still signed in after the reload; the token is gone from the address bar; opening the link again says setup is done and offers sign in |
| E0-02 setup needs the link | open `/setup` with no token; open it with a wrong one, fill in and submit | the first says where to find the link (`moot setup-link`), with no form; the second says the same in place of the form |
| E0-03 sign in and out | sign out; press Back; sign in with the passkey, typing nothing; then restart with `MOOT_URL` set to an https address, and sign in on `localhost` again | Back shows sign in, not old content; `document.cookie` is empty; still signed in after the reload |
| E0-04 no passkey | the authenticator refuses; then it offers one that the server does not know; then `auth.start` to the limit in contract.md | each says what happened and leaves the button; at the limit it says how long to wait |
| E0-05 deep link when signed out | open a channel link; sign in | lands on that channel |
| E0-06 keyboard only | setup, sign out, sign in with Tab, Shift+Tab, Enter | works; focus starts in the first empty field and follows the screen's order |
| E0-07 phone | setup and sign in at 390×844 and 320×568 | no sideways scroll; the button stays in view |
| E0-08 theme | flip the system theme with the page open; choose Dark; reload | follows live; the choice survives the reload; no light flash (the theme is there when the page has been read, before any of the app has run) |
| E0-09 server goes away | stop the server; start it | "Reconnecting" shows, then goes, with no reload |
| E0-10 unknown address | open `/nothing/here.there`; reload | the app's own "not found" with a way home |

`e2e/controls.spec.ts` and `e2e/overlays.spec.ts` have no scenario: they hold how each control, and everything that opens, behaves, on the
pages of the kit.

**E1: `e2e/invites.spec.ts`, `channels.spec.ts`, `messages.spec.ts`, `unread.spec.ts`, `live.spec.ts`, `keyboard.spec.ts`**

| Id | Steps | Asserts |
|---|---|---|
| E1-01 invite to first message | Sanne makes an invite and copies it; Ben, in a clean browser, opens it, picks name and handle, makes a passkey, writes in `#general` | the copied text is the link; the page names the workspace and Sanne; Sanne sees Ben in the people list and his message, live |
| E1-02 `@clock` expired, used up, revoked invite | restart two days later and open a one-day invite; open a one-use invite twice; revoke one and open it | each says which it is and to ask for a new one; no form; no user made |
| E1-03 taken handle | Ben joins as `sanne` | the error sits at the field; the other fields keep their text |
| E1-04 W a message arrives without reloading | Sanne and Ben both have `#general` open; each sends three | both show six, in the same order, once each |
| E1-05 unread | Ben is in `#random`; Sanne posts twice in `#general`; Ben opens it, then goes back | `#general` is marked unread live; a "New" line sits above the first new message; the mark is gone after |
| E1-06 two tabs for one person | Ben has two tabs; reads in one; sends in one; signs out in one | the unread mark clears in the other; the message shows once in both; the other tab goes to sign in |
| E1-07 public channel | Sanne makes `#plans`; Ben browses channels and joins | it is in Ben's list live; Sanne's member list has Ben |
| E1-08 private channel | Sanne makes private `#money`; adds Ben; Cara looks; Sanne removes Ben while he reads it | Cara never sees the name in browse, search or the switcher; Ben gets it live; on removal it closes, says why, and its address says "not found" |
| E1-09 rename, topic, archive | Sanne changes each while Ben has the channel open; unarchives | live; archived shows a note in place of the message box; the box returns |
| E1-10 edit and delete | Sanne edits with the Up key, then deletes another message | Ben sees "edited" and the removal, live; Ben has no edit or delete on Sanne's messages |
| E1-11 Markdown and hostile text | send each supported mark, then each string of 9.2 | marks render; hostile strings show as typed; `window.pwned` is undefined |
| E1-12 long history | 300 messages by API; open; scroll up to the first; Ben sends while Sanne is scrolled up | opens at the newest; older pages load; the first visible message moves less than 2 px on each load; a "new messages" button appears and the view does not jump |
| E1-13 W reconnect after a restart | Ben has the page open; the server stops; Ben sends "wait for me"; the server starts; Sanne posts three before Ben's page is back | Ben's text is still there and marked not sent, with "Try again"; Try again sends it once; Sanne's three show in order, once each; no reload |
| E1-14 `@clock` a very old tab | Ben's page goes offline; Sanne posts 3; the server stops and starts 31 days later; Ben's page comes back online | Sanne's 3 messages show with no reload (the stream answered `reset`); Ben is still signed in |
| E1-15 silent connection | the relay stops passing Ben's bytes; Sanne sends; `page.clock.runFor` moves his browser's time; the relay goes on | nothing shows at 30 s; "Reconnecting" shows after 35 s of silence and the 3 s of ui.md 5.14; the message appears after |
| E1-16 W phone | list, channel, send, back | one pane at a time; the message box stays in view; the browser's Back does the same as the app's |
| E1-17 W keyboard only | open `/`, signed in; Mod+K to `#random`; send; make a channel; Esc | no mouse; focus returns to the message box after each dialog |
| E1-18 too long, empty | paste one character over the limit; send spaces | says how many characters too long, keeps the text; nothing is sent |
| E1-19 fast typing | 20 messages with Enter, as fast as Playwright types | all 20, in order, once each, on both pages |
E1-20 was about plain HTTP on a network. M2.5 takes it away: E7-10 says what happens there now.

**E2: `e2e/threads.spec.ts`, `reactions.spec.ts`, `people.spec.ts`, `mentions.spec.ts`, `direct.spec.ts`, `presence.spec.ts`**

| Id | Steps | Asserts |
|---|---|---|
| E2-01 thread | Sanne replies to Ben's message; Ben opens the thread; Sanne replies again; Ben reloads | the reply count is live; the second reply arrives in the open thread; the address reopens it |
| E2-02 reactions | Sanne, Ben and Cara add the same emoji; Ben takes his off | the count goes 1, 2, 3, 2 on all pages; my own is marked; the names are readable |
| E2-03 mention | Sanne types `@be`, picks Ben with Enter, sends; Cara has the same channel | Ben's channel shows a mention badge, Cara's only unread; `@ben` inside a code block gives no badge |
| E2-04 W direct message | Sanne opens Ben from the people list and writes; opens it again; Sanne starts one with Ben and Cara | it appears for Ben live; the same conversation the second time; Cara never sees the first |
| E2-05 typing | Sanne types; stops; types and sends | Ben sees "Sanne is typing"; it goes away by itself, and at once on send |
| E2-06 presence | Ben closes his only page; opens it | Sanne sees away, then active |
| E2-07 notify levels | Ben sets `#general` to mentions, then none; Sanne posts and mentions; Ben has a second tab | badges follow the rules in contract.md; the second tab shows the new level |
| E2-08 deleted root | Sanne deletes a message with replies while Ben reads the thread | a "message deleted" line stays; the replies stay |
| E2-09 W phone thread | open a thread, reply, Back | full screen; returns to the same place in the channel (within 2 px) |
| E2-10 keyboard only | move to a message, react, open its thread, reply, Esc | works; focus returns to that message |

**E3: `e2e/uploads.spec.ts`, `files.spec.ts`, `search.spec.ts`**

| Id | Steps | Asserts |
|---|---|---|
| E3-01 W upload three ways | pick, paste and drop a file each; send with text | progress shows; Ben sees them live; what Ben downloads has the same sha256; the images' space is reserved, so nothing jumps |
| E3-02 too large | the server runs with `MOOT_MAX_UPLOAD=1000000`; add a 2 MB file and a small one | names the file and the limit; the text and the small file stay and can be sent |
| E3-03 upload breaks | drop the connection half way; try again | the file shows as failed with "Try again"; the second try works; one file is sent |
| E3-04 not shown in place | send an SVG with a script, and an HTML file; click each | both download; no page runs them |
| E3-05 private file | Cara opens the address of a file in `#money`; Ben opens it, leaves the channel, opens it again | Cara gets "not found"; Ben too after leaving |
| E3-06 search | search a word; narrow by channel, person and date; open a result | results show the word marked; the result opens in its place in the conversation, marked |
| E3-07 search keeps secrets | Cara searches a word that is only in `#money`; then `"`, `NEAR(`, `*` | no result and no hint that there is one; no error |
| E3-08 delete a file | Sanne deletes her file | Ben sees it go, live; its address says "not found" |
| E3-09 phone and keyboard | search on a phone; search, move through results and open one with keys only | works in both |

**E4: `e2e/agents.spec.ts`**

| Id | Steps | Asserts |
|---|---|---|
| E4-01 CLI and browser | Ben makes a token in settings; `moot login`; `moot send`; `moot watch --mentions`; Sanne mentions Ben | the token shows once and never again; Sanne sees the message live; `watch` prints one line |
| E4-02 bot | Sanne makes a bot and a token; the bot posts | marked as a bot; Ben's settings have no bots page |
| E4-03 incoming webhook | make one; `POST {"text":"built"}`; delete it; post again | shows live under the webhook's name; the second post gets 404 |
| E4-04 outgoing webhook | the test runs a small HTTP server; Sanne posts | the event arrives; its signature checks out; when the receiver is down, chat is not slowed |
| E4-05 MCP | a script lists channels and sends through `/mcp` | Sanne sees the message live, under the token's owner |
| E4-06 revoked token | revoke while `moot watch` runs | `watch` ends with exit code 3 |
| E4-07 a bot changes | Sanne gives a bot another name, picture and status, deactivates it, and brings it back; Ben looks at its profile | he sees each of them live; its token stops at once; after Reactivate it needs a new one |

**E5: `e2e/admin.spec.ts`, `notify.spec.ts`**

| Id | Steps | Asserts |
|---|---|---|
| E5-01 profile | Ben changes name, picture and status | live for Sanne, on old messages too |
| E5-02 roles | Sanne makes Ben an admin, then a member; Cara opens the admin address | Ben's admin pages come and go live; Cara gets "not found"; over the API, the last owner cannot step down (409) |
| E5-03 a deactivated user | Sanne deactivates Ben, who is in two workspaces, while he has a page of each open | that of this workspace shows the page of ui.md, 5.14, and its button leads to the other, which goes on; the invite he joined with, opened signed out, says that it was cancelled; his messages stay, marked; `@ben` is no longer offered; reactivating lets him in |
| E5-05 sessions | Ben is signed in on two browsers; ends the other | that browser goes to sign in |
| E5-07 push | allow notifications; turn push on; deliver a push to the service worker with the DevTools command `ServiceWorker.deliverPushMessage` | `push.keep` was called; `getNotifications()` has one that names the person and channel and carries the message's address. This test allows service workers, and replaces `PushManager.prototype.subscribe`, because the real one needs the browser maker's push service. The made-up endpoint is `https://fcm.googleapis.com/fcm/send/test`, and nobody writes to Ben, so the server sends nothing. To know that the push arrived, wrap `registration.showNotification` in the worker and wait for the call |
| E5-08 push for one workspace | Ben is in two; he turns push on in one | the other says off; the browser has a subscription with the scope of the first only; signing out takes it away, and the notifications that are still shown |
| E5-09 install as an app | read the manifest and its icons | valid; all icons load; starts at `/`, with the scope `/`, and opens the workspace one had last |

**E6: `e2e/day.spec.ts`**

| Id | Steps | Asserts |
|---|---|---|
| E6-01 W a day | Sanne on a desktop, Ben on a phone, Cara with keys only: 40 steps across every feature | all three end with the same messages, counts and unread marks as a fresh `client.boot` |
| E6-03 upgrade | start the last released binary, chat, stop; start this one on the folder | all there; a tab that was open all along reconnects, can still send, and opens the emoji picker and Settings |
| E6-04 twenty people | four browsers, one on a phone, and sixteen programs with live streams in one channel; each sends five | all 100 in the same order, once each, on every page and every program stream |

E6-04 leaves most of the clients as programs so a small runner spends its time on moot, not on drawing twenty browsers.
The local [Worker stream checks](../../scripts/check-streams.mjs) also send the same burst without browsers and check every stream.

**E7: `e2e/workspaces.spec.ts`, `passkeys.spec.ts`, `allow.spec.ts`, `places.spec.ts`**

| Id | Steps | Asserts |
|---|---|---|
| E7-01 W two workspaces | Sanne makes "Other" from the menu; writes in both; switches back and forth | each has its own channels, people and drafts; the address says where one is; one comes back to the conversation one had there; Back works |
| E7-02 something new elsewhere | Sanne is in both and reads "Test"; Ben, who is in "Other" only, writes to her there | the dot shows when her tab is shown again and in a minute at most; the menu has the pill at "Other"; it goes when she has read it |
| E7-03 W join with an account | Ben, signed in, opens an invite of "Other" and presses Join | he types no name and makes no second account; Sanne sees him live |
| E7-04 W signing out | Sanne has a page of each workspace open and signs out in one | both go to sign in, at once |
| E7-05 the wrong workspace | Ben, who is only in "Test", opens `/other/c/1`, then `/nothing/` | word for word the same page, with a way to his workspaces |
| E7-07 a second device | Ben makes a link in Account; opens it in another browser; makes a passkey there; signs out and in with it; removes the first passkey | the link works once; Account lists two, named after browser and system; the browser of the removed one is signed out |
| E7-08 the last passkey, and a fresh one | Ben has one passkey; 11 minutes later (`@clock`) he presses Add a device | the last one has no Remove; "Use your passkey again" comes first, and Cancel makes no link |
| E7-09 lost everything | Sanne, a server admin, makes Daan a server admin; he makes "Other", Ben joins it, and she takes the role away again; then she makes a link for Ben in the server's settings, and Daan, the owner of "Other", looks for such a thing | Ben gets in and makes a passkey; Daan finds none, and the operation refuses him |
| E7-10 where passkeys cannot work | open a link at `http://127.0.0.1:<port>`; then `/login`, `/setup#…` and an invite on `server.lanUrl`; then the same at `http://moot.localhost:<port>`, which is secure and not moot's address; then with `PublicKeyCredential` taken away | the first lands on `localhost` with its token; the others say what is needed and how to get it, and use no link up |
| E7-11 the demo | `/login` of the demo: go in as Priya; the same page on a server with a data folder | she is in; the other has no such list |
| E7-12 an invite, signed out | Cara has an account: she opens an invite of "Other", signs in with her passkey, joins | the page came back to the invite after signing in; she makes no second account |
| E7-13 a login provider | the test runs a small provider at another name; Cara opens an invite and presses "Sign in with Stroopwafel ID"; signs out; signs in with it on `/login`; 11 minutes later (`@clock`) she presses "Make a passkey here"; then disconnects the provider; signs out and tries it again | she types only her name and handle; she is sent there first and comes back to the page; the passkey is made; after Disconnect the page says that no account is connected |
| E7-14 connecting one | Ben has a passkey: he connects in Account, signs out, comes in with it. Dan, who has no account, presses it on `/login`. A server without the settings | Ben is Ben; Dan is told that he needs an invite, and gets in nowhere; the other server has no such button, on `/login`, on an invite or in Account |
| E7-15 what a token may do | Daan, an admin, makes one that can manage for 1 day, and one that can write; with each a program deletes a message of Sanne | the list says until when; the first asks for `sure`, and does it; the second is told where to make another one |
| E7-16 a person says yes | a program with a token of Sanne that may manage asks for a webhook into `#general`; Sanne opens the link, signs in, and presses Allow | the page says who asks for what, and "Done."; the program gets the address and posts with it; the secret is nowhere on the page |
| E7-17 and says no | the same, and she presses Enter | "Nothing happened."; the program hears that somebody said no; there is no webhook |
| E7-18 a token of the server | Ben, who is no server admin, comes to `/account/tokens` from Settings, Access tokens; makes one; `moot login` at the server; `moot account update --handle`; `moot workspace list`; revokes it | his new handle is on Sanne's page live; the list is refused, "Only a server admin can do this."; after Revoke the next command says to sign in again |
| E7-19 a workspace is deleted, and comes back | Sanne deletes "Other" at `/server/workspaces`, with her passkey, while Ben has it open; then she restores it | Ben's page says that there is no workspace here for him, and `/` who deleted it and until when it can come back; after Restore he opens it, and every message is there |
| E7-20 what only the command line could | Sanne puts a bell back to "As in my settings"; searches between two days; makes an outgoing webhook with a name; opens notes to herself, from New message and from her own profile; makes an invite for 3 days and 2 people; turns notifications off on all her devices | each is as `moot` shows it; her other browser, which had them on, is off when moot opens there |

`e2e/places.spec.ts` has E7-20, and one step for each row or field that no other test comes by. The check of 4.1 needs them.

`e2e/restored.spec.ts` has no scenario. It has a browser that keeps the page one leaves and shows it again at Back, as everybody's does and
Playwright's own does not: such a page loads again (ui.md, section 3).

E6-03 finds the last released binary by itself, in this order:

| | The binary |
|---|---|
| `MOOT_LAST_BIN` is set | that one, on every system |
| macOS | the installed Homebrew one, `$(brew --prefix)/bin/moot`: the last released version until step 10 of the next release |
| Linux, CI | `/usr/local/bin/moot` out of `ghcr.io/helico-tech/moot:latest`, with `docker create` and `docker cp` |

With none of them the test is not skipped (section 11). It fails with one line: "E6-03 needs the last released moot. Set
MOOT_LAST_BIN to it, or leave this test out: just e2e --grep-invert E6-03".

Web Push's encryption and sending are Rust tests: `ops/push.rs` writes a subscription for a local receiver straight
into the store, because `push.keep` takes only the browser makers' hosts, and decrypts the body with the test's
own key. The server looks at the host again before it sends, so a `TestServer` lets every host through; `Options { real_pushes: true }`
does not.

## 5. Demo data

`moot serve --demo` runs a made-up team in memory. It serves people who want to look, `just dev`, the
screenshots and the speed checks. It lives in `crates/moot-server/src/demo.rs`, with its files in
`crates/moot-server/demo/` (under 500 KB in all, drawn for moot, no photos of people).
It has two workspaces, so that the switcher can be seen.

- It is made by **calling the operations** as those people, with the clock set back. So it cannot hold
  a state that the product cannot make. Only the people are written straight into the stores. They have no real passkey: one signs
  in with `auth.demo`. Sanne has two rows of made-up ones, for the page that lists them.
- Nothing is random. Texts are written by hand, in a fixed order.
- It makes no request to anyone: outgoing webhooks and Web Push are stored and shown, but never sent.
- It prints `Open http://localhost:<port> and pick somebody.` There one goes in as any of them.

**The team: Stroopwafel Software**, at `/stroopwafel`, a company that makes an app for invoices. The accounts are those of the first eleven.

| Handle | Name | Why |
|---|---|---|
| `sanne` | Sanne de Vries | the owner, and the server admin; screenshots are hers unless the catalogue says so |
| `daan` | Daan Visser | admin, active |
| `priya` | Priya Nair | active, with a status: "In the office" |
| `bram` | Bram Jansen | away |
| `aiko` | Aiko Tanaka 田中愛子 | Japanese text |
| `sam` | Sam O'Neill | an apostrophe |
| `fleur` | Fleur Daniëls | accents |
| `omar` | عمر حداد | a right-to-left name |
| `lee` | Lee | one word |
| `jeroen-van-oldenbarnevelt` | Jeroen van Oldenbarnevelt-Hoogendoorn | long |
| `noor` | Noor el Amrani | deactivated; her messages remain |
| `deploys-bot` | Deploys | the bot of the incoming webhook into `#deploys` |

Sanne, Daan, Priya and Bram have a picture (drawn); the others have initials.

| Channel | Holds |
|---|---|
| `general` | with a topic; the long conversation: 240 messages over nine days, see below |
| `platform` | pictures: one wide, one tall, one very wide (4000×300), four in one message |
| `website` | 3 unread, 1 mention of Sanne; a code block of 20 lines with one of 140 characters |
| `deploys` | 128 unread from the bot: bold and no pill; opens at the "New" line. (The `99+` pill is in `kit/lists`) |
| `random` | notify level none, with new messages; everyone and the bot are in it |
| `customer-support-and-refund-requests-europe-2026` | a long name |
| `ideas` | empty |
| `money` | private: Sanne, Daan, Fleur |
| `hackathon-2025` | archived |
| `design` | Sanne is not in it; for browsing |

| Direct messages | Holds |
|---|---|
| Daan | 1 unread, a PDF, a ZIP and a sound file |
| Priya and Bram | three people |
| Jeroen | a long name, a file with a name of 120 characters |
| Noor | from before she was deactivated |

Also: one outgoing webhook; 2 tokens and 3 sessions of Sanne; 2 open invites, one made by Priya; and at least 5 messages
with the word "export" in 3 channels, a thread and a direct message; two of them by Daan in the last 30 days.

`general` contains, in its newest 60 messages: several in a row by one person; a day line; every
supported mark; a link of 300 characters; a message of only emoji; one of 3 000 characters; one in
Japanese and one in Arabic; an edited one; a deleted one whose thread remains; a mention of Sanne and
one of Daan; one with 12 different reactions, two of them Sanne's; `<script>alert(1)</script>` as text; a
thread with 14 replies, on a message by Sanne, and one with a single reply; a message by Noor.

**Canal Rowing Club**, at `/canal-rowing`: Vera Lindqvist (`vera`, its owner, in no other workspace), Daan, a member, and Sanne, a
member, with another name there: "Sanne (cox)". `general` with 12 messages and one mention of Sanne, and `boats` with 3 unread. So the
switcher has a pill, and Priya, who is only in Stroopwafel Software, has no switcher.

**Time.** Every message is an offset back from the clock at start ("3 days and 5 h 18 min ago"). With
the real clock, the demo looks recent. For screenshots, `MOOT_TEST_NOW=1773325800000` (Thursday
2026-03-12, 14:30 UTC) fixes the server and `page.clock.setFixedTime` fixes the browser. Then two runs give the
same screens. The demo sets presence as in the table above, and it stays so with no socket open. Typing
is set by the test.

## 6. The screenshot suite

`just shots [filter]` photographs every row of the screen catalogue in ui.md into `target/shots/`, runs
the UX scan on each, and exits 1 when the scan finds anything. The filter is any part of an id:
`just shots conversation`, `just shots loading`.

**The catalogue.** ui.md has a table under the heading "Screen catalogue". The first cell of a row is
the id, in backticks: `<screen>/<state>`, both in kebab-case (`conversation/long`,
`conversation/thread-open`, `signin/failed`). `e2e/shots/screens.ts` has one entry per id that is
built. A unit test compares the two (section 3).

```ts
export const screens: Screen[] = [
  { id: "conversation/long", path: "/c/general" },             // of /stroopwafel; `at: "server"` for a page of the server
  { id: "conversation/reconnecting", path: "/c/general",
    reach: async (page, server) => { await page.waitForLoadState("networkidle"); await server.stop(); await expect(page.getByText("Reconnecting")).toBeVisible(); },
    allow: [/ERR_CONNECTION_REFUSED/] },
  { id: "setup/empty", server: "empty", path: (s) => s.setupLink },
];
```

The camera's browser has no service workers, but for a screen with `workers: true`.

| Matter | Rule |
|---|---|
| Server | each screen and size gets its own new `moot serve --demo` (or an empty one), because opening a channel changes what is unread |
| Getting there | sign in over the API (on the demo team as Sanne, unless the entry says `as`; `as: "nobody"` stays signed out), open `path`, wait until it is settled, then `reach` clicks and types as a person would. Never by setting state inside the app |
| States that need a fault, or an answer that the demo cannot give | `page.route` (slow, 500, that answer), `server.stop()`. Loading states hold the answer back until the picture is taken. A state that needs seconds to pass uses `page.clock.runFor` |
| Sizes | `desktop` 1440×900 at 1× (at `SHOT_SCALE` when it is set, which only `just site` does), `phone` 390×844 at 2× with touch |
| Themes | the state is reached once per size; light is taken, then `page.emulateMedia` flips to dark in place |
| Settled | fonts loaded, images complete, nothing `aria-busy` (unless it is a loading state), the mouse at 0,0 |
| Picture | the window, not the full page, except the `kit` rows (at 1× where 2× is higher than the 16 384 px that Chromium can draw); animations off, no caret. A scrolled state is its own row |
| Random text | links and tokens are the only random text. A screen that shows one replaces it in that call's answer with `demo-link-not-real` |
| Width sweep | `signin/empty`, `conversation/long`, `conversation/thread-open`, `search/results` and `settings/profile` (each once it is built) are also scanned, without a picture, at 320, one below and at each breakpoint of ui.md, 1024 and 1920 px |
| In between | `conversation/people`, `conversation/long` and `conversation/thread-open` are also photographed at 900×900, light and dark, as `<screen>--<state>--middle-<theme>.png`. They belong to the same row, and the visual designer reads them |

**Files**

| File | What |
|---|---|
| `<screen>--<state>--<size>-<theme>.png` | `conversation--thread-open--phone-dark.png` |
| `index.html` | the contact sheet: one row per state, its four pictures side by side, findings first |
| `sheet-<size>-<theme>.png` | four overview pictures of every state, to judge the screens as one family |
| `manifest.json` | per picture: `id`, `size`, `theme`, `file`, `sha256`, `text` (what the page says), `findings` |

A run with a filter replaces the pictures of its own rows and keeps the others, so these files always hold every screen. A picture whose
screen is gone is removed, and a screen that could not be photographed has none: the old one never passes for it.

The binary without the web app, for `no-ui/page`, is moot built with the feature `no-ui` of `moot-web`, which leaves
`ui/dist` out. `just shots` builds it beside the whole one, as `target/debug/moot-no-ui`.

`sha256` tells the review which screens changed between two runs. It never fails anything: moot has no
pixel baselines (vision.md). `target/` is not committed.

## 7. The UX scan

`e2e/shots/scan.ts` runs in the page after each picture. It finds things by role and `data-slot`. The checks marked
"new" are not in the web spike's scan yet. `contrast` and `unnamed` are axe's (`@axe-core/playwright`, tags `wcag2a`,
`wcag2aa`, `wcag21a`, `wcag21aa`); the rest is our own. It prints
`UX scan: nothing found.` or one line per finding: `- [conversation/long phone-dark] cut: "Notify
me" — its label is cut off`.

| Check | Finds | Threshold |
|---|---|---|
| `covered` | a control with a corner under something else | any of four points, in from the corners by 4 px, or by 0.3 × the corner radius and 1 px, whichever is more. A round button is one of the good pages |
| `overlap` | two controls on top of each other | more than 2×2 px |
| `offscreen` | a control, heading, dialog or menu past the window's edge, outside anything that scrolls. Not on the page behind an open dialog: that is held still, and moves again once the dialog is closed | more than 1 px |
| `sideways` (new) | the page itself scrolls sideways, or its `main` | `scrollWidth` > `innerWidth`, or the width of the `main` |
| `icon` | an SVG with no drawing, or a speck | smaller than 3×3 px on a 16 px grid |
| `cut` | a control's label cut off; text cut with no ellipsis; an ellipsis whose full text is not in `title` or the accessible name. The window cuts too, where the page does not scroll, but not behind an open dialog | more than 1 px |
| `unnamed` | a control or image with no accessible name, and axe's other findings. The invisible stops that Base UI puts around an open list are excepted: they hand the focus on | any |
| `twins` | two controls with one name that are not each in their own row, list item or group | any |
| `clipped` | a menu, list or dialog cut off by its container | less than 95 % visible |
| `stacked` | two dialogs at once. The image viewer is not counted: its bin asks on top of it | more than one |
| `target` (new) | a control that is hard to hit. Links inside message text are excepted | under 44×44 px on the phone, 24×24 px on the desktop |
| `contrast` | text or a placeholder too faint on what is behind it, or text on a gradient. Disabled controls are excepted. What axe leaves open, such as a single digit, we measure ourselves | under 4.5:1; under 3:1 from 24 px, or 18.66 px bold. (Icons, ring and controls: the token test of section 3) |
| `small` (new) | text too small | under 11 px |
| `zoom` (new) | a field that makes a phone zoom in | under 16 px on the phone |
| `broken` (new) | an image that did not load; `undefined`, `null`, `NaN`, `Invalid Date` or `[object Object]` as a word, also in a field. Message text and a draft in the composer are excepted | any |
| `blank` (new) | a visible main area, region or dialog with no text and no control | any |
| `jump` (new) | things that move while the page settles | layout shift over 0.02 |
| `focus` (new, desktop) | Tab through up to 60 stops: a stop with no visible ring, with a side of the ring cut off, hidden, or outside an open dialog | ring under 2 px or under 3:1. The composer may show it by a border that reaches 3:1 |
| `edge` (new) | the left edges of header, messages, dividers and composer that are not on one line; names, text, the box of an edit, chips and thread lines that are not on one | more than 1 px |
| `size` (new) | a part with another height or width than ui.md says: header 52; sidebar row 28; control 28, 32 or 40, phone 44; dialog 480, 400 or 560 (not the image viewer, which has all of the window) | more than 1 px |
| `type` (new) | text whose size, line height or weight is not in ui.md's table, or Inter not loaded. The row `code` is for the monospace font alone. Initials in an avatar and a message of only emoji are excepted | any |
| `token` (new) | a colour or a corner radius that is no token | any |
| `notch` (new, phone) | a control or a text under the notch or the home bar, when moot runs from the home screen: 59 px at the top and 34 px at the bottom, as Chromium's `setSafeAreaInsetsOverride` makes them. After the pictures, so these do not change. What scrolls may pass under them, when it comes out at the end of its list | more than 1 px |
| `console` (new) | console errors, uncaught errors, content-security-policy reports, failed requests | any that `allow` does not name |

**The names it looks for.** A part without its name is not measured, so whoever builds the part gives it the name. A component of
[ui.md, section 4](ui.md#4-components) has its own name as `data-slot`.

| `data-slot` | On | For |
|---|---|---|
| `page-header` | the header of a pane | `size`, `edge` |
| `nav-item`, `button`, `icon-button`, `input`, `select` | the part whose height ui.md gives | `size` |
| `popover` | the popover: its role is `dialog`, but it is no dialog | `stacked`, `size` |
| `image-viewer` | the image viewer: a dialog that has all of the window | `stacked`, `size` |
| `list-row` | a row that is no `li` | `twins` |
| `avatar` | the face, round it all | `type`, `token` |
| `message`, and in it `message-author`, `message-text`, `message-files`, `message-reactions`, `message-thread` | each part whose left edge counts | `edge`; links and words in `message-text` are a person's own (`target`, `broken`) |
| `message-emoji` | the text of a message of only emoji | `type` |
| `composer` | its frame | `focus`, `edge`, `token` (22 px corners on a phone) |

A scrim has `role="presentation"`, as Base UI gives it: what lies under it, or under a menu or a dialog, is covered on purpose.

Rules:

- The scan passes only with "nothing found". There is no list of accepted findings.
- `scan.spec.ts` keeps a small bad page and a small good page per check. The bad one must be found and
  the good one must not.
- A check changes only when it is wrong about a good screen: in a commit of its own, with that screen
  added as a good page. Never in the commit that needs it to pass.
- The scan does not judge looks. That is section 8.

## 8. The designer review

An orchestrator runs this at the end of each milestone. It decides the milestone's `design` gate.

### 8.1 Roles

Every role is an agent with a new context. They run on Opus 5.6.

| Role | Does | Gets | Never gets |
|---|---|---|---|
| Visual designer | reads every screenshot against the quality bar in ui.md. One agent per 8 catalogue rows (32 pictures), whole screens together; one more reads the four overview sheets for consistency | ui.md, its pictures, `manifest.json` without `text`, the output format | the code, the diff, commit messages, the round number, earlier findings |
| Interaction designer | uses the running app | ui.md, vision.md, two addresses (a `--demo` server and an empty server with its setup link), the missions, a Playwright starter script. Missions 1, 2 and 11 go to a second agent that gets only the address, the mission and the script: a newcomer has not read ui.md | the same |
| Fixer | fixes findings | the findings, ui.md, AGENTS.md, the repo | the right to change ui.md's quality bar, the catalogue or the scan |
| Orchestrator | splits work, checks answers, merges findings, decides the end | everything | an opinion on looks; it never edits a verdict |

A fixer never reviews, in any round. The agent that built a screen never reviews it.

### 8.2 Before a round

`just ci`, `just e2e` and `just shots` are green and the scan says "nothing found". A designer's time is
not spent on what a machine can find.

### 8.3 The visual designer

The instruction, in full:

> You are a visual designer with high standards. The bar is the quality bar in ui.md. Open every
> picture on your list, one by one. For each catalogue row, compare its four pictures: light, dark,
> desktop, phone. Look for: alignment to the grid, uneven spacing, weak hierarchy, crowded or empty
> areas, text that wraps badly, long names, right-to-left text, dim text, colours that mean two things,
> icons that differ in weight, a dark theme that looks like an inverted light one, a phone screen that
> is a squeezed desktop, words that a newcomer would not understand. Ask of each: would you put this
> picture on the product's home page? If not, say what stops you: as a finding when it matches an item of
> the quality bar, else in `weakest`. Judge what you see. Do not guess at the code.

The answer is JSON:

```json
{
  "verdicts": [
    { "id": "conversation/long", "verdict": "pass", "seen": "Can you bring the blue frame",
      "weakest": "the day line is a little loud" }
  ],
  "findings": [
    { "id": "conversation/long", "size": "phone", "theme": "dark", "severity": "major",
      "what": "Two reactions wrap under the time and touch the next message",
      "where": "third message from the top, around x 60, y 412",
      "fix": "4 px gap above the reaction row; wrap inside the text column",
      "rule": "ui.md, item 3" }
  ]
}
```

- `verdict` is `pass` or `fix`. `fix` needs at least one blocker or major finding.
- `seen` is a few words copied from the picture. `weakest` is required on a `pass` too: a reviewer that
  finds nothing at all has not looked.

| Severity | Means | Example |
|---|---|---|
| `blocker` | a person cannot do or read something, or would think that it is broken | the send button is hidden behind the keyboard |
| `major` | a person would notice, and trust the product less | text columns of two messages do not line up |
| `minor` | a designer would notice | a gap of 7 px where Anatomy says 8 |
| `polish` | could be better; nothing is wrong | the empty state could say what the channel is for |

**A blocker or major names an item of ui.md, section 11, and matches that item's own column.** A finding that
matches no item is minor or polish, however strongly it is felt. The orchestrator lowers one that breaks this
rule. This is what makes the loop end.

### 8.4 The interaction designer

The instruction, in full:

> You are an interaction designer. You have never seen this app. Use it, through a real browser, as the
> missions say. Do not read the code. When you are unsure what to do, that is a finding: write what you
> expected and what you saw. Take a picture of every problem. Text that a person typed must never be
> lost. Every action must show within 100 ms that it was taken.

| Mission | From | Do |
|---|---|---|
| 1 First run, owner | M1 | empty server, setup link, name the workspace, make a passkey (from M2.5), find out how to invite someone, write a first message. Under two minutes, using only what the screen says |
| 2 First run, invited | M1 | open an invite on a phone, join, understand where you are, answer someone |
| 3 Keyboard only | M0 | no mouse at all: everything mission 5 does, plus the switcher, every menu and every dialog. Always know where the focus is |
| 4 Sizes | M0 | drag the width from 320 to 1920 px and back in steps of 40, with text in the message box, a thread open and a dialog open. Nothing is lost, jumps or overlaps; heights of 500 and 1200 px too |
| 5 A normal morning | M1 | as Sanne on the demo: catch up on unread, answer, react, start a thread, write to someone, find an old message, share a photo |
| 6 Slow network | M1 | 400 ms delay and 50 KB/s (`Network.emulateNetworkConditions`): is it clear what is happening? |
| 7 Failing network | M1 | go offline while typing; send; have `message.send` answer 500; restart the server. Errors in plain words, no lost text, it recovers by itself |
| 8 Two people | M1 | two browsers, fast back and forth; one scrolled up; one in a thread |
| 9 Wrong turns | M0 | Back, reload and Esc at every layer; double clicks; old links; empty forms |
| 10 Too much | M1 | paste 5 000 characters; 20 lines of code; ten files; a very long name |
| 12 Two teams | M2.5 | as Sanne on the demo: find out what is new in the other workspace, answer there, come back; make a third workspace; get your phone signed in |
| 11 Agents | M5 | make a token and get the CLI and an MCP client talking, using only what the screen says |

A mission skips the steps whose features are not built yet. The answer uses the same `findings`, each
with `steps` (how to see it again) and `picture` (a file in `target/review/`), and in place of `verdicts`:

```json
{ "missions": [ { "mission": 3, "result": "done", "seconds": 140, "stuck": ["could not reach the emoji picker"] } ] }
```

`result` is `done`, `done with help` (it had to guess or look elsewhere) or `failed`. `failed` needs a
blocker, `done with help` a major.

### 8.5 The loop

1. **Review.** All designers run at the same time.
2. **Check the answers.** The orchestrator refuses an answer, and asks again with a new agent, when: a
   row on the list has no verdict; `seen` is not in that row's `text` in `manifest.json` (spaces and
   letter case ignored); a finding lacks a field; a `fix` has no finding.
3. **Merge.** The same problem in several pictures becomes one finding. When two designers disagree on
   severity, the higher one counts. Findings get ids: `R1-01`, `R1-02`, …
4. **End?** With no blocker or major left, the gate passes. Go to step 7.
5. **Fix.** Fixers take blockers and majors, and minors in the files they touch anyway. A problem seen on
   several screens is fixed in `components/ui/` or the tokens. One commit per finding, with its id. The
   answer per finding: `{ "id", "result": "fixed" | "disputed", "commit", "note" }`. A disputed finding
   goes to the owner and counts as open until the owner decides; the fixer does not close it.
6. **Shoot again.** `just ci`, `just e2e`, `just shots`, then the next round from step 1 with **new
   agents** and this list: every row with a picture whose `sha256` changed, every row with an open
   finding, and a quarter of the rest (at least five, those not seen for the longest first). Missions 1
   and 3 always run again; the others when they had a finding. After a visual designer has given its
   answer, and only then, it gets the old findings on its rows with the old and new pictures and
   answers `gone` or `still there` for each.
7. **Record.** Write the record (8.6). Set the gate: `node scripts/progress.mjs gate M1 design pass`.

At most **three rounds**, and one extra round of fixing and checking when a blocker or major is still open
after the third. With none left after it, the gate passes and the milestone is released. Is one still open
then, the gate is `fail`, the open findings go to the owner with their pictures, and the milestone is not
released until the owner decides. Minor and polish findings that remain become one issue in `work/issues/` per milestone.

**Why nobody grades their own work.** Each round has new agents. A designer is not told that there was an
earlier round, what changed or which rows were picked because of a fix. It reviews blind first and looks
at old findings after. The orchestrator compares; the fixer never says that something is fixed well.

### 8.6 The record

`work/design-review/<milestone>.md`, committed:

```markdown
# Design review: M1

Commit 1a2b3c4 · 2026-03-12 · 2 rounds · result: pass

## Screens
| Screen | Desktop light | Desktop dark | Phone light | Phone dark | Last round | Weakest point |
|---|---|---|---|---|---|---|
| conversation/long | pass | pass | pass | pass (R1-01) | 2 | the day line is a little loud |

## Missions
| Mission | Result | Seconds | Stuck on |
|---|---|---|---|

## Findings
| Id | Screen | Size, theme | Severity | What | Result |
|---|---|---|---|---|---|
| R1-01 | conversation/long | phone dark | major | reactions touch the next message | fixed in 5d6e7f8, gone in round 2 |

## Open
Nothing, or one line per finding with the owner's decision.
```

Every row built so far is in the first table. A row without a verdict means the review is not done.

## 9. Security tests

They make up the milestone's `security` gate, with the `/security-review` of the milestone's changes.

### 9.1 The access matrix

`access.rs` calls every operation as every actor and compares the answer with what the table and one
line per operation say. That line is `fn rule(id: &str) -> Rule`, a `match` with no catch-all for unknown
ids: a new operation without a line fails.

Actors: `nobody` (no session), `gone` (the session of a user who is deactivated here), `elsewhere` (an owner of another
workspace), `server_admin` (a server admin who is in no workspace), `foreign` (a token of another workspace), `outsider` (a member
who is not in
the channel), `inside` (in the channel), `author`, `bot` (in the channel), `admin` and `owner` (neither
in the channel).

| Rule | Operations | Allowed |
|---|---|---|
| `Anyone` | `server.info`, `auth.start`, `auth.finish`, `auth.use_provider`, and those with a link or setup token | all; the link's own checks are in 9.5 |
| `Account` | those with who = `account` in the spine | every person with a session, `gone`, `elsewhere` and `server_admin` too, each for their own; a token of the server that may do what the row needs. No token of a workspace |
| `ServerAdmin` | those with who = `server admin` | `server_admin`; not `owner` and not `admin` |
| `SignedIn` | those with who = `member` in the spine | all but `nobody`, `gone`, `elsewhere`, `server_admin` and `foreign` |
| `Admin` | those with who = `admin` | `admin`, `owner` |
| `Person` | `presence.set` | all signed in but `bot`, which gets 403 |
| `SaysYes` | the rows with `passkey` and with `browser`, together with their own rule | as that rule, with a session; at `browser` it gets `needs_person` too. The same person's token that may manage gets `needs_person` with `open_url` and `question`, and nothing happened. A bot gets 403, "A bot cannot do this." |
| `Session` | `push.keep` and the steps of the server, together with their own rule | as that rule, with a session. A token gets 403, "Only a browser can do this.", at the server too; a token of the other place 401 |
| `Manage` | the rows with `manage`, together with their own rule | as that rule, with a session or a token that may manage. With less the token gets 403, "This token may not do that. …", when its person could |
| `InChannel` | send, react, unreact, typing, mark read, notify, update, add member | `inside`, `author`, `bot`. Someone who is not in it gets 403 for a public channel |
| `CanRead` | show, members, list, file show, join, leave | in a public channel all signed in; in a private one its members only, so not `admin` or `owner` |
| `AdminWhoCanRead` | `channel.unarchive` | `admin` and `owner`; for a private channel only when they are in it |
| `Author` | `message.edit` | `author`; others in the channel get 403 |
| `AuthorOrAdmin`, `CreatorOrAdmin` | delete; archive, remove member | as named. An admin who is not in a private channel gets 404 |
| `Own` | sessions, passkeys, tokens, push, `invite.list`, `invite.revoke` | the person whose thing it is; for invites and bots' tokens also `admin` and `owner` |

Refusals are 401 `unauthorized` for `nobody` and `foreign`, 404 `not_found` in a workspace for `gone`, `elsewhere` and
`server_admin`, with the body of a workspace that does not exist, 403 `forbidden` for too low a role, for someone who is not
in a public channel and for someone who is not the author, and 404
`not_found` for a private channel and everything in it. That 404 has the same body as for an id that
does not exist, so it does not say that the channel exists. After every refusal the database is unchanged.
The event stream is accepted everywhere and then closes with 4401: `signed out` where the others say 401, `deactivated` where they
say 404 for the workspace (contract.md, section 5).

**The levels.** A member, an admin, an owner and a bot each ask every row with a token that may read, one that may write and one that may manage (a bot
has no such one). The rows that depend on what they hit are asked with an admin's three, about somebody else's thing.
At the server a member and a server admin each ask every row and every step with the three tokens of the server, and so they do every row of a workspace, where they are nobody.

Whoever has a token, and nobody, asks each row over MCP too: the code, the words and what changed are the same as over HTTP.

The same matrix covers the ways around operations: `GET /files/{id}/{name}`, the event stream,
`client.boot`, `event.list`, `message.search` and MCP. For each, `outsider` finds no trace of a private
channel: not its name, its members, its messages, its files or its count. An outgoing webhook never carries an event
of a private channel or a DM, and stops when its maker is no longer an admin. No answer but that of `webhook.create` has a part of the
address that it sends to, but for the host, and neither has the log. It reaches nothing in the server's own network, unless a server
admin made it (contract.md, section 8). A push goes only to people the
message is for, and who may still read it when its turn comes.

### 9.2 Text that tries to run

Each string is used as a message, a channel name and topic, a person's name, handle and status, a
workspace name, a file name, a webhook's `text` and a search. Names that contract.md does not allow must
be refused; all others must show as typed. In the browser each payload would set `window.pwned`; it must
stay undefined, no request may leave the server's origin, and there may be no policy report.

```
<script>window.pwned=1</script>
<img src=x onerror=window.pwned=1>
[x](javascript:window.pwned=1)      [x](JaVaScRiPt&colon;window.pwned=1)
[x](data:text/html,<script>window.pwned=1</script>)      [x](vbscript:x)
![x](https://attacker.example/x.png)      [x](//attacker.example)
"><svg onload=window.pwned=1>      ${window.pwned=1}      {{constructor.constructor('window.pwned=1')()}}
\u202Egnp.exe      \u0000      @everyone</b></div></script>
```

The CLI prints text from others with control characters shown as escapes (`\u{1b}`), so a message cannot
drive a terminal.

### 9.3 Uploads

| Try | Must happen |
|---|---|
| names `../../x`, `a/b`, `C:\x`, `a\0b`, `a\r\nSet-Cookie: x=1`, 300 characters | stored under the sha256; the download name is cleaned; no extra header |
| HTML sent as `image/png`; a GIF that is also a script | served with the type found in the bytes or as a download; `nosniff` and the sandboxing policy on every answer |
| an SVG with a script | downloads, never shown |
| a picture with `width=100000&height=100000` | both are null; the server reads nothing of the picture but its first bytes |
| zero bytes; past the limit with a false `Content-Length`; past the limit with chunks | refused; the connection stops at the limit; no file is left in `files/` |
| the connection drops half way; the disk fills up half way | no file and no row is left |
| a file id of someone else's upload, or one already attached elsewhere, in `message.send` | refused as `not_found` |
| the same bytes from two people; one deletes theirs | the other's still downloads |
| a row in `files` whose `sha256` is `/home/…/thesis.txt` or `../../thesis.txt`: its download, `file.delete`, `message.delete`, the clean-up | "That file is gone."; the thesis is still there |
| an 11th upload while ten go on that send a byte now and then; a 21st download | 429, the download after 30 seconds; nobody else is held up |
| all of these again at an `upload_url` | the same |
| an `upload_url` used twice, by two at the same moment, after 10 minutes, after its token was revoked or its person deactivated; a `download_url` of one file with the number of another, for sending, and after its person was taken out of the private channel | 410, and 404 for the last one; one file at most |
| `curl -F file=@plan.pdf`, at both places | refused, with the way to do it; no file is kept |
| a file taken off a message in one tab after another tab has sent it | it stays on the message |
| a download that nobody reads | the connection ends, and one that is read slowly comes whole |
| the words of a deleted message and the name of its file, in the bytes of `moot.db` after a stop | not there |
| an untrusted `.moot` in this folder or above it | commands ignore it and leave its contents alone (`cli.rs`) |

### 9.4 Requests from other sites

`e2e/crosssite.spec.ts` signs Ben in, then opens an attacker's page on another port of the same host
(the browser sends the cookie there) and one on `127.0.0.1` (another site). Each tries a form post, a
`fetch` with `text/plain` and one with JSON, both with credentials, a WebSocket to `/test/api/v1/events`, an
`<img>` of a private file, and moot in an `<iframe>`. Nothing is changed or read, the socket is refused,
and the frame stays empty. Rust tests repeat it with headers: cookie and no `Origin`, a wrong `Origin`,
`Origin: null`, `Sec-Fetch-Site: same-site`. The right `Origin` with no `Sec-Fetch-Site` is accepted:
some browsers leave that header out. A bearer token needs neither.

### 9.5 Links and tokens

| Try | Must happen |
|---|---|
| the setup token after setup; a wrong one | refused |
| an invite that is expired, revoked or used up; two people using the last use at the same moment | refused; one of the two gets in |
| a sign-in link used twice; by two browsers at the same moment; one made before a newer one; one after an hour | refused; one of the two gets in |
| a sign-in link as an invite, an invite as a sign-in link, the setup token as either | refused |
| a sign-in link made before a passkey of that account was removed, before a session of it was ended by hand, or before somebody signed out of it | refused |
| the same three, and a link that a server admin made in that session for somebody else; one that another server admin made | refused; that one works |
| a sign-in link, for anybody, that was open when somebody stopped being server admin | refused |
| a cookie after sign out, after it was ended from another device, and after a passkey of the account is removed in another session, also when a link was used in that browser since | 401 in every workspace; its open event streams close |
| a cookie after deactivation | 404 in that workspace, its stream there closes; the others go on |
| any invite of the workspace that was open when somebody was deactivated, opened signed out | `gone`; no account and no user is made |
| a token after revoking it; a deactivated person's or bot's token; a bot's token whose maker is deactivated or no longer an admin | 401; its open event stream closes; the next MCP call gets 401 |
| a passkey that is removed while a sign-in with it is being checked | 401, no session is written |
| signing in to one moot on `localhost`, then to another on another port, then using the first (from M3) | both stay signed in; neither takes the other's cookie |
| a cookie value as a bearer token, and the other way round, with a token of a workspace and with one of the server | 401 |
| a token of the server after it was revoked; after its person removed a passkey or disconnected the login provider; after 90 days without use | 401 |
| the same token at a workspace, and a workspace's token at the server, over HTTP and MCP | 401 |
| `workspace.create` that waits for its turn while the token that asked is revoked | 401; there is no workspace, and its address is free |
| a thief with a token that may manage asks to end each session of the owner, while the owner signs in and revokes it | every session stays; the token is gone |
| `passkey.delete` and `provider.disconnect` that a token asked for and a person allowed | the token ends with it, and still gets its answer |
| a sign-in link that a token asked for, after 9 and after 11 minutes | works; `gone` |
| two hundred sign-in links that do not exist | the limit of contract.md answers 429; the right person can still get in after it |
| the same from a private address without `MOOT_URL`, with a new `X-Forwarded-For` on each try | it does not help: the 121st is a 429 |
| read the answers of `auth.start`, `auth.finish` and `invite.show` | nothing in them says whether an account, a handle or a workspace exists |
| read the bytes of `server.db`, each `moot.db`, their `-wal` and the server's log after all this | no token, cookie, link or answer of a passkey in clear text, apart from the signing key of an outgoing webhook |

### 9.6 Workspaces and passkeys

`workspaces.rs` has two workspaces, A and B, with the same ids in both: person 2, channel 1, message 5, file 1. So an id that is
looked up in the wrong place finds something.

| Try | Must happen |
|---|---|
| A's member with a session, at every operation and route of B | 404, word for word that of an address that nobody has; nothing in B changed. The stream: accepted, then 4401 `deactivated`, at both |
| nobody, at the same of B and of an address that nobody has | 401 at both. The stream: accepted, then 4401 `signed out`, at both |
| a token of A, or of A's bot, at every operation, `/mcp`, the stream and the files of B | 401; the stream closes with 4401 `signed out` |
| A's invite at B; its hash is in A only | `not_found`; no use is counted |
| ids of B's channels, messages, files, users and tokens, sent to A | A's own thing with that id, or 404: never something of B |
| A's `since` at B's stream | B's events only |
| a stream of A while things happen in B | nothing of B arrives. After a sign-out both close |
| a server admin who is in neither | the address of A is 404; `workspace.list` has names and counts, and no channel, message or person's name |
| an admin and an owner of A, at `account.sign_in_link`, `account.list`, `account.set_admin`, `workspace.create`, and `passkey.*` for somebody else | 403 or 404; the target's passkeys, links and sessions are unchanged |
| the owner of A deactivates somebody who is also in B | their session, passkeys and place in B stay |
| joining A with the handle of A's bot | the person has their handle, the bot has another; the bot's tokens still work |
| an address such as `api`, `Api`, `..`, `%2e%2e`, `a%2fb`, one of 33 characters | refused by `workspace.create`; as a path 404; no folder is made |
| an answer of a passkey with another challenge, origin, port, host name or signature; without user verification; an old answer again; one attempt used twice; one of `auth.start` given to `passkey.finish` | refused, and the attempt is gone |
| a passkey of Ben with the user id of Sanne | 401 |
| `passkey.finish` in another session than its `start` | refused |
| a credential that is registered already, for another account | `conflict` |
| `passkey.start` and every row with `passkey`, 11 minutes after the last passkey | `needs_person`, `prove` is `passkey`, and no `open_url` |
| the same with a copied cookie and `Host: localhost:<port>`, on a server with an https `MOOT_URL`: a session that a passkey opened, and one that a link opened, of an account with a passkey for the real name | the same |
| a copy of the cookie from before "use your passkey again", and one from before a passkey was made in that session | 401 from then on, and a stream that was opened with it closes with 1001 `new cookie`; the browser's own cookie works, and its stream comes back |
| one address, one account and one IPv6 /48 that each start more attempts than there can be of all together | only their own go; somebody who was at the fingerprint prompt meanwhile gets in |
| `workspace.create` that waits for its turn while the session ends, or the role is taken away | 401, 403; no workspace |
| a session that removes the passkey it was opened with, 11 minutes later, with `MOOT_URL` https and passkeys for localhost only | the same |
| `auth.start` and `auth.finish` with `Host: chat.example.com:9999`, another name or an IP address, with and without `X-Forwarded-Proto: https`; the same for each operation that contract.md names there | `invalid`; no attempt is kept and no link is used up; `open_url` in `server.info` names the right address, and is null at the two that count |
| `passkey.delete` for the only one that works here; for one of an old name with none of this name left; for that same one after a new one was made here | `conflict`, `conflict`, removed |
| `setup.finish` twice at once | one account and one workspace |
| a deleted workspace, for each who was in it, with a session and with a token: every operation and route | as an address that nobody has. Its streams have closed with 4401 `deactivated` |
| an owner of A who is no server admin deletes A | 403; it is there |
| joining, or making an account with an invite, while the workspace is deleted before it is their turn | 404; nobody is in it after it was restored, and there is no account |
| an upload under way while it is deleted and restored | 404, and nothing is kept |
| half a request with JSON, to an operation, a webhook and `/mcp`, also from nobody, while it is deleted and restored | restoring does not wait for it. When the rest comes in between, it does nothing |
| the same address made again after a deleted one is gone: tokens, invites, webhooks and addresses of files of the old one | nothing of it works, as if it never was |
| a data folder of 25 days ago put back, with a workspace in it that was deleted then; a clock that jumps a month | it is there for 24 more hours, and can be restored |
| `workspace.delete` and `workspace.create` in a loop, with one account and several tokens | the 11th in a row is `rate_limited` |

### 9.7 Questions

`signing_in.rs` has these in the module `questions`. A question is one that a token of Sanne asked, which may manage ([contract.md](contract.md#a-person-says-yes)).

| Try | Must happen |
|---|---|
| Allow, and then the same call with `question`: once, twice, and after 11 minutes | the same secret twice, and one token was made; then `gone` |
| Allow after the program is gone | it is done |
| what the operation refuses by the time of Allow | nothing is done; the page and the program hear the same sentence |
| `question` with another input; with a default written out; with a name in place of an id | `invalid`; the answer; the answer |
| two holders of one token send the same input, and one question is allowed | only its asker gets the secret |
| `allow.show` and `allow.answer` by somebody else; with a token | `gone`; 401 |
| the token revoked, its days over, the role taken away, between the question and Allow | `gone`, `gone`, 403 or `gone`; nothing is done |
| the token revoked, and a new one gets its id | the old questions stay `gone`, and do not count for the new one |
| the handle belongs to somebody else by then, or somebody has another role than the page showed | `conflict`, nothing is done, and the page shows what is so now. The question ends 10 minutes after it was asked, and not later |
| asked at `localhost` and at the address in numbers, on a server with `MOOT_URL` | the link is at `MOOT_URL` |
| Allow a second after a passkey was used, without a proof; with the proof of another question; with that of `auth.start` | `needs_person`; `invalid`, twice |
| Allow twice at once | one runs |
| a sixth open question; a loop that asks and asks, while the owner revokes the token | `rate_limited`; every question ends with it |
| an id that leads to nothing | `not_found`, and nobody is asked |
| a token called `Allow` with a line break, a person with a name of 80 characters, a webhook called `ok.” Allow it. “` | they show as names, between quotes, on one line |
| an outgoing webhook to a host of more than 80 characters that begins as that of somebody else | the whole host shows |
| read the log and the bytes of the databases after all this | neither secret of a question |

### 9.8 A login provider

`provider.rs` has a small provider in the test, which signs what it is told to. Each of these leaves no session, no account and no
connection, and the browser ends at the page it came from, with the word of [contract.md](contract.md#a-login-provider).

| Try | Must happen |
|---|---|
| another `state`; none; the right one twice; one after 5 minutes; one with the key of `/oidc/start`, and the other way round | `late` |
| the right `state` in another browser: without the cookie, and with that of an attempt of its own | `late`, and the attempt is gone |
| an answer with another `nonce`, issuer, audience, one more audience, a wrong signature, the algorithm `none`, a key that the provider does not have, or one that has expired; one without a subject, or with one of 256 characters; no ID token at all | `failed` |
| another `iss` beside the code | `failed` |
| the provider is down; answers with 500, with 2 MB, with a redirect, or as another issuer | `unreachable`; passkeys go on working |
| an answer with the email address and the name of somebody here, and another subject | `unknown` |
| the same subject at another issuer: the host has changed `oidc_issuer` | `unknown` |
| an invite that was cancelled, or a handle that was taken, while the person was at the provider | no account |
| `provider.start` finished in another session, or after its session has ended; with who is connected with another account | nothing is connected; `taken` |
| `provider.again` as somebody else there; without `auth_time`; with one of 11 minutes ago; with one in the future | not fresh. In the future counts as now |
| signing in with an old `auth_time`, or for who has a passkey, then `passkey.start` | `needs_person`, `prove` is `provider`; and `passkey` |
| the host takes the provider away, or names another one: a session of an account without a passkey, that came from the old one, after 10 minutes | 403 without a field for `passkey.start`, `token.create` and `account.sign_in_link`; after a sign-in link they work |
| `provider.disconnect` without a passkey that works here | `conflict` |
| `to` with another site: `//evil.example`, `/\\evil.example`, `https://evil.example`, a line break | `invalid` |
| read the log, `server.db` and its `-wal` after all this | no code, token, `state`, client secret or email address |

## 10. Speed

`just speed` builds a release binary and prints a table: what, measured, budget. It measures what is built so far and exits
1 past a budget. Both tables are measured up to five times, until each row was within its budget once, and the lowest of each
row counts: other work on the machine can only make a time longer. It runs before each release, on the owner's Mac, and not in CI: shared runners are too uneven.
Two data sets: the demo, and "large", filled through the store in a few seconds: 30 people, 60 channels,
200 000 messages, 5 000 files (rows only; from M3-01, with their table).

On a Mac the browser's table is measured in a Linux container, with Docker (`scripts/webkit.sh --speed`): the same test and the same budgets. A browser on the Mac itself
waits for the screen to draw, and longer when that is locked. That time says nothing about moot. The server's table is measured on the Mac.

| Measured | On | Budget |
|---|---|---|
| start to `GET /healthz` answering | demo, large | 300 ms, 500 ms |
| `client.boot`, 95th percentile | demo, large | 20 ms, 50 ms |
| `message.send`, 95th percentile | large | 10 ms |
| `message.list` of 50, newest and in the middle | large | 10 ms |
| `message.search`, a common and a rare word | large | 50 ms |
| 50 streams open, 20 messages a second for 30 s from all 30 people: from send to the last stream, 95th percentile | large | 200 ms, none lost |
| the server's memory at the end of that | large | 150 MB |
| Enter in one browser to shown in another, 95th percentile of 20 | demo | 150 ms |
| my own message shown after Enter | demo | 50 ms |
| signed in, open the address to messages readable | demo, processor slowed 4× | 1.5 s |
| switch to a channel: seen before, not seen before | demo | 100 ms, 200 ms |
| the longest task while typing 100 characters, and while scrolling `general` to its first message | demo, processor slowed 4× | 50 ms, 100 ms |
| JavaScript and CSS for the first screen, as sent (gzip) | the build | 340 KB, 20 KB |
| going to another workspace, from the press to messages readable | demo | 1 s |
| the release binary | the build | 20 MB |

The longest task is the longest one over 50 ms: a browser reports no shorter ones, and then the table says 0. "Shown" is after the frame is drawn.
The slowed page opens in a browser that has nothing of moot yet.

Settings, search, the emoji set, the image viewer and `/kit` are not in the first screen: they load when first opened. So do the
pages for who is not signed in. The dialogs that make or change something, and the list of all channels, come right after it: once
the first screen has its answers and the browser is idle (`app/later.tsx`). So they still open at once, and they do not count here.
Times are for an Apple silicon laptop. A budget changes only with a line in the commit that says why.

## 11. CI

The jobs are in [release.md, section 4](release.md#4-ci). They need no secrets, so they run for forks too. The goal is an answer within
10 minutes; `just stats` says how long it takes now. That the milestone's gates (`ci`,
`e2e`, `design`, `security`) are `pass` in `work/progress.json` is checked by `scripts/release.sh`, before the tag.

**The log of a release** is tried there too: the job `host` runs `just private`, because what libraries write at `debug` is left out of a release build only.

**Where moot is installed** is tried there and nowhere else, because it needs Linux. `deploy/docker/smoke.sh` starts the image as it is, with a
file mounted, with that file by its name, with a wrong one, and with a secret that it cannot read and then can. `deploy/systemd/smoke.sh` types
the lines of the head of `moot.service`, changes a setting, breaks one, gives a secret with `LoadCredential`, and then does it with the unit of
0.5.0, which is in `deploy/systemd/smoke/`. Both ask the server which address it has, and the command beside it the same.

### Cloudflare checks

For [M5.9](../../work/epics/M5.9-cloudflare.md) the `cloudflare` job of `full.yml` runs when somebody asks for it, and before each release. It needs no deployment credentials. The [JavaScript fixture](../../proof/storage/worker/README.md)
is evidence about storage only. The [local check](../references/worker.md#local-check), `just test-cloudflare`, builds the real workspace crate and checks operation lookup and the API document. It also runs SQLite migrations in both kinds of object, interrupts an upgrade and retries after a restart. It checks FTS triggers, shared Rust search and message pages, typed parameters and read isolation. It runs the native store's 32-writer scenario before and after restart. A callback cannot write between two frames. Live frames must match paged replay, in order, without the refused writes. Only local fixtures enable `worker-checks`. Also run the default release build through signed delivery, push, provider sign-in, diagnostics, deep links, asset compression and a two-build upgrade. Never ship a fixture entry point or test exports.

[Routing checks](../../scripts/check-routing.mjs) use the Worker entry point and private bindings. Seed accounts, sessions, tokens, a private channel and an invite in local fixture objects. Check origin, token scope, private visibility, missing workspaces, switching and retry after a lost join reply. Stop creation between commits, restart workerd, refuse a probe, repeat repair concurrently and observe an actual alarm. Count memberships, events and creation actions. Check deletion, restoration, the grace period after a clock jump, mismatched and missing objects and a lost cleanup reply with other private R2 files beside the target. During interrupted restoration the switcher still works and a wrong key gets the same answer and lookup as for an unknown address. Deletion uses the same session checks as a public call. There is no test-only approval switch.

[Browser authentication](../../scripts/check-login.mjs) uses Chromium with a virtual authenticator against the actual local Worker entry point. Check setup with a missing or incorrect key, interrupted and racing registrations, a single audit action and reservation, assertion replay, cookie rotation, connected devices, one-use links and revocation. Check receipt-confirmed rotation, retirement, expiry, handle and admin changes, a new hostname, replacement passkeys and reuse after restarting workerd. Also drive setup, the deployment receipt, rescue and a replacement passkey through the built React pages at desktop and phone widths. Playwright serves those pages locally and sends the operations to workerd. Check that the keys stay out of history and browser storage. For new invitees, check wrong origins and workspaces, read and write tokens, a bot taking the handle and two accounts racing for one use. Interrupt the join before and after the workspace commit. Verify that the alarm was armed, restart and sign in with the new passkey. Only a committed join appears in the switcher after repair. Never print the temporary credentials. These are not hosted checks.

[Fault checks](../../scripts/check-faults.mjs) use the limits of the platform on local workerd. SQLite gets its real page limit, so a full database is a real one. The end of the daily writes is simulated: every statement that writes, every key and every alarm is refused. Check that a refused message is never acknowledged, that the same nonce gives one message afterwards, that events continue without a gap, and that sessions, tokens and MCP still read, also from objects that start again meanwhile. Meanwhile reads count in the memory of the object, on top of the stored debt: a caller over the limit stays refused. A departure marker that cannot be removed does not end reading. Refused calls are tried once. Failing alarms back off, and the next call, also one that only reads, arms what the platform gave up on. The parts with a full database and with refused calls are regression checks: they passed before reading without writes was added. Local checks cannot show when the platform refuses or with which words.

| Recipe | Where | Checks |
|---|---|---|
| `just cloudflare` | local | run the application in workerd with temporary storage |
| `just test-cloudflare` | `just full cloudflare`, on three machines, the last with the build that ships | compile Wasm, run shared storage and access tests and Worker-specific fault tests |
| `just e2e-cloudflare` | `just full cloudflare`, in three shards, with a quicker build | same browser scenarios against the local Worker, including WebKit on Linux |
| `just build-cloudflare` | `just full cloudflare` | build and verify the self-contained deployment package |
| `just cloudflare-bench personal`, `small` or `busy` | local; a hosted test only when authorized | measure a sample of a workload below and write a dated report with a monthly estimate into `target/cloudflare-bench/` |

CI uses pinned tools and local bindings, never credentials. Keep one list of cases specific to a host, with reasons and
replacement coverage. A failed shared scenario is not an exception. Exercise eviction between sign-in steps, hibernation
and revocation, lost replies, repeated alarms, interrupted R2 writes, quota failures, mixed versions and migration recovery.
Force faults locally. Do not exhaust a live account to test failures.

**Hosted evidence.** The owner authorizes resources and potential charges first and signs in locally. Use only disposable,
isolated objects, buckets, domains and synthetic teams. Check the target before provisioning or cleanup. Record the
commit, package, plan, date, scenarios, results and verified teardown without credentials. Local emulation cannot prove
hosted passkeys, quotas, live R2, provisioning or upgrades. Test the button and upgrade procedure before release.

| Workload | Members | Messages/day | Channels | Uploads/day | Active hours | Workspaces |
|---|---:|---:|---:|---:|---:|---:|
| Personal | 3 | 100 | 5 | 5 | 8 | 1 |
| Small team (target) | 20 | 1,000 | 20 | 50 | 8 | 2 |
| Busy team | 50 | 5,000 | 50 | 250 | 10 | 5 |

Include DMs, typing, threads, reactions, search, reconnects, presence and idle periods. Record upload sizes, concurrency,
background tabs and starting history. Measure Worker and object requests separately, CPU, startup, object duration and
hibernation, rows read and written, database growth, R2 operations and bytes, and median and p95 delivery time. Compare
with the current [Worker](https://developers.cloudflare.com/workers/platform/limits/), [object](https://developers.cloudflare.com/durable-objects/platform/pricing/)
and [R2](https://developers.cloudflare.com/r2/pricing/) allowances. Separate measured usage from projected monthly costs.
Free for the small team is a target, not a gate. Never trade features or security for it.

[The script](../../scripts/cloudflare-bench.mjs) starts its own workerd and counts calls at its bindings and storage. Each report lists its assumptions and
keeps what was measured apart from what was calculated. Billed CPU, object duration and hibernation come only from a hosted run. That needs a fresh,
disposable deployment for each workload and `--hosted URL --setup-key-file PATH --max-requests N --max-minutes N`. The script refuses a
plan above the limit on requests, and stops at either limit.
`--plan` says how many requests a run sends, and sends none. Run `node scripts/cloudflare-bench.mjs` directly for a hosted run, without a build.

### Flaky tests

A test that fails once without a change in the code is a bug, in the product or in the test.

- No retries, no longer time limit, no `#[ignore]` (except in `speed.rs`), no `test.skip` or `test.fixme`.
- Find the cause with the trace, on the same day. If the cause is not found, delete the test and write an
  issue in `work/issues/` that says what is no longer covered.
- Running a red job again without a fix is not an answer.

## Not in v1

- Pixel baselines (vision.md: the designer review instead).
- Component tests, markup snapshots, a mutation tester, a coverage target.
- Firefox: moot uses nothing that it lacks. Add it when a bug shows up there.
- Real phones and a real push service: the owner tries both by hand before M4 is released.
- Load beyond 50 open connections: moot is for small teams.
