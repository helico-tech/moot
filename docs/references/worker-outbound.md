# What Workers Fetch guarantees for outbound calls

**Keep outgoing webhooks off until the destination rules are verified.** Cloudflare documents some, but not all of
[moot's restrictions](../design/contract.md#where-it-may-send). [ADR 0021](../adr/0021-worker-outbound-boundary.md) accepts
Cloudflare's documented network isolation, proxy and connection reuse. Web Push can use a ten-second total deadline.
The comparison below explains where Fetch differs from native.

Checked 30 December 2026 against `main` at `989dbaf4`. Scope: global `fetch()` on a deployed public Worker, not bindings or
local `workerd`. Documentation only. The local `@cloudflare/workers-types` 5.20261217.1 `index.d.ts` (`fetch`, `Fetcher`,
`RequestInit`, `RequestInitCfProperties`, `AbortSignal`) describes the interface, not what the network enforces.

## Which addresses Cloudflare blocks

[Outbound Fetch IP protections](https://developers.cloudflare.com/workers/runtime-apis/fetch/#outbound-fetch-ip-protections)
apply with or without `global_fetch_strictly_public`:

| Target | Documented result |
|---|---|
| IPv4 or IPv6 literal, even public, except Cloudflare's `1.1.1.1` resolver endpoints | HTTP 403 (1003) |
| Name resolving to `0.0.0.0/8`, `10.0.0.0/8`, `127.0.0.0/8`, `169.254.0.0/16`, `172.16.0.0/12`, `192.168.0.0/16`, `255.255.255.255/32`, `::1/128`, `fc00::/7` or `fe80::/10` | HTTP 530 (1016) |
| Name resolving to internal Cloudflare infrastructure IPs | HTTP 409 (1024 or 1001) |

The [flag](https://developers.cloudflare.com/workers/configuration/compatibility-flags/#global-fetch-strictly-public) changes
same-zone routing. With it, requests pass through Cloudflare's public entry point and can reach the same Worker. Without it,
they go straight to the zone's origin. It is not a stronger address filter.

**Partial.** Both link-local ranges are explicit, as are loopback and private ranges. The list does not establish all of
moot's exclusions, including shared, documentation, benchmarking and multicast space, the IPv6 `2000::/3` restriction or
how embedded IPv4 counts. It gives no guarantee for a public address on the sender's own IPv4 `/24` or IPv6 `/48`.
Unlisted does not mean reachable. The documented blocks have no exception for a maker who is also a server admin.

## Outgoing webhooks

- **Creation and delivery: not established.** [Creation](../design/contract.md#where-it-may-send) checks the name, accepts
  a missing answer or a five-second timeout and limits concurrent lookups to eight per workspace. A Fetch error after
  attempting delivery is not that check. [Each attempt](../design/contract.md#outgoing) needs the maker's current rights
  and a fresh check. Neither the IP rules nor [Request options](https://developers.cloudflare.com/workers/runtime-apis/request/#options)
  document how mixed or changing DNS answers are bound to a checked set. A prior lookup cannot constrain Fetch.
  `resolveOverride` takes another same-zone hostname (proxied per the pinned types), not checked addresses;
  preserving `Host` is not proof of TLS identity.
- **Proxy and reuse: accepted differences from native.** Cloudflare's
  [security model](https://developers.cloudflare.com/workers/reference/security-model/#api-design) describes a mandatory outbound HTTP
  proxy. Its [origin connections](https://developers.cloudflare.com/ssl/origin-configuration/automatic-key-exchange/) can be
  reused without a new handshake. Neither [Fetch](https://developers.cloudflare.com/workers/runtime-apis/fetch/#parameters)
  nor the pinned options offer a direct, fresh connection per event. Cache controls concern responses. The
  [Fetch standard](https://fetch.spec.whatwg.org/#concept-connection-obtain) itself allows pooling and proxy selection.

## HTTPS, redirects and time limits

- **HTTPS: scoped guarantee.** Rejecting non-HTTPS URLs is an application check.
  [Workers error 526](https://developers.cloudflare.com/support/troubleshooting/http-status-codes/cloudflare-5xx-errors/error-526/#error-526-in-the-workers-context)
  specifies [Full (strict)](https://developers.cloudflare.com/ssl/origin-configuration/ssl-modes/full-strict/) for
  out-of-zone, non-Cloudflare-proxied hosts: validity dates, trusted chain and requested or target hostname. This is not a
  promise for every route or a way to authenticate the original URL host while connecting only to approved IPs.
  [HTTPS identity](https://www.rfc-editor.org/rfc/rfc9110.html#section-4.3.4) and address selection are separate checks.
- **No redirects: supported.**
  [Workers `manual`](https://developers.cloudflare.com/workers/runtime-apis/request/#redirect-handling) returns the response without
  following it. `error` rejects before contacting the next destination when supported (default support from compatibility
  date `2026-12-22`, earlier with `fetch_redirect_error`). URL calls still default to `follow`. Only 2xx counts for webhooks;
  do not read the body.
- **Ten seconds total: cancellation available. Three seconds to connect: not established.**
  [Subrequests](https://developers.cloudflare.com/workers/platform/limits/#subrequests) have no set timeout.
  [Request `signal`](https://developers.cloudflare.com/workers/runtime-apis/request/#options) and
  [`AbortSignal.timeout`](https://dom.spec.whatwg.org/#dom-abortsignal-timeout) support a timer for the whole call. Neither
  Fetch nor the pinned types expose a connect deadline or a connected event.
  [Waiting for response headers](https://developers.cloudflare.com/workers/platform/limits/#simultaneous-open-connections)
  includes server time.
  Aborting the whole request at three seconds can reject a timely connection with a slow response.

## Whose HTTPS identity matters

A native client authenticates the public hostname. For a [proxied name](https://developers.cloudflare.com/dns/proxy-status/),
that means the [edge certificate](https://developers.cloudflare.com/ssl/concepts/#edge-certificate), not the separate
connection between the proxy and its origin. Requiring strict validation behind that edge would ask more than the native client can check.

For a [different zone](https://developers.cloudflare.com/workers/configuration/routing/custom-domains/#security-evaluation-of-same-zone-subrequests),
the destination zone's security rules apply. [Custom Domains](https://developers.cloudflare.com/workers/configuration/routing/custom-domains/#certificates)
issue certificates and [routes](https://developers.cloudflare.com/workers/configuration/routing/routes/) select Workers by URL.
Within the same zone, require `global_fetch_strictly_public` to use the public route. These documents do not say whether
internal dispatch checks for a valid public edge certificate before sending a request. Relying on Cloudflare to authenticate
that destination is a separate [trust decision](../../work/issues/worker-outbound.md#https-identity).

## Other callers

**Web Push.** The [browser allowlist](../design/contract.md#push) is moot's check, not Cloudflare's: HTTPS at
`fcm.googleapis.com`, `*.push.services.mozilla.com`, `*.push.apple.com` or `*.notify.windows.com`.
[Recheck before sending](../design/contract.md#who-is-notified), remove invalid subscriptions and never follow redirects. The Worker gets ten seconds for its single attempt. Only native has a separate three-second connection deadline.

**Login provider.** The [host chooses the issuer](../design/contract.md#a-login-provider), not a member. Assess discovery,
keys and code exchange separately: verify HTTPS identity for their routes, keep server calls distinct from browser redirects
and check the ten-second `unreachable` result. The push connection limit and webhook address rules are not provider
requirements. No provider path was verified here.

[Before enabling outgoing webhooks](../../work/issues/worker-outbound.md#what-would-close-this), require documented coverage of the
gaps and isolated checks of refusals, changed addresses, TLS failures, redirects, slow connections and slow responses. No
hosted checks ran; they need separate permission. If the platform cannot enforce a requirement, return to the owner.
