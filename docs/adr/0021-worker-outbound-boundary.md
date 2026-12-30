# Trust Cloudflare's documented network isolation for Worker delivery

Accepted 30 December 2026. This refines the outbound decision in [ADR 0020](0020-worker-host-differences.md). Cloudflare manages the network, including its [mandatory proxy and connection pool](../references/worker-outbound.md). On Workers, trust the isolation Cloudflare documents and allow it to proxy requests and reuse connections. The native server still controls its own connections.

- **Web Push:** keep the existing service allowlist, HTTPS, destination recheck, no redirects and a single attempt. Give the entire Worker request ten seconds. Fetch cannot time the connection separately. The three-second connection limit remains on native.
- **Outgoing webhooks** (destination policy superseded by [ADR 0022](0022-worker-public-https.md)): require HTTPS, reject redirects, keep the ten-second deadline and check the destination and current authority at creation and on every attempt. Do not equate documented blocks on private addresses with coverage of every restricted destination. Verify the remaining restrictions before enabling the sender. A preliminary DNS lookup alone cannot constrain a later Fetch.

This decision does not permit a new service, weaker destination checks, hosted tests, spending or publication.
