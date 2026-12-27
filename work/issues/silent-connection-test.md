# The test of a silent connection often fails at its end

**Found in** M3-02. On the commit before it, E1-15 in `e2e/live.spec.ts` failed 7 times of 10 (`just e2e --project=chromium live -g E1-15 --repeat-each=10`),
and with M3-02 3 times of 10.

Every step passes. Then the fixture finds a `channel.mark_read` that was refused: `net::ERR_CONNECTION_REFUSED`.

**A guess:** the test closes its relay in `finally`, and the page still marks the last message as read just then.

**Do:** wait at the end until the channel is read, or close the page before the relay. Do not allow the error for the whole test.
