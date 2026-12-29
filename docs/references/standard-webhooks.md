# Standard Webhooks

What moot takes from [the specification](https://github.com/standard-webhooks/standard-webhooks/blob/main/spec/standard-webhooks.md),
version 1.0.0, read on 27 December 2026 as it was at commit
[3d65b18](https://github.com/standard-webhooks/standard-webhooks/blob/3d65b1824b6697f05a5a4584e7062bd23512fc8e/spec/standard-webhooks.md)
of 18 November 2026. Its licence is Apache 2.0. moot uses no library of it: signing is one HMAC, in `crates/moot-server/src/webhook_protocol.rs`. The
rules of moot are in the [contract](../design/contract.md#outgoing).

## What it asks, and what moot does

| The specification | moot |
|---|---|
| `webhook-id`: of the event, the same at each try. Without a `.` | `4-812`, the webhook and the `seq` |
| `webhook-timestamp`: Unix seconds of this try | the same |
| `webhook-signature`: a list with spaces between. `v1,<base64>` is HMAC-SHA256 | one, `v1` |
| what is signed: `<id>.<timestamp>.<body>`, the body as it is sent | the same |
| the secret: 24 to 64 random bytes, `whsec_` and their base64. The key is the bytes and not the text | 32 bytes |
| a secret for each address | one for each webhook, made by the server |
| 2xx is a success, everything else is a failure, a redirect too | the same |
| tries again for some days, with longer and longer waits | 3 days ([contract](../design/contract.md#outgoing)) |
| the body: JSON with `type`, `timestamp` and `data` | the event as on the stream, so `at` in milliseconds and no `timestamp` |

## What moot leaves out

- **`v2a`,** signatures with a key pair (ed25519). They are for a sender that does not want its receivers to know its key.
- **Two secrets at once,** to change one without a break. Delete the webhook and make another.
- **Stopping at 410.** One rule is enough: 3 days, then the next event.
- **Asking the address first** whether it wants the events, which is an extension of the specification.
- **Choosing the types of events.** The receiver looks at `type`.

## For whoever receives

The [libraries](https://github.com/standard-webhooks/standard-webhooks/tree/main/libraries) take the secret with its `whsec_`, the three headers
and **the body as it came**: one that was parsed and written again does not fit any more. They refuse a time more than 5 minutes away.
On 27 December 2026 `standardwebhooks` 1.4.2 from npm took a delivery that a debug build of moot sent to it, and refused the same one with another
body, another id and a time 400 seconds earlier.
What they do not do is to leave out an event that came twice: that is what `webhook-id` is for.

By hand:

```sh
printf '%s' "$id.$timestamp.$body" |
  openssl dgst -sha256 -mac HMAC -macopt "hexkey:$(printf '%s' "${secret#whsec_}" | base64 -d | xxd -p -c 99)" -binary | base64
```
