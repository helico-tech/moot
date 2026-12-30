# Local browser checks

`just cloudflare` starts the built app at a temporary HTTPS localhost address. It uses Miniflare’s development certificate. Choose **Use a setup key**. Read the one-use key from the private file named by the command. Do not copy it into a URL, a log or an issue. Stopping the command removes the directory, including the SQLite objects and local R2 data. No Wrangler, account, hosted traffic or saved login.

`just e2e-cloudflare` runs the ordinary Playwright specs in `crates/moot-web/ui/e2e`. A file such as `e2e/live.spec.ts` or `--grep 'E1-13'` selects a subset. Chromium runs everywhere. Linux also runs the `@webkit` cases. No Mac WebKit (see `playwright.config.ts`). The Worker reporter prints test names and failing source lines instead of action logs or page contents. No traces, videos or screenshots. The full run keeps the shared `places.ts` checks.

## What runs

Each test starts its own workerd. It serves the built UI, with the Worker before the assets binding. Requests go to the real Server and Workspace objects. A restart keeps their storage and the browser address. Worker setup uses the masked key field, never a link. Reloading or correcting a form requires pasting the key again. The tests check the address, navigation history and both browser stores for the key. `worker-team.ts` makes Harbour Bikes with setup, invitations, passkeys and operations. It does not import demo sessions or turn on demo sign-in.

The local command and E0-04 use the default Worker with normal limits. The latter checks that too many requests delay sign-in and that the browser lets the person try again. Most cases prepare data faster than a person could. Like the native fixture, the private `browser-checks` build lets those buckets refill immediately. It does not enable `worker-checks`, which has a different webhook check for its storage fixtures. Neither the default build nor `worker-checks` alone exports `browser_fixture`. A test that sets the time does so in its own isolate, never with a request header or a production binding.

* A loopback listener relays encrypted bytes unchanged. E1-15 pauses it without closing connections. The other person can still post to the same Worker through Miniflare. E3-03 cuts the connection during upload. These test connection loss, not a power failure on Cloudflare’s machines.
* The unmodified CLI does not trust a development certificate. Its dedicated HTTP loopback listener has one pinned HTTPS upstream, the local Worker. It accepts operation calls and the test workspace’s watch stream, not arbitrary destinations. The CLI reports this listener’s address. The browser uses HTTPS directly.
* `check-outbound.mjs` and the fixture refuse outbound Fetch. Only the exact synthetic webhook and provider endpoints can reach receivers chosen by the test, on loopback, without following redirects. A separate local HTTPS page serves the provider’s consent form or the cross-site fixture. The browser proxy refuses non-local traffic. The notification cases use the same local push stand-in as native, not a browser vendor’s push service.

## Shared examples

| Specs | What to look for |
|---|---|
| `fixtures`, `start`, `operator-keys`, `passkeys`, `provider`, `invites`, `crosssite` | Deep links, real registration and sign-in, one-use links, cookies and origin checks |
| `live`, `unread`, `presence`, `notify`, `restored` | Lost replies, unsent messages after changing channels, reconnect after a restart (E1-13), silence (E1-15), read marks, notifications and history |
| `files`, `uploads` | Private attachments and interrupted uploads. Audio scrolling and the unsent case in [the stability issue](../../work/issues/native-audio-and-unsent.md) both carry `@webkit`. |
| `messages`, `channels`, `direct`, `edit`, `mentions`, `reactions`, `threads`, `search`, `text` | Authorship, private membership, ordered updates, formatting and navigation |
| `admin`, `people`, `workspaces`, `profile`, `tokens`, `agents`, `allow`, `health`, `actions`, `numbers`, `places` | Member, workspace admin and server admin kept separate; CLI, MCP, signed webhooks, approvals, audit and diagnostics |
| `shell`, `phone`, `keyboard`, `overlays`, `controls` | Loading, recovery, focus, layout and touch |

## Host differences

Six native cases are marked `test.skip` on the Worker, by the tests themselves. There is no file exclusion list.

| Native case | Why, and what checks the Worker |
|---|---|
| `fixtures`: invalid startup flags | Only `moot serve` parses them. `check-worker.mjs` checks wrong settings, trusted origin and missing bindings. The shared restart case checks the owner’s workspace after two restarts, not the name of a database file or a listening log line. |
| `passkeys`: E7-11 demo chooser; `allow`: approval without a passkey in the demo | Only `--demo` offers these two exceptions. `check-login.mjs` checks that `auth.demo` is refused. E7-11 on a normal server, real passkey approvals and provider approvals run in the browser. |
| `passkeys`: E7-10 plain LAN and alternate names; `invites`: opening locally with a different public address | The Worker serves only its configured HTTPS origin. E0-03 runs through sign-out and sign-in, but not the final change to a second address. E7-10 still checks browsers without passkeys on the configured origin: login, setup, invite and sign-in pages may only ask for `server.info`. The numeric-address E7-10 case, cross-site tests, shared invite links, `check-worker-assets.mjs` and `check-login.mjs` cover wrong origins and origin-bound links. |
| `numbers`: rename a column in a live native SQLite file | No such file belongs to the Worker’s operator. `check-default-diagnostics.mjs` checks request numbers in real failures, logs and searchable history. The other `numbers` cases and the history and filter checks in `health` run in the browser. |

The Worker uses an admin operation for a sign-in link, not a command on a server’s data directory. `actions` checks who made it. As on native, the shared rescue form case uses a sign-in link and changes the displayed deployment header. `check-login.mjs` separately checks actual `MOOT_RESCUE_KEY` rotation, retirement and replacement passkeys.

The Worker has no unclean process exit to report, so `health` causes three provider failures and checks the warning as both admin and member. `agents` checks the Worker’s public HTTPS rule even for a server admin, as well as a real signed delivery to the local receiver. These are local checks, not evidence about hosted certificates, service limits or delivery to external services.
