# My own message took longer than 50 ms to appear

Found while measuring the native baseline for M5.9-01 on 29 December 2026. Pick up with M5.9-12.
The checkout was `16ffd3cb` with changes under `proof/cloudflare/` only. No Worker ran in the browser test.

Two runs of `just speed` on the Mac missed the same browser budget. The best p95 of 20 sends in each run was
77.7 ms and 100 ms from pressing Enter to seeing the message. The budget is 50 ms. The server met all its budgets:
`message.send` p95 of 300 was 5.1 ms and 5.3 ms. These are separate workloads, not parts of a single measurement.

M5.9-02 (`4ac6dcce`): `just speed` missed the same row at 141.4 ms. All server budgets passed (`message.send` p95 4.9 ms).
Running the same Playwright speed test with the two release binaries in turn gave 162.6, 226.7 and 208.2 ms before
the split and 159.5, 146.0 and 151.9 ms after it (old/new, new/old, old/new). Both missed 50 ms every time.
The comparison does not show a new regression or establish the cause.

Check the sender’s timeline in `crates/moot-web/ui/e2e/speed.spec.ts` on an idle machine. Separate the time spent
waiting for a browser frame from the work of sending, updating the cache and drawing the message. Keep the budget.
