# Changelog

What changed for people who use or host moot. Newest first.

## Unreleased

- Open the setup link that `moot serve` prints: name your workspace and make your account. `moot setup-link` makes a new link.
- Invite people with a link: "Invite people" is in the sidebar, in the workspace menu and in `#general`. You choose how long the link works, 1, 7 or 30 days, and for how many people, 1, 10 or 100. Whoever opens it picks a name, a handle and a password, and is in.
- See the invites that are still open, and revoke them, in Settings, Invites. You see your own, an admin sees all of them.
- An invite link has the address in `MOOT_URL`, or else the one you opened moot at. The dialog warns when that works only on this computer. The README says how to run moot for your team.
- Sign in with your handle and password, and sign out from your menu at the bottom of the sidebar. Signing out also ends it in your other tabs.
- Too many wrong passwords, or too many requests, have to wait. The answer says how long.
- `moot serve --demo` says how to sign in: as `mia`, with the password `demo-team`.
- See who is in a channel: press the number of people at its top, or on a phone its name.
- An admin can change the workspace's name, in Settings. Everyone sees the new name at once.
- For scripts: `moot workspace update`, `moot user list`, `moot user show`, `moot channel members`, `moot invite list` and `moot invite revoke`.
- The web app opens in `#general` and shows your channels. It keeps itself up to date.
- A request that is never finished no longer keeps others out.

## 0.1.0 (2026-12-25)

- The web app is inside the program: open the server's address in a browser. For now it only says that moot is running.
- Light and dark: the web app follows your system, or what you choose in Settings.
- A Docker image for amd64 and arm64, `ghcr.io/helico-tech/moot`. It keeps everything in one volume, `/data`.
- `moot serve --demo` shows a made-up team. It is all in memory, and gone when it stops.
- `moot server info` asks a server for its name and version. The same over HTTP (`docs/openapi.json`) and as an MCP tool at `/mcp`.
