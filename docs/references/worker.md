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

Use the numeric workspace id as the [object name](https://developers.cloudflare.com/durable-objects/api/namespace/). Reserve the address, id, first account and random stamp together. Write that stamp in the same transaction as the first owner, `general`, a P-256 push key made by Rust and their events. Publish only after a matching probe or a confirmed initialization. Copy the current name and active members, not a second grant to the first owner. The creation action commits with publication. Never give up the reservation on a failed or mismatched probe.

Serialize the handoff with [blockConcurrencyWhile](https://developers.cloudflare.com/durable-objects/api/state/). The workspace never calls back into the waiting server. Schedule a durable [alarm](https://developers.cloudflare.com/durable-objects/api/alarms/) before writes that can leave work on the other side. Save a rotating cursor before contacting at most four workspaces per alarm. Keep an hourly wakeup while retaining deleted workspaces. Ordinary eviction is not a restart. A missed heartbeat of over two hours or a backward clock jump starts a new day of grace.

Deletion and restoration advance the generation on both sides. Closing copies the last active members, including joins whose replies never arrived. A stale call cannot reopen a closed workspace. Keep a reopening workspace out of routing and the switcher until it acknowledges the new generation. Before removal, mark the directory entry and seal the matching workspace against restoration. Only then remove [private R2 objects](https://developers.cloudflare.com/r2/api/workers/workers-api-reference/) under `workspaces/<id>/<stamp>/`, one page per turn. Record the confirmed removal of the last file page in the directory. Only then ask the workspace to forget its alarm and database, and free the address after confirmation. A lost reply can repeat that work safely. An empty database before file removal is not permission to remove anything. These are local checks, not measurements of hosted durability or limits.

## Web Push

Both hosts use [web-push-native](rust-stack.md#web-push) 0.6.0. Its P-256 `SigningKey::try_generate` uses `getrandom` and therefore Web Crypto in the Worker. Only the public half goes to the caller of `push.key`. Local workerd can also sign, encrypt and open a test notification. The test checks the VAPID expiry against the isolate clock. It does not send anything. `push.unsubscribe` works without a sender; `push.keep` and `push.subscribe` still need approval and delivery in the Worker.

### Queue handoff for `message.send`

Only the local checks supply a message writer, presence and a push receiver. The public Worker does not turn them on.

1. In the authenticated Server turn, call `pushes.before(address)` just before the Workspace write. This arms the alarm and saves a due mark before the remote call. Pass the returned `key` and `looking` user ids over the private binding, never from a request. `Server.looking(key, now)` must read the live two-minute rule for this incarnation and generation, not the ten-minute presence dot. Losing a session or saying away removes its word. The fixture supplies this snapshot until the live presence reader is connected.
2. In Workspace, call `store::push_queue::enqueue(tx, key, message_id, &looking)` after setting mentions in the **new** message branch, never on a nonce replay. It returns how many old pushes were dropped. The event, message and waiting browser revisions commit together. Do not call back to Server. A lost reply still leaves a wake. A rollback or replay leaves at most a check for an empty queue.
3. Server visits one due Workspace at a time, reading up to 32 offers and reserving places across all running sends. A page contains no address, browser secret or message. Server rechecks the session owner, expiry and presence. For each browser it asks `Server.looking(key, now, user_id)` only about the recipient. Workspace checks the generation, exact subscription, destination and current news before returning a signed, encrypted post. It consumes the intent **before** transport: an interruption can lose that notification, but cannot repeat it. No post is saved. Closing or replacing a workspace cancels waiting work. A late 404 or 410 cannot remove a replacement subscription.

A visit skips a full page only if none of its offers could go. A free place lets the oldest eligible offer go first. If the page or `Take` call fails, Server waits a minute before checking that Workspace again. Neither a free place nor a new message shortens that wait.

The synthetic receiver runs outside both object gates. It gets a `Request` with manual redirects and an abort signal. It returns a status or `null` for a timeout. No network request is made. As on native, three consecutive timeouts rest the address for five minutes. Server remembers at most 1,000 address hashes in memory, forgetting the oldest first. Eviction loses this short history and live reservations, not the waiting queue or deadlines. A confirmed empty queue needs no further push alarm. Directory repair keeps its own deadline.

## Local check

Install `wasm32-unknown-unknown` for the pinned Rust toolchain. Run `cargo install --locked --root target/tools wasm-bindgen-cli --version 0.2.130`, then `just test-cloudflare`. The script checks the two dependency trees, runs Wasm Clippy, builds the workspace crate and checks its bindings against `docs/openapi.json` in [Miniflare](https://developers.cloudflare.com/workers/testing/miniflare/) 5.20261217.1 with workerd 1.20261217.1. No browser, account or Wrangler. With packages already cached, set `CARGO_NET_OFFLINE=true` and `npm_config_offline=true`.

The [browser proof](../../proof/cloudflare/README.md) is a separate experiment. It does not establish that the full dispatcher or the WebAuthn verifier builds for production.
