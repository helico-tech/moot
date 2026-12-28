# Use `serve` as the only hosting command

**Found in** the CLI design discussion. Promoted to [M5.5-08](../epics/M5.5-storage.md#m55-08-use-serve-as-the-only-hosting-command), for 0.9.0 after the 0.8.0 release. That story owns the implementation criteria; this is the original finding.

## Decision

Host moot with `moot serve`. Homebrew, systemd, Docker or another process manager handles background execution, restarts, status and logs.

Remove the folder-local hosting mode rather than rename its help category. A project folder is not another kind of workspace, and moot does not need its own second process manager. Changing directories must not change where a chat command sends a message.

The product is not live yet. No migration or compatibility layer is needed.

## Scope

- Remove `init`, `start`, `stop`, `status` and `logs`, and the “This project” help category.
- Remove `.moot` discovery, its settings, automatic port selection, background launching, log rotation and stop files.
- Keep `serve`, including `--demo`, explicit flags, environment settings and normal defaults. Keep the data-folder lock and graceful shutdown.
- Keep `setup-link` and `sign-in-link` as local administration commands, using explicit data settings or the normal default. Keep `server info` as an API query, not process management.
- Remove folder-based targeting from chat commands, login, logout and whoami. Explicit `--server` wins, otherwise use the saved login. Require an address for login.
- Update help, current design docs, README, agent instructions and the changelog together. Historical release records need not be rewritten.
- Delete obsolete implementation and tests; do not leave dormant folder-hosting support. Do not delete user data folders.

## Tests

- Removed commands are rejected.
- A `.moot` folder in the working directory or a parent has no effect on hosting settings or the CLI target.
- Explicit server selection and saved logins still work for workspace and server operations.
- `serve` still respects its data, address and URL settings, refuses a second process using the same data, and shuts down cleanly.
- Setup and sign-in links still work with the selected data folder.
- Keep loopback proxy bypass and other protections that are not specific to folder hosting.
- Run `just ci` and the affected CLI integration tests.

## Detail to settle during implementation

`server info` currently defaults to localhost when no address or login exists. Decide explicitly whether to retain that convenience or require an address; removing folder discovery alone does not require changing it.
