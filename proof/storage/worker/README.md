# Native Worker storage check

This is the Worker half of [M5.5-02](../../../work/epics/M5.5-storage.md#m55-02-prove-the-storage-interfaces-in-a-native-worker). It is a small JavaScript storage fixture, not a port of the Rust handlers or a deployment.

From the repository root, with Node 24 or newer and npm:

```sh
sh proof/storage/worker/run.sh
```

The script uses npm **offline**. The cache must already have `miniflare@5.20261217.1`, `workerd@1.20261217.1` and their dependencies for this machine. If npm reports a cache miss, prepare that cache separately on a machine allowed to fetch packages. For example, run `npm install --ignore-scripts --no-save --no-package-lock --no-audit --no-fund miniflare@5.20261217.1 workerd@1.20261217.1` in an empty temporary directory there. No global installation, account, credentials or Docker are needed.

Expect the workerd version and three `PASS` lines. The script installs the tools in a fresh temporary directory and removes it on exit. Miniflare starts workerd on an ephemeral loopback port with Cloudflare metadata fetching and the dev registry disabled. `check.mjs` disposes of each runtime before starting the next one over the same temporary storage. The Worker uses native SQLite Durable Objects and RPC. **R2 is Miniflare's local implementation** of the bucket binding, not the hosted service.

## What the assertions cover

- **Reservation and repair.** One `Server` object reserves two addresses. One call stops after the reservation is durable. In the other, a separate `Workspace` object commits its schema, identity, owner and `general`, waits for storage to sync, then throws instead of returning success. Neither address routes, including after restarting workerd. Repair probes the object by its stable numeric id. It releases the empty reservation and publishes the completed one with the membership and action in one server transaction. A second pass changes nothing. Reusing the released address gets a fresh id. An injected probe failure leaves both reservations intact and unpublished for a later retry.
- **Rollback and replay.** Create a private channel, send a message and keep its event cursor. The channel event puts the cursor one ahead of the message id. Upload a file, then throw inside `transactionSync` after inserting another message, attaching the file and inserting its event. Check messages and events separately. The same file can still be attached in a successful send. After a second restart, replay after the saved cursor returns only that next committed event. Full history has both successes; the other workspace has neither.
- **Private bytes.** The Worker waits for the R2 put before recording the file. The owner gets the exact bytes and a `206` with the right `Content-Range` for `bytes=1-4`. Another active workspace user cannot see the private message or events. The same file address gives that user an empty `404` for both requests. After joining the channel the user can read the range.

## What carries over to the binary

Keep a write and its durable events in one workspace transaction, ordered for replay. `transactionSync` cannot await a bucket write or another object. Reserve, initialize and publish separately. In particular, a missing success reply does **not** justify deleting a reservation. Probe durable completion first. Keep authorization and range handling with moot, and give the byte store only a workspace-scoped key and the requested slice. Neither the live transport nor how repair is scheduled belongs in these storage checks.

The fixture reads the current server and workspace SQL migrations unchanged, in order, as fresh schema batches. A batch ending in a SQL comment caused an error in this workerd version when trying workspace `0002_files.sql` alone; the runner terminates batches with `SELECT 1;`. This does not test upgrades, search behavior or the binary's database-opening pragmas.

The faults are injected at known boundaries, not power cuts or real network failures. Repairs run serially, not by alarm. `X-Proof-User` selects made-up accounts instead of authenticating anyone. Test RPCs set up users and send as the owner. Replay reads durable rows, not a WebSocket. The check buffers a tiny upload and handles only explicit start–end ranges. It does not test the full HTTP contract, short-lived links, cleanup, remote durability or service limits. Do not expose this fixture as a server.
