# Use one client for S3 and Azure, and never reuse a retired object name

Status: accepted. [ADR 0011](0011-configurable-storage.md) keeps the choice of uploads independent of the database. The default still needs no network. The server already checks access, stages a bounded upload, hashes it and serves ranges. Only the server talks to the bucket or container.

## Decision

Use Apache `object_store` 0.14.3 in the server, without default features and with `aws` and `azure`. It uses the same reqwest and rustls stack as moot. This adds one client API rather than two provider SDKs. We do not implement request signing, token exchange or multipart protocols ourselves. Keep the existing local file and in-memory demo paths. Do not expose the client's types to operations or use its general filesystem API for local uploads.

Build the selected client from explicit settings. Pass either injected credentials or a complete workload identity, never both. Do not search a developer's profiles or fall back to metadata services. Do not print provider errors, signed URLs or credentials. Use create-only writes for the ownership marker. If the reply is lost, read it back and check the whole identity before proceeding.

## Why a digest alone is not a remote name

The client's delete takes a path, not a condition on an object version. A timeout does not mean the provider stopped. A delayed delete of yesterday's upload could remove today's identical upload, even if a lock kept both calls apart on this machine.

Give each new remote object a fresh name inside the instance and workspace. Keep the digest for sharing. While a digest has a live reference, another upload can use that object. Publish the name and file record together only after the bytes are durable. Retire a name only when no file refers to it. Never return a retired name to use, even for the same bytes. An old delete can then be retried safely. If a database reply is lost, check committed references before deleting anything. A sweep can reclaim abandoned objects; it must never mistake an upload still in progress for an orphan.

## Consequences

Stream bounded parts, abort incomplete uploads when possible and document provider cleanup of abandoned parts. Removing a reference is not a promise to purge provider versions, snapshots or soft-deleted objects. Test interruption, replayed deletes, shared bytes, private ranges and namespace isolation. Local doubles cannot establish support for real credentials, provider permissions or identity rotation. Test both credential modes on both services before calling them supported.
