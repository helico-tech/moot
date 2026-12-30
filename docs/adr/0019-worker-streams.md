# Keep Worker sockets with the object that ends sessions

A workspace knows who may see an event, but only `Server` knows whether a browser has signed out.
Keep the hibernating socket on `Server`. It can check the session, ask `Workspace` for the events still visible
and queue them in one turn, without letting a sign-out or a membership change slip between the check and the send.

A socket on `Workspace` would avoid moving events between objects. But calling back into a waiting `Server`
can deadlock, and a cached session or a lost revocation notice can expose messages after sign-out.
Keep the log and audience checks on `Workspace`. A notice after commit only says to look again.

This shares delivery time across workspaces. Bound the number of readers, bytes and calls in a turn, keep the
next position with each socket and let an alarm continue. Measure the cost and latency under load before release.
