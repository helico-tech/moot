# Run the same moot on native Cloudflare Workers

Accepted for [M5.9, 0.11.0](../../work/epics/M5.9-cloudflare.md), subject to its first story. This replaces the
Cloudflare schedule in [ADR 0011](0011-configurable-storage.md) and the database shim and export plans in
[ADR 0005](0005-hosts.md). A team should be able to host moot in its own account without a machine or an
external database. Containers can now use remote storage, but would still need that database.

## What stays together

One SQLite Durable Object for the server and one per workspace preserve the existing ownership of records.
A single object for the whole installation would simplify sign-out but couple unrelated workspaces' activity and storage.
Keep the transaction interface in `store`: a synchronous write can commit the change and its events before live delivery.
Neither an R2 call nor a call to another object can join that transaction. Preserve ordered writes and repair across stores.

Share the Rust handlers, access checks, operation table, protocol and web app. Put the Worker entry point and bindings in
`moot-cloudflare`. Adapt the transaction implementation, not every query or all of rusqlite. Use narrow interfaces where
implementations differ; don't add a universal host trait or split out another core crate speculatively. Hibernation and
alarms need different lifetimes than threads and timers. Neither runtime should have to emulate the other.

## Consequences

The [storage fixture](../../proof/storage/worker/README.md) did not run today's Rust handlers or authenticate a browser.
Prove those first. Stop for a new decision rather than weaken security, fork the application or compromise native builds.
A paid plan is acceptable. No separate limited edition.

One release supplies both hosts. The operator owns the deployed copy, chooses upgrades and manages recovery of records
and uploads. No moot-managed backup, export to the binary or cross-host migration. This does not remove account recovery,
workspace restore or upgrade checks. See [hosting](../design/hosting.md#5-cloudflare) and [release](../design/release.md#6-releasing).
