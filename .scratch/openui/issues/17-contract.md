# Which operations and events carry the message lifecycle?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 07, 08, 13, 14, 15, 16, 19
```

- [How should writers update one live message?](07-live-writes.md)
- [How does an answer reach the right integration?](08-delivery.md)
- [How do authors discover a compatible document format?](13-discovery.md)
- [How can people author and preview documents without slowing down chat?](14-composer.md)
- [What text represents a structured message outside the conversation?](15-text.md)
- [What limits keep documents safe and chat responsive?](16-limits.md)
- [What exactly can an author put in a versioned message document?](19-document-schema.md)

## Question

Which existing operations and events can grow compatibly and which need new rows? Set inputs, outputs, errors, repeat behaviour, rights, author and channel checks and event audiences. Walk the same send, update, read, submit and delete examples through web, HTTP, CLI and MCP. Decide what existing incoming and outgoing webhooks support and what remains unchanged. How does a caller explicitly confirm a consequential choice on each surface, and how is a stale confirmation rejected without blocking an answer after an unrelated progress update?

Specify the `server.info` capability fields, the discovery and validation queries, and the shared error extension. Distinguish invalid author input, unsupported formats or kinds and unavailable operations. How can an author validate references to existing files or messages without gaining access to anyone else’s data? Show how the compact MCP input description preserves full server validation and CLI support.

When a format becomes read-only for new documents, what happens to an active live writer, corrections, outstanding retries and open questions? Check compatibility against the existing API promises.

Trace a delayed write from before an interruption arriving after resume with unchanged content. How do lifecycle transitions guard against stale requests, including after receipts expire? Specify how a signal that the writer is still working differs from a document change.

For the [native JSON document](06-technology.md), specify how the generated CLI accepts nested objects without changing ordinary text arguments. Today [the argument generator](../../../crates/moot/src/args.rs) skips objects and arrays of objects. Check a nested example against the generated CLI, MCP schema and web types.

For [How can people author and preview documents without slowing down chat?](14-composer.md), specify how an ordinary text edit carries the revision it started from, and what the conflict returns so that the author can compare. What happens to a caller that sends no revision? Show how a reader gets the shared source for View document without private or server-only facts.

For [What text represents a structured message outside the conversation?](15-text.md), name the marker that a document exists and the way to ask for the document. Say what events and outgoing webhooks carry on a live update. Keep the names and counts of a message unchanged by a live update, although a correction works them out again: what happens to a name that a live update added?

Add the buckets and bounds from [What limits keep documents safe and chat responsive?](16-limits.md) to the operation rows, and say how a follower tells combined live updates from a missed event.

For [What exactly can an author put in a versioned message document?](19-document-schema.md), specify how a write says that a question was only reworded, and how an author opens a new question that started closed.

## Answer

Names follow [the contract](../../../docs/design/contract.md#names). They can still change when the rows are written, but the behaviour should not.

### Agreed

- **Editing without a revision** keeps working for an ordinary message: the last edit wins, as now. The web app always sends the revision, and moot checks it when it is there. A structured or live message requires it.
- **How an answer came in** stands with it: `browser` for a session, `token` for anything else. The author decides what to accept. Respondents are told before they answer. It does not prove that a person clicked, because an agent can drive a browser. Asking a person to say yes in the browser is left out of the first version.
- **Incoming webhooks** can post a structured message, without questions and not live. `{"text": "…"}` works as before.

### Settled without asking

#### What grows

| Operation | New input | New output |
|---|---|---|
| `server.info` | | `documents`: readable and writable versions, the preferred one, catalogue revision, whether live messages and questions are there |
| `message.send` | `document` in place of `text`; `live` with an optional `deadline_seconds`; `references`, private, by question key | as below |
| `message.edit` | `document` in place of `text`; `revision`; `reworded`, the keys of questions whose change is cosmetic; `references` | as below |
| `message.list`, `message.show`, `message.search`, `event.list`, the stream | `include_documents`, false by default | `document` and its occurrences |

Every `Message` gets `revision` and `has_document`. Where they apply it gets `live` (`state`: `live`, `interrupted` or `finished`; `run`; `deadline_at`; `changed_at`) and `questions` (`id`, `key`, `attempt`, `is_open`, and why not). All are optional in the document of the API, because stored events from before lack them. An ordinary post sent as live has one passage with the key `text`.

#### What is new

| Operation | Who, in an open channel they are in | Right | Second call |
|---|---|---|---|
| `message.describe_document` | member | `read` | query |
| `message.validate_document` | member | `read` | query |
| `message.update` | author | `write` | `same`, by `request_id` |
| `message.resume` | author | `write` | `same`, by `request_id` |
| `question.answer` | who [may answer](05-audience.md) | `write` | `same`, by `request_id` |
| `question.withdraw` | respondent, when allowed | `write` | `same` |
| `question.list_answers` | author: all; anyone else: their own | `read` | query |
| `question.acknowledge` | author | `write` | `same` |
| `question.open`, `question.close` | author | `write` | `same` |

Each gets its row, its place in the web app and a line in the access test, as for any operation.

- **`message.update`** takes `message_id`, `run`, `revision`, `request_id`, `changes`, `reworded` and `finish`. A change is `replace_document`, `replace_component`, `append_text` or `append_items`. Without changes and without `finish` it only says that work continues: it renews the deadline and needs no `revision`.
- **`question.answer`** takes `question_id`, `attempt`, `request_id`, and `choice` or `values`. To revise, add `submission_id` and `submission_revision`.
- **`question.acknowledge`** takes `submission_id`, `submission_revision` and optionally `outcome` (`accepted`, `declined`, `failed`) with a note of at most 300 characters.
- **`question.open`** takes `question_id` and the `attempt` it knows, and starts the next one. It also opens a changed question that started closed.
- **`message.validate_document`** gives the problems and the derived text. With `message_id` it checks as that message's author would write it.

#### One life, four ways

| Step | HTTP and MCP | CLI | Web app |
|---|---|---|---|
| Send | `message.send` with `document`, `live` | `moot message send deploys --document @deployment.json --live` | Compose a document |
| Update | `message.update` with `append_text` | `moot message update 42 --changes @changes.json …` | Manage live message |
| Read | `message.show` with `include_documents` | `moot message show 42` prints text and moot's facts; `--json --include-documents` the tree | the message |
| Answer | `question.answer` | `moot question answer 9 --choice deploy …` | the button |
| Delete | `message.delete`, `sure` | `moot message delete 42 --sure` | More, Delete |

The CLI takes an object or a list of objects as JSON in a flag, from a file with `@file` and from standard input with `@-`. Flags that take text do not change, also when the text starts with `@`. In MCP, `document` is an object with `version` and `components`, whose description points to `message_describe_document`. The server checks it in full everywhere. OpenAPI and the web types have the whole schema.

#### Consequential choices

A choice with `confirm` needs `sure`. Without it nothing happens, and the answer uses the form of [asking first](../../../docs/design/contract.md#asking-first): moot's sentence, with the question, choice and consequence as quoted lines. The `input` to send again names the question and attempt. New terms are a new question with another id, so a stale yes is refused with `conflict`. Progress elsewhere changes neither, so the answer goes through.

#### Delayed and repeated requests

Each resumption starts a new **live run**, a number that `message.update` and `message.resume` must name.

1. A writer sends an append in run 1 at revision 8. It is delayed.
2. The deadline passes. The author resumes, which starts run 2. The document is still at revision 8.
3. The delayed append arrives. Its revision matches, its run does not: `conflict`.

Look for a receipt first, then check the run, then the revision. A delayed sign of work from run 1 cannot renew run 2 either. Once its receipt has expired, a repeated finish or resume is a `conflict` that shows the present state, never a second action.

`message.resume` names the questions that are still valid. The others stay closed. An update to an interrupted message is a `conflict` that says to resume. When the author leaves the channel or is deactivated, the message is interrupted. An archived channel accepts no live writes.

#### Events

| Event | When | Who gets it |
|---|---|---|
| `message.created`, `message.deleted` | as now | as now |
| `message.updated`, with `change`: `correction`, `live`, `lifecycle` or `question` | content, state, or a question opening or closing. Never who answered or what | as now. Outgoing webhooks skip `live` |
| `submission.changed`, with ids, revision and what happened, without values | an answer, revision, withdrawal, acknowledgement or outcome | its author and its respondent, one event each |

Both are checked for access to the message again when `submission.changed` is sent or replayed. Do not set a channel on it, because a channel and a user on one event mean either.

A `revision` that jumps means that updates were combined. Nothing was missed that the newest state does not show. Only `reset` means starting over. Documents are in an event when the reader asked for them; outgoing webhooks get text and `has_document`.

**Mentions.** A name that a live update adds is highlighted, so it is in `named_user_ids` but not in `for_user_ids`. A correction adds or removes only the names that it changes itself. So fixing a typo does not suddenly count a name that a live update had added.

#### Errors

Keep the error codes of today. An `invalid` document adds `problems`, a list of `path`, `reason` and `message`, and `field` is `document` or `changes`. `unknown_version` also gives the writable versions. `no_operation` means that the server has no documents at all. A `conflict` over a revision gives the present `revision` and `run`; the caller reads the message to compare.

Validation answers the same `unknown_reference` for a file that does not exist and for one that is somebody else's. Only the caller's own unsent uploads and the files of a message they wrote count.

**View document** is `message.show` with `include_documents`. What it gives is shared by design: respondent ids are in it, `references` and submissions are not.

#### Webhooks

An incoming webhook takes `document` beside or in place of `text`. When both are there and the server knows documents, the document counts. An older server posts the text, so sending both is the author's own fallback. An invalid document is refused; its text is not posted instead.

#### When a format is retired

It stops for new messages only. A live message in it can still be updated, resumed, corrected and finished in the same format. Retries and open questions work as before. Replacing its document may also use a newer format.

#### Against the promises of the API

Everything above adds to it, with two exceptions for structured and live messages, which did not exist before: the revision is required, and `text` cannot replace a document. Scripts that send and edit text see no difference.
