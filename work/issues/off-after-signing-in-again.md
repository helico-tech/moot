# "Turn off on all my devices" does not hold where one signs in again

Found in the review of M5-16. Minor.

What the server remembers of "off" is the row of the subscription, and that goes with its session. The browser keeps its own choice and its
subscription on purpose: `hidePushes` leaves them for when somebody is back. So on a device that was signed out from another one, before or
after the button was pressed, the first page after signing in sends `push.keep` again. The server takes it, and notifications are back
without anybody turning them on. Settings shows the switch on then, and one press turns it off.

The contract, ui.md and the changelog say so since M5-16.

**Maybe:** `end_subscriptions` keeps the rows that are off, and `subscribed_sessions` leaves them out. That is not enough for a device that was
signed out first: its row is gone when the button is pressed. For that the server would remember the time of the press for each person, and
`push.keep` the time that the browser was subscribed. The rows, or that time, need an end of their own, because an address of a browser should
not stay for ever.
