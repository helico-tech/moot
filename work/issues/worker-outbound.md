# Worker fetch does not say which address it connects to

Open for [M5.9-08](../epics/M5.9-cloudflare.md#m59-08-alarms-push-notifications-webhooks-and-mcp). Keep the production senders off until each meets its contract. A local fake receiver tests ordering and retries, not connection safety.

[ADR 0020](../../docs/adr/0020-worker-host-differences.md) approves pursuing a Worker policy: HTTPS only, no redirects, strict timeouts and destination restrictions. Document and test Cloudflare's isolation before enabling either sender. This does not approve any weaker guarantee. If it cannot be done on this host, return to the owner.

[Documentation check, 30 December 2026](../../docs/references/worker-outbound.md): Cloudflare blocks several private and internal ranges, including link-local. It also requires an outbound HTTP proxy. Fetch cannot satisfy the current no-proxy requirement. Other gaps include the checked destination set and an independent connection deadline. Neither sender is cleared for production.

## Outgoing webhooks

A workspace admin can choose the receiver. [Where it may send](../../docs/design/contract.md#where-it-may-send) requires checking the destination when creating the hook and again on every delivery, with the maker's current rights. Link-local addresses are never allowed. Native checks the addresses, including the network it would send from, then gives the HTTP client only the checked addresses. It does not follow redirects, use a proxy or keep a connection for the next event.

In the pinned Worker types (`@cloudflare/workers-types` 5.20261217.1, `index.d.ts`, `Fetcher` and `RequestInitCfProperties`), `fetch` offers no way to supply that set of addresses and still authenticate the original hostname. A separate name lookup does not constrain the later connection. `resolveOverride` names a proxied host in the same zone, not an arbitrary checked IP. A public-only network rule alone would not prove the same checks.

`cloudflare:sockets` is a different interface. `SocketInfo` can omit both local and remote addresses. A check after opening a socket cannot prevent the connection itself. `expectedServerHostname` for a TLS upgrade does not establish a safe route. These are observations about local types, not results from a hosted test.

## Web Push

Push has a different rule: HTTPS to the listed services, with the address checked again before sending. Keep the 10-second total timeout and [3-second connection limit](../../docs/design/contract.md#who-is-notified). A timer that aborts `fetch` after 10 seconds does not bound the connection phase to three. A timer that aborts the whole request after three seconds can drop a valid delivery. Test slow connections and slow responses separately.

## What would close this

Identify a supported transport with documented guarantees for the checks above. Test refusals, changes of address, TLS hostname and certificate failures, redirects and deadlines with isolated fixtures. A successful delivery does not prove which addresses the transport can reach. Hosted checks need separate permission. If the host cannot enforce a requirement, take the difference to the owner before changing the contract or adding any service. Do not change the native protections.
