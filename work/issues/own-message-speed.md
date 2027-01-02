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

M5.9-12, 1 January 2027: two causes in moot are fixed in `6f80d5f5` on `lane/M5.9-12-speed`, not integrated yet. A sent message waited for a timer, and each send drew every other message again. Measured with the screen unlocked, old and new in turn, five runs each, at a load of 8 to 14 on 18 cores: p95 from 86–128 ms to 57–62 ms. Switching to a channel seen before took 81–103 ms and 72–113 ms, so no clear slowdown. The budget of 50 ms is still missed. With a locked screen the browser draws late, even on an empty page: never measure then.

Closed, 1 January 2027, at 8027ef43. On a Mac with a locked screen the same build took 122–137 ms, so `just speed` now refuses to measure the browser then. Measured in the
Linux container of Playwright, which has no screen to wait for, three runs on the release binary: my own message p95 18–23 ms (budget 50), a channel seen before 44–48 ms
(budget 100), a channel not seen before 51–55 ms (budget 200), in another browser 16–20 ms (budget 150). The 57–62 ms on the Mac include waiting for its screen to draw.
All server budgets hold on the Mac: `message.send` p95 4.2 ms, `/healthz` of a large server after 29.5 ms, 35.3 MB of memory.

2 January 2027: on a Mac `just speed` now measures the browser in that container by itself, so a locked screen no longer stops a release. Five runs on the Mac with its screen
unlocked, while another project was testing, still gave 58–76 ms for this row, and in the container 24.6 ms. In four pairs of runs on the busy Mac, 0.10.1 took 96–161 ms and this build 64–126 ms,
and this build was the faster one each time.
