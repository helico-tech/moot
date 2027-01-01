# How does an answer reach the right integration?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 03, 05
```

- [What can an MCP client discover and receive without a callback?](03-mcp.md)
- [Who can act on a message and see each answer?](05-audience.md)

## Question

An agent asks a question, disconnects, and returns after someone answers. How does it correlate and acknowledge the right submission through polling, a live connection or an outgoing webhook? How does moot keep answers private to the respondent and author, and how do two integrations acting as the same author tell their answers apart? Decide payload visibility, retention, retries and what the respondent sees when delivery or the external action fails. Trace duplicate clicks, revisions, withdrawals, a late answer from a previous attempt, loss of access and deletion before replay.

## Answer

Keep submissions independently of the event stream. A private event tells the recipient what changed. A query returns the current answer. Reading it does not acknowledge receipt, and receipt does not mean an external action succeeded.

### An agent returns the next morning

1. The agent posts a question and saves the message, question and attempt ids. It can stop without opening a connection or registering a callback.
2. Mia answers. Moot commits the submission and its private event together, even if the agent is offline. For a once-only question, the same transaction closes the attempt.
3. On return the agent can query submissions directly, even without an event cursor. The author can list across messages or filter by message, question, attempt, author reference or unacknowledged status. Offer the same query through web, HTTP, CLI and MCP.
4. To follow changes, the agent can poll `event.list` or listen on the existing WebSocket. Save the starting `seq` before querying so an answer arriving during the query cannot fall through a gap. Process pages and save the returned `seq`, including on empty pages. After a reset, boot first and query again. An empty reset page does not mean nobody answered. [MCP does not wake a stopped agent](03-mcp.md).

Creation, revision and withdrawal each produce a distinct private event. Include the message, question, attempt and submission ids and the submission revision, not the answer values. Notify the author and respondent privately of relevant changes. Never send these events to the channel or existing outgoing webhooks. No separate callback service.

Apply the [audience rules](05-audience.md) on retrieval and replay. A user id alone does not establish continued access. In particular, today's event targeting with both channel and user means **either**, not both. Channel membership alone must not reveal a private event, nor may a former recipient replay it after losing access.

### Two programs using Deploy Bot

An author can attach a short, optional reference such as `production:deployment:482` to a question. Only the author can read it with the submissions. Keep it out of the shared document and respondent views. It identifies work, not permission. Never put credentials in it.

Programs acting as Deploy Bot share access and acknowledgements. Each can keep its own event cursor and select work by ids or reference. Use separate bot identities when answers must be isolated. No program registration or token-specific inbox.

### Retries and changes of mind

- **Double-click or lost reply.** Give each intentional submission a unique request id. Disable Submit while waiting. Keep the draft until acceptance is confirmed. Retry with the same id to recover the original submission, not create another. A deliberate repeat uses a new id and, if allowed, creates a new submission even for identical text.
- **Competing answers.** The first accepted answer wins a once-only attempt. Reject a late answer from an earlier attempt, even if the same controls are visible again.
- **Changed vote.** Tuesday, then Thursday, then withdrawal are three revisions of one submission. Check the expected submission revision, not the document revision. A stale change conflicts. A returning agent can tell Mia withdrew, but cannot retrieve her old choices.
- **Acknowledgement.** The author may explicitly acknowledge a particular submission revision. Repeating that acknowledgement is harmless. It does not cover a later revision or withdrawal. Reading, advancing a cursor and acknowledging are separate actions.
- **Crash after acting.** If Deploy Bot starts work and crashes before acknowledging, it can retrieve the submission again. Use the submission id and revision to recognise work already handled. Workers coordinate external actions themselves. Moot promises retrieval while retained and accessible, not exclusive processing or exactly-once execution.

### What Mia sees

| What is known | Private feedback |
|---|---|
| Moot refused the answer | Not submitted. Explain why. |
| The connection broke before confirmation | Offer to retry the same request. Do not claim it failed. |
| Moot stored it | Submitted to Deploy Bot |
| Deploy Bot acknowledged this revision | Received by Deploy Bot |
| The recipient became unavailable | Recipient unavailable |

No acknowledgement is required. Silence alone is not delivery failure and never triggers automatic resubmission. The author can report a private outcome for a specific revision: **Accepted**, **Declined** or **Failed**, with a short explanation. Only the author and respondent see it. Attribute it to the author: “Declined by Deploy Bot: You don't have production access.” This does not reopen the question. External job progress belongs in the message document.

### What remains

Keep each submission for the life of its message, independently of event retention. Preserve the respondent, original question terms and attempt, timestamps, current revision and any acknowledgements and outcomes tied to their revisions. Keep only the current answer values. Withdrawal removes those values but preserves the fact of withdrawal.

Closing a question or removing its controls does not erase submissions. Losing access prevents retrieval even by id. Deleting the message deletes its submissions and prevents replay, including when a thread placeholder remains. Moot cannot recall copies already delivered.
