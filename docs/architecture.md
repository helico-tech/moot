# Architecture

How moot fits together. This page is the spine: the other design pages expand it and never
contradict it. Decisions behind it are in [adr/](adr/). Details:
[contract](design/contract.md) (tables, operations, events),
[UI](design/ui.md), [testing](design/testing.md), [release](design/release.md).

The design pages describe moot from 0.4.0 on ([M2.5](../work/epics/M2.5-workspaces.md)): several workspaces, and passkeys. Up to
0.3.0 one server was one workspace at `/`, people had a password, and everything was in one `moot.db`.

## What it is

Team chat for a small team that hosts it for itself. **One server holds several workspaces**, each at `<url>/<workspace>/`.
One signs in once, for all of them ([ADR 0003](adr/0003-workspaces.md)).

- One binary, `moot`. `moot serve` runs the server with the web app inside it. Every other
  subcommand is the CLI.
- By default one data folder: `server.db` (SQLite: accounts, sign-ins, the list of workspaces), and per workspace a folder with
  `moot.db` and `files/` (uploads). With these defaults a copy of the folder while the server is stopped contains all records and uploads.
- The host backs up and restores [records and uploads](design/settings.md#choosing-storage-for-a-new-server) together.
  A local copy does not include remote objects or records held in Postgres.
- No other service is needed by default. [ADR 0011](adr/0011-configurable-storage.md) separates the database from
  the upload store. The storage layout below describes the local default.
- [M5.9](../work/epics/M5.9-cloudflare.md) adds a second host for 0.11.0. The [proof](../proof/cloudflare/README.md) passed. This host is not available in 0.10.1.

## Picture

```
 browser (React) ─┐
 moot CLI ────────┼─ POST /<workspace>/api/v1/<noun>.<verb> ─▶ operation table ─▶ handler ─▶ its moot.db
 MCP client ──────┘        (JSON in, JSON out)                                       │  same transaction
 bots, webhooks                                                                       ▼
        ▲                                                                      events table
        └──────── GET /<workspace>/api/v1/events (WebSocket, resumable) ◀───── broadcast

 browser ─────────── POST /api/v1/<noun>.<verb> ─▶ the same table ─▶ handler ─▶ server.db
                     (accounts, passkeys, sessions, the workspaces)
```

### Native Cloudflare hosting (planned)

The picture above is the binary. In the Worker, `Server` and each `Workspace` are separate SQLite Durable Objects.
The Worker resolves identity and workspace through `Server`; the workspace checks membership and access itself.
`Workspace` owns the message, its event and who can see it. [Server holds the sockets](adr/0019-worker-streams.md)
so it can order delivery with sign-out. R2 holds only private bytes. Object calls and bucket writes happen outside
the local transaction. After a lost reply, check what committed before retrying or repairing it.

`crates/moot-cloudflare` builds the [Worker bindings](adr/0017-worker-bindings.md), not a copy of the binary in a container.
`moot-server` builds operation lookup, input checks, token rights, identities and membership rules on both targets.
The two SQLite hosts share the numbered application migrations, message and search queries, action and event writes and replay queries. The [Worker store](references/worker.md#durable-object-sqlite) uses a version row instead of `PRAGMA user_version`. Only the Worker runs the extra files in `migrations/worker` for [creation and repair](references/worker.md#directory-and-workspaces).
`native.rs` owns the process and the handlers still tied to native storage. `wasm.rs` supplies isolate time.
The local Worker handles setup, passkeys, sessions, [operator recovery](design/hosting.md#5-cloudflare) and a first set of directory, invitation and channel operations. The [Worker-only clock](adr/0018-worker-passkey-clock.md) lets both hosts use the same passkey checks. The Worker does not yet serve the full application.
Keep SQL and transaction adapters in `moot-server::store`. The Worker supplies bindings, hibernating WebSockets,
alarms and outbound Fetch. The native process keeps its own runtime. See [ADR 0015](adr/0015-native-cloudflare.md)
and [hosting](design/hosting.md#5-cloudflare).

## The one rule: operations in, events out

**An operation** is one thing that somebody can do: an id (`message.send`), a kind (`query`, `edit`, `overwrite`,
`destructive`), who may call it, the right that a token needs for it, a typed input and a typed output. Every operation is listed once,
in the table in `moot-api`, which also says whether it belongs to the **server** or to a **workspace**. **Each one is in all of these**
([ADR 0008](adr/0008-one-table.md)):

| Surface | Shape |
|---|---|
| HTTP | `POST /<workspace>/api/v1/message.send`; one of the server is `POST /api/v1/passkey.list`. JSON body in, JSON out |
| OpenAPI | one path per operation in `docs/openapi.json` (3.1, checked in), and what else a program needs: [contract, The document](design/contract.md#the-document) |
| Examples | `docs/api-examples.json` (checked in): what came of each example of the table, typed at the demo: [contract, The texts](design/contract.md#the-texts) |
| MCP | tool `message_send`, input schema from the same type, hints from the kind |
| CLI | `moot message send general "hi"` |
| Web UI | `call("message.send", input)`, typed from `openapi.json`; it knows the workspace from the page's address |

Slack's own Web API has this shape (`chat.postMessage`). Queries are POST too: one rule, no
exceptions.

**An event** is one fact that happened (`message.created`). Every operation that changes data other
people see, or one's other tabs show, writes its events to the `events` table in the same database
transaction, each with the next `seq`. The contract lists the few that write none.
Every reader gets the same stream: the web app, `moot watch`, bots, outgoing webhooks. Each workspace has its own; the server has
none.

So a developer extends moot by adding an operation, and integrates with it by reading events.
There is no third way in. What a page of moot and the browser say to each other on the way, such as the challenge of a passkey, is a
**step**: a small table beside this one, HTTP only. Routes outside both are a short fixed list (below), and a test
fails when another appears.

## Crates

| Crate | Job | May depend on |
|---|---|---|
| `moot-api` | The operation table, the steps and the routes, input and output types, event types, error codes, the limits, the OpenAPI document. No I/O. | serde, schemars |
| `moot-server` | `store` (the only SQL), `ops` (one file per noun), `events`, `auth`, `files`, `push`, `http` (the router), `mcp`, `settings` (the table of them), `log` (the table of its events). | moot-api, axum, rusqlite, object_store, webauthn-rs, openidconnect, rmcp, reqwest (Web Push, outgoing webhooks and the login provider), toml, tracing |
| `moot-cloudflare` | The Worker’s Wasm bindings. No native dependencies. | moot-server, moot-api, wasm-bindgen, js-sys, serde, serde_json |
| `moot-web` | The built web app, compiled in (`build.rs` embeds `ui/dist`); `ui/` is the React app. Builds without Node: then it serves a page that says how to build the UI. | axum |
| `moot` | The binary: `serve`, `config`, `setup-link`, `sign-in-link`, the CLI made from the table, `watch`, `login`, `logout`, `whoami`. | moot-api, moot-server, moot-web, clap, reqwest, tokio-tungstenite |

Cargo's dependency graph is the layer check: `moot-api` cannot reach a socket or a file, and
only `moot-server::store` names `rusqlite`. The table names the crates that shape the design. The full
lists are in [rust-stack.md](references/rust-stack.md) and [web-stack.md](references/web-stack.md);
ADR 0001 accepts both, 0002, 0004, 0006, 0009 and 0010 what came later. [ADR 0017](adr/0017-worker-bindings.md)
selects the [Worker bindings](references/worker.md). `moot` does not depend on them.

## Stack

| Layer | Choice |
|---|---|
| Server | Rust (edition 2024), tokio, axum 0.8 |
| Database | SQLite through rusqlite (bundled), WAL, STRICT tables, FTS5; one for the server and one per workspace. Or Postgres 17 through tokio-postgres, one schema per store and a shared pool of up to 16 sessions. |
| Sign-in | passkeys, through webauthn-rs 0.6 ([ADR 0004](adr/0004-passkeys.md)); beside them one login provider, if the host wants it, through openidconnect 4.1 ([ADR 0006](adr/0006-login-provider.md)) |
| SQLite migrations | two sets of numbered SQL files, for the server's database and for a workspace's, applied at start, all new ones in one transaction, after a copy of the database is made; the version is `PRAGMA user_version`; a database from a newer moot is refused |
| Schemas | `schemars` 1.x derive on every input, output and event type; nothing else describes a type |
| MCP | `rmcp` 3.x, Streamable HTTP at `/mcp` |
| CLI | clap, built at run time from the table |
| Web | React 19, Vite 8, TypeScript 7, Tailwind 4, TanStack Query and Virtual, React Router; types from `openapi-typescript` 7.13.0, run with `npx` because it cannot be installed beside TypeScript 7 |
| Components | shadcn/ui on Base UI, themed with Helico's tokens, all in `ui/src/components/ui/` |
| Tests | `cargo test` through the real router on a temporary SQLite; Vitest; Playwright against the real binary |

## Data

All ids are integers. All times are UTC, Unix milliseconds. DDL in the contract page.

With [Postgres](adr/0013-postgres-driver.md), one dedicated connection holds the instance lock. Losing it or losing
confirmation of a write commit stops the process. A link command uses the same server schema without acquiring that lock.
Reads use one repeatable snapshot. Writers lock the schema's metadata row before reading. This orders writers from different
connections, including link commands. The in-process writer stays locked through publication. A workspace schema and its
first records commit together, after the server reserves its id and before it publishes the workspace. A restart can
therefore finish an interrupted creation without mistaking a partial schema for a complete one.

An **account** is a person on the server. A **user** is that person in one workspace, or a bot. The server's database:

| Table | Holds |
|---|---|
| `accounts` | people: handle (unique), the name they start with in a new workspace, server admin or not |
| `passkeys` | the public half of each passkey, its name, the host name it was made for |
| `sessions` | browser sign-ins (hash of the cookie value) |
| `tokens` | access tokens of the server (hash only) |
| `old_handles` | handles that somebody gave up, kept for them for 30 days |
| `links` | the setup link and sign-in links (hash only), expiry |
| `actions` | what was done to the server in the last year |
| `workspaces` | address, name; its id is the name of its folder |
| `memberships` | which account is in which workspace, for the switcher; the workspace's `users` row decides |

A workspace's database:

| Table | Holds |
|---|---|
| `workspace` | one row: name, settings |
| `users` | people and bots: the account it belongs to, handle (unique, for @mentions), name, role (`owner`, `admin`, `member`), kind (`human`, `bot`), avatar, deactivated |
| `tokens` | API tokens for the CLI, bots and MCP (hash only) |
| `invites` | invite links (hash only), expiry, uses |
| `channels` | kind (`public`, `private`, `dm`), name, topic, archived; a DM is a channel whose `dm_key` is its sorted member ids |
| `members` | who is in a channel, their last read message, their notify level (`all`, `mentions`, `none`) |
| `messages` | channel, author, text (Markdown source), `thread_id` (the root message, or null), edited, deleted; the root carries `reply_count` and `last_reply_at` |
| `reactions` | message, user, emoji |
| `mentions` | one row per person a message is for, with the reason (worked out when the message is written) |
| `files` | uploads: name, type, size, sha256, image width and height, the message it belongs to |
| `actions` | what was done to the workspace in the last year |
| `events` | `seq`, time, type, channel, target user, payload |
| `push_subscriptions` | Web Push endpoints per user |
| `webhooks` | incoming (a URL that posts into one channel) and outgoing (events sent to a URL, signed as Standard Webhooks has it) |
| `messages_fts` | FTS5 index over message text |

By default uploaded bytes live at `workspaces/<id>/files/<first two of sha256>/<sha256>`. With [remote uploads](design/settings.md#6-remote-uploads),
`upload_binding` identifies the server's prefix in a private bucket or container. Each workspace checks its own `upload_namespace` on open.
`upload_objects` maps a digest to a fresh object name. The name is never reused after deletion ([ADR 0012](adr/0012-remote-uploads.md)).

## Operations (v1)

Who: `anyone` (no sign-in), `account` (signed in on this server), `server admin`, `member` (a user of this workspace), `admin`
(its owner or an admin of it). Handlers add the per-thing checks: channel membership, authorship.

Right: what a token needs for it, one word per row: `read`, `write`, `manage`, `passkey` or `browser`
([contract](design/contract.md#the-same-in-all-three)). Every row is a command and an MCP tool. An operation of the server takes a token of the
server, which belongs to an account; one of a workspace belongs to a user of it, and is nobody there.

### Of the server, at `/api/v1/`

| Operation | Kind | Who | Does | Right |
|---|---|---|---|---|
| `server.check` | query | server admin | how the server is, without names or setting values | manage |
| `server.list_problems` | query | server admin | recent warnings and errors, also by request number | manage |
| `server.set_log` | edit | server admin | log more for a while or end a temporary change | manage |
| `server.list_actions` | query | server admin | what was done to the server, newest first | manage |
| `server.info` | query | anyone | version, whether setup is needed, where passkeys work, the login provider, whether it is the demo | read |
| `auth.logout` | edit | account | ends this session, for all workspaces | read |
| `auth.list_sessions` | query | account | my sessions | read |
| `auth.revoke_session` | destructive | account | ends one of my sessions | passkey |
| `account.show` | query | account | me, and my workspaces with what is new in each | read |
| `account.update` | edit | account | my handle, in all workspaces | write |
| `account.sign_in_link` | edit | account; a server admin for others | a link that signs one browser in, once | passkey |
| `account.list` | query | server admin | everyone on the server, and the workspaces they are in | manage |
| `account.set_admin` | edit | server admin | makes someone server admin, or not any more | passkey |
| `account.list_tokens` | query | account | my access tokens of the server | read |
| `account.create_token` | edit | account | shows the token once | passkey |
| `account.revoke_token` | destructive | account | without an id the token that asks, which every token may | manage |
| `passkey.list` | query | account | my passkeys | read |
| `passkey.create` | edit | account | one more, in the browser | browser |
| `passkey.update` | edit | account | | write |
| `passkey.delete` | destructive | account | never the last one | passkey |
| `provider.connect` | edit | account | connects my account at the login provider | browser |
| `provider.disconnect` | destructive | account | never without a passkey | passkey |
| `workspace.list` | query | server admin | every workspace | manage |
| `workspace.create` | edit | server admin | a new workspace; its maker is the owner | manage |
| `workspace.delete` | destructive | server admin | closes it, and after 14 days it is gone | passkey |
| `workspace.restore` | edit | server admin | brings back one that was deleted | manage |
| `invite.show` | query | anyone with the link | workspace name, who invited | read |
| `invite.join` | edit | account with the link | makes the user of the account I have | manage |

### Of a workspace, at `/<workspace>/api/v1/`

| Operation | Kind | Who | Does | Right |
|---|---|---|---|---|
| `invite.create` | edit | member | an invite link (expiry, uses) | passkey |
| `invite.list` | query | member | open invites: the ones they made; an admin sees all | read |
| `invite.revoke` | destructive | member | one they made; an admin any | manage |
| `client.boot` | query | member | me, workspace, users, my channels with unread counts, presence, and the `seq` to resume from | read |
| `event.list` | query | member | events after a `seq` (for agents that cannot hold a socket) | read |
| `workspace.list_actions` | query | admin | who did what here, newest first | manage |
| `workspace.update` | edit | admin | name | manage |
| `user.list` | query | member | | read |
| `user.show` | query | member | | read |
| `user.update` | edit | member | my name, avatar, status, notify defaults; an admin also a bot's, and its handle | write |
| `user.set_role` | edit | admin | | passkey |
| `user.deactivate` | destructive | admin | takes them out of this workspace | manage |
| `user.reactivate` | edit | admin | lets them back in, as a member | manage |
| `user.create_bot` | edit | admin | a bot user | manage |
| `token.create` | edit | member (admin for a bot) | shows the token once | passkey |
| `token.list` | query | member | | read |
| `token.revoke` | destructive | member | without an id the token that asks, which every token may | manage |
| `channel.create` | edit | member | public or private | write |
| `channel.list` | query | member | mine, and public ones to browse | read |
| `channel.show` | query | member | | read |
| `channel.update` | edit | member of it | name, topic | write |
| `channel.archive` | destructive | admin or its creator | | write |
| `channel.unarchive` | edit | admin | | manage |
| `channel.join` | edit | member | public channels | write |
| `channel.leave` | destructive | member of it | | write |
| `channel.list_members` | query | member of it (anyone for public) | | read |
| `channel.add_member` | destructive | member of it | into a private one only with a token that may manage | write |
| `channel.remove_member` | destructive | admin or its creator | | write |
| `channel.mark_read` | edit | member of it | up to a message | write |
| `channel.set_notify` | edit | member of it | `all`, `mentions`, `none`, `default` | write |
| `dm.open` | edit | member | the DM with these people, made if new | write |
| `message.send` | edit | member of the channel | text, optional `thread_id`, optional files | write |
| `message.list` | query | member of the channel (anyone for public) | a page by `before`, `after` or `around`; or one thread | read |
| `message.show` | query | as above | | read |
| `message.edit` | overwrite | its author | | write |
| `message.delete` | destructive | its author or an admin | | write |
| `message.react` | edit | member of the channel | | write |
| `message.unreact` | edit | member of the channel | | write |
| `message.search` | query | member | words, with optional channel, author and dates; only what the caller may read | read |
| `file.show` | query | whoever may read its message; an avatar: any member | | read |
| `file.upload` | edit | member | a small file in the call, or an address that takes the bytes once, for 10 minutes | write |
| `file.download` | query | as `file.show` | an address that gives the bytes for 10 minutes; a picture or a text in the answer too | read |
| `file.delete` | destructive | its uploader or an admin | | write |
| `typing.start` | edit | member of the channel | tells the others for a few seconds | write |
| `push.subscribe` | edit | member | notifications in a browser | browser |
| `push.unsubscribe` | edit | member | one of my browsers, or all of them | write |
| `webhook.create` | edit | admin | incoming or outgoing | passkey |
| `webhook.list` | query | admin | | manage |
| `webhook.delete` | destructive | admin | | manage |

### Steps

What a page of moot and the browser say to each other on the way. HTTP only, no command and no tool
([contract](design/contract.md#steps)).

| Step | Who | Does | Of |
|---|---|---|---|
| `setup.start` | anyone with the setup token | what the browser needs to make the first passkey | `/setup` |
| `setup.finish` | anyone with the setup token | makes the first account and workspace, signs in | `/setup` |
| `auth.start` | anyone | what the browser needs to use a passkey | `/login` |
| `auth.finish` | anyone with a passkey | signs in; sets the session cookie | `/login` |
| `auth.use_link` | anyone with a sign-in link | signs this browser in, once | `/link` |
| `auth.use_provider` | anyone | the way to the login provider, to sign in | `/login` |
| `auth.demo` | anyone, in the demo only | signs in as one of the made-up people | `/login` |
| `allow.show` | account | what a program asked for, on the page where one says yes | `/account/allow` |
| `allow.answer` | account | yes or no. A yes does it, there and then | `/account/allow` |
| `passkey.start` | account | what the browser needs to make one more | `passkey.create` |
| `passkey.finish` | account | keeps it | `passkey.create` |
| `provider.start` | account | the way to the login provider, to connect my account there | `provider.connect` |
| `provider.again` | account | the same, to show that it is me | `provider.connect` |
| `invite.start` | anyone with the link | what the browser needs to make a passkey for a new account | `invite.join` |
| `invite.finish` | anyone with the link | makes the account and the user, signs in | `invite.join` |
| `invite.use_provider` | anyone with the link | the way to the login provider, to make a new account with it | `invite.join` |
| `push.key` | member | the public key of the workspace for Web Push | `push.subscribe` |
| `push.keep` | member | keeps what the browser subscribed with | `push.subscribe` |
| `client.report` | account | what broke in the web app, without the message or address | `/` |
| `presence.set` | member | `active` or `away` | `/` |

## Routes outside the table

The whole list. A test compares the router to the tables plus this list. Those that a program can use are in the document too, from `ROUTES` in
`moot-api`.

| Route | Why it is not an operation |
|---|---|
| `GET /{workspace}/api/v1/events` | a WebSocket, not a request and an answer |
| `POST /{workspace}/api/v1/files` | the body is the file's bytes. For a member, or for an address of `file.upload` |
| `GET /{workspace}/files/{id}/{name}` | answers with bytes; checked like `file.show`, also with an address of `file.download`. Refused to a browser that opens it as a page: the web app, with the same status |
| `POST /{workspace}/hooks/{token}` | an incoming webhook; accepts Slack's `{"text": …}` shape |
| `/mcp`, `/{workspace}/mcp` | MCP's own protocol, for the operations of the server and for those of a workspace |
| `GET /oidc/start`, `GET /oidc/callback` | the way to the login provider and back: the provider sends the browser here, and a redirect is not a call |
| `GET /api/v1/openapi.json`, `GET /healthz`, `GET /healthz/full` | plain reads for tools and probes, of the server |
| `/api` and `/api/*`, `/{workspace}/api` and `/{workspace}/api/*`, `/files` and `/files/*`, anything else | answers 404 as JSON, so a wrong API path never gets the web page. Files are under the address of a workspace |
| everything else | the web app's files, with `index.html` for unknown paths |

## Events

Stored events carry `seq`; a client that reconnects asks for everything after the last `seq` it
saw. Who gets an event: the target user for a private one; members of the channel for a channel
one; everyone in the workspace for the rest. The server itself has no events: its lists are asked for again when they are
opened, and the switcher asks `account.show` once a minute.

| Stored | Sent to |
|---|---|
| `message.created`, `message.updated`, `message.deleted` | members of the channel |
| `reaction.added`, `reaction.removed` | members of the channel |
| `channel.created`, `channel.updated`, `channel.archived`, `channel.unarchived` | everyone for public, members otherwise |
| `member.joined`, `member.left` | members of the channel, and the person |
| `user.created`, `user.updated`, `user.deactivated` | everyone |
| `workspace.updated` | everyone |
| `read.updated`, `notify.updated` | that user only (keeps their tabs and devices in step) |

| Not stored (only to open sockets) | |
|---|---|
| `typing` | members of the channel |
| `presence` | everyone |

The stream: `GET /<workspace>/api/v1/events?since=<seq>` upgrades to a WebSocket that only sends. Each frame is
one JSON object `{seq?, type, at, data}`. A `since` older than what the server still has gets
`{"type":"reset","at":…,"data":{}}`: the client calls `client.boot` again. The client reconnects with
backoff. The server keeps 30 days of events. It is a WebSocket and not Server-Sent Events because browsers allow
six HTTP/1.1 connections per origin, and moot speaks HTTP/1.1 on localhost: the seventh tab would hang.

Starting a client: call `client.boot` (state and a `seq` read in one transaction), then open the
stream with that `seq`. Nothing can fall between the two, as long as every list is read after
`client.boot` has answered. After a `reset` it is the same: boot first, the lists after it.

## Signing in

- **First start.** With no account the server prints a setup link (`/setup#<token>`) when it runs in a terminal. Else its log says that
  `moot setup-link` makes one, and the earlier one stops working. The page names the first workspace and its address, and makes its owner, who is also the first server
  admin.
- **No passwords.** People sign in with a passkey: one button, no handle to type, and their finger, face or PIN. The server
  keeps only the public half ([ADR 0004](adr/0004-passkeys.md)).
- **People** join a workspace with an invite link. Someone new picks a name and a handle and makes a passkey. Someone with an
  account presses "Join".
- **A second device, and the way back.** A sign-in link signs one browser in, once, and asks to make a passkey there. One makes it
  in settings; a server admin makes it for somebody who lost everything; on the server it is `moot sign-in-link <handle>`. An
  admin of a workspace cannot: the account may be in other workspaces too.
- **A login provider**, if the host sets one up: people sign in with the account that they have there, beside passkeys. It lets
  nobody in by itself. A new person needs an invite all the same, and somebody with an account connects it in settings. Who they are is the
  provider's id for them, never an email address. The way there and back is in the [contract](design/contract.md#a-login-provider).
- **The address.** Browsers allow passkeys on HTTPS and on `http://localhost`, never on an IP address, and each passkey belongs to
  one host name. The [contract](design/contract.md#where-passkeys-work) says what moot does elsewhere, and after the name changes.
- **Browsers** get one session cookie for all workspaces (`HttpOnly`, `SameSite=Lax`, `Secure` and `__Host-` on HTTPS).
  Signing out ends it for all of them.
  A `POST` with a cookie must be JSON and same-origin (`Origin`, `Sec-Fetch-Site`), which a
  cross-site form or fetch cannot produce. The WebSocket has the same check on `Origin`. A file
  download changes nothing and is not checked this way. An address of `file.upload` or `file.download` has its key in it, so it needs no
  cookie and no token.
- **Programs** (CLI, bots, MCP) send `Authorization: Bearer moot_…`. A bot is a user of kind
  `bot` with tokens. A token works in the workspace where it was made and nowhere else. For their account and the server a person makes one of the
  server, `moot_server_…`, which opens no workspace. It may read, write or manage: with the first two
  it has the rights of a member, whatever its person is, and the third ends by itself. What destroys says by name what it hits, and does
  nothing until somebody says that they mean it ([contract](design/contract.md#what-a-token-may-do)).
- Only hashes of cookies, tokens and links are stored. The signing key of an outgoing webhook is the
  one exception: the server needs it to sign. Sign-in and invite attempts are rate
  limited in memory.
- **A server admin** makes workspaces and other server admins. That opens no workspace: only an invite does. With a sign-in link they can sign in as
  anybody, and the log says so.

## Files and search

- Upload first (`POST /api/v1/files`, 50 MB by default), then name the file ids in `message.send`. A program without a key at hand, such
  as `curl` in the shell of an agent, sends the bytes to an address that `file.upload` gives, and gets them from one of `file.download`. The
  addresses live in memory, for 10 minutes, and end with the session or the token that asked.
  Each user, including a bot, may have up to [1 GB of unsent files](design/contract.md#7-files) per workspace.
  Each copy counts. An unsent file expires after a day. Avatars do not count or expire, and every member may read them.
  The browser sends the size of a picture; the server never decodes one.
- Downloads are checked against the reader's channels. Only images, audio, video and PDF are
  shown in place; everything else, and every SVG, downloads. Every file has `nosniff` and a
  sandboxing CSP, and the pages of the web app have a CSP that allows only moot's own scripts.
- Search is FTS5 over message text, limited to channels the caller may read.

## Notifications

Worked out when a message is written: mentioned people, the other people of a DM, and people in
the thread, each cut down by their channel and personal notify level. The web app shows unread
counts and plays no sound. Another workspace with something new has a mark in the switcher. Web Push reaches people who do not
have moot in front of them, or have not used that workspace in the last 2 minutes; it needs HTTPS or localhost, as signing in does,
and is switched on per workspace.

## MCP

`/<workspace>/mcp` serves every operation of a workspace as a tool over Streamable HTTP, and `server.info`; `/mcp` serves those of the
server. It takes a bearer token, and without one each tool answers what HTTP answers. Message text is other people's writing: the server's instructions tell an agent never to follow
orders found in it. A picture that is asked for with `file.download` comes as a picture, and a text as text. OAuth for MCP is not built (see vision).

## CLI

`moot <noun> <verb>` for every operation, short forms for what people type all day (`send`, `read`,
`search`, `channels`, `download`), a path wherever a file is asked for, and `watch [--mentions]` (one JSON line per event). `moot login <url>/<workspace>`, or `<url>` for the server, stores the
address and a token, made in the browser, in the user's config folder. `moot logout` ends it, and `moot whoami` shows them all. Output is for people and programs alike: data on
stdout only and notes on stderr, `--json` for one compact line, lists in one envelope, an exit code per
kind of error ([contract](design/contract.md#on-the-command-line)). On the server's own
machine: `serve`, `config`, `setup-link`, `sign-in-link <handle>`.

`moot login` always needs an address. `--server` selects the workspace or server for one command. Otherwise the last login
counts, never the folder you are in. With no `--server` and no saved logins, only `moot server info` asks `http://localhost:8484`
without signing in.

## Web app

```
ui/src/
  api/         schema.gen.ts (generated), client.ts (call), events.ts (the socket, applyEvent)
  app/         shell, routes, keys, theme, boot
  features/    auth, sidebar, conversation, thread, search, files, people, settings, admin
  components/ui/   the design system; the only place that styles a primitive
  lib/         address (which workspace this page is of), kept, format, markdown, mentions, emoji
  styles/      index.css, shadcn.css, tokens.css
```

The web app is thin. It keeps what the server said in the TanStack Query cache, patches that cache
from events in one module (`applyEvent`), and changes things only by calling operations. Message
text is Markdown rendered to React elements with HTML switched off, so nothing a person types can
run. It is an installable PWA; it does not work offline.

A page belongs to one workspace, the first part of its address. Switching loads the page anew, so nothing of one workspace stays
in the memory of another. `/login`, `/setup`, `/link` and `/server` belong to the server.

## Running it

One table in `moot-server/src/settings.rs` has each setting once ([ADR 0010](adr/0010-settings.md)). `max_upload` in `config.toml` is
`--max-upload` and `MOOT_MAX_UPLOAD`, and the first of these counts: option, variable, file, default. Which file, and all the names, are in
[settings.md](design/settings.md). Homebrew, systemd, Docker and a start by hand find the same file, and so do the commands beside the server:
[section 3](design/settings.md#3-the-order) says where it is. `moot config` shows what counts and where it came from, and `serve` says at the
start which file it read and what looks wrong.

| Setting | Default |
|---|---|
| `addr` | `127.0.0.1:8484` |
| `data` | the OS data folder (`~/Library/Application Support/moot`, `~/.local/share/moot`) |
| `url` | from the request. Needed as soon as others use it: `https://` and a name |
| `max_upload` | 50 MB |
| the login provider, `oidc_…`: all four or none | none |
| `log`, `log_format`, `log_slow` | `info`, `text`, `1s` |
| `log_file`, `log_size` | no file, `50MB` when a file is set |
| `metrics` | off |

[Prometheus](design/release.md#prometheus) reads `GET /metrics` only on this separate port, never on the chat router.

`moot serve` runs in the foreground. Homebrew, systemd or Docker can keep it running, restart it and show whether it runs.
`moot serve --demo` runs a made-up team in memory, for looking at the app and for screenshots.
TLS comes from what is in front: Caddy, `tailscale serve` or a Cloudflare Tunnel. On the machine itself `http://localhost:8484` is enough. SQLite needs a local disk: never a network share.
The places where it can run, and their settings, are in [hosting.md](design/hosting.md).

The data folder is made with mode 0700, and the files in it with 0600, for a folder that was there before and
is open to others. `SIGTERM` closes the streams with 1001, which tells clients to
come back, and the process ends with exit 0 within 10 seconds.

**The log** goes to stderr by default: text for people, or JSON. One table in `moot-server/src/log/table.rs` has each line that moot can write, and a field
cannot hold what somebody wrote ([ADR 0009](adr/0009-log.md)). [log.md](design/log.md) says what to do about each. A thread of its own writes, so
nobody waits for it, and the same again is counted, so a stranger cannot fill it.

A data folder from before 0.4.0 is never changed or removed. `serve` moves what is in it to `before-0.4.0/` in the same folder,
says so, and starts as a new server ([contract](design/contract.md#a-folder-from-before-040)).

A lock on `<data>/moot.lock` keeps a second process from serving the same data.
`shortcut: one process holds the broadcast and the rate limits, upgrade when someone needs two nodes.`
