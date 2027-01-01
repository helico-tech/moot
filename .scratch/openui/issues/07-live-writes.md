# How should writers update one live message?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 02, 04
```

- [How do published protocols update a live message?](02-update-precedents.md)
- [What belongs to a message document?](04-document.md)

## Question

What does an author send to replace a document, change one component or stream text and rows? Decide how a retry, a late progress tick after completion, concurrent edits and an interrupted stream affect the visible and durable result. Which changes are corrections? Specify what a reconnecting reader needs, including after event reset, and whether streaming requires a separate protocol. If a form disappears and returns under the same identity while a reader is offline, how does the reader know not to restore the old draft?

## Answer

The author declares a message live when posting it. Readers can tell it may change. This applies even to a single Markdown passage. An ordinary message accepts corrections only; it cannot later become live. Both use the same [message document](04-document.md).

### What the author sends

Streaming means repeated writes through ordinary operations, not a second protocol. Batch generated text or rows into complete requests. Each request names the message and the expected document revision. A live write also carries a unique request identifier.

| Change | What to supply |
|---|---|
| Replace document | The entire new tree, in reading order |
| Replace component | Its identity and the complete replacement, including children |
| Append text | The identity of a Markdown passage and the next piece of text |
| Append items | The identity of a table or group and the next rows or children |

Target components by identity, not position or JSON path. There is no arbitrary property merge. A writer can combine changes in one request. Validate the resulting tree and commit the whole change and its event together, or none of it. Every accepted change is durable. Readers never see a half-applied batch.

**Correction or live update** is the author's explicit choice, not something inferred from the size or shape of a change. A correction sets the edit marker without stopping the writer. A live update neither sets nor clears that marker. Neither creates a new unread message or sends a notification. Progress ticks do not move the reader's scroll position.

### Concurrent writes and lost replies

One increasing revision covers the entire document, distinct from its format version and the workspace event sequence. Each committed batch that changes the document advances it once. Corrections use the same check. Reactions and replies do not advance it.

- **Two writers.** Europe completes at revision 13. A tick expecting 12 conflicts, even if it updates another region. Reread and reconcile with the new document, including any correction. Do not retry stale content with a newer revision just to make it pass.
- **Lost reply.** Request A appends “world” to “Hello ” at revision 8. The reply never arrives. An identical retry returns confirmation that A succeeded at revision 9, even if the document has since advanced. No second append or event. Reusing A with different input conflicts. Check for an accepted retry before treating its revision as stale.
- **Receipt expiry.** Keep receipts for a bounded period, provisionally 24 hours. After expiry the original expected revision still prevents a duplicate append. Reread if the outcome is uncertain. Finishing and resuming also have retry protection.

### When updates stop

| State | What happens |
|---|---|
| Live | Accept live writes. With no inactivity timeout, stay live until explicitly finished. |
| Interrupted | Preserve the last accepted content and explain that updates stopped. Require explicit resumption before further live updates. Silence says nothing about whether an external deployment failed. |
| Finished | The author can include a last change in the same request that finishes the message. Reject later live writes, even with a current revision. Corrections remain possible. A new deployment gets a new message. |

The author can set an inactivity timeout appropriate to the work. An accepted live update renews it. A writer can also signal that it is still working without changing the document. The deadline survives a server restart. Expiry interrupts the message; it never invents a final result.

Finishing the document does not close its [questions](05-audience.md). A finished report can still collect feedback. Interruption suspends submissions but preserves compatible drafts. On resumption the author must explicitly confirm which questions are still valid before they accept answers again. This does not reopen a closed attempt or override loss of access.

### What a returning reader needs

Guarantee the latest state, not playback of every tick. Delivery may combine updates. If a reader misses changes, fetch the current message rather than guessing how to apply a partial change. After an event reset, boot again and reload current messages. The snapshot must carry the document, revision, live state, component occurrences and current questions and attempts. Private submissions are separate facts, not intermediate document states.

Moot assigns each identified component a persistent occurrence number. Moving it or updating a sibling preserves that number. Removal ends the occurrence, as does changing kind under the same identity. Anonymous components have no continuity guarantee.

For example, the reader leaves at revision 10 with a draft for `production`, occurrence 1. The author removes the form at 11 and adds `production` again at 12. The returning reader sees occurrence 2 and discards the old draft even without seeing 11. Restore local presentation only for the same occurrence. A draft also needs the same question and attempt.
