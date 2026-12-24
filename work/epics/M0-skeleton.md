# M0 Skeleton (0.1.0)

**Goal.** One thin line through the whole product: one operation on every surface, the web shell with its
tokens and components, and every tool that later milestones lean on (tests, screenshots, scan, release).

**At the end a person can** install moot with Homebrew or Docker, start it, open it in a browser and see the
shell in light and dark. There is no sign-in yet: the only operation is `server.info`, and it tells nothing private.

"contract 5" means section 5 of [contract.md](../../docs/design/contract.md); the same for
[testing](../../docs/design/testing.md), [ui](../../docs/design/ui.md) and [release](../../docs/design/release.md).
"rust-stack" and "web-stack" are the [references](../../docs/references/): read them first, most of the code
below is in them, compiled. Every story also meets "Done means" in [AGENTS.md](../../AGENTS.md).

| Story | | Screens change |
|---|---|---|
| M0-01 | The repository, the workspace and CI | |
| M0-02 | The server, its data and the event stream | |
| M0-03 | One operation on every surface, and the demo server | |
| M0-04 | The web app in the binary | |
| M0-05 | End-to-end tests, screenshots and the UX scan | yes |
| M0-06 | Controls | yes |
| M0-07 | Lists and overlays | yes |
| M0-08 | The shell and the theme | yes |
| M0-09 | Docker, the release script and the speed check | |
| M0-10 | Release 0.1.0 | |

## M0-01 The repository, the workspace and CI

**Goal.** A public repository whose first commit is the finished design, and a Cargo workspace that is checked on
every push. The design pages and these epics say the same about what lands when.

**Depends on:** the owner's go. The owner also says yes to the public push, and to the name and address that
`git log` will show: history cannot be taken back.

**Done when**

- [ ] The story starts with `node scripts/progress.mjs phase build` and `node scripts/progress.mjs milestone M0 doing`.
- [ ] The design pages are changed as the [table below](#design-pages-to-bring-in-line) says.
- [ ] `.gitignore` is changed as release 2 says. The two checks of release 2 are clean.
- [ ] No page names a private repository. Three do now: architecture.md ("CLI") and contract.md (section 1, "Lists") point at
      another project's ADR 0008, so write what is meant there; release.md (section 2) has a name inside the check itself, and
      that check leaves release.md out. Whoever checks types the names by hand and searches every file, release.md too.
- [ ] `README.md` is short: what moot will be, and "Nothing to install yet".
- [ ] `docs/adr/0001-stack.md` accepts the crates of rust-stack ("Versions") and the packages of web-stack ("Versions").
- [ ] The first commit is the design, without code and without `.github/workflows/`; it is this story's base commit. The repository, its topics, the private
      vulnerability form and both rulesets are made with the commands of release 2.
- [ ] The workspace has the crates `moot-api`, `moot-server`, `moot-web` and `moot`, with the dependencies of architecture.md
      ("Crates"). The root `Cargo.toml`, `clippy.toml` and `rustfmt.toml` are those of rust-stack; `rust-toolchain.toml` and
      `[profile.release]` those of release 3. `unsafe` is forbidden; `unwrap`, `expect` and `panic!` are denied outside tests.
- [ ] The version is `0.0.0` in `[workspace.package]`, and nowhere else. Not `0.1.0`: the release script skips closing the
      changelog when `Cargo.toml` already has the version it releases.
- [ ] `moot --version` prints `moot 0.0.0`.
- [ ] `CHANGELOG.md` has the heading, the first line and an `Unreleased` section (release 1).
- [ ] `justfile` has `default`, `ci` and `rust`. `ci.yml` has its header and the job `rust` (release 4). Each other recipe and
      job comes with the story that makes what it runs. `ci` is green on `main`.

**Test**

- By hand, once: a wrong format, a clippy warning and a failing test each make `just rust` fail.

### Design pages to bring in line

The epics decide what lands when. The design pages were written with another split. The ids of screens and scenarios stay as
they are: E1-05 keeps its name, though it now lands in M2.

| Page | Change |
|---|---|
| contract 2, the table of migrations | Milestones as in [the queue](../queue.md). `0001_start.sql` (M0) also gets the table `tokens`, because `/mcp` takes a bearer token from its first day. `0005_push.sql` is M4. `0006_webhooks.sql` (M5) has `webhooks` only. Move the SQL blocks the same way |
| testing 2.2 | `ada.with_token()` works from M0: the test writes the token into the store |
| testing 2.7 | `setup_link` from M1. `one_server_per_folder` from M0, its `setup-link` part from M1, its `backup` part from M6. `backup` from M6 |
| testing 3, "the catalogue" | While a milestone is being built its rows are not all there, so: every id in `screens.ts` is in ui.md, and every row up to `MILESTONE` is in `screens.ts`. The last story that builds screens raises `MILESTONE`, not the first |
| testing 4.3 | The table of milestones, from the queue. The number in a scenario's id no longer names its milestone; the epics say which story has it |
| testing 4.4, E6-03, and release 7, the last line | Where the last released binary comes from on macOS, on Linux and in CI, as [M6-02](M6-release.md#m6-02-upgrade-a-whole-day-and-speed) says |
| testing 8.4 | Missions 1, 6 and 7 from M1. Mission 11 from M5 |
| testing, "Not in v1" | The owner tries real phones and a real push service before M4 is released |
| ui 10, column "From", now M1 | `setup/empty`, `setup/errors`, `setup/no-token`, `setup/bad-token`, `signin/empty`, `signin/wrong-password`, `signin/limited`, `signin/signed-out`, `home/loading`, `home/failed`, `home/first-day`, `home/user-menu` |
| the same, now M2 | `conversation/unread`, `conversation/private`, `conversation/people-menu`, `channel-new/private`, `channel-add-people/picked`, `channel-add-people/everyone`, `channel-leave/confirm` |
| the same, now M4 | `conversation/typing`, `settings/profile`, `settings/profile-taken`, `settings/profile-saved`, `settings/notifications`, `settings/notifications-on`, `settings/notifications-blocked`, `settings/notifications-http` |
| the same, now M5 | `settings/tokens`, `settings/tokens-empty`, `settings/token-created`, `settings/token-revoke`, `settings/bots`, `settings/bots-empty`, `settings/bot-new`, `settings/webhooks`, `settings/webhooks-empty`, `settings/webhook-incoming`, `settings/webhook-outgoing`, `settings/webhook-created` |
| ui 10, `settings/list` | M0 to M3: "On this device" with Theme. From M4: the list on a phone, Profile when wider |
| ui 8 | A row "Start page of 0.1.0 (M0 only)": "moot is running · Channels and sign-in come with the next version." M1-01 removes the row together with the text |
| ui 10, `home/default` | In M0 it shows that start page |
| release 2, the check before the push | The pattern loses the name of the private repository. The page says in words: also search every file, this page too, for the names of private repositories, typed by hand |
| release 4, job `docker` | The last line, which checks the compose file, comes with M6 |
| release 6, step 1 | "every story of the milestone is `done`" leaves out the last one: it is the release itself |
| release 9 | The site is first deployed with 1.0.0. So the footer's line for "before 1.0.0" goes: nobody would ever see it |
| release 10, "Use it from a program", and the map in AGENTS.md | `skills/moot/`: the skill for Claude Code, from M5 (M5-08) |
| AGENTS.md, `just dev` | The server is on :8585, as in release 3, not on :8484 |

## M0-02 The server, its data and the event stream

**Goal.** `moot serve` starts, keeps its data safely in one folder and stops cleanly.
A signed-in client can follow the events, and can come back after a break without missing one.

**Depends on:** M0-01

**Done when**

- [ ] `moot serve` takes `--addr`, `--data`, `--url` and their variables, with the defaults of architecture.md ("Running it").
      It makes the data folder with mode 0700.
- [ ] `0001_start.sql` is that of contract 2, with `tokens`. Every connection sets the pragmas of contract 2. All new
      migrations run in one transaction.
- [ ] A database from a newer moot is refused with the text of release 8 and exit 1. The file is unchanged.
- [ ] A second `serve` on the folder prints `Another moot is already using <folder>.` and exits 1.
- [ ] stdout has only `Listening on http://<address>`, flushed at once. The log goes to stderr, and never has what contract 6
      ("Lifetimes and secrets") keeps out of it.
- [ ] `GET /healthz` answers 200 and `ok`, only after the database is open and migrated.
- [ ] `store` has one writer and four readers, all called with `spawn_blocking`. A write stores its events in its own
      transaction and sends them out after the commit, before the writer is free again.
- [ ] `auth::identify` knows a session by its cookie, under the same-origin rule of contract 1, and a token by
      `Authorization: Bearer`. The tables hold hashes only.
- [ ] `GET /api/v1/events` does the six steps of contract 5 in that order, and the close codes 1000, 1001, 4400, 4401, 4408 and
      4429. The `presence` frame comes with M4-02.
- [ ] On SIGTERM the streams close with 1001 `restarting` and the process ends with exit 0 within 10 seconds.
- [ ] Handlers read the time from `Clock` only. `MOOT_TEST_NOW` and `MOOT_TEST_LIMITS` are read only under
      `cfg(debug_assertions)`.
- [ ] `TestServer`, `Client` and `Events` are those of testing 2.2. `Events::up_to_now()` comes with `workspace.update` in M1-03.

**Test**

- `events.rs`: `resume`, `silent_client`, `slow_reader`; one test per close code; an upgrade with a wrong `Origin` is a 403. There is
  no operation that writes yet, so these tests put their events in through the store.
- `contract.rs`: `a_newer_database_is_refused`, `only_store_names_rusqlite`; the number of migrations equals the number of files.
- `crates/moot/tests/cli.rs`: `sigterm`, `one_server_per_folder`.

## M0-03 One operation on every surface, and the demo server

**Goal.** `server.info` is one row in the table, and HTTP, OpenAPI, the CLI and MCP all answer from that row.
The tests that keep every later operation on these rails are in place.

**Depends on:** M0-02

**Done when**

- [ ] `moot_api::operations!` has the row `server.info`. `moot-server` makes the handlers from the same macro. A row without a
      handler does not compile.
- [ ] `POST /api/v1/server.info` answers `ServerInfo`: `name` null, `needs_setup` true, `min_password` 10 and the version. It
      follows contract 1: an empty body is `{}`, an unknown field is `invalid`, another content type is refused, the headers are there.
- [ ] Every other path under `/api/` answers 404 as JSON.
- [ ] `docs/openapi.json` (3.1) is checked in and served at `GET /api/v1/openapi.json`. `just gen` writes it.
- [ ] `moot server info` prints it, and `--json` prints one compact line. `--help` shows the example of the row. Exit codes are
      those of contract 1.
- [ ] The CLI has one global flag, `--server <url>`, with the default `http://127.0.0.1:8484`. No page says how the CLI finds a server
      before `moot login`, so contract 1 ("On the command line") gets this line in the same commit. From M5-04 a stored
      login comes before the default.
- [ ] `/mcp` has the tool `server_info` with the hints of contract 1. Without a right token it answers 401 with
      `WWW-Authenticate: Bearer`. The instructions text comes with M5-08; until M5-04 nobody can make a token.
- [ ] The `ping` of the event stream carries the same version as `server.info`.
- [ ] `moot serve --demo` runs in memory with the workspace "Harbour Bikes" and the twelve people of testing 5, written straight into the
      store. It starts in under 300 ms. Channels, messages and the rest join with the stories that build them, by calling operations.

**Test**

- Operations: `server.info`
- `contract.rs`: `routes_are_the_table_plus_the_list`, `every_operation_has_tests`, `every_operation_is_in_the_spine`,
  `mcp_tools_are_the_flagged_operations` (tools and hints), `openapi_is_current`; in `crates/moot`:
  `every_operation_has_a_cli_command`; in `moot-api`: `rows_are_sound`, `one_name_one_shape`.
- `access.rs` with `fn rule` and no catch-all (testing 9.1); `hostile.rs`, driven by the table (testing 2.5). Both grow by
  themselves with each new row.
- `mcp.rs` with rmcp's own client: no token and a wrong one get 401; `server_info` answers.
- `cli.rs`: `exit_codes`, the cases 2 and 6.

## M0-04 The web app in the binary

**Goal.** The React app builds into the binary, wears moot's tokens and type, and calls `server.info` with types that come from
the table. Nobody needs Node to build moot.

**Depends on:** M0-03

**Done when**

- [ ] `crates/moot-web/ui` has the project files of web-stack ("Project files"), `package-lock.json`, and `.npmrc` with
      `ignore-scripts=true`.
- [ ] `styles/tokens.css` has every token of ui 2 in both themes, and only those; `@theme` clears Tailwind's own. Inter and the
      face `Inter fallback` are served by moot.
- [ ] `public/theme.js` sets the theme before the first paint. `theme-color` follows `--sidebar`.
- [ ] `components/ui/icon.tsx` has every icon of ui 2, and `lucide-react` is not installed. The mark, `favicon.svg`, `favicon-dot.svg` and
      `apple-touch-icon.png` are those of ui 9. The other icon files come with M4-05.
- [ ] `/kit/foundations` shows what its catalogue row says. It loads on its own.
- [ ] `build.rs` embeds `ui/dist`, packed. The files have the headers of contract 1 ("The web app's files"). An unknown path gives
      `index.html`; a missing file under `/assets/` is a 404.
- [ ] `cargo build` works without Node. Such a binary serves the page of ui 5.14 ("A binary built without the web app").
- [ ] `src/api/schema.gen.ts` is generated and `api/client.ts` is that of web-stack. `call("server.info", {})` is typed, and a wrong
      field does not compile.
- [ ] `just web`, `just dev` and the rest of `just gen` work as release 3 says, and `just ci` runs `rust` and `web`. `ci.yml` has the
      job `web`.

**Test**

- `contract.rs`: `pages_have_the_policy`. In `just web`: `types_are_current`.
- Vitest: the contrast of every allowed pair in `tokens.css`; class names that name no token (testing 3).
- By hand: `just dev` in a folder whose name has a space; a change in Rust and one in a component both show.

## M0-05 End-to-end tests, screenshots and the UX scan

**Goal.** From here on every screen is photographed in every size and theme and measured by a machine, and every scenario
runs against the real binary.

**Depends on:** M0-04

**Done when**

- [ ] `playwright.config.ts` has the projects `chromium`, `webkit`, `shots`, `speed` and `site`, with the settings of testing 4.1.
- [ ] `e2e/fixtures.ts` gives each test its own `server` (testing 4.2) with `url`, `dir`, `lanUrl`, `stop`, `start`, `restart`, `log` and
      `cli`. Every page fails its test on a console error, an uncaught error, a policy report or a 5xx. `server.setup()` comes with
      M1-01, `server.join()` with M1-04.
- [ ] `just e2e` and `just shots [filter]` work as release 3 says. `just web` fails when `waitForTimeout` appears in `e2e/`.
- [ ] `e2e/shots/screens.ts` has one entry per catalogue row that is built. The suite follows every rule of testing 6: a new server
      per screen and size, both themes, the settled rule, the width sweep and the pictures at 900 px.
- [ ] `target/shots/` gets the pictures, `index.html`, the four overview sheets and `manifest.json` (testing 6, "Files").
- [ ] `e2e/shots/scan.ts` has every check of testing 7 with its threshold, and prints `UX scan: nothing found.` or one line per finding.
      A finding makes `just shots` exit 1.
- [ ] The suite can photograph a binary that was built without the web app. How it gets one is the builder's choice, as long as the
      page comes from the real binary.
- [ ] `ci.yml` has the jobs `e2e` and `shots` (four parts).

**Test**

- `scan.spec.ts`: for each check a bad page that must be found and a good page that must not.
- Vitest: the catalogue test, in the form of the table in M0-01.
- Screens: `no-ui/page`, `kit/foundations`

## M0-06 Controls

**Goal.** Every button and field of the design exists once, in every variant, size and state, and can be looked at on one page.
Later stories build screens and never style a primitive.

**Depends on:** M0-05

**Done when**

- [ ] `components/ui/` has these components of the table in ui 4, with their variants and sizes: `button`, `icon-button`, `input`,
      `password-input`, `textarea`, `field`, `select`, `checkbox`, `radio-group`, `switch`, `segmented`, `copy-field`, `kbd`, `tooltip`,
      `progress`, `spinner`, and `icon` since M0-04. The others come with M0-07.
- [ ] They are built on Base UI in the way of web-stack ("shadcn/ui on Base UI"). `cn` comes from `lib/utils` and knows moot's sizes.
- [ ] Each control has the states of ui 4 (hover, active, focus, disabled, loading, error). Distances are those of "Anatomy".
- [ ] On a phone every control answers to 44 × 44 px. The list of `select` becomes a sheet with M0-07.
- [ ] No component breaks the content security policy: `CSPProvider disableStyleElements` is around the app once.
- [ ] `copy-field` works where the browser has no clipboard: the text is selected and the button says which keys to press.
- [ ] `/kit/controls` shows all of it.

**Test**

- Screens: `kit/controls`
- By hand in the running app, keyboard only: Tab reaches every control of the page and its keys work.

## M0-07 Lists and overlays

**Goal.** The rest of the kit: what lists are made of, and everything that opens on top of a page.

**Depends on:** M0-06

**Done when**

- [ ] `components/ui/` has the rest of the table in ui 4: `avatar`, `avatar-group`, `tag`, `count-pill`, `nav-item`, `section-label`,
      `list-row`, `skeleton`, `empty-state`; `form-notice`, `menu`, `popover`, `dialog`, `sheet`, `command-list`, `combobox`, `toast`, `page-bar`.
      Now every component of that table exists.
- [ ] They follow the same rules as M0-06: Base UI, `cn`, the states, "Anatomy", 44 × 44 px on a phone, the content security policy.
- [ ] On a phone, menus, dialogs, selects and popovers are sheets.
- [ ] `/kit/lists` and `/kit/overlays` show all of it, drawn open in place where the row says so. The avatars show all eight
      colours of ui 2.

**Test**

- Screens: `kit/lists`, `kit/overlays`
- By hand in the running app, keyboard only: a dialog keeps the focus inside, Esc closes the top layer, and the focus goes back to what
  opened it.

## M0-08 The shell and the theme

**Goal.** The frame that every later screen sits in: sidebar, main area, settings, light and dark, desktop and phone.
It works before anyone can sign in.

**Depends on:** M0-07

**Done when**

- [ ] The three layouts of ui 3 hold (1100 px and wider, 700 to 1099 px, below 700 px). The page itself never scrolls.
- [ ] The sidebar shows the mark and the workspace's name from `server.info`, or `moot` while it has none.
- [ ] The workspace menu has "Settings" and, as plain text, `moot <version>`. Nothing else of ui 5.2 shows: an entry appears with the
      milestone that builds what it opens.
- [ ] The main area of `/` is an `empty-state` with the title "moot is running" and the sentence "Channels and sign-in come with the
      next version." (ui 8, "Start page of 0.1.0"). It exists in 0.1.0 only: M1-01 removes it.
- [ ] `/settings` shows "On this device" with the theme: System, Light, Dark. The choice is kept as `moot.theme`.
- [ ] An unknown address shows the not-found page of ui 5.14, with a way home. `/api/nothing` still answers JSON.
- [ ] Every row up to M0 is in `screens.ts`, and `MILESTONE` is `M0`.

**Test**

- End to end: E0-08, E0-10
- Screens: `home/default`, `home/workspace-menu`, `settings/list`, `not-found/page`

## M0-09 Docker, the release script and the speed check

**Goal.** One command releases a version and can always be run again. The image, the GitHub release and the formula follow from the tag.

**Depends on:** M0-08

**Done when**

- [ ] `deploy/docker/Dockerfile`, `.dockerignore` and `deploy/docker/smoke.sh` are those of release 7. The smoke test passes on the owner's
      Mac and in the new job `docker` of `ci.yml` (without the compose line).
- [ ] `.github/workflows/release.yml` is that of release 4.
- [ ] `scripts/release.sh` does the 14 steps of release 6, and `just release <version>` runs it. It stops with one line at the first thing
      that is wrong, and skips what is done when it runs again. Step 1 does not ask for the release story itself to be done.
      Step 13 does nothing while there is no `site/`.
- [ ] Each step sets `now` through `scripts/progress.mjs`. Steps 2 and 14 record what release 6 ("What is recorded") says.
- [ ] `just speed` prints its table and exits 1 past a budget. It has the rows that can be measured now: start to `/healthz` on the demo, the
      size of the JavaScript and CSS, the size of the release binary (testing 10).
- [ ] `just rust` runs `old_databases_open`. With `UPDATE_DB=1` it writes `tests/data/v<version>.db`.

**Test**

- `contract.rs`: `old_databases_open`.
- By hand: run the script with a dirty tree, an empty changelog, an open gate and a story that is not done. Each time: one line, exit 1,
  nothing changed.
- By hand: `docker run` with `--read-only --tmpfs /tmp` and one volume; open the shell.

## M0-10 Release 0.1.0

**Goal.** Version 0.1.0 is out, and `brew install` on the owner's Mac gives a server that starts and shows the shell.

**Depends on:** M0-01 to M0-09

**Done when**

- [ ] The gates `ci`, `e2e`, `design` and `security` of M0 are `pass`, and `work/design-review/M0.md` is written (testing 8).
- [ ] `Formula/moot.rb`, as in release 5, is in the tap before the script runs: its first step asks for it.
- [ ] Then, still before `just release`, Homebrew builds moot from `main`: `brew install --HEAD helico-tech/tap/moot` works, and the
      installed moot, started on a free port with a temporary data folder, answers `/healthz` and serves the shell. After that
      `brew uninstall moot`. Homebrew has never built moot before, and once the tag is out its source cannot change. `brew test` waits
      for the release: its first line wants the released version, which a build from `main` does not have.
- [ ] README and CHANGELOG say what works now: the shell, and how to look at it with Docker. No Homebrew command in the README.
- [ ] `just release 0.1.0` ends without an error: the tag `v0.1.0`, the GitHub release, the image for amd64 and arm64, the formula with
      the tag's commit.
- [ ] The owner makes the package `moot` public on GitHub, once, by hand (release 4). After that the last smoke check of step 12 passes too.
- [ ] On the owner's Mac: `brew install helico-tech/tap/moot`, `brew test helico-tech/tap/moot` and `brew services start moot` work;
      `moot --version` prints `moot 0.1.0`; `server.info` on :8484 says 0.1.0; a browser shows the shell.
- [ ] `work/progress.json` has M0 as `released`, `v0.1.0`, in Homebrew.

**Test**

- The smoke check of release 6, step 12.
