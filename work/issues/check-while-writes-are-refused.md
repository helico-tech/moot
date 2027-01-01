# The server check does not say that writes are refused

Found in the review of `f6f96105` (M5.9-12) on 1 January 2027.

While Cloudflare storage refuses every write, reads still answer. `server.check` may answer too, but its `wrong` list covers only the login provider, pushes and webhooks. An administrator could then see nothing wrong while nobody can post. Before this change the check failed with 503.

Call `store::probe_write` in `crates/moot-server/src/server/check.rs` and add a line to `wrong`. The smaller fix is to keep `server.check` out of the reads that answer in that state. Extend `scripts/check-faults.mjs` with `server.check` and `server.list_problems`: only `workspace.list` covers the admin reads now.
