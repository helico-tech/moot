# Worker bindings

Checked 29 December 2026 for [ADR 0017](../adr/0017-worker-bindings.md). The versions are in `Cargo.toml` and `Cargo.lock`.

- [wasm-bindgen](https://wasm-bindgen.github.io/wasm-bindgen/reference/deployment.html) 0.2.130 and the CLI of that exact version. Build `wasm32-unknown-unknown`, generate `--target web`, import the compiled module and call `initSync({ module })` once per isolate. Use [Result](https://wasm-bindgen.github.io/wasm-bindgen/reference/types/result.html) for errors. A failed write must reach the transaction owner as a failure, not a successful return containing an error.
- [js-sys Date](https://docs.rs/js-sys/0.3.107/js_sys/struct.Date.html#method.now) 0.3.107 supplies Unix milliseconds. Read it in a request. [Workers time](https://developers.cloudflare.com/workers/runtime-apis/performance/) may not advance during CPU work. Never spin waiting for a later reading. This does not fix a library's own calls to `SystemTime::now()`.
- [getrandom](https://docs.rs/getrandom/0.4.4/getrandom/#webassembly-support) 0.4.4 uses [Web Crypto](https://developers.cloudflare.com/workers/runtime-apis/web-crypto/) with `wasm_js`. No global Rust flags. On [failure](https://docs.rs/getrandom/0.4.4/getrandom/fn.fill.html) discard the entire buffer, issue nothing and return a generic internal error.
- [url](https://docs.rs/url/2.5.9/url/struct.Url.html) 2.5.9 parses an address. It does not check whether a connection to that address is safe. Keep the outgoing destination and redirect checks on the host that connects.

## Durable Object SQLite

Checked with local workerd 1.20261217.1. The [synchronous storage API](https://developers.cloudflare.com/durable-objects/api/sqlite-storage-api/) accepts numbered parameters separately. Read `raw()` rows by position, not name. Bind blobs as `ArrayBuffer` and booleans as 0 or 1. Reject integers outside the safe JavaScript range on the way in and out. Pass a missing message cursor as null and let SQLite supply the upper bound. Never bind `i64::MAX` as a JavaScript number. For changed rows, use SQLite `changes()`, not the number of index writes. Do not return or log driver exceptions.

`transactionSync` must see a throw on refusal. The Rust [scoped callback](https://docs.rs/wasm-bindgen/0.2.130/wasm_bindgen/closure/struct.ScopedClosure.html) cannot suspend or escape. Roll back reads even on success. Publish a write's frames only after the runner returns successfully, in the same turn. This tests local commit order, not a remote durability failure. Never wait for another object or R2 in the callback.

workerd denies both forms of `PRAGMA user_version` with `SQLITE_AUTH`. Open each object with the numbered files from `store/migrations.rs` and a single `moot_schema` row for kind and version. Apply all pending files and the stamp together. Run each file whole so triggers keep their semicolons. Do not initialise over unknown tables or use a newer schema. Native SQLite keeps its own version and backup procedure.

## Directory and workspaces

`worker.mjs` accepts only the configured HTTPS origin. It constructs a fresh message with the operation, workspace address, body and authentication inputs. It does not forward identity headers. Only `Server` resolves accounts. A session supplies a 16-byte account uid. A workspace bearer supplies only its hash, never a fallback cookie. `Workspace` checks its own active membership or token and the operation’s rights before reporting input errors. Neither object exposes a public URL. For unknown or closed addresses, use one empty lookup object (id zero). It does the same indexed lookup but cannot grant access. Never allocate one object per guessed name.

Use the numeric workspace id as the [object name](https://developers.cloudflare.com/durable-objects/api/namespace/). Reserve the address, id, first account and random stamp together. Write that stamp in the same transaction as the first owner, `general`, a Web Crypto P-256 push key and their events. Publish only after a matching probe or a confirmed initialization. Copy the current name and active members, not a second grant to the first owner. The creation action commits with publication. Never give up the reservation on a failed or mismatched probe.

Serialize the handoff with [blockConcurrencyWhile](https://developers.cloudflare.com/durable-objects/api/state/). The workspace never calls back into the waiting server. Schedule a durable [alarm](https://developers.cloudflare.com/durable-objects/api/alarms/) before writes that can leave work on the other side. Save a rotating cursor before contacting at most four workspaces per alarm. Keep an hourly wakeup while retaining deleted workspaces. Ordinary eviction is not a restart. A missed heartbeat of over two hours or a backward clock jump starts a new day of grace.

For a rename, arm the alarm and mark the directory entry before asking the workspace to write. A lost reply leaves the mark. After a confirmed write, copy just the name. A failed copy does not undo success. Clear the mark only if it was not already there: an earlier handle or membership change may still need repair. For a new bot, Server checks the exact cleaned handle against current and retained account handles and holds its turn until the workspace has answered. Workspace rechecks the caller and their rights in the write, then charges for a bot only if the handle is free there too.

For `user.deactivate` and `user.reactivate`, use the same alarm and repair mark. Even a repeat with nothing to change copies the one account’s membership. It does not settle anyone else’s pending changes. A bot has no directory entry. Deactivation increments a user’s membership number in the same transaction. Returning as a member does not restore the old number, tokens or push subscriptions.

Deletion and restoration advance the generation on both sides. Closing copies the last active members, including joins whose replies never arrived. A stale call cannot reopen a closed workspace. Keep a reopening workspace out of routing and the switcher until it acknowledges the new generation. Before removal, mark the directory entry and seal the matching workspace against restoration. Only then remove [private R2 objects](https://developers.cloudflare.com/r2/api/workers/workers-api-reference/) under `workspaces/<id>/<stamp>/`, one page per turn. Record the confirmed removal of the last file page in the directory. Only then ask the workspace to forget its alarm and database, and free the address after confirmation. A lost reply can repeat that work safely. An empty database before file removal is not permission to remove anything. These are local checks, not measurements of hosted durability or limits.

## Invite and token cleanup

`membershipExpiry(workspace, now, cleanup)` contributes one absolute UTC deadline in milliseconds, or none, to the Workspace alarm. It reads the first entry in each of two indexes. A cancelled invite stays for 30 days after cancellation. Any other invite, even one used up, stays for 30 days after its expiry. A human token stays for 90 days from its last use or, if never used, its creation. Access checks use the request clock, never the alarm. A delayed cleanup grants nothing.

The Worker migration records whether each token belongs to a person so idle bots need no alarm. This is only an index hint. Check the owner’s kind again before deleting a token. Repair an incorrect bot hint instead of repeatedly selecting the same row. One turn handles at most 64 rows from each index in one transaction. Recheck the object name and active workspace identity. Pause during closure and purge, and plan again on restore. Do not touch the event log, reader cursors or the Server’s deletion grace.

Discover existing work on first admission. If scheduling fails, keep the original answer and retry discovery on the next admitted turn. Before a confirmed revocation, a deactivation or a change of generation, arm a retry. Recompute the deadline afterwards. A token touch can only postpone expiry, so the existing alarm can check again when it wakes. Pace a backlog at one second, preserve earlier wakes and stop when no work remains.

When integrating approved `invite.create` and `token.create`, include their private creation commits in the same guard and recheck. Never arm on the public request or preview. Combine the deadline with those for uploads, events, webhooks and other cleanup under the one Workspace alarm.

## Token calls

For `token.list`, count one call after the ordinary rate check, even if the role, token rights or input later fail. Count an authenticated socket opening once, not the checks on later pages or wakes. The count includes the list call itself. The last-use timestamp is separate and is touched after the handler.

The native process counts in memory from startup. Workspace instead keeps one private storage value per user who called with a token. Counts survive ordinary eviction and Worker restarts for the same workspace generation. It holds at most 50 token ids, each with 60 minute totals, and an owner check tied to the workspace incarnation, generation and user. It holds no token secrets or lookup hashes. Deleting and restoring a workspace starts a new generation at zero. Purging it removes the storage. Drop a token’s totals on confirmed revocation. Count only the current minute and the preceding 59. Old bins can remain in storage while idle. Ignore expired minutes on access and prune stale ids on a list (even an empty one) or when making room. No timer runs to maintain counts. Statistics are best effort: a storage failure can lose counts but cannot undo or repeat an operation.

## Local check

Install `wasm32-unknown-unknown` for the pinned Rust toolchain. Run `cargo install --locked --root target/tools wasm-bindgen-cli --version 0.2.130`. Install the UI’s Chromium once with `cd crates/moot-web/ui && npm ci && npx playwright install chromium`. From the repository root run `just test-cloudflare`. It builds the web app, checks the two dependency trees, runs Wasm Clippy, builds the workspace crate and checks its bindings against `docs/openapi.json` in [Miniflare](https://developers.cloudflare.com/workers/testing/miniflare/) 5.20261217.1 with workerd 1.20261217.1. No Cloudflare account or Wrangler. With packages and Chromium already cached, set `CARGO_NET_OFFLINE=true` and `npm_config_offline=true`.

The [reconnect check](../../scripts/check-reconnect.mjs) opens two Chromium tabs on an isolated HTTPS port at `localhost`. Only the test supplies a session and serves the built app. Operations and WebSockets go to the Worker. One tab gets an HTML error, reloads, loses its connection and misses a successful send reply. The check compares retries, replay, drafts and read marks with the other tab and a fresh boot. Before that last boot, two starts and one reload made three `account.show` calls locally. Reconnecting needed no extra boot or message list. This short check does not measure the cost of the once-a-minute account refresh or hosted wakeups.

The [browser proof](../../proof/cloudflare/README.md) is a separate experiment. It does not establish that the full dispatcher or the WebAuthn verifier builds for production.

### Hibernating WebSockets

Run the [transport check](../../scripts/check-hibernation.mjs) separately with the same cached packages. It needs no Wasm build.

```sh
mkdir -p target/check-worker
npm_config_offline=true npm install --prefix target/check-worker --ignore-scripts --no-save --no-package-lock --no-audit --no-fund \
  miniflare@5.20261217.1 workerd@1.20261217.1
cp scripts/check-hibernation.mjs target/check-worker/
(cd target/check-worker && unset MINIFLARE_WORKERD_PATH && node check-hibernation.mjs)
```

`unsafeEvictDurableObject` with `webSockets: 'hibernate'` evicted a local test object with two open sockets. A call woke a new instance. It found the sockets by tag, read the saved tags and attachment and sent on the original connection. The client saw 4401 `signed out` after that frame. For an unknown attachment version the first event was 1001 `restarting`, with no frame. These are sample closes, not tests of sign-out or access checks. Allow about 30 seconds for Miniflare to report the closes.

The same check opens two other sockets, each in its own object, without forcing eviction. Four 15-second alarms advance a counter in each attachment. Locally the idle object had a new instance on every wake. The one with a 33-second timer kept the same instance for the first two wakes, then slept. A timer can keep an object active and cost money. A deadline for an outstanding passkey prompt is not a reason to run a timer continuously. A timer cannot guarantee survival across restart.

The [stream](../design/contract.md#the-stream) needs a fresh cursor and access check every 15 seconds. A fixed reply cannot do that. The local socket exposed no `ping()` or `pong()` method. A separate local client saw no incoming control Ping in 60 seconds, although its own Ping received a Pong. A JSON `ping` is not a protocol Ping. The Worker does not yet meet the 45-second unanswered Ping rule.

`just test-cloudflare` also runs the [application fixture](../../scripts/check-streams.mjs) through the public upgrade and the real Rust checks. [Server](../adr/0019-worker-streams.md) saves a version, workspace identity and generation, user and credential ids, the membership number, a cookie rotation marker for sessions, cursor and wake times in each attachment. No credential or reusable lookup hash. After commit, read the log again, never trust an old audience. Local tests force eviction, lose the reply to a join, interrupt replay after 500 events and remove a reader from a private channel before the next page. They check a real alarm, the open-stream limit and credential changes without waiting for another heartbeat.

One delivery turn asks one workspace about at most 64 readers in a single call. Stop at 500 frames or after the event that reaches 1 MiB across that call. Read at most 16 plus one lookahead from SQLite at a time. Give the next turn to the oldest pending reader. Keep a five-second fallback alarm until delivery and repair have both chosen their next deadline.

The fixture opens 50 sockets across three accounts (20, 20 and 10), then hibernates Server. Two public messages with a private one between them take one batched Workspace read per commit. Each socket must receive exactly its account’s `event.list` in order, followed by a presence update. This checks delivery, not cost or speed.

Before sending a frame, the Worker closes the socket with 4408 `too slow` if `bufferedAmount` exceeds 1 MiB. In a separate local check, two `ws` 8.23.1 clients connected directly over loopback TLS. After both initial pings, we paused one client’s socket and waited for the other to read each batch of 60 synthetic events with 8,000 characters each. The check stops sending on a close, after 50 batches or at the 60-second deadline. In two runs the fourth batch crossed the limit. The other client received all 240 events in order and its queue drained to zero. On resuming, the paused client received 231 or 232 events and 4408. Reconnecting with its last received `seq` recovered the remaining nine or eight events.

This byte limit does **not** implement the [native lag rule](../design/contract.md#the-stream). Native closes with 4408 when a stream misses an item in the workspace’s queue of 1,024 live notifications, including transient frames and credential checks. Neither a gap in `seq` nor a count of unacknowledged frames measures that lag. Historical replay alone does not fill the native queue. A native write timeout is separate.

With 1,080 such events already stored and no new writes, an actively reading local Worker client twice saw 4408 after just 199 events. In a diagnostic only, deferring the next replay page for 100 ms while bytes remained queued let it read all 1,080 through the final ping. That experiment did not test revocation or a permanently stalled write.

Typing goes only to connected readers checked in that turn, never to a deferred batch. Presence is a whole list. Keep the latest word in memory and on each of that person's live sockets. Give priority to people in their ten seconds to reconnect, then to the newest words, when saving up to twelve disconnected people's words on each remaining socket in that workspace. This keeps the attachment under 2 KiB. Excess disconnected words and a room with no sockets have no copy after eviction. There is no presence history or database table.

Recheck session sources together on wake and on sign-out. A token socket that learns it was signed out withdraws only its own word. `token.revoke` also withdraws the token’s word directly, even if it never had a socket. Restore the saved words first. Remove only the latest word for that workspace and person if it came from that token, before saving attachments again. A later word from another client still counts for both the dot and the two-minute push check.

Before sending a confirmed `token.revoke` or the deactivation of an active person, Server saves one private interruption marker. It holds the workspace identity, user id and either the token id or membership number. It contains neither a presence declaration nor a credential. Server holds its turn, so only one marker can exist. An explicit refusal keeps the word. On a lost reply or a restart with that marker, ask Workspace whether the same token or membership still works. A lost reply never counts as success.

If the check says yes, keep the word. Otherwise forget only the matching word, even if the check itself failed. Remove every copy from socket attachments before clearing the marker. Finish recovery before serving a reader, checking push suppression or taking another declaration. A failed check alone does not close a stream.

When the token or membership in the marker has ended, close its readers without waiting for a delivery turn. Move unrelated spare words to remaining sockets with room. Clear old words and readers before letting a person back in. An old socket must not count towards the returning person’s stream limit, save their new word or make them appear connected. Check the membership number and credential again on every page. This also catches tokens the deactivated person made for a bot, without ending other grants to that bot. Closing an old socket must not clear a newer word.
