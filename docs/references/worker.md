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

Deletion and restoration advance the generation on both sides. Closing copies the last active members, including joins whose replies never arrived. A stale call cannot reopen a closed workspace. Keep a reopening workspace out of routing and the switcher until it acknowledges the new generation. Before removal, mark the directory entry and seal the matching workspace against restoration. Only a confirmed seal authorizes removal of [private R2 objects](https://developers.cloudflare.com/r2/api/workers/workers-api-reference/) under `workspaces/<id>/<stamp>/`.

Leave the one-minute retry armed before releasing the directory turn. Drain one page of at most 500 objects per sealed workspace outside both input gates. Run these tasks independently with `waitUntil` so other alarms can run. Give each list and delete 30 seconds. On failure or a truncated page, list from the beginning next time. A late list reply cannot start a delete. On the last confirmed page, re-enter the directory turn and check the same id, address, stamp, generation and purge state before recording removal. Do not move an alarm that arrived during storage I/O. Only then ask the workspace to forget its alarm and database, and free the address after confirmation. A lost reply can repeat that work safely. An empty database before file removal is not permission to remove anything. These are local checks, not measurements of hosted durability or limits.

## Private R2 bytes

[`r2.mjs`](../../crates/moot-cloudflare/r2.mjs) is a byte transport, not a route. Pass a private bucket and the trusted `{ id, stamp }` from the workspace key, never an address, file name or object path from a request. Rust checks access and limits, decides the media type, owns sharing and publication, and handles HTTP ranges and headers.

- `upload(bucket, workspace, body, length, limit, stage)` takes a byte stream, a parsed byte count or `null` if unknown, the effective per-file limit (default 50 000 000 bytes) and the function that registers the write with the workspace. It checks the count as bytes arrive and again at the end. The 30-second timeout applies while waiting for bytes, not to the whole upload. Empty chunks do not restart it. Only after R2 confirms the size does it return `{ name, intent, size, sha256, head }`. The name is 32 fresh random bytes in lower-case hex under `workspaces/<id>/<stamp>/`, **not** the digest. `sha256` is lower-case hex. `head` is the first 12 bytes or fewer, for `ops/upload.rs`.
- `read(bucket, workspace, name, size, offset, length)` takes the stored name and size. Omit the last two arguments for the whole file. It checks the returned size and interval and returns the R2 body stream, or `null` for a missing object. A storage error is not proof of absence.

The Worker accepts `file.show`, `file.download`, `file.upload` and `file.delete`. With `content`, `file.upload` sends the file inline. The 256 KiB JSON limit fits the 180 KB of decoded inline bytes. `stageInline` checks the same size and SHA-256 metadata as a download, then compares the bytes before sharing an object. Only a confirmed absence allows repair. The first call checks access and the unsent allowance. It returns a private staging plan to `Server`, never to the client. Neither object holds its turn during storage I/O. Each storage call, including each multipart step and any removal, has a 30-second deadline. If a GET returns after its deadline, cancel the body.

For uploads, downloads, deletions and profile changes, read the JSON into one reserved 256 KiB buffer with a 30-second deadline for the whole body. Report an interrupted body only after checking membership and token rights. For both inline and streamed uploads, only after admission does `Server` take a transfer slot, using the verified workspace id, stamp and user id. All sessions and tokens of that user share ten slots. Another transfer gets the native `rate_limited` response and `Retry-After`. A client disconnect does not free a slot while its storage operation is still running. Release it after publication or failure, including any removal. This is separate from the bucket for attempts over time.

Without `content`, `file.upload` returns a ten-minute address for `POST /<workspace>/api/v1/files?key=…`. It shares the cap of 1 000 addresses per workspace user with downloads. One sender claims it at a time. A refusal or interruption releases the claim without extending its expiry or restoring an evicted address. A transfer admitted in time can finish later. A successful publication consumes the key. If the publication reply is lost, consume it too: a retry cannot create a second file. Losing the R2 write reply before publication is different. No file row can exist yet, so the address still works.

For a direct `POST` use `?name=…`, a session with the same-origin check or a workspace token. With a key, ignore other credentials and take the metadata from `file.upload`. Both paths refuse forms. Send the body as a stream over the private RPC. Check a known length against the file limit and unsent allowance before writing. Stage a fresh object, then ask the workspace which object has the same digest. Read and hash that whole object before sharing it. Discard only the unused fresh copy. A confirmed miss permits repair, not a failed read or a digest mismatch.

For `file.upload`, `file.delete`, `message.delete` and `user.update`, `Command::Call.initial` distinguishes admission from storage rechecks. `Server` counts the JSON call against the session, or `Workspace` against the token. If the body exceeds 256 KiB, discard it and send only an overflow flag in its place. Check the ordinary allowance, membership and token rights before returning 413. After checking rights and fields, count inline content against the workspace user too, before decoding. Neither an oversized request nor issuing an address costs an upload.

Direct and keyed raw POSTs count against the user at `Stream::Start`, before token rights and header checks. If a direct session has no user in the workspace, including at a missing address, count the session instead. Only the membership lookup can say this, not a 404 from the handler. `Inspect` and `Publish` never charge again or update last use.

[Bucket writes](../../crates/moot-server/src/store/worker_limits.rs) commit separately from publication. Failures still count and a restart does not reset the allowance. All sessions and tokens of one workspace user share 60 uploads, with one back each second. The JSON allowance is 300 per session or token, with one back every 50 ms. `Retry-After` and `retry_after` give the same wait in whole seconds, rounded up.

After staging, both objects admit the same request again. Check the original workspace incarnation and generation, the user, and the digest. The publication transaction checks the workspace, membership, object generation and allowance. A changed mapping gives `unavailable` for a clean retry. On a confirmed refusal, remove only this attempt’s fresh object outside both turns. Never remove shared bytes or act on a lost reply.

Bind each file address and staging plan to the [active membership](../../crates/moot-server/src/store/lifecycle.rs), not just the user id. The [workspace trigger](../../crates/moot-server/migrations/worker/workspace/0007_membership_epoch.sql) advances `membership_epoch` when the user is deactivated. Reactivation must not revive an old address or let an earlier upload finish, even if nobody tried to use it while the user was out.

`file.download` returns a ten-minute address even with `inline`. `Server` keeps only hashes of keys and credentials, in memory. Eviction or restart ends outstanding addresses. A key replaces all other credentials. Each use checks the original login, workspace incarnation and generation, active membership and permission to read or upload the file. It does not update the login’s last use. Never put the key or the request URL in a log.

An idle Durable Object can sleep and lose its address book well before ten minutes. `Server` shares one [memory lease](../../crates/moot-cloudflare/memory.mjs) across its in-memory deadlines. The file contribution to `db.memory_until()` is the last address expiry, including claims that may still retry. Issuing a later address moves the timer. Consuming the last one shortens or clears it. Other requests read a cached deadline without scanning addresses, polling or extending a grant. No key is saved to storage.

Keeping `Server` awake can incur duration charges for up to ten minutes after issuance, continuously if new grants overlap. It cannot prevent forced eviction or a restart: ask for a new address after a 410. The local workerd check uses HTTP only, with no test stub holding `Server` open. It waits 16 seconds between requests, checks both kinds of address and observes normal sleep again after consuming the last upload. This does not measure hosted costs or guarantee availability.

For `GET` and `HEAD` under `/<workspace>/files/<id>/<name>`, Rust selects the headers and byte range after checking access. Each user has twenty download places per workspace. The next request waits up to 30 seconds. Keep the place through the last write, cancellation or failure. An idle transfer ends after 60 seconds. `HEAD` checks R2 metadata without reading the body. `GET` streams through `FixedLengthStream`.

Match the first part of the path as written, before decoding the file id. Under `/api/` and `/files/` even a path that looks like a workspace file gets the server’s 404 JSON before any login or key check. Under `/assets/` the file check still runs, but a missing asset gets an empty 404 in place of a page. Neither asks for the app.

When a person opens a file and gets 401 or 404, return the web app with that status and `no-store`. Use the [same navigation check and page policy](../../crates/moot-web/src/page.rs) as the native server. Ask the private `ASSETS` binding only for `/` at the configured origin. Start a fresh GET without the incoming headers or query and never follow a redirect. Accept only a 200 HTML response within 256 KiB and 30 seconds, including the fetch. Set the headers ourselves. Send no body on `HEAD`. If the binding is absent or fails, keep the ordinary denial. Programs, pictures, ended addresses and other errors never ask for the app.

Before issuing an address or returning bytes, recheck access and the exact mapping after R2 I/O, outside both object turns. Check object size and the range returned. Check the SHA-256 metadata on single writes. Multipart writes have no whole-object checksum in R2; a range cannot verify the other bytes. For an inline answer reserve space before reading, check the entire digest and use the native text and picture limits.

In local workerd 1.20261217.1, [R2](https://developers.cloudflare.com/r2/api/workers/workers-api-reference/) rejects a plain stream of unknown length for both `put` and `uploadPart`. Use [DigestStream](https://developers.cloudflare.com/workers/runtime-apis/web-crypto/) for SHA-256. A file shorter than 5 MiB uses one `put`. Otherwise wait for each part before reading more. No second stream queues up behind the slower writer.

Each isolate reserves at most 50 MiB in total for transfer buffers, leaving room within the [128 MB limit](../../proof/cloudflare/README.md) for Wasm, input chunks and R2 calls. For inline transfers, the entry point counts the body and RPC message while waiting. `Server` counts its request, serialized plan and parsed strings. Allow two bytes per character. Before decoding the staging array, reserve room for it and a comparison chunk or a copy for the write. A fresh write also reserves its upload part.

Before reading a stream, reserve the smaller of one 5 MiB part and the declared length (or the file limit if unknown). For unknown lengths start with at most 64 KiB and grow only if needed. Release the part before looking for duplicates. Count up to one part again while hashing a matching object. If the reservation cannot fit, return `unavailable` for retry without waiting. Release the reservation on every exit. This is not a change to the per-person limits.

Upload failures report `empty`, `too_large`, `interrupted` or `unavailable`, never a provider message. Try to abort only the pending multipart upload. An abort can fail or a completion reply can be lost. Never delete an object on that evidence. The owner must resolve uncertain outcomes and check references before cleanup ([ADR 0012](../adr/0012-remote-uploads.md)).

### Deleting a file or message

`file.delete` uses the [same preview and removal](../../crates/moot-server/src/ops/attachments.rs) as native. Check visibility, the uploader or admin right, pictures and `only_unsent` before asking for `sure`.

`message.delete` also uses the [native checks and write](../../crates/moot-server/src/ops/removal.rs). The author or an admin must still be able to read the channel, even in an archive. A message that has already been deleted is gone, even if its replies still show. Compare the original time, author, place, full text digest and attachment ids, not the short quote or the date as displayed. The year can change between turns.

A preview costs an ordinary call but no destructive allowance. With `sure`, the workspace charges a token itself. It returns a private `Checked` value to `Server`, which checks the same workspace and any session again, charges the session once and sends `Commit` for either credential.

Arm the cleanup alarm before the write in `Commit`, never on an unauthenticated call. In the write, recheck access, the membership and the exact preview. Remove the file or all the files of the deleted message. Update the message, thread, reactions, mentions, search and earlier events and record any action together. Retire each object name that lost its last reference in that same transaction. The alarm removes bytes outside both turns, even if the reply was lost. Deleting a loose file sends no event.

### Updating a profile

`user.update` uses the [same validation and write](../../crates/moot-server/src/ops/profile.rs) as native. Only the member can change their own profile. An admin can also change a bot’s. Keep the resolved user id across the private `Directory` handoff. `Server` checks the same session and workspace again and looks up the requested handle among current and retained account handles. A bot can keep its own handle even if an account has since taken it.

Hold the directory turn through the workspace write and any name copy. Check the caller, token, rights and exact target again in the write. Send `user.updated` for public changes and `notify.updated` only to that user. Copy only a person’s own new name to the account with the same uid. Losing the workspace reply skips the copy. A failed copy does not change the result. Repeating the name repairs the copy without repeating events.

A bot renamed by its old handle may have one private [receipt](../../crates/moot-server/migrations/workspace/0015_bot_renames.sql). Store the bot and caller ids, a hash of the old handle and a hash of the caller, normalized request and complete answer in the rename transaction. A current handle always wins. Only if the old handle is missing can the same caller repeat the same rename. Check current rights, the receipt and the unchanged answer on both workspace turns. Return that answer without another profile write. The old handle is not an alias. Changing the bot, reusing the old handle or taking away the caller’s authority ends the receipt.

Only an admitted change of picture needs the cleanup guard. Check the caller’s own loose upload inside the write. Choosing it takes it off the expiry list and releases the unsent allowance. Replacing or removing a picture retires the old file’s last reference in that same transaction. No R2 call runs in the turn.

### Upload cleanup

[Workspace storage](../../crates/moot-server/src/store/upload_cleanup.rs) decides what can be removed, not the age of a bucket entry. Before `put` or multipart `complete`, `stage` records the fresh name, digest and workspace generation and returns a one-use number. Parts alone cannot publish an object. Waiting for the body does not start the cleanup clock. Publication checks the number and consumes it in the transaction that records the mapping and file. A lost commit reply cannot turn a published object into an orphan.

After an hour an alarm can instead retire the intent. That transaction rules out any later publication of those bytes, even after a clock jump. An unsent file expires after 24 hours. Sending it or choosing it as a picture takes it off the expiry list. In the transaction removing a message, file or picture, pass the removed digests to `upload_cleanup::retire`. It queues only the exact name that lost its last reference. Another upload of the same bytes uses a new name. The migration indexes existing unsent files and queues mappings without a file.

Guard writes with `guardUploads`, then call `scheduleUploads` to choose the earliest wake. A failed replan leaves the recovery wake in place and does not change the answer. After opening a database, check for old cleanup work on the first admitted call. If scheduling fails, try again on the next one. Include operations changing attachments and avatars when adding their handlers. Keep the upload deadline independent of other alarm tasks. One alarm expires up to 50 files and claims up to 50 names. It saves a one-minute retry before issuing one R2 delete outside both object turns. After success, acknowledge just that attempt and replan. Closing pauses cleanup, restoring replans, and a sealed workspace belongs to the whole-workspace purge. With no work left there is no alarm.

A timed-out write may still succeed. Try to remove a late success and repeat the alarm removal of an uncertain name once, a day later. Neither pass can guarantee collection if storage finishes even later and the original Worker is gone, or if a write arrives after the workspace was purged. There is no bucket scan for objects abandoned before this migration. Keep provider cleanup of incomplete multipart uploads enabled. These limits can leave private bytes without a file, not a way to publish or download them.

### Local R2 check

Run the isolated [R2 check](../../scripts/check-r2.mjs) from the repository root with the packages from `scripts/check-worker.sh` already cached:

```sh
mkdir -p target/check-worker
cp crates/moot-cloudflare/r2.mjs scripts/check-r2.mjs target/check-worker/
(
  set -e
  cd target/check-worker
  npm install --prefix . --offline --ignore-scripts --no-save --no-package-lock --no-audit --no-fund --logs-dir=. \
    miniflare@5.20261217.1 workerd@1.20261217.1
  env -i PATH="$PATH" HOME="$PWD" TMPDIR="$PWD" node check-r2.mjs
)
```

This uses temporary Miniflare storage on loopback. It checks a chunked 50 MB transfer, reads across parts, simultaneous stalled uploads, stalled inline comparisons and recovery of buffer space. Allow 30 seconds for the idle checks. Only the fixture interrupts local writes or drops replies. This does not check hosted R2 limits, permissions or durability.

## Local check

Install `wasm32-unknown-unknown` for the pinned Rust toolchain. Run `cargo install --locked --root target/tools wasm-bindgen-cli --version 0.2.130`, then `just test-cloudflare`. The script checks the two dependency trees, runs Wasm Clippy, builds the workspace crate and checks its bindings against `docs/openapi.json` in [Miniflare](https://developers.cloudflare.com/workers/testing/miniflare/) 5.20261217.1 with workerd 1.20261217.1. No browser, account or Wrangler. With packages already cached, set `CARGO_NET_OFFLINE=true` and `npm_config_offline=true`.

The [browser proof](../../proof/cloudflare/README.md) is a separate experiment. It does not establish that the full dispatcher or the WebAuthn verifier builds for production.
