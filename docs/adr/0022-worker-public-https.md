# Trust Cloudflare to reach the public HTTPS destination

Accepted 30 December 2026. For provider sign-in, Web Push and outgoing webhooks, trust Cloudflare to authenticate the public hostname, including when it routes a request internally. Require global Fetch with `global_fetch_strictly_public`, no destination override and no redirects. This is a trust decision, not a claim that every route performs a new certificate check. Keep the time limits in [ADR 0021](0021-worker-outbound-boundary.md).

For Worker webhooks, use [Cloudflare’s documented network isolation](../references/worker-outbound.md) instead of native DNS and connection controls. Check the HTTPS URL and the maker’s authority at creation and on every attempt. Reject IP literals and local names. No admin exception for internal delivery. Fetch decides which addresses a name reaches. Do not promise native address pinning, inspection of every DNS answer, identical excluded ranges or a check against the sender’s subnet. A blocked name may fail only on delivery.

This supersedes the requirement in ADR 0021 to prove native address restrictions on Workers. Native checks, provider identity checks, push service restrictions, webhook signing and permissions stay unchanged. Hosted testing, spending and publication still require separate permission.
