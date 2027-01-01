# The admission group of the routing check depends on timing

Found in M5.9-12 on 1 January 2027, while testing storage faults (`6a669c9c` on `lane/M5.9-12-faults`).

With four copies running at once, the admission group in `scripts/check-routing.mjs` failed 42 of 120 runs with the JavaScript from before that change and 44 of 120 with the new one, both on the same Wasm build. So the change is not the cause. A single run on a quiet machine passes. A busy GitHub machine could fail on it too.

One full run of `just test-cloudflare` also stopped once with "real cleanup did not finish". It did not happen again and the cause is not known.

Make the group wait for what it checks instead of for an amount of time. Do this before the groups run side by side.

It also failed on GitHub in run 53118787243, in `repairAlarm`: the witness row was gone before the next call, most likely removed by an alarm that was already due. The row and the alarm are now set in one turn. Whether that was the only cause is not established: repeat the group under load.
