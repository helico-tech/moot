# The full health check on Cloudflare answered 503 twice, without a reason

`GET /healthz/full` answered `503 not well` once on each of two hosted trials, in December 2026 and on 2 January 2027, while moot worked and the next answer was 200.

Tried on 2 January 2027, without a second 503: 96 requests right after four new versions, two after a rest of 70 and 90 seconds, and 15 a minute apart after the same kinds of
request that came before it. The clocks of the Worker and an object did not differ the wrong way in 320 calls. A first request after a rest took up to 1.1 seconds, and
the check has 2 seconds for all workspaces together, so a slow start can be the cause. That is not proven.

A monitor can give a false alarm by this, and nobody can see why: the check leaves no line in the log. To do: a row in the log with the step that failed, then decide on
the time. Until then a monitor should warn after two failures in a row, more than a minute apart: the answer is kept for a minute.
