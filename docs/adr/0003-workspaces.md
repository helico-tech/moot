# ADR 0003: several workspaces on one server, with a database each

Status: accepted, 26 December 2026

## Context

Until 0.3.0 one server was one workspace. Somebody who hosts moot for two teams had to run it twice, with two addresses and two
sign-ins. The owner decided: one server holds several workspaces, each at `<url>/<workspace>/`, people are invited per workspace,
one signs in once for all of them, and switches in the web app.

## Decision

- **One small server database**, `server.db`: accounts, their passkeys, sessions and links, the workspaces, and who is in which.
- **One database and one folder of files per workspace**, with everything else. Its tables, queries, events, triggers and access
  rules are those of the one workspace of before. No query has a workspace in it.
- **An account is the person; a user is the person in one workspace.** Handle, passkeys and sessions belong to the account. Name,
  picture, role, status and notify level belong to the user. A bot is a user without an account: it lives in one workspace.
- A request to a workspace looks the session up in the server database, then the user of that account in the workspace. No active
  user there: the workspace does not exist for this person.
- **The user row decides who gets in.** The server's row of "who is in which" is an index, for the switcher. Where the two differ
  after a crash, the user row wins, and the next start repairs the index. Two SQLite files have no common transaction, so each
  action that needs both has an order in which half of it never lets anybody in
  ([contract](../design/contract.md#when-a-write-needs-both-databases)).
- A server admin makes workspaces and sign-in links. That gives no rights inside a workspace: only an invite does. **But a server admin can sign in
  as anybody with a link, and the log says so.** With it they read and write what that person can. A passkey is asked for each link, and the
  person sees each new passkey in their list.
- Each row of the operation table says whether it belongs to the server or to a workspace.

A trial showed that it fits: one `App` with a `Store` per workspace, today's router under `/<workspace>`, and only the look-up of
the caller changed.

Not chosen:

- **One database with a workspace column on everything.** Every query, index and unique rule gets it, and one that is forgotten
  shows a team's messages to another. The search index has no such column. Two files cannot be mixed up by a missing `WHERE`.
- **A server process per workspace** behind a proxy. One sign-in and one switcher then need a service beside them.
- **Channels or direct messages shared between workspaces.** Not built ([vision](../vision.md)).

## What follows

- Workspaces keep data apart, not browsers: they share one origin, so also the cookie and the browser's storage. A script that got
  into one page could reach all workspaces of that person. The content policy and the way messages are drawn stay the guard.
- A backup is several databases. They are copied one after the other, and the repair at the start makes them fit.
- Each workspace holds about a dozen files open. `shortcut: every workspace is open from the start, upgrade when a server has
  dozens.`
- A workspace's writes do not wait for those of another.
- A folder has the workspace's id as its name. An id is never used again, also not one that only a folder still has, and moot makes
  no empty database in the place of one that is gone: so a half restored server cannot show or overwrite somebody else's messages.
- There is no way to give a workspace another address: it is in every link, webhook and MCP client. Until 0.7.0 there was none to delete
  one either. [ADR 0008](0008-one-table.md#a-workspace-can-be-deleted) changed that.
- Data from before 0.4.0 is put aside and not carried over: moot was not in use anywhere.
