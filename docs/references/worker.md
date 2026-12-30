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

Deletion and restoration advance the generation on both sides. Closing copies the last active members, including joins whose replies never arrived. A stale call cannot reopen a closed workspace. Keep a reopening workspace out of routing and the switcher until it acknowledges the new generation. Before removal, mark the directory entry and seal the matching workspace against restoration. Only then remove [private R2 objects](https://developers.cloudflare.com/r2/api/workers/workers-api-reference/) under `workspaces/<id>/<stamp>/`, one page per turn. Record the confirmed removal of the last file page in the directory. Only then ask the workspace to forget its alarm and database, and free the address after confirmation. A lost reply can repeat that work safely. An empty database before file removal is not permission to remove anything. These are local checks, not measurements of hosted durability or limits.

## JSON operation bodies

Read at most 256 KiB into one buffer, with one 30-second deadline for the whole body. Keep the same operation promise alive with `waitUntil` if the client disconnects. Never dispatch a second time. A complete empty body is an empty string. On overflow send only the `oversized` flag in place of the body. On interruption omit both. Neither headers nor JSON fields can supply these signals. Apply the normal identity, allowance and rights checks before reporting the input error. A failed read cannot run a handler.

The Server returns a status and a JSON string, followed only in the private logging checks by optional temporary settings and request context. Forward successful JSON without parsing it in JavaScript: old event payloads may contain integers that do not fit in a `Number`. Parse errors to attach the request number and set `Retry-After`. The Workspace binding reports authorization separately from its opaque reply. An empty membership lookup is a successful RPC, not permission to schedule cleanup.

## Workspace alarm

Keep one alarm per workspace. `workspaceWake` selects the earliest pending deadline. `Database.workspace_expiry` contributes an absolute UTC millisecond or no work. Combine other jobs there, not in separate alarm handlers. A closed workspace keeps its cleanup until final removal. An alarm after removal must not create another database.

For a call that can leave a bucket or action, check the generation and caller before arming a retry. End the read transaction first. After the wait, recheck the caller and any time limits before charging once. Opening the database is not proof that cleanup was scheduled. Discover old rows on the first successful lookup and retry discovery if both alarm writes failed.

Bucket refill uses the exact stored time. When an alarm sees a backwards clock jump, both Server and Workspace restart refill from the observed time with the exact debt at the last charge. Do not spend a unit or change a legacy deadline without a charge time. Check again in one second if any future charges remain, including address charges.

Drain at most 64 rows from each index per wake. For an overdue cleanup batch the Server checks again in a minute and the Workspace in one second. Only collection of a Workspace bucket that is not full yet may wait up to one extra minute. Keep any earlier alarm, including the exact action deadline, and stop when no work remains.

## Private logging checks

`server.set_log` is not ready for public use. Two gaps with the [contract](../design/contract.md) need investigation before activation:

- Native can log more on a full disk after checking the admin again, even if it cannot record the action. The Worker cannot reliably distinguish a full store from other failures or keep a change in process memory across eviction. Never guess from exception text. For now, refuse the change if the Server cannot commit it and its action together.
- Requests that end before a Server reply (including wrong methods and an unavailable object) use the entry Worker’s configured levels. A returned override can only add to those levels. Check the cost and availability of covering these early outcomes before activation.

Only the Server’s trusted version metadata (`VERSION.id`) identifies the run. Entry Workers from either side of a rollout may call the same Server. Never take a deployment id from them or from a browser. Reopening on the same version keeps the override and recent problems. A committed change of Server version, including a rollback, starts fresh. A failed check uses the configured levels and retries; a deployment never observed in durable storage cannot mark a restart. Missing metadata disables temporary logging. Do not publish counts from an unverified run.

The Server keeps a generation and start time with that version. A committed change advances the generation and clears the previous run in the same transaction. An upgrade from a version without a start time uses the first trusted observation after the upgrade. A missing binding cannot reset the generation. Check both the version and the generation when recording a delayed observation: a rollback to the same version is still a new run.

The private checks record `http.failed`, `http.unavailable` and `http.slow` alongside `app.failed`. The entry measures the request without the body read. It gets an account from the Server or a user and workspace from an admitted Workspace call. Only individual warning and error lines may name the caller. The Server gets no caller, path, exception or log line in the observation. It keeps problems even when the level filters the line. An ordinary request or refusal needs no extra call.

Only the entry prints the individual HTTP line. It uses `waitUntil` to ask the Server for a decision without delaying the response. A committed repeat belongs to the Server’s count. If no call was made or the Server confirms no commit, print the filtered line once. If the reply is lost or takes more than two seconds, do not print or retry: the Server may already have counted it. An individual line can be lost. There is no durable HTTP history without a numbered request and a trusted Server reply. These checks do not expose the diagnostic operations publicly.

The private Server also logs `action.done` once a Server action commits, including when repair finishes a creation. Repair has no request number. The sink shares the store’s guard against nested writes. A failed sink never retries the action.

A rejected session or token lookup gives `auth.bad_key`, not a missing key, a wrong site or a denied operation. A failed write of the last use gives `db.not_noted`. The private Workspace reply carries only a flag for that failure, not the storage error. Count repeats by key kind or by what could not be noted. Only the warning goes into problem history. Neither stored observations nor counts contain a caller or address. These checks do not aggregate guesses by address.

## Private server check

Only the local fixture enables `server.check`. Use the shared report text, the Server’s recorded start time, its effective log levels and the names of supplied bindings, never their values. The Worker has no local log, backups, upgrade copies or separate write-ahead log. Free space is unknown. This fixture has no login provider or connection and delivery services. It does not probe writes. Before public activation, connect the actual live stream counts, delivery and provider totals and their current problems. Do not use the empty fixture values for those services.

Read `storage.sql.databaseSize` on the owning object, after authorization. Local workerd reports a positive integer in bytes; reject missing, fractional or unsafe values. This is not a storage quota. Read the directory eight rows at a time in id order, including retained closed workspaces. Refuse an incomplete transition or more than 32 entries before contacting any workspace. Check the key and closed state at the Workspace and check the directory and admin again after each reply.

### Uploaded bytes

Only an explicit, admitted check lists R2. After each Workspace has verified its identity, release both object gates. The private continuation keeps the credential and directory in Wasm and gives JavaScript just the verified ids and stamps. List the current objects under each `workspaces/<id>/<stamp>/` prefix. Count completed objects once, not file references. This includes bytes awaiting cleanup, but not incomplete multipart uploads. As with the native folder walk, this is a point-in-time scan, not an atomic snapshot. Concurrent uploads and deletions can change the contents between pages. No names, cursors, stamps or provider errors go into a report or log.

Use at most 40 pages of 500 objects across **all** workspaces. Check strict key order across page boundaries. Share a five-second deadline across the first Workspace pass, [R2 lists](https://developers.cloudflare.com/r2/api/workers/workers-api-reference/#list) and second Workspace pass. A timer from a previous serialized turn cannot interrupt the next turn in local workerd. Race each read against the time left. A timed-out read may finish, but starts no further calls. A missing page, invalid size, overflow or timeout means `unavailable`, never a partial total.

Re-enter the Server gate and recheck the run, original credential, administrator rights and whole directory, including additions. Verify each Workspace again and take fresh database sizes and timings. There is only one operation admission. No alarm lists uploads for this check.

### Last-hour timings

For an admitted Workspace operation the Server measures from receipt in JavaScript through the Workspace reply, not the client body read or the later diagnostic work. A handler’s refusal counts. A missing identity, failed admission or lost reply does not. Each object measures its own wait from JavaScript receipt to entry into its serialized turn. The longer of the two is the visible admission wait. It does not measure a platform queue before dispatch, network time or the alarm write. Never subtract clocks on different objects. A clock that does not advance can give a real zero with an operation name. Discard invalid or reversed intervals and waits longer than the whole call.

Keep one slot per UTC minute for each workspace, using the Server’s completion time. Write only for a new minute or a higher duration or wait. The two maxima are independent. Read at most 60 slots, excluding future minutes. After a clock reversal an older minute cannot replace a newer one in the same slot. A Server run change hides old slots immediately without sweeping the table. New samples overwrite those slots, and permanent deletion removes them. There is no added RPC. Losing a measurement cannot change an operation’s answer.

## Local check

Install `wasm32-unknown-unknown` for the pinned Rust toolchain. Run `cargo install --locked --root target/tools wasm-bindgen-cli --version 0.2.130`, then `just test-cloudflare`. The script checks the two dependency trees, runs Wasm Clippy, builds the workspace crate and checks its bindings against `docs/openapi.json` in [Miniflare](https://developers.cloudflare.com/workers/testing/miniflare/) 5.20261217.1 with workerd 1.20261217.1. No browser, account or Wrangler. With packages already cached, set `CARGO_NET_OFFLINE=true` and `npm_config_offline=true`.

The [browser proof](../../proof/cloudflare/README.md) is a separate experiment. It does not establish that the full dispatcher or the WebAuthn verifier builds for production.
