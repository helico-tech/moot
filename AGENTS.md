# moot — instructions for agents

Team chat a small team hosts for itself. One Rust binary, `moot`: `moot serve` runs the server
with the web app inside, the rest is the CLI. One server holds several workspaces, each with its own SQLite file and folder of
uploads, and one small database for accounts and passkeys. Read [docs/architecture.md](docs/architecture.md) first, then the design
page for what you touch. Start work from [work/queue.md](work/queue.md).

## Build, run, test

```sh
just dev      # the server on :8585 with demo data and Vite on :5173, both reloading
just ci       # fmt, clippy -D warnings, cargo test, contract checks, tsc, vitest, the UI build
just e2e      # Playwright against the real binary; its WebKit part runs only on Linux, so on GitHub
just shots    # every screen, light and dark, desktop and phone, into target/shots/, with the UX scan
just gen      # rewrites docs/openapi.json and ui/src/api/schema.gen.ts
just speed    # the speed budgets, on a release binary
just site     # from M6. The product site: fresh pictures, then photograph and scan it
just program  # the program to download, for this kind of machine, into target/programs/
just release <version>   # section 6 of docs/design/release.md
cargo run -p moot -- serve --demo     # a made-up team in memory
cargo run -p moot -- help             # the CLI
```

Needs Rust (see `rust-toolchain.toml`), Node 24 or newer and `just`. Nothing else: no Docker and
no service to start.

## Map

| Path | What |
|---|---|
| `crates/moot-api` | the operation table, its types, event types, the OpenAPI document; no I/O |
| `crates/moot-server` | `store` (the only SQL), `ops` (one file per noun), `events`, `auth`, `files`, `push`, `http`, `mcp` |
| `crates/moot-web` | the web app compiled into the binary; `ui/` is the React app |
| `crates/moot` | the binary: `serve`, `setup-link`, `sign-in-link`, the CLI made from the table; `init`, `start`, `stop`, `status`, `logs` (from M3-07), `watch` (from M5), `backup` (from M6) |
| `site/` | the product site for moot.helico.app (static files, Cloudflare; from M6) |
| `deploy/` | Dockerfile; `moot.service` for systemd, the chart for Kubernetes (from M5.5), compose with Caddy (from M6) |
| `skills/moot/` | the skill that teaches Claude Code to use moot (from M5) |
| `docs/` | [vision](docs/vision.md), [architecture](docs/architecture.md), [design](docs/design/), [ADRs](docs/adr/), [references](docs/references/) (checked notes on the libraries: read before using one) |
| `work/` | [queue](work/queue.md), [epics](work/epics/), [issues](work/issues/), `progress.json` (the status), `design-review/` |

## Rules

- **Everything is an operation.** User-visible behaviour is one row in the table in `moot-api`
  with a handler in `moot-server/src/ops/`. HTTP, OpenAPI, MCP, the CLI and the web app's types
  all come from that row. Never add a route, a CLI command or an MCP tool by hand. The few
  commands about the program itself are listed in [contract](docs/design/contract.md#in-a-project-folder).
- **Events out.** An operation that changes data other people see writes its events in the same transaction.
  Nothing learns about a change any other way.
- **Only `store` has SQL.** User input reaches SQL only as bound parameters.
- **Never crash.** No `unwrap`, `expect` or `panic!` outside tests; `unsafe` is forbidden. Request
  bodies, files, links, tokens and message text are hostile.
- **Check who is asking** in every handler: the table says the role, the handler checks the
  channel and the author. A new operation gets a line in the access test.
- **Server or workspace.** The table says which of the two an operation belongs to. A workspace's operation sees its own database
  only. A server admin has no rights inside a workspace, and an admin of a workspace none over an account.
- **The web app is thin.** It reads the cache and calls operations. Components come from
  `components/ui/`; colours, type and spacing come from tokens. A missing piece goes into
  `components/ui/`, not into a feature.
- **Generated files are never edited by hand:** `docs/openapi.json`, `schema.gen.ts`. Run `just gen`.
- **A made-up key looks made up:** `mtp_not-a-real-token`, never random letters. Scanners read every push and warn the owner.
- **Times are UTC, Unix milliseconds. Ids are integers.**
- **No new dependency without an ADR.** The lists in `docs/references/` are accepted by ADR 0001,
  0002, 0004, 0005 and 0006.
  Rust versions live in the workspace manifest, web ones in the one `package.json`.
- **Not on the list, not in the product.** [docs/vision.md](docs/vision.md) says what moot does not
  build. Do not add it; write an issue.
- **A shortcut says so:** `// shortcut: <the limit>, <when to upgrade>`.
- **Plain English** in the app and the docs: short sentences, sentence case, no jargon.

## Recipes

**Add an operation.** 1. Input, output and the row in `moot-api`, under `server` or `workspace`, with [names that can stay](docs/design/contract.md#names). 2. The handler in
`moot-server/src/ops/<noun>.rs`, with its events. 3. A test through the router: the good path, who
may not call it, bad input. 4. `just gen`. 5. Use it from the web app if a screen needs it.

**Add a table or a column.** A new numbered file in `crates/moot-server/migrations/server/` or
`workspace/`; never edit an old one. The queries go in `store`.

**Add a screen or a state.** 1. Build it from `components/ui/`. 2. Add it to the screen catalogue
so `just shots` photographs it in every size and theme. 3. An end-to-end step if it has behaviour.
4. Read the screenshots against [docs/design/ui.md](docs/design/ui.md) before calling it done.

## Done means

`just ci` is green, the story's end-to-end steps pass, the UX scan says "nothing found" for the
screens you touched, and you looked at their screenshots. Update `work/progress.json` with
`node scripts/progress.mjs` (never by hand), then commit.

## Work

`work/queue.md` is the order. Each milestone is an epic in `work/epics/` with stories: goal,
acceptance criteria, what to test. Findings outside your story become an issue in `work/issues/`
and a line in the queue. A decision that is hard to undo gets an ADR.
