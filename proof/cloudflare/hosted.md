# M5.9-01: disposable HTTPS test

**Passed on Workers Paid, 29 December 2026 UTC. Removed after the test.** The owner authorized one isolated Worker
and two SQLite Durable Objects on the existing subscription. No changes to the plan, DNS or existing deployments.
The [local experiment](README.md) explains the Rust source selection, clock change, native baseline and limits.

## What ran

- Code: `c841ba4d` plus the test client's non-JSON diagnostic, committed as `826cb756`. The three JavaScript source
  files used in the successful test matched that commit. Rust 1.100.1, wasm-bindgen 0.2.130, Node 26.15.1,
  Playwright 1.66.1, Wrangler 4.168.0, compatibility date `2026-12-17`.
- `https.mjs` served a blank page on the exact new `workers.dev` HTTPS address. Only JSON requests with the correct
  origin and a temporary secret could reach an object. The secret was independent of the session. It granted access
  to the test, not an identity. The browser still had to register or prove a passkey. No real people or chat data.
- A short key and a wrong key of the right length failed. Chromium's virtual authenticator registered a discoverable
  passkey. A saved session cookie worked before logout and failed after it and again after deployment two. A request
  with the wrong origin failed. Independently, the hosted verifier refused a valid assertion from a different port.
  Only that negative case used an intercepted blank page. Sign-in worked and a consumed challenge failed.
- The Rust handlers denied sending without channel membership and rejected an unavailable attachment. Two messages
  were sent. Retrying the second with the same nonce returned the original. `message.show` returned the same message.
- A second deployment changed the run marker. Unique per-instance markers changed for **both** objects. The current
  session and stored message survived. An interrupted sign-in did not. From cursor 1, `event.list` returned just the
  second `message.created` at sequence 2. From 2, no items and no reset. Signing out and back in worked again.
- The fault after event insertion ran **locally**, not over HTTPS. Both entry points import `worker.mjs`. Only
  `local.mjs` can throw at that point. The upload did not contain that module or its test controls.

## Measurements

Wrangler reported **1,484.48 KiB** uploaded (**446.32 KiB** gzip) each time, including the two migration batches.
Startup was **5 ms** and **6 ms**. This is the selected code, not the size or startup time of the whole application.

The passing scenario in `check-https.mjs` issued 30 POSTs, including negative cases. Two bad keys and one wrong
request origin stopped at the Worker. The call path accounts for 27 Server calls and 12 Workspace calls, including
creation. These are counts from the scenario, not an invoice. They exclude page loads, readiness probes, earlier
attempts and deployment traffic.

`wrangler tail --format json` supplied 33 live records. The login could not query historical telemetry (HTTP 403).
Do not treat this partial sample as all usage or project a monthly price from it.

| Execution | Records seen | Sum of reported CPU | Largest reported CPU |
|---|---:|---:|---:|
| Worker, including GETs | 12 | 3 ms | 1 ms |
| Server | 9 | 13 ms | 7 ms |
| Workspace | 12 | 32 ms | 17 ms (creation) |

These are whole milliseconds from [`cpuTime`](https://github.com/cloudflare/workerd/blob/main/src/workerd/api/trace.c++),
not wall time. A zero need not mean no work. The sample does not establish Free plan suitability or an incremental
charge. The full workload and cost checks belong to M5.9-12.

## Rollout and cleanup

The first attempt did not serve the expected build within the probe window. On the second, registration finish
received HTML instead of JSON. The cause was not established. The passing run waited for the exact build marker
and allowed another 16 seconds before starting Chromium. A readiness probe saw a 404 before the new page appeared;
after redeployment a probe still saw the first marker before the second appeared. Never retry a consumed ceremony
blindly or treat one responding edge as proof of a complete rollout.

The disposable Worker was `moot-m59-66f1790d47876c`. The passing versions were `a1193a05-96a0-4b2d-931f-4e6da56ae750`
and `4e8ecb0c-1240-460a-9264-c61d56036793`. After **each** attempt the runner matched the exact account, script,
class names and SQLite namespaces, deleted only that script without force, then verified that the script and both
namespace IDs were absent and all pre-existing namespace IDs remained. A final independent inventory read found no
matching script or namespace. The temporary secret file was removed. No bucket or other service was provisioned.

## Reproduction with fresh approval

1. Follow the [local instructions](README.md). Use a new private scratch directory under `target/cloudflare-proof/`.
   Copy `moot_proof.js`, `moot_proof_bg.wasm`, `worker.mjs`, `https.mjs` and `check-https.mjs` into it. Make
   `server.txt` and `workspace.txt` by joining the numbered SQL files in name order as in `check.mjs`, with a final
   `SELECT 1;`. Do not copy `local.mjs`.
2. Have the owner sign in locally. Confirm the account, plan and existing `workers.dev` subdomain. Select a fresh
   random Worker name. Verify absence and record the existing namespace IDs **before** any upload.
3. Set Wrangler's entry to `https.mjs`, the compatibility date above, `workers_dev: true`, `preview_urls: false`,
   and no routes. Set `ORIGIN` to the exact HTTPS origin without a trailing slash and `RUN` to `first`. Bind `SERVER`
   to `Server` and `WORKSPACES` to `Workspace`. Use one `v1` migration with both in `new_sqlite_classes`.
4. Check `wrangler deploy --dry-run --outdir bundle --no-autoconfig` for the expected modules and bindings. Use a
   new random 32-byte value encoded as hex for `PROOF_KEY`. Supply it only through a private temporary JSON file
   with `--secrets-file`, not in a variable printed by Wrangler, an argument value or a URL. Remove the file in a
   `finally` block. Check the deployment URL, marker and namespace ownership. Start a live tail for this Worker only;
   retain only numeric metrics and non-sensitive operation labels, never request headers or bodies.
5. Import `check` from `check-https.mjs` and call `await check({ origin, key, restart })`. The `restart` callback
   deploys the same code and bindings with `RUN` set to `second` and waits for that marker. Verify the namespace IDs
   did not change. Use a `finally` block for the verified cleanup above, even on a failed check.

## Decision

**Go on Paid.** On 29 December 2026 the owner accepted the recommendation to proceed with M5.9-02 through 14.
The registration clock and the storage and runtime adapters were isolated without changing native handlers. This
does not resolve distribution of the modified WebAuthn library, prove a complete port or authorize any later hosted
work or publication. Keep measuring Free plan suitability without trading away features.
