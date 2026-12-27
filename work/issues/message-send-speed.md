# Sending a message is close to its budget

Measured in turns on the owner's Mac on 2026-12-27, five times each, `message.send`, 95th percentile of 300, on "large":

| Version | ms |
|---|---|
| 0.3.0 | 7.7, 8.0, 8.0, 8.2, 9.0 |
| 0.4.0 | 8.1, 8.1, 9.0, 10.1, 11.9 |

The budget is 10 ms. Find what 0.4.0 added to a write, and take it out of the way of the answer when it need not be there. If
it is only the disk of a busy machine, say so here and close this.
