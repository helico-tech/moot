# moot — instructions for agents

Team chat a small team hosts for itself. One Rust binary, `moot`: `moot serve` runs the server
with the web app inside, the rest is the CLI. One server holds several workspaces, each with its own SQLite file and folder of
uploads, and one small database for accounts and passkeys. Read [docs/architecture.md](docs/architecture.md) first, then the design
page for what you touch. Start work from [work/queue.md](work/queue.md).

## Build, run, test

```sh
just dev      # the server on :8585 with demo data and Vite on :5173, both reloading
just check    # what your changes touch, in a few minutes, here; then push
just full <part>   # what a push does not run, on GitHub: cloudflare, safari, pictures, install, or all. Only when you need it
just ci       # fmt, clippy -D warnings, cargo test, contract checks, tsc, vitest, the UI build
just e2e      # Playwright against the real binary, in Chromium
just webkit   # the Safari tests in a Linux container, under a minute; needs Docker
just shots    # every screen, light and dark, desktop and phone, into target/shots/, with the UX scan
just gen      # rewrites docs/openapi.json, docs/api-examples.json, the block in settings.md and ui/src/api/schema.gen.ts
just speed    # the speed budgets, on a release binary; on a Mac the browser part needs Docker
just site     # the product site: build it, open every page, and look for errors and dead links
just site-deploy   # puts it on moot.helico.app
just stats    # how the development loop does: CI time, tokens per story
just program  # the program to download, for this kind of machine, into target/programs/
just release <version>   # section 6 of docs/design/release.md
cargo run -p moot -- serve --demo     # a made-up team in memory
cargo run -p moot -- help             # the CLI
```

Needs Rust (see `rust-toolchain.toml`), Node 24 or newer and `just`. No service to start. Only E6-03 needs the last released
moot: set `MOOT_LAST_BIN` to it, install it with Homebrew on macOS, or use Docker on Linux. Without it, run
`just e2e --grep-invert E6-03`.

## Map

| Path | What |
|---|---|
| `crates/moot-api` | the operation table, its types, event types, the OpenAPI document; no I/O |
| `crates/moot-server` | `store` (the only SQL), `ops` (one file per noun), `events`, `auth`, `files`, `push`, `http`, `mcp`, `settings` |
| `crates/moot-web` | the web app compiled into the binary; `ui/` is the React app |
| `crates/moot` | the binary: `serve`, `config`, `setup-link`, `sign-in-link`, the CLI made from the table, `login`, `logout`, `whoami`, `watch` |
| `site/` | the product site for moot.helico.app ([how it is made](docs/design/release.md#9-the-product-site)) |
| `deploy/` | Dockerfile; `moot.service` for systemd, Docker Compose with Caddy and the Kubernetes chart (from M5.5) |
| `skills/moot/` | the skill that teaches Claude Code to use moot (from M5) |
| `docs/` | [vision](docs/vision.md), [architecture](docs/architecture.md), [design](docs/design/), [ADRs](docs/adr/), [references](docs/references/) (checked notes on the libraries: read before using one) |
| `work/` | [queue](work/queue.md), [epics](work/epics/), [issues](work/issues/), `progress.json` (the status), `design-review/` |

## Rules

- **Everything is an operation.** User-visible behaviour is one row in the table in `moot-api`
  with a handler in `moot-server/src/ops/`. HTTP, OpenAPI, MCP, the CLI and the web app's types
  all come from that row. Never add a route, a CLI command or an MCP tool by hand. The few
  commands about the program itself are listed in [contract](docs/design/contract.md#on-the-command-line).
- **The same in all three.** Everything that somebody can do is in the web app, the command line and MCP, with the same input: there is
  no word for "not here" ([ADR 0008](docs/adr/0008-one-table.md)). What protects is the right. Each row has one word that says what a token
  needs for it: `read` looks, `write` is what a member writes, `manage` is what an admin does and what ends or lets in, `passkey` also
  needs a person who says yes with a passkey, `browser` a person who does it there. A row for admins never has `read` or `write`. Each
  also says what a second call does: `same`, `refused` or `another`. What only a page and the browser say to each other is a step in
  `steps!`, over HTTP alone, and that list is closed.
- **One voice in the help.** The texts stand in the row, and the help, the tool and the OpenAPI document use the same. The first line starts
  with a verb, "Create", has at most 62 characters and no full stop. Details are whole sentences. A field says what to type: no
  backticks, no default, no maximum, those come from the schema. A new noun gets a line in `NOUNS`. The rules are in
  [contract](docs/design/contract.md#the-texts), and the test `every_text_has_the_form` holds them.
- **Events out.** An operation that changes data other people see writes its events in the same transaction.
  Nothing learns about a change any other way.
- **One application, two hosts.** For [M5.9](work/epics/M5.9-cloudflare.md) read [ADR 0015](docs/adr/0015-native-cloudflare.md)
  and [hosting §5](docs/design/hosting.md#5-cloudflare). Keep host differences out of `ops/` and the shared client.
  Keep Worker dependencies out of native builds. Test shared behaviour on both targets as the port lands.
  Use local fixtures by default. Hosted checks need explicit owner approval, isolated resources and synthetic data.
- **Only `moot serve` hosts the native server.** Leave background runs, restarts and process status to the process manager. Changing folders
  must never select a server or login. Leave backup and restore to the host's database and upload storage tools.
  For operations, `--server` wins over the saved login. `moot login` needs an address.
- **A setting is a row** in `moot-server/src/settings.rs`: the option, the variable, the line in `config.toml`, the help and the page come from it
  ([ADR 0010](docs/adr/0010-settings.md)). No other code reads a `MOOT_` variable. What somebody with the stolen session of an admin must not
  change is a setting; everything else is an operation.
- **A line of the log is a row** in `moot-server/src/log/table.rs`: its level, its sentence and its fields ([ADR 0009](docs/adr/0009-log.md)). No
  text that somebody typed fits in a field: no message, name, handle, path of a request or sentence of an error, only ids and words of ours. A
  new row gets a line in [log.md](docs/design/log.md) that says what to do about it. A command speaks to a person with `log::tell`.
- **Only `store` has SQL.** User input reaches SQL only as bound parameters.
- **Never crash.** No `unwrap`, `expect` or `panic!` outside tests; `unsafe` is forbidden. Request
  bodies, files, links, tokens and message text are hostile.
- **Check who is asking** in every handler: the table says the role, the handler checks the
  channel and the author. A new operation gets a line in the access test.
- **Server or workspace.** The table says which of the two an operation belongs to. A workspace's operation sees its own database
  only. A server admin has no rights inside a workspace, but can sign in as anybody with a link, and the log says so. An admin of a workspace
  has none over an account.
- **The web app is thin.** It reads the cache and calls operations. Components come from
  `components/ui/`; colours, type and spacing come from tokens. A missing piece goes into
  `components/ui/`, not into a feature.
- **Generated files are never edited by hand:** `docs/openapi.json`, `docs/api-examples.json`, the block in `docs/design/settings.md`, `docs/configuration.md`, `docs/commands.md`, `docs/config.example.toml`, `schema.gen.ts`. Run `just gen`. Only the release script writes
  `docs/openapi-released.json` and `docs/configuration-released.json`. For settings and CLI changes see [the release checks](docs/design/release.md#6-releasing).
- **What is in the document stays.** [What stays](docs/design/contract.md#what-stays) says what may change, and a test compares with the last
  release. Before 1.0.0 a change that it finds goes into the changelog, under "Changed for programs", by name.
- **A made-up key looks made up:** `mtp_not-a-real-token`, never random letters. Scanners read every push and warn the owner.
- **Times are UTC, Unix milliseconds. Ids are integers.**
- **No new dependency without an ADR.** The lists in `docs/references/` are accepted by ADR 0001,
  0002, 0004, 0005, 0006, 0009 and 0010.
  Rust versions live in the workspace manifest, web ones in the one `package.json`.
- **Not on the list, not in the product.** [docs/vision.md](docs/vision.md) says what moot does not
  build. Do not add it; write an issue.
- **A shortcut says so:** `// shortcut: <the limit>, <when to upgrade>`.
- **Plain English** in the app and the docs: short sentences, sentence case, no jargon.

## Recipes

**Add an operation.** 1. Input, output and the row in `moot-api`, under `server` or `workspace`, with
[names that can stay](docs/design/contract.md#names): its texts, one for each field of the output too, a `$` line that runs in the demo, a `!` line for
each error of its own with a command that causes it, the word for its right, and what a second call does. One that needs another limit than
the rest says so in `limits.rs`. 2. The handler in `moot-server/src/ops/<noun>.rs`, with its events. 3. A test
through the router: the good path, who may not call it, bad input. A line in `access.rs` and one in `samples.rs`. 4. `just gen`. 5. Its place in
the web app, in `ui/src/api/places.ts`: `tsc` fails without it, and `just e2e` when no test did it there. A new field needs its place too, with all
its values: a form with three choices out of thirty is not enough.

**Add a table or a column.** A new numbered file in `crates/moot-server/migrations/server/` or
`workspace/`; never edit an old one. The queries go in `store`.

**Add a screen or a state.** 1. Build it from `components/ui/`. 2. Add it to the screen catalogue
so `just shots` photographs it in every size and theme. 3. An end-to-end step if it has behaviour.
4. Read the screenshots against [docs/design/ui.md](docs/design/ui.md) before calling it done.

## Done means

`just check` is good, and CI on your pull request or branch `try/<story>` is green: all Rust tests and all browser tests in Chromium. Start `just full <part>` only for
a part that your change can break, and not to be sure: a release runs all of it. The UX scan says "nothing found" for the
screens you touched, and you looked at their screenshots. Commit the work and hand its checks to the coordinator, who updates `work/progress.json` with
`node scripts/progress.mjs` (never by hand) after integration, naming the integration branch when it is not main.

## Work

Before claiming a story, starting a parallel session or integrating work, read [work/README.md](work/README.md) for ownership, worktrees and progress updates.

`work/queue.md` is the order. Each milestone is an epic in `work/epics/` with stories: goal,
acceptance criteria, what to test. Findings outside your story become an issue in `work/issues/`
and a line in the queue. A decision that is hard to undo gets an ADR.
