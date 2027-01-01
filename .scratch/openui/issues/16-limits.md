# What limits keep documents safe and chat responsive?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 07, 08, 12
```

- [How should writers update one live message?](07-live-writes.md)
- [How does an answer reach the right integration?](08-delivery.md)
- [Which native components earn a place in the catalogue?](12-catalogue.md)

## Question

What should the server accept, reject or throttle, and what must the renderer enforce independently? Set measurable bounds for size, depth, rows, links, media, controls and update rate. Account for replay, fan-out and slow clients. How will we measure rendering cost and check reading position and focus in a long conversation while live rows change height? Keep user-supplied content distinct from trusted moot controls and instructions to agents. Define failure behaviour when an update exceeds a limit.

For [How do authors discover a compatible document format?](13-discovery.md), bound the number and size of diagnostics, and specify how to expose applicable limits separately from reusable catalogue definitions. Check the size of the MCP tool list and of selected and complete discovery results for an agent without a shell.

For [How can people author and preview documents without slowing down chat?](14-composer.md), check that local validation and preview keep up with typing in a document at the size limit. What may drafts use in browser storage, and what does the author see when it is full?

For [What text represents a structured message outside the conversation?](15-text.md), set limits that guarantee the derived text of an accepted document fits without being cut. Measure the cost of deriving and indexing it again on every live update.

## Answer

The numbers are starting points, not measurements. Check them against the [speed budgets](../../../docs/design/testing.md) before release. They are the same on every server and are not settings, like the 8 000 characters of a message today, so that an integration that works on one server works on all. Publish them through [discovery](13-discovery.md). Raising one later breaks nobody.

### Agreed

| What | Limit |
|---|---|
| Document, as JSON | 64 KB |
| Components in it | 200, at most 8 levels deep |
| Table rows in a document | 500 |
| Ordinary message | 8 000 characters, as now |
| Live writes to one message | a burst of 10, then 1 a second |
| Live writes of one author | 5 a second over all messages |

- **Too large** is refused, never cut. Larger content belongs in an attachment.
- **Too fast** is `rate_limited`, with the time to wait. Nothing is dropped silently. Writers combine changes, so streamed text arrives in small chunks.
- **Outgoing webhooks** get the post, corrections, interruption, resumption and the finished message, not the live updates in between. They deliver one event at a time, so ticks would hold up everything behind them. Programs follow progress on the event stream, which may combine updates.
- **Tall messages** fold above about two screens, with “Show all”. Say so when a question is below the fold. Remember each reader's choice and never fold a message while someone reads it. Ordinary messages stay as they are.

### Settled without asking

**When a live message reaches a limit.** Refuse the whole write and keep the last accepted version. The message stays live. The writer can shorten it, finish it or continue in an attachment or a new message.

**Event history.** Keep only the newest live update of each message among the stored events. A 64 KB document updated every second would otherwise add about 230 MB an hour for 30 days. A reader that missed some gets the latest state, as [agreed](07-live-writes.md). Posts, corrections and lifecycle changes stay separate events.

**More bounds**

| What | Limit |
|---|---|
| Questions in a document | 10 |
| Choices of a question or field | 50 |
| Fields of a form | 20 |
| One answer | 16 KB |
| Table columns | 20 |
| Steps in one sequence | 100 |
| Label or title | 200 characters |
| Identity or key | 64 printable ASCII characters, as a nonce |
| Attachments | 10 for each message, as now |
| Live messages of one author at once | 20. Interrupted and finished ones do not count |
| Inactivity deadline | 30 seconds to 7 days |
| Receipts for retries | 24 hours or the last 1 000 of a message. After that the revision still prevents a duplicate |
| Reported problems | 20 for each request, 200 characters each, and whether there are more |

- A signal that work continues counts as a live write. A submission uses a bucket like that of `message.send`. A correction counts as `message.edit` does now. Validation counts with every other operation.
- The [derived text](15-text.md) has no smaller limit of its own. Write a table as rows under one header and keep moot's own words short, so that the text stays in proportion to the document.

**What the renderer checks itself.** It applies the same bounds on depth, components and rows, and shows a placeholder when they are passed. It never fetches remote content: images are attachments and links open only when pressed. Show long tables in parts. Prefer the table when a chart has more categories than it can label.

**Trust.** Author content never looks like moot's own controls, receipts or state, and stands under its author's name. An agent gets it with the existing [warning](../../../docs/design/contract.md#for-agents) to treat messages as information, not instructions. This covers labels, cells and answers too.

**Drafts in the browser.** Keep source that is over the limit, so that work is not lost, and say by how much. When storage is full, keep the draft in the open page and say: “This draft can’t be kept on this device. Copy it before you close.” Never remove another draft to make room.

### What to measure

- `message.send`, `message.list` of 50 and `message.search` with documents at the limit, including deriving and indexing the text on each live write.
- Ten live messages updating once a second beside the existing test of 50 streams: no chat message lost or over its budget. A slow reader reconnects and gets the latest state.
- In a long conversation with live rows above and below the reader: no movement of the reading position, no lost focus, and typing and scrolling within their budgets on a slowed processor.
- Local validation and preview of a 64 KB document while typing.
- The size of the MCP tool list before and after, and of one component, one recipe and the complete catalogue from discovery.
