# `just speed` gives up when a row is just over its budget

**Found in** M5.3-01. **Pick up with** M5.3-09, before the release is measured. Minor.

`message.send` once took 10.02 ms on a busy Mac. The test prints that as `10.0 ms … too much` and fails. `scripts/speed.mjs` reads the 10.0, which is
within 10, so it takes the failure for another one and ends at once, without the four more tries that it has for this.

**Do:** `ROW` in `scripts/speed.mjs` already finds `too much` at the end of a row. Take that as the answer, and not the rounded number.
