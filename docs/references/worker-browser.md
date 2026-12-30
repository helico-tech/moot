# Local browser checks

`just cloudflare` runs the built web app on a temporary HTTPS localhost port with Miniflare's local certificate. Choose **Use a setup key**. Read the one-use key from the private file named by the command. Do not copy it into a URL, a log or an issue. Stopping the command removes the directory, including the SQLite objects and local R2 data. No Wrangler, account, hosted traffic or persistent login.

`just e2e-cloudflare` uses the ordinary Playwright specs in `crates/moot-web/ui/e2e`. Arguments such as `e2e/live.spec.ts` select a subset. Chromium runs everywhere and Linux also runs the `@webkit` cases. No Mac WebKit (see `playwright.config.ts`). The worker reporter prints source locations instead of action logs or page contents. No traces, videos or screenshots.

Each test starts its own workerd. Setup, sign-in and invitations use the same passkeys as in native tests. A restart keeps the port and temporary storage. The built UI comes from the assets binding, with the Worker first. `check-outbound.mjs` refuses outbound Fetch by default. Like the native test process, browser data preparation can fill a channel faster than the normal rate limit. Only the `worker-checks` build has the private `browser_fixture` export; it changes bucket refill, not authentication or rights. E0-04 uses the default build with normal limits.

## Shared examples

| Specs | What to look for |
|---|---|
| `fixtures`, `start`, `operator-keys`, `passkeys`, `invites` | Deep links, real setup, browser credentials, sessions and one-use links |
| `live`, `unread`, `presence` | Lost replies, unsent messages after changing channels, reconnect after a restart (E1-13), typing and read marks |
| `files`, `uploads` | Private attachments and interrupted uploads. Both the audio scroll and unsent cases in [the stability issue](../../work/issues/native-audio-and-unsent.md) run on both browser paths. |
| `messages`, `channels`, `direct`, `edit`, `reactions`, `threads`, `search` | Authorship, visibility, private membership, ordered updates and navigation |
| `admin`, `people`, `workspaces`, `profile`, `tokens`, `agents`, `allow`, `health`, `actions` | Member, workspace admin and server admin kept separate; grants, program approvals and diagnostics |
