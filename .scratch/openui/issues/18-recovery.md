# What must survive a restart or missed updates?

```text
Type: grilling
Label: wayfinder:grilling
Status: open
Blocked by: 07, 08, 16, 17
```

- [How should writers update one live message?](07-live-writes.md)
- [How does an answer reach the right integration?](08-delivery.md)
- [What limits keep documents safe and chat responsive?](16-limits.md)
- [Which operations and events carry the message lifecycle?](17-contract.md)

## Question

How should SQLite, Postgres and the web cache keep the latest document and recover it without storing or replaying every intermediate tree? Identify what commits together, what can expire and what must be removed from earlier events on correction or deletion. Account for the existing event sequence, replay window, slow readers and the cost of rewriting earlier message payloads on every tick.

Trace a migration from ordinary text, a restart after an append commits but before its reply arrives, an inactivity deadline that passes while moot is down, and a reader returning after an event reset. Show how receipts, component occurrences, question attempts and private submissions survive only as long as needed. Check the storage and cache costs against the agreed limits on both database backends.

Include what the browser keeps for an author: document drafts, edits with their original revision and [unsent messages](14-composer.md). Which survive an event reset or an app update that no longer writes their format, and what clears them when access is lost while the browser is closed?

Include the derived text and search index from [What text represents a structured message outside the conversation?](15-text.md): they commit with the document, and go from earlier events on correction or deletion.

For [What limits keep documents safe and chat responsive?](16-limits.md), show how only the newest live update of a message stays among the stored events while `seq` keeps its meaning for readers and outgoing webhooks.
