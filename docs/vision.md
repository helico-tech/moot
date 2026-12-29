# Vision

moot is team chat a small team runs for itself. It should feel familiar in the first minute and
never get in the way after that.

- **Yours.** One binary on a machine you pick. By default, one data folder and no account anywhere else. If you choose managed
  storage, it is in your own account. One server holds the workspaces of all your teams.
- **Just works.** `moot serve` and a browser. Nothing else to install, configure or keep alive. For more people than you: a
  name and HTTPS, because passkeys need them.
- **Familiar.** Channels, threads, direct messages, reactions, mentions, files, search. A person
  who has used any team chat knows where everything is.
- **Agents are users too.** Every action is an operation, so a person, the CLI, an MCP client and
  a bot all do the same things in the same way.
- **Never crash, never lose a message.** Bad input gets an error. A message that was accepted is on
  disk.
- **Looks cared for.** Calm, quick, readable. Light and dark. Desktop and phone from the same code.
- **Plain English.** Short sentences and common words, in the app and in the docs.
- **Small on purpose.** A new idea has to earn its place against the list below.

## Not building

Each of these is a decision. Adding one needs an ADR that says what changed.

| Not building | Instead |
|---|---|
| Channels or direct messages shared between workspaces | a workspace per team, on one server, and one sign-in for all |
| A required database or object storage service | SQLite and a folder by default; optional Postgres, AWS S3 and Azure Blob Storage ([ADR 0011](adr/0011-configurable-storage.md)) |
| More than one process for a workspace, a cluster of moots | one process, also in Kubernetes |
| Email, and sign-in by email | invite links and sign-in links |
| Passwords, codes from an app (TOTP) | passkeys |
| SAML, SCIM, more than one login provider | passkeys; from M5 one OpenID Connect provider per server, if the host wants it |
| OAuth for MCP | a bearer token |
| Calls, huddles, screen sharing | paste a link to a call |
| Federation, shared channels between servers | |
| End-to-end encryption | TLS in front, a server you trust |
| Native desktop and phone apps | an installable web app |
| Working offline | the web app needs the server |
| A plugin runtime | operations, events, webhooks, bots |
| A rich-text editor | Markdown in a text box |
| Link previews fetched by the server | the link, as text |
| Custom emoji | Unicode emoji |
| Pins, bookmarks, starred channels, sidebar sections | |
| Per-thread read state, a Threads inbox | a thread's replies notify the people in it |
| Thumbnails made by the server | the browser scales the image |
| Guests, and roles beyond owner, admin, member | |
| Message retention rules, exports for compliance | |
| Backup and restore commands | the host backs up and restores records and uploads together with the tools for SQLite or Postgres and the upload store |
| Translations of the app | English |
| Pixel-diff screenshot baselines | the designer review of every screen at every milestone |
