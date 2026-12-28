# Nobody sees in the app that an outgoing webhook does not arrive

**Found in** the review of 0.7.0. Minor.

An address that is wrong, or a program that is down, shows nothing under Settings, Webhooks: the row looks as if all is well. Only the log of
the server says "event 1 did not arrive", and an admin of a workspace often cannot read that. moot goes on trying and nothing is lost for 3 days,
but nobody is told to look.

**Do:** keep two times for each outgoing webhook: the last delivery that arrived, and the first that failed since. They go into
`webhook.list` as `arrived_at` and `failing_since`, which can both be `null`. The row then says, in the place of who made it: "Nothing has
arrived since 3 March, 09:20. moot keeps trying." It needs a migration, so it goes with the next change of `webhooks`.
