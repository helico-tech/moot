# The admission group of the routing check depends on timing

**Closed in M5.9-10.** The check let the Workspace clock run. Moot applied the documented refill.

Found in M5.9-12 on 1 January 2027, while testing storage faults (`6a669c9c` on `lane/M5.9-12-faults`).

With four copies running at once, the admission group in `scripts/check-routing.mjs` failed 42 of 120 runs with the JavaScript from before that change and 44 of 120 with the new one, both on the same Wasm build. So the change is not the cause. A single run on a quiet machine passes. A busy GitHub machine could fail on it too.

## What happened

GitHub run 53137204149 expected 429 for `harbour/channel.show` and got 400. This call used the Workspace token, not the session in the earlier loop. `server.syntheticClock(true)` stops Server alarms. It does not stop Workspace cleanup or freeze requests.

In a local failure, Workspace cleanup moved the token’s last charge back to 1798807010426 and its full refill to 1798807025426. All 15,000 ms of debt survived the clock change. The call reached Workspace at 1798807010504, 78 ms later. One place comes back every 50 ms, so the call reached the input check. Moving the clock explicitly confirmed 429 at 49 ms, 400 at 50 ms and 429 for a second call at 50 ms.

## What changed

The check sets both ends of each handoff and the Workspace cleanup clock. After eviction it triggers a real alarm and waits for the token’s exact refill deadline. The session checks no longer empty the same bucket again between refusals. The idle address check sets the two charges in the past instead of sleeping.

Four copies of the admission group passed 30 rounds each on the Mac. This includes `repairAlarm`, which failed in GitHub run 53118787243 before the witness and alarm were set in one turn. The separate “real cleanup did not finish” failure from one run of `just test-cloudflare` did not recur. That check waits on the Server alarm, not the Workspace token. Its original cause remains unknown.
