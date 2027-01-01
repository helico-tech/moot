# What text represents a structured message outside the conversation?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 04, 05
```

- [What belongs to a message document?](04-document.md)
- [Who can act on a message and see each answer?](05-audience.md)

## Question

Which content supplies search terms, mentions, thread summaries, notifications, copy and plain CLI output? Compare author-supplied and derived text. Trace a live status change and a correction containing a new mention. What stays searchable without notifying again, disclosing a private answer or misrepresenting an action?

For [How do authors discover a compatible document format?](13-discovery.md), specify the safe text an older reader can show without interpreting an unknown format. Where does it come from and how does it stay current without making an unsupported question look actionable?

## Answer

### One derived text

Moot derives the text from the document. There is no author-supplied fallback: it could go stale, contradict the document or tell agents something that people in the conversation never see. Authors influence it by putting the important part first.

Keep `text` on every message. For an ordinary post it is the exact Markdown, as now. For a structured message it is the derived text, saved in the same transaction as each document revision. It is read-only there: refuse a plain text edit that would discard structure.

Include everything shared, in reading order, and nothing private or local:

| Component | What it adds |
|---|---|
| Markdown | Its source |
| Attachment | Caption and description |
| Group | Title, description and contents, also when collapsed |
| Status, progress, steps | Labels, states in words, values and evidence |
| Table | Title, column names and all rows, whatever a reader filters |
| Question | The question, its choices and field labels |

Leave out identities, keys, submissions, receipts, drafts and eligibility. Collapsed means less prominent, not hidden.

### Mentions

Only Markdown passages can mention people, by the [existing rules](../../../docs/design/contract.md#who-a-message-is-for). `@mia` in a cell, label or choice is plain text. Being eligible to answer a question does not notify anyone.

| Change that adds `@mia` | Highlighted | Unread count | Push |
|---|---|---|---|
| New message | Yes | Yes | By her settings |
| Correction | Yes | Yes, if she has not read past it | No |
| Live update | Yes | No | No |

A live update neither adds nor removes anyone the message is for. A program that needs Mia halfway through posts a reply that mentions her. An agent that streams its answer and names her only at the end does not reach her: say so in the documentation and the agent recipe.

### Search

Index the latest shared content only. Find text in collapsed groups and table cells, and expand the group for that reader when they open the result. Replaced text is no longer found. Do not index words moot adds for readability, such as “Choices:”, or a search for “choices” would return every poll. File names stay out, as now; captions and descriptions are in.

### Full text and preview

The full text is readable Markdown. For a deployment it could be:

```text
Release 2.8.4 is ready for production. @mia, please check the notes.

Status: Waiting for approval
Steps: 2 of 3 done
- Build: succeeded
- Test: succeeded, 412 tests passed
- Deploy: waiting

Question: Deploy 2.8.4 to production?
Choices: Deploy, Cancel
```

Never cut it silently. The limits on a document must guarantee that its text fits.

Make the preview from the full text by the [push rules](../../../docs/design/contract.md#who-is-notified): one line, no Markdown signs, at most 140 characters. Use it in push notifications and the message line of the phone's action sheet. Search results keep showing the part around the found word.

**Questions.** Give the question and its choices, never whether it can be answered and never “Reply with Deploy”. A question can close, or a writer go silent, without the document changing. Writing “Deploy” in the thread is an ordinary reply, not an answer.

**Moot's own facts.** Where the live state is known, show it beside the text, as the CLI does with `(edited)`: `(live)`, `(updates stopped 14:20)`, `(question closed)`. Keep these out of the text, so that an author's claim is not mistaken for moot's. A search result can still say “Deploy: running” a month after its writer disappeared.

### In each place

| Place | What it gets |
|---|---|
| Push notification | The usual title, with the preview as its body. Pressing it opens the message. No answer buttons: a notification cannot reliably show the full question, its context and a confirmation. A waiting push uses the message as it is when sent |
| Copy text | The whole shared text, whatever the reader filters. Never a draft or receipt. Ordinary messages copy their exact Markdown. Selecting by hand copies the selection; View document copies the JSON |
| CLI, for people | Text, with moot's facts beside it |
| HTTP, MCP and `--json` | Text and a marker that a document exists. The document on request, so that reading a channel stays cheap for an agent |
| Web app | Always asks for the document |
| Outgoing webhooks | Text and the marker, for public channels only, as now |

**A reader that does not know the format** shows the text under “This message needs a newer version of moot. This is its text. Reload to see all of it.” Attachments, replies and reactions keep working. Offer no answer controls and no Edit. When only one component is unknown, render the rest with a [placeholder](13-discovery.md) in its place.

### Correction and deletion

Replace or remove the text, preview and search index in the same transaction as the content they came from. After a correction only the new text remains; after a deletion, none, and a waiting push is not sent. Moot cannot recall a push, webhook or copy that has left. Say so in the documentation.
