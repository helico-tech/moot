# Changelog

What changed for people who use or host moot. Newest first.

## Unreleased

- Open the setup link that `moot serve` prints: name your workspace and make your account. `moot setup-link` makes a new link.
- Sign in with your handle and password, and sign out from your menu at the bottom of the sidebar. Signing out also ends it in your other tabs.
- Too many wrong passwords, or too many requests, have to wait. The answer says how long.
- `moot serve --demo` says how to sign in: as `mia`, with the password `demo-team`.
- See who is in a channel: press the number of people at its top, or on a phone its name.
- An admin can change the workspace's name, in Settings. Everyone sees the new name at once.
- For scripts: `moot workspace update`, `moot user list`, `moot user show` and `moot channel members`.
- The web app opens in `#general` and shows your channels. It keeps itself up to date.
- A request that is never finished no longer keeps others out.

## 0.1.0 (2026-12-25)

- The web app is inside the program: open the server's address in a browser. For now it only says that moot is running.
- Light and dark: the web app follows your system, or what you choose in Settings.
- A Docker image for amd64 and arm64, `ghcr.io/helico-tech/moot`. It keeps everything in one volume, `/data`.
- `moot serve --demo` shows a made-up team. It is all in memory, and gone when it stops.
- `moot server info` asks a server for its name and version. The same over HTTP (`docs/openapi.json`) and as an MCP tool at `/mcp`.
