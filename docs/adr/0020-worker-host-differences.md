# Keep four Cloudflare decisions explicit

Accepted for [M5.9](../../work/epics/M5.9-cloudflare.md), 30 December 2026. A sleeping Worker cannot keep process state or drive every part of the network connection. Keep [the same application](0015-native-cloudflare.md) and leave native behavior unchanged.

- **Live connections.** Let Cloudflare detect dead peers. Hibernating sockets do not expose protocol Ping and Pong. Keep the 15-second JSON heartbeat and access checks, 35-second client silence timeout, replay and stream limits. Do not promise server removal after 45 seconds. Measure how long a dead socket occupies a slot and what it costs before release.
- **Outbound delivery.** Refined by [ADR 0021](0021-worker-outbound-boundary.md). Pursue a Worker policy for Web Push and outgoing webhooks: HTTPS only, no redirects, strict timeouts and destination restrictions. Require documented network isolation and tests for each guarantee. A separate name lookup does not bind a later connection. Keep each sender off until verified. This is not permission to weaken protection or introduce a relay. If the platform cannot enforce it, return to the owner before changing the architecture.
- **Temporary logging.** Persist the change and its audit action together or refuse it, even when storage is full. An in-memory change can disappear on eviction. Use the configured level for requests that end before a trusted Server reply.
- **Repeated warnings.** The first warning may show the grouped IP address. Keep only a bounded pseudonymous digest to group later warnings across sleep. Never log the digest or retain the address for a delayed summary. Keep the counts and times. Apply the same rule to address-based rate warnings.

These decisions do not authorize a hosted test, spending or publication.
