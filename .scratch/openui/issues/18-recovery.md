# What must survive a restart or missed updates?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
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

## Answer

This follows from earlier decisions, so all of it is settled without asking.

### What is stored

| Where | What |
|---|---|
| The message's row | `text`, as now; the document as JSON or null; revision; words for search when they differ from the text; live state, run and deadline; the last occurrence number |
| Component keys | the keys now in the document, each with its kind and occurrence |
| Questions | id, key, terms, attempt, whether it is open and why not, the private reference |
| Submissions | question, attempt, respondent, revision, present values, how it came in, request id, acknowledgements and outcomes |
| Receipts | request id, a hash of the input and the revision it made |

Only the newest document is kept. Occurrence numbers come from one counter per message, so a removed key leaves nothing behind and can never get its old number back.

### What commits together

- **A live write:** document, text, search words, keys, questions, state, receipt and event.
- **An answer:** submission, its private events, and for a once-only question its closing with the event for the channel.
- **A deletion:** document, text, search words, keys, questions, submissions and receipts go, and the earlier events give only what is left of the message.

Nothing is visible to anyone before its commit.

### Events without copies of the document

Today an event stores the whole message, and an edit rewrites that message in all its earlier events. With 64 KB documents every tick would write several copies.

For a structured or live message, store only its id in the event, with what kind of change it was. Fill in the message as it is now when the event is sent, as JSON from the row. The reader gets what the rewriting gives today: the present message in every earlier event. So nothing old can linger after a correction or deletion. Ordinary messages keep the stored payload.

Keep only the newest `live` event of a message:

1. **Insert the new event before removing the old one.** `seq` is the highest stored number plus one. Removing first could hand out the same number again, and readers would skip the update.
2. **Keep the start of the replay window as a value of its own.** It is now the lowest stored `seq`. Removing a live event there would move it and send readers a needless `reset`, and mark webhooks as having missed something.

Gaps in `seq` are normal for readers today.

### Five cases

| Case | What happens |
|---|---|
| **Upgrade** | New columns are empty, and no message is rewritten. An empty document means that the text is its one passage. Revisions start at 1. Events from before stay as they are, so no reader needs a reset |
| **Restart after a commit, before the reply** | The writer repeats the request. The receipt answers with the revision it made. No second append, no second event |
| **The deadline passes while moot is down** | Time goes on, but a writer could not renew. So after a start, a live message has at least 60 seconds before it is interrupted. Then the interruption is recorded with its event |
| **A reader returns after a reset** | It boots and loads the messages again. Document, occurrences, live state, questions and attempts come with them. It keeps a draft only for the same occurrence, question and attempt. Its own answers come from `question.list_answers` |
| **A backup is put back** | The message, its run and its questions are as they were then. A writer with newer numbers gets a `conflict` and reads again |

### How long things stay

| What | Until |
|---|---|
| Document, questions, submissions | the message is deleted |
| Receipts | 24 hours, or the last 1 000 of the message. The request id of a submission stays as long as the submission |
| Questions that were replaced or removed | as long as they have submissions, else at once |
| Events | 30 days, as now |

### In the browser

Keep document drafts, edits with their original revision, unsent messages and unfinished answers in the existing storage for each account and workspace. Documents of others are not stored there.

- **Event reset:** everything stays and is checked against the loaded messages.
- **An app update that no longer writes the draft's format:** the draft stays and can be read and copied. It cannot be sent, and says why.
- **Access lost while the browser was closed:** at the next start, before showing anything, remove what belongs to a workspace or conversation that is no longer in the boot answer. For a public channel one left, keep ordinary drafts as now, but remove unfinished answers.

### SQLite and Postgres

Both store the same: JSON as text, written and read by the same Rust types, never queried inside. Every case above runs in the existing tests against both.

- **Search.** The index follows the search words where there are any, else the text. That index is rebuilt once at the upgrade, which takes time in a large workspace. Measure it and say it in the release notes.
- **Cost of a tick** at the limit: one row of about 130 KB with document and text, its index entries, and one small event. Measure it with ten live messages at once, on both, by [the limits](16-limits.md). SQLite's `secure_delete` and the log of writes add to it.
- **If indexing is too slow,** the first thing to try is a slower pace for live messages, not a delay in removing old words.

### On Cloudflare

Since this work began, `main` gained a second host: one SQLite Durable Object for each workspace, in M5.9 (ADR 0015 there, not yet on this branch). One release serves both hosts, so all of the above must hold on it too. This is from reading the decisions, not from a test.

- A deadline is a stored job for the object's one alarm, beside its clean-up and deliveries. An object that wakes up was not down, so the 60 seconds after a start do not apply there.
- Nothing above relies on memory between two requests. Receipts, runs and the start of the replay window are stored.
- Every tick is a request and several written rows in the owner's own Cloudflare account. Measure what an hour of one live message costs, and put it in the hosting guide before live messages ship.
