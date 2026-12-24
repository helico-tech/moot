# Architecture

How moot fits together. This page is the spine: the other design pages expand it and never
contradict it. Decisions behind it are in [adr/](adr/). Details:
[contract](design/contract.md) (tables, operations, events),
[UI](design/ui.md), [testing](design/testing.md), [release](design/release.md).

## What it is

Team chat for a small team that hosts it for itself. **One server is one workspace.**

- One binary, `moot`. `moot serve` runs the server with the web app inside it. Every other
  subcommand is the CLI.
- One data folder: `moot.db` (SQLite) and `files/` (uploads). `moot backup` makes a whole copy
  while the server runs; with the server stopped, a copy of the folder is one too.
- No other service: no Postgres, no Redis, no object store, no mail server.

## Picture

```
 browser (React) ─┐
 moot CLI ────────┼─ POST /api/v1/<noun>.<verb> ─▶ operation table ─▶ handler ─▶ store (SQLite)
 MCP client ──────┘        (JSON in, JSON out)                          │  same transaction
 bots, webhooks                                                          ▼
        ▲                                                         events table
        └──────── GET /api/v1/events (WebSocket, resumable) ◀──── broadcast
```

## The one rule: operations in, events out

**An operation** is one user-visible action: an id (`message.send`), a kind (`query`, `edit`,
`destructive`), who may call it, a typed input and a typed output. Every operation is listed once,
in the table in `moot-api`. From that table come:

| Surface | Shape |
|---|---|
| HTTP | `POST /api/v1/message.send`, JSON body in, JSON out |
| OpenAPI | one path per operation in `docs/openapi.json` (3.1, checked in) |
| MCP | tool `message_send`, input schema from the same type, hints from the kind |
| CLI | `moot message send --channel general "hi"` |
| Web UI | `call("message.send", input)`, typed from `openapi.json` |

Slack's own Web API has this shape (`chat.postMessage`). Queries are POST too: one rule, no
exceptions.

**An event** is one fact that happened (`message.created`). Every operation that changes data other
people see, or one's other tabs show, writes its events to the `events` table in the same SQLite
transaction, each with the next `seq`. The contract lists the few that write none.
Every reader gets the same stream: the web app, `moot watch`, bots, outgoing webhooks.

So a developer extends moot by adding an operation, and integrates with it by reading events.
There is no third way in. Routes outside the table are a short fixed list (below) and a test
fails when another appears.

## Crates

| Crate | Job | May depend on |
|---|---|---|
| `moot-api` | The operation table, input and output types, event types, error codes, the OpenAPI document. No I/O. | serde, schemars |
| `moot-server` | `store` (the only SQL), `ops` (one file per noun), `events`, `auth`, `files`, `push`, `http` (the router), `mcp`. | moot-api, axum, rusqlite, rmcp, reqwest (Web Push and outgoing webhooks) |
| `moot-web` | The built web app, compiled in (`build.rs` embeds `ui/dist`); `ui/` is the React app. Builds without Node: then it serves a page that says how to build the UI. | axum |
| `moot` | The binary: `serve`, `backup`, `setup-link`, `reset-link`, the CLI made from the table, `watch`, `login`. | all of the above, clap, reqwest, tokio-tungstenite |

Cargo's dependency graph is the layer check: `moot-api` cannot reach a socket or a file, and
only `moot-server::store` names `rusqlite`. The table names the crates that shape the design. The full
lists are in [rust-stack.md](references/rust-stack.md) and [web-stack.md](references/web-stack.md);
ADR 0001 accepts both.

## Stack

| Layer | Choice |
|---|---|
| Server | Rust (edition 2024), tokio, axum 0.8 |
| Database | SQLite through rusqlite (bundled), WAL, STRICT tables, FTS5; one writer connection, a few readers, called with `spawn_blocking` |
| Migrations | numbered SQL files applied at start, all new ones in one transaction, after a copy of the database is made; the version is `PRAGMA user_version`; a database from a newer moot is refused |
| Schemas | `schemars` 1.x derive on every input, output and event type; nothing else describes a type |
| MCP | `rmcp` 3.x, Streamable HTTP at `/mcp` |
| CLI | clap, built at run time from the table |
| Web | React 19, Vite 8, TypeScript 7, Tailwind 4, TanStack Query and Virtual, React Router; types from `openapi-typescript` 7.13.0, run with `npx` because it cannot be installed beside TypeScript 7 |
| Components | shadcn/ui on Base UI, themed with Helico's tokens, all in `ui/src/components/ui/` |
| Tests | `cargo test` through the real router on a temporary SQLite; Vitest; Playwright against the real binary |

## Data

All ids are integers from SQLite. All times are UTC, Unix milliseconds. Tables (DDL in the
contract page):

| Table | Holds |
|---|---|
| `workspace` | one row: name, settings |
| `users` | people and bots: handle (unique, for @mentions), name, role (`owner`, `admin`, `member`), kind (`human`, `bot`), password hash, avatar, deactivated |
| `sessions` | browser sign-ins (hash of the cookie value) |
| `tokens` | API tokens for the CLI, bots and MCP (hash only) |
| `invites` | invite links and password-reset links (hash only), expiry, uses |
| `channels` | kind (`public`, `private`, `dm`), name, topic, archived; a DM is a channel whose `dm_key` is its sorted member ids |
| `members` | who is in a channel, their last read message, their notify level (`all`, `mentions`, `none`) |
| `messages` | channel, author, text (Markdown source), `thread_id` (the root message, or null), edited, deleted; the root carries `reply_count` and `last_reply_at` |
| `reactions` | message, user, emoji |
| `mentions` | one row per person a message is for, with the reason (worked out when the message is written) |
| `files` | uploads: name, type, size, sha256, image width and height, the message it belongs to |
| `events` | `seq`, time, type, channel, target user, payload |
| `push_subscriptions` | Web Push endpoints per user |
| `webhooks` | incoming (a URL that posts into one channel) and outgoing (events sent to a URL, signed) |
| `messages_fts` | FTS5 index over message text |

Uploaded bytes live on disk at `files/<first two of sha256>/<sha256>`.

## Operations (v1)

Who: `anyone` (no sign-in), `member` (any signed-in user), `admin` (owner or admin). Handlers add
the per-thing checks: channel membership, authorship. `mcp: no` marks operations that hand over
identity, and the few that only a browser needs; they are never MCP tools. Seven operations need a
browser session and refuse a token; the contract names them.

| Operation | Kind | Who | Does | MCP |
|---|---|---|---|---|
| `server.info` | query | anyone | name, version, whether setup is needed | yes |
| `setup.complete` | edit | anyone with the setup token | names the workspace, makes the owner, signs in | no |
| `auth.login` | edit | anyone | handle and password; sets the session cookie | no |
| `auth.logout` | edit | member | ends this session | no |
| `auth.sessions` | query | member | my sessions | no |
| `auth.revoke_session` | destructive | member | ends one of my sessions | no |
| `auth.change_password` | edit | member | needs the current password | no |
| `auth.reset_password` | edit | anyone with a reset link | sets a new password | no |
| `invite.create` | edit | member | an invite link (expiry, uses) | no |
| `invite.list` | query | member | open invites: the ones they made; an admin sees all | yes |
| `invite.revoke` | destructive | member | one they made; an admin any | yes |
| `invite.show` | query | anyone with the link | workspace name, who invited | no |
| `invite.accept` | edit | anyone with the link | makes the user, signs in | no |
| `client.boot` | query | member | me, workspace, users, my channels with unread counts, presence, and the `seq` to resume from | yes |
| `event.list` | query | member | events after a `seq` (for agents that cannot hold a socket) | yes |
| `workspace.update` | edit | admin | name | yes |
| `user.list` | query | member | | yes |
| `user.show` | query | member | | yes |
| `user.update` | edit | member | my name, handle, avatar, status, notify defaults; an admin also a bot's | yes |
| `user.set_role` | edit | admin | | no |
| `user.deactivate` | destructive | admin | signs them out everywhere | no |
| `user.reactivate` | edit | admin | | no |
| `user.reset_link` | edit | admin | a password-reset link for someone | no |
| `user.create_bot` | edit | admin | a bot user | no |
| `token.create` | edit | member (admin for a bot) | shows the token once | no |
| `token.list` | query | member | | no |
| `token.revoke` | destructive | member | | no |
| `channel.create` | edit | member | public or private | yes |
| `channel.list` | query | member | mine, and public ones to browse | yes |
| `channel.show` | query | member | | yes |
| `channel.update` | edit | member of it | name, topic | yes |
| `channel.archive` | destructive | admin or its creator | | yes |
| `channel.unarchive` | edit | admin | | yes |
| `channel.join` | edit | member | public channels | yes |
| `channel.leave` | edit | member of it | | yes |
| `channel.members` | query | member of it (anyone for public) | | yes |
| `channel.add_member` | edit | member of it | | yes |
| `channel.remove_member` | destructive | admin or its creator | | yes |
| `channel.mark_read` | edit | member of it | up to a message | yes |
| `channel.set_notify` | edit | member of it | `all`, `mentions`, `none` | yes |
| `dm.open` | edit | member | the DM with these people, made if new | yes |
| `message.send` | edit | member of the channel | text, optional `thread`, optional files | yes |
| `message.list` | query | member of the channel (anyone for public) | a page by `before`, `after` or `around`; or one thread | yes |
| `message.show` | query | as above | | yes |
| `message.edit` | edit | its author | | yes |
| `message.delete` | destructive | its author or an admin | | yes |
| `message.react` | edit | member of the channel | | yes |
| `message.unreact` | edit | member of the channel | | yes |
| `search.messages` | query | member | words, with optional channel, author and dates; only what the caller may read | yes |
| `file.show` | query | whoever may read its message; an avatar: any member | | yes |
| `file.delete` | destructive | its uploader or an admin | | yes |
| `typing.start` | edit | member of the channel | tells the others for a few seconds | no |
| `presence.set` | edit | member | `active` or `away` | no |
| `push.key` | query | member | the server's Web Push public key | no |
| `push.subscribe` | edit | member | | no |
| `push.unsubscribe` | edit | member | | no |
| `webhook.create` | edit | admin | incoming or outgoing | no |
| `webhook.list` | query | admin | | no |
| `webhook.delete` | destructive | admin | | no |

## Routes outside the table

The whole list. A test compares the router to the table plus this list.

| Route | Why it is not an operation |
|---|---|
| `GET /api/v1/events` | a WebSocket, not a request and an answer |
| `POST /api/v1/files` | the body is the file's bytes |
| `GET /files/{id}/{name}` | answers with bytes; checked like `file.show` |
| `POST /hooks/{token}` | an incoming webhook; accepts Slack's `{"text": …}` shape |
| `/mcp` | MCP's own protocol |
| `GET /api/v1/openapi.json`, `GET /healthz` | plain reads for tools and probes |
| `/api` and `/api/*`, anything else | answers 404 as JSON, so a wrong API path never gets the web page |
| everything else | the web app's files, with `index.html` for unknown paths |

## Events

Stored events carry `seq`; a client that reconnects asks for everything after the last `seq` it
saw. Who gets an event: the target user for a private one; members of the channel for a channel
one; everyone for the rest.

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

The stream: `GET /api/v1/events?since=<seq>` upgrades to a WebSocket that only sends. Each frame is
one JSON object `{seq?, type, at, data}`. A `since` older than what the server still has gets
`{"type":"reset","at":…,"data":{}}`: the client calls `client.boot` again. The client reconnects with
backoff. The server keeps 30 days of events. It is a WebSocket and not Server-Sent Events because browsers allow
six HTTP/1.1 connections per origin, and plain HTTP on localhost or a tailnet is a main way to run
moot: the seventh tab would hang.

Starting a client: call `client.boot` (state and a `seq` read in one transaction), then open the
stream with that `seq`. Nothing can fall between the two, as long as every list is read after
`client.boot` has answered. After a `reset` it is the same: boot first, the lists after it.

## Signing in

- **First start.** With an empty database the server prints a setup link (`/setup#<token>`);
  `moot setup-link` makes a new one, and the earlier one stops working. The page names the workspace and makes the owner.
- **People** join with an invite link and pick a handle, a name and a password (argon2id). There
  is no email, so there is no mail server. A lost password is fixed by an admin's reset link, or
  on the server with `moot reset-link <handle>`.
- **Browsers** get a session cookie (`HttpOnly`, `SameSite=Lax`, `Secure` and `__Host-` on HTTPS).
  A `POST` with a cookie must be JSON and same-origin (`Origin`, `Sec-Fetch-Site`), which a
  cross-site form or fetch cannot produce. The WebSocket has the same check on `Origin`. A file
  download changes nothing and is not checked this way.
- **Programs** (CLI, bots, MCP) send `Authorization: Bearer moot_…`. A bot is a user of kind
  `bot` with tokens.
- Only hashes of cookies, tokens and links are stored. The signing key of an outgoing webhook is the
  one exception: the server needs it to sign. Sign-in and invite attempts are rate
  limited in memory.

## Files and search

- Upload first (`POST /api/v1/files`, 50 MB by default), then name the file ids in `message.send`.
  A file nobody attached within a day is removed; an avatar stays, and every member may read it. The
  browser sends the size of a picture; the server never decodes one.
- Downloads are checked against the reader's channels. Only images, audio, video and PDF are
  shown in place; everything else, and every SVG, downloads. Every file has `nosniff` and a
  sandboxing CSP, and the pages of the web app have a CSP that allows only moot's own scripts.
- Search is FTS5 over message text, limited to channels the caller may read.

## Notifications

Worked out when a message is written: mentioned people, the other people of a DM, and people in
the thread, each cut down by their channel and personal notify level. The web app shows unread
counts and plays no sound. Web Push reaches people who have not used moot in the last 2 minutes; it
needs HTTPS (or localhost), so a server on plain HTTP has the counts only.

## MCP

`/mcp` serves the table's `mcp: yes` operations as tools over Streamable HTTP, with a bearer token.
Message text is other people's writing: the server's instructions tell an agent never to follow
orders found in it. OAuth for MCP is not built (see vision).

## CLI

`moot <noun> <verb>` for every operation, short forms for what people type all day (`send`, `log`,
`channels`, `find`), and `watch [--mentions]` (one JSON line per event). `moot login` stores a
server URL and a token in the user's config folder. Output is for people and programs alike: data on
stdout only and notes on stderr, `--json` for one compact line, lists in one envelope, an exit code per
kind of error ([contract](design/contract.md#on-the-command-line)). On the server's own
machine: `serve`, `setup-link`, `reset-link <handle>`, `backup <dir>`.

## Web app

```
ui/src/
  api/         schema.gen.ts (generated), client.ts (call), events.ts (the socket, applyEvent)
  app/         shell, routes, keys, theme, boot
  features/    auth, sidebar, conversation, thread, search, files, people, settings, admin
  components/ui/   the design system; the only place that styles a primitive
  lib/         format, markdown, mentions, emoji
  styles/      index.css, shadcn.css, tokens.css
```

The web app is thin. It keeps what the server said in the TanStack Query cache, patches that cache
from events in one module (`applyEvent`), and changes things only by calling operations. Message
text is Markdown rendered to React elements with HTML switched off, so nothing a person types can
run. It is an installable PWA; it does not work offline.

## Running it

| Setting | Flag, env | Default |
|---|---|---|
| Address | `--addr`, `MOOT_ADDR` | `127.0.0.1:8484` |
| Data folder | `--data`, `MOOT_DATA` | the OS data folder (`~/Library/Application Support/moot`, `~/.local/share/moot`) |
| Public URL | `--url`, `MOOT_URL` | from the request |
| Upload limit | `MOOT_MAX_UPLOAD` | 50 MB |

There is no config file. `moot serve --demo` runs a made-up team in memory, for looking at the app
and for screenshots. TLS comes from what is in front: Caddy, `tailscale serve` or a Cloudflare
Tunnel. SQLite needs a local disk: never a network share.

The data folder is made with mode 0700, and the files in it with 0600, for a folder that was there before and
is open to others. `SIGTERM` closes the streams with 1001, which tells clients to
come back, and the process ends with exit 0 within 10 seconds.

One process, held to that by a lock on `<data>/moot.lock`. `shortcut: one process holds the broadcast and the rate limits, upgrade when someone
needs two nodes.`
