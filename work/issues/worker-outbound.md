# Worker fetch does not say which address it connects to

Local implementation complete on `lane/M5.9-all`. The default Worker uses public HTTPS Fetch for the login provider (`42447137`), signed webhooks (`d6eb4093`) and Web Push (`08e312ad`). All three passed with intercepted Fetch on the combined build. Local receivers test the application, not Cloudflare’s routing.

[ADR 0021](../../docs/adr/0021-worker-outbound-boundary.md) accepts Cloudflare's documented isolation, mandatory proxy and connection reuse. Require HTTPS, no redirects, strict timeouts and destination restrictions. Native protection stays unchanged.

[Documentation check, 30 December 2026](../../docs/references/worker-outbound.md): Cloudflare blocks several private and internal ranges, including link-local. This does not cover every native exclusion or establish how a changed or mixed DNS answer is handled. [ADR 0022](../../docs/adr/0022-worker-public-https.md) accepts that difference. Check public HTTPS hostnames at creation and delivery, reject literal and local addresses and leave resolution and network isolation to Cloudflare.

## HTTPS identity

[M5.9-05](../epics/M5.9-cloudflare.md#m59-05-passkeys-sessions-setup-and-recovery) also depends on [authenticated public routing](../../docs/references/worker-outbound.md#whose-https-identity-matters). The login provider can name different hosts for discovery, signing keys and the token exchange. The last call carries the client secret. Checking the issuer after a reply cannot authenticate the connection that sent it. The owner accepts Cloudflare’s handling of HTTPS identity, including internal routes. Require `global_fetch_strictly_public` and never override the destination.

## Outgoing webhooks

A workspace admin can choose the receiver. [Where it may send](../../docs/design/contract.md#where-it-may-send) requires checking the destination when creating the hook and again on every delivery, with the maker's current rights. Link-local addresses are never allowed. Native checks the addresses, including the network it would send from, then gives the HTTP client only the checked addresses. It does not follow redirects, use a proxy or keep a connection for the next event.

In the pinned Worker types (`@cloudflare/workers-types` 5.20261217.1, `index.d.ts`, `Fetcher` and `RequestInitCfProperties`), `fetch` offers no way to supply that set of addresses and still authenticate the original hostname. A separate name lookup does not constrain the later connection. `resolveOverride` names a proxied host in the same zone, not an arbitrary checked IP. A public-only network rule alone would not prove the same checks.

`cloudflare:sockets` is a different interface. `SocketInfo` can omit both local and remote addresses. A check after opening a socket cannot prevent the connection itself. `expectedServerHostname` for a TLS upgrade does not establish a safe route. These are observations about local types, not results from a hosted test.

## Web Push

Push has a different rule: HTTPS to the listed services, with the address checked again before sending. The Worker has one ten-second total timeout, without the [native three-second connection limit](../../docs/design/contract.md#who-is-notified). In `f1c6fb0f` the local intercepted Fetch check cancelled stalled requests after 10,016 and 10,177 ms. It accepted responses after 3,513 and 3,516 ms and did not follow a 307. Closing the workspace cancelled a pending request. This checks timing and cancellation, not hosted routing or HTTPS identity. No push service was contacted.

## What would close this

[M5.9-11](../epics/M5.9-cloudflare.md#m59-11-deployment-package-button-and-upgrades) must reject either distribution copy without the required public routing and logging settings. In [M5.9-13](../epics/M5.9-cloudflare.md#m59-13-hosted-verification-and-independent-security-review), verify the deployed configuration, delivery and stored log metadata with synthetic data. Hosted checks need separate permission. A successful delivery does not prove which other addresses the platform can reach.
