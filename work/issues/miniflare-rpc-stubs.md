# The local Worker checks sometimes warn about an RPC stub

**Fixed for the affected fixtures in M5.9-10.** `just test-cloudflare` could pass and still print `An RPC stub was not disposed properly.` Keep that warning visible. A clean run alone does not show that the cause has gone.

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

## What changed

On `lane/M5.9-all`, `cb144fb5` moved the affected fixture calls into test-only Worker code. The same upload checks warned in both runs through the old Node proxy and neither run through the new path. Direct calls and explicit disposal passed the controls above. The lifetime check exercises eviction and refuses inherited methods. The deployed Worker does not expose a fixture dispatcher.

The SQLite `NOSENTRY` warnings had a separate cause. Manual and automatic alarms could compete, and two webhook directory tests left scans pending when unrelated checks reopened their storage. `482d6d88` separated those stores without separating the two sides of an intentional restart. The old setup failed both new checks for inherited work. Six runs of all 16 webhook alarm groups passed without either warning. All 340 groups in `scripts/check-worker.sh` then passed at `7c845fbc` without either warning. No diagnostics were filtered. This does not claim that every Miniflare proxy consumer is fixed.
