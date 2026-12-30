# The local Worker checks sometimes warn about an RPC stub

**With M5.9-10.** `just test-cloudflare` can pass and still print `An RPC stub was not disposed properly.` Keep that warning visible. A clean run alone does not show that the cause has gone.

## What reproduces it

On 30 December 2026, Node 26.15.1, Miniflare 5.20261217.1 and workerd 1.20261217.1. A local Worker with one Durable Object, no moot code, Wasm, sockets or R2. `ping()` returned `true`. A second method returned plain data like the Workspace reply. Each row ran in a fresh process, with `await mf.dispose()` in `finally`.

| 1,600 calls or lookups | Warning |
|---|---|
| Get a fresh object by name in Node, do not read a method | No |
| In Node, read `typeof stub.ping`, without calling it | Yes |
| In Node, call `await stub.ping()` | Yes |
| Use `dispatchFetch` and have the Worker call `await stub.ping()` | No |
| As above, returning a plain object with `reply`, `changed` and `signal` | No |
| In the Worker, extract `const ping = await stub.ping`, then call it | Yes |
| As above, with `ping[Symbol.dispose]()` in `finally` | No |

Use batches of 80, dropping references between batches. Run Node with `--expose-gc`. Between batches, collect Node garbage, allow 150 ms for Miniflare to release objects and make six requests that each build 30,000 short-lived objects in workerd. Two shorter runs of 480 lookups did not reproduce the warning.

Miniflare's `workers/core/entry.worker.js` reads the `RpcProperty` for a method and awaits it to return a function to the Node proxy. Its `FREE` handler deletes the corresponding entry from its map. Reading the method alone can leave a remote function to be collected. This explains a source of warnings in the fixtures. It does not rule out an independent leak in the application.

## Check the fix

Prefer a verified upstream fix. Otherwise call the fixture methods directly from **test-only** Worker code, as the socket checks do. Keep the fixture names explicit. Do not send method names through the deployed Worker, change application access checks or suppress diagnostics. Preserve concurrent calls, faults, rollback assertions and forced eviction. Holding a Node reference can also prevent the test from evicting an object. Repeat the checks with the positive control above.
