# Updating a live message

Read on 30 December 2026. Slack edits a stored message or streams a new one. A2UI updates a renderer's
surface, not a chat record. These notes cover Slack's Web API and the [current A2UI protocol, 1.0][versions],
not guarantees an SDK or a particular transport might add.

## A progress tick: from checking to done

- **Slack edit.** The author calls [chat.update](https://docs.slack.dev/reference/methods/chat.update/#usage-info)
  with `channel`, the original `ts` and the new `text` or complete `blocks` array. To change one row,
  send the other rows too. Omit `blocks` and the old blocks stay **unless** `text` is supplied; `blocks: []`
  clears them. Omitted attachments stay. This is not a wholesale replacement of every field.
  [Section blocks](https://docs.slack.dev/reference/block-kit/blocks/section-block/#fields) should get fresh
  `block_id`s on edit. On [message_changed](https://docs.slack.dev/reference/events/message/message_changed/#usage-info),
  clients replace the cached message matching the channel and **nested** `message.ts`, not the event's `ts`.
- **Slack stream.** [Start](https://docs.slack.dev/reference/methods/chat.startStream/#chunks) with a
  `task_update` chunk (`id: check`, `title: Check`, `status: in_progress`). [Append](https://docs.slack.dev/ai/developing-agents/#streaming)
  another with the same task ID and title and `status: complete`. Use the returned `channel` and stream `ts`,
  not the parent's `thread_ts`. Slack [counts distinct task IDs and allows replacement by `block_id`](https://docs.slack.dev/reference/methods/chat.startStream/#limits)
  in streamed blocks. It does not specify a general field merge for omitted task details.
  [Ordinary edits fail during streaming](https://docs.slack.dev/reference/methods/chat.update/#errors) (`streaming_state_conflict`).
- **A2UI.** [Create][create] surface `job` with a `Text` component bound to `{"@path":"/status"}`.
  Send `{"version":"1.0","updateDataModel":{"surfaceId":"job","path":"/status","value":"Done"}}`.
  The [path][model] is a JSON Pointer: create or replace that value; `null` removes the key. Omitting the path
  or using `/` replaces the whole model, not the component tree. To change layout, [updateComponents][components]
  adds or replaces the listed IDs on that surface. Each [definition is replaced in full][full], not patched.

## An interrupted answer: “The ” then “result”

**Slack.** With [ordinary edits](https://docs.slack.dev/reference/methods/chat.update/#arguments), send `The `,
then the full `The result`. There is no separate finish call. With a stream, only the starting app may append
or stop. [Keep one mode throughout](https://docs.slack.dev/reference/methods/chat.startStream/#behavior):
`markdown_text`, or `chunks` for mixing Markdown with tasks. [Append](https://docs.slack.dev/reference/methods/chat.appendStream/#arguments)
just `result`. Normally [stop](https://docs.slack.dev/reference/methods/chat.stopStream/#usage-info) finalises the message,
optionally with last chunks and trailing blocks. If the writer disappears, Slack saves what arrived and marks
pending and in-progress tasks `error` [ten minutes after start](https://docs.slack.dev/reference/methods/chat.startStream/#timeout),
not ten minutes after the last append.
Later append or stop calls return `message_not_in_streaming_state`. A new stream is a new message.
A [user stop](https://docs.slack.dev/ai/agent-sessions/#stopping) instead names stopped streams in `agent_session_stopped`;
the app must stop work and change the session status.

**Lost reply.** [Append errors](https://docs.slack.dev/reference/methods/chat.appendStream/#errors) distinguish
`stopped_by_user` (no more appends) and rate limiting (follow `Retry-After`). Even `internal_error` can mean
partial success. The cited Slack methods document no ordering across concurrent calls, expected revision,
append offset or retry key. An older edit need not be rejected; retrying `result` could duplicate it.
[Reading the thread](https://docs.slack.dev/reference/methods/conversations.replies/#usage-info) retrieves messages,
not receipts for individual chunks.

**A2UI.** For a bound `/answer`, send `The ` then `The result`. Sending only `result` replaces the prefix.
The [transport must deliver framed messages in generation order][order]; the [renderer dispatches in arrival order][dispatch].
The [transport signals turn end][turn]. [Deleting][delete] removes the surface and data, not just the loading state.
A duplicate create on an active ID or update to an unknown surface is an [integrity error][error]; deleting an absent
surface is a no-op, and the ID may be reused. The [update envelopes][schema] have no text append, write revision
(`version` is the protocol), or deduplication key. Retrying `The ` after `The result` would overwrite the newer
value. If delivery stops after `The `, the core protocol specifies no timeout, automatic final
answer, rollback or resume cursor. [sendDataModel][sync] can return current data with the next outgoing message
to the creating agent; it does not replay missed updates.

[versions]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/versions.json#L3-L8
[create]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/docs/a2ui_protocol.md#L178-L223
[components]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/docs/a2ui_protocol.md#L225-L260
[full]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/docs/a2ui_protocol.md#L1715
[model]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/docs/a2ui_protocol.md#L1042-L1056
[order]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/docs/a2ui_protocol.md#L85-L98
[dispatch]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/docs/a2ui_protocol.md#L318-L324
[turn]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/docs/a2ui_protocol.md#L22-L35
[delete]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/docs/a2ui_protocol.md#L285-L292
[error]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/docs/a2ui_protocol.md#L1576-L1585
[schema]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/json/agent_to_renderer.json#L92-L145
[sync]: https://github.com/a2ui-project/a2ui/blob/93730e57acf2d653f9b572da1d2ed094840c03d7/specification/v1_0/docs/a2ui_protocol.md#L1101-L1108
