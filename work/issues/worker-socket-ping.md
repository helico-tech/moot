# The Worker cannot send a WebSocket Ping

Decided for [M5.9-06](../epics/M5.9-cloudflare.md#m59-06-hibernating-websockets-presence-and-live-events) in [ADR 0020](../../docs/adr/0020-worker-host-differences.md). Check dead-peer cleanup and cost in M5.9-12 and the separately authorized hosted checks.

Every 15 seconds native sends a JSON `ping` with the cursor, **and** a WebSocket Ping. If nobody answers for 45 seconds it drops the connection. A silent but healthy browser answers a protocol Ping without the web app doing anything. Neither the web app nor `moot watch` replies to the JSON event.

## Local evidence

Miniflare 5.20261217.1, workerd 1.20261217.1, compatibility date 2026-12-17. On loopback, open two connections through the Worker to the same Durable Object using its hibernation API. Use a client that counts incoming Ping and Pong frames (`ws` 8.23.1 in the local Miniflare install). Leave automatic Pong on for one and turn it off for the other. From the first client send one Ping. On the object, save a counter in each socket attachment and use four consecutive 15-second alarms to send a text frame with the counter and a fresh identifier per instance. Do not force eviction.

- Both connections received all four alarm frames in 60 seconds. Five different instances handled the initial connection and the four wakes. Neither client received a Ping. The first client received one Pong in response to its own Ping. Neither socket exposed `ping()` or `pong()` on the object.
- The [hibernation interface](https://developers.cloudflare.com/durable-objects/api/state/#websocket-methods) and pinned types expose data sends and callbacks for messages, errors and closes, not a way to send a control Ping and inspect its Pong. Auto-response pairs answer incoming data messages. An event handler timeout is not a deadline for the peer.
- This was a local transport probe, not a hosted test. It does not measure when Cloudflare notices a broken network. A successful write and an empty write queue are not acknowledgements.

## Decision

Keep native unchanged and let Cloudflare detect dead connections without promising the same 45-second cutoff. Keep 15-second access checks and cursor updates, the client's 35-second silence timeout, replay, stream limits and slow-reader protection. A dead connection can occupy a stream slot and cause extra wakeups until the runtime closes it. Test that cost and cleanup before release.

If a fixed deadline is essential, investigate a negotiated acknowledgement for new clients. That changes the application protocol and still does not give existing clients a control Ping. Do not disconnect every quiet reader after 45 seconds or call the JSON event a protocol Ping.

## After 0.11.0

Still to measure on a hosted copy: how long the platform keeps a connection whose device lost its network. A container on a Mac cannot show it, because Docker there closes the
connection properly (tried on 2 January 2027). Use a phone that goes into airplane mode with moot open, and look when it leaves `active_user_ids`. Until then the worst case can be calculated from
the workloads of 2 January 2027: a dead connection costs what an open page costs, about two object requests in each 15 seconds, some 11,500 a day or less than $0.01, and it keeps
`Server` awake. One person has at most 20 of them.
