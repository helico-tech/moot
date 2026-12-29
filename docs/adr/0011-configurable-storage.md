# Keep local storage by default and let the host choose

Status: accepted. Revises the storage and Cloudflare release decisions in [ADR 0005](0005-hosts.md). The binary still runs with SQLite and a folder of uploads, without another service. An operator can put uploads in managed storage without changing databases, or use Postgres and managed uploads to run without a persistent local disk. We accept the cost of testing each combination rather than making an external service necessary for every install.

## The binary

- Every standard binary includes SQLite and Postgres for records, and local files, AWS S3 and Azure Blob Storage for uploads. Pick the two independently at startup, once for the whole instance. SQLite and local files are still the defaults. Other S3-compatible providers are not supported until tested by name.
- In 0.9 read storage settings from the startup environment. [ADR 0014](0014-startup-settings.md) extends the input forms in 0.10. Commands that work beside the server use the same settings. Inject credentials as secrets or use the provider's workload identity; do not take secrets as command-line arguments or print them. `setup-link` and `sign-in-link` still work with Postgres without copying a local data directory.
- The operator provides the database and bucket or container. Moot makes its own schemas and uses a dedicated upload namespace, owned by the instance recorded in the database. Claim remote targets explicitly; an ordinary start does not claim them, fall back to another backend, or start an empty team when a target is missing or mismatched. Explicit initialization does not overwrite another instance. Listing and deletion stay inside moot's namespace.
- With Postgres and remote uploads, local files can be temporary. There is still one serving process, including during upgrades. SQLite keeps the data-folder lock; Postgres uses an advisory lock for the instance. Losing the connection that owns the lock stops the server. This is not a plan for replicas or high availability.

## What the implementations share

**Records and durable events.** Keep SQL in `store`. Start from the transactions the operations need, not a portable SQL API or a trait with one method for every query. In Postgres, use one database with a server schema and one schema per workspace. Keep the existing ordered commits and repair between the server and a workspace even when they share a database. Within a workspace write, the change and its event commit together, in an order that is safe to resume from. Preserve operation behavior, access checks and the [search contract](../design/contract.md#search-queries); adapters can use different queries and migrations to do it.

**Attachment bytes.** Keep buckets and containers private. Moot authorizes and serves files, including its existing short-lived links and range reads. It stores the completed bytes before committing the file record and removes bytes only when no file record still refers to them. Interrupted work may leave bytes for cleanup, not a successful upload whose bytes are missing. Don't delegate those rules to the object store.

**Hosting runtime.** Durable events are not live notifications. The binary can keep its own delivery and scheduled work; a Worker can use Durable Objects, WebSockets and alarms. Don't make those look the same unless a real call site needs a shared interface.

## Delivery

[The storage milestone](../../work/epics/M5.5-storage.md) starts with a small native Cloudflare proof against today's server/workspace split. It tests a workspace write and event replay, interrupted workspace creation including a lost reply after commit, and a private attachment round trip. Use the old trial as evidence, not code to merge. If the proof finds a mismatch, narrow the shared interface instead of building a general compatibility layer.

Ship remote attachments with SQLite first, then add Postgres and verify all six binary combinations. Use the same behavior tests across the adapters; validate AWS S3 and Azure Blob Storage with the real services before calling them supported. No new dependency is accepted by this decision alone.

The full native Cloudflare deployment was not a gate for 0.9.0. [ADR 0015](0015-native-cloudflare.md) schedules it for M5.9. Update for 1.0: backup and recovery belong to the operator and the storage tools, not to moot. There are no live installs to move, so changing a selector does not migrate data and there is no cross-backend migration tool in this milestone.
