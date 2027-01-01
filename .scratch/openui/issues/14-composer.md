# How can people author and preview documents without slowing down chat?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 07, 12
```

- [How should writers update one live message?](07-live-writes.md)
- [Which native components earn a place in the catalogue?](12-catalogue.md)

## Question

What optional web workflow exposes the same inputs as scripts and agents while keeping typing, pasting and editing ordinary Markdown unchanged? Decide entry, preview without real submissions, error recovery, drafts and what to show when the message changes during editing. Include a phone and a keyboard-only author.

Apply [How do authors discover a compatible document format?](13-discovery.md) to the component reference and validation feedback. How does an author locate a nested error? What can a stale editor safely preview or change if it cannot understand every component or question?

## Answer

Someone who never uses structured messages should barely notice that they exist. Advanced authoring is an optional tool, not a mode of the message box.

Keep the [ordinary composer](../../../docs/design/ui.md#54-composer) unchanged. No new permanent control or automatic mode detection. Pasting even a valid document into ordinary chat pastes text. Preserve existing shortcuts, completions, attachments and phone behaviour.

### Entry and destination

Offer **Compose a document** in the conversation’s More menu and command palette, with an equivalent action for thread replies. Keep the channel, DM or thread destination visible. Do not add a separate application or shortcut.

Use the existing **Edit** action, including Up in an empty composer. Open the inline editor only when editing Markdown is lossless, including ordinary messages with files and file-only posts. A single passage with an identity or properties that text editing would lose needs the advanced editor. If the editor cannot understand the document, offer safe read-only inspection until a compatible editor is available.

Readers of a structured message can **View document**, copy the shared source or use it to start an independent draft. Exclude private answers, drafts, author-private references, credentials and server-only state. Reuse starts new identities and questions, not a continuation of the original. Require explicit resolution of attachment references; never transfer files silently.

### Source and preview

Use the same versioned JSON as HTTP, CLI and MCP. In a spacious desktop dialog, show a multiline monospace source editor beside the real renderer at the intended message width. On a phone, use a full-screen editor with Source and Preview views. Switching preserves the caret, scroll position and unfinished input. Start with native controls, not an IDE, visual builder or second language.

Offer an empty document, a copy of the current draft as one Markdown passage, a catalogue recipe or pasted JSON. Opening the editor never overwrites the ordinary draft. Confirm before replacing non-empty work with a recipe. Provide Format JSON, Copy document, a component reference, examples to copy or insert, live preview and navigable validation errors.

Label the preview as a simulation. Run disclosure, filtering, sorting, chart switching, field validation and confirmation locally. Simulate submission without contacting an integration or sending answers. Reset clears simulated values and local presentation. Preview cannot change a message, emit events or notify anyone.

Default to ordinary publication. **Live message** is an explicit posting option outside the document JSON, available even for a single Markdown passage. Explain interruption, completion and the optional inactivity deadline. A question can accept answers without the document being live.

### Validation

- **Local check.** After a short pause in typing, check JSON syntax, known structure, required properties and other constraints the browser can verify. Use the generated contract, not a separate reading of the rules. Never upload unfinished source because someone is typing.
- **Server check.** Run it on an explicit **Validate** and on every write. It decides on document rules, references, permissions and limits. A successful Validate is not required before sending.

While the source is invalid, keep the last valid preview with a persistent notice: “Preview is out of date. Fix the errors in Source to refresh it.” Without a valid version yet, show an empty preview with guidance. Never repair malformed JSON or send the previous valid document in place of the current source.

List problems with their line and a plain sentence. Selecting one moves the caret to the property, or to the nearest containing component when a required property is missing. Use the JSON Pointer paths from [How do authors discover a compatible document format?](13-discovery.md). Make the list reachable by keyboard and screen reader. Do not take focus while someone types, and drop results that belong to older source.

### Drafts and attachments

Keep one document draft per conversation or thread, apart from its ordinary draft, and one per message being edited. Store the exact source, even when invalid, with the format version, the live options and, for an edit, the original document revision. Use the existing browser storage, scoped by account and workspace.

Closing the editor keeps the draft. **Discard** removes it, and so does successful publication. Never reopen the editor because a draft exists. Offer **Resume document draft** where the editor is opened.

Use the existing upload controls outside the source. **Insert reference** adds an `attachment` component. Removing a reference does not delete the file; unreferenced files appear below the document. If a restored draft refers to an upload that has gone, mark the reference unresolved and let the author replace or remove it. Correcting the content of a published message and managing its attachments stay separate actions.

### Sending and correcting

| Action | What it does |
|---|---|
| Enter | New line |
| Tab | Next control, so the keyboard is never trapped |
| Send | Publish the document. The destination stands beside the button |
| Save | Correct an existing message |
| Escape or Back | Close the current layer and keep the draft |
| Discard | Give up the draft |

Disable Send and Save while there are known blocking errors or unfinished uploads.

**Someone else changed the message.** An author opens revision 14 and the integration publishes 15 before they save. Keep the source and say: “This message has changed. A newer version is available. Your changes have not been saved.” Offer View latest, Compare (the original, the current source and the latest), Start from latest after confirmation, and Copy my changes. Never merge, overwrite or retry with the newer revision automatically. Give ordinary inline editing the same protection without changing how it normally looks. Today `message.edit` takes no revision.

**Live messages.** Edit always means a [correction](../../../GLOSSARY.md). A separate **Manage live message** action offers the [live writes](07-live-writes.md) available to programs: publish an update, replace a component, append, signal that work continues, resume and finish. Preview the change first. Confirm Finish because it cannot be undone. An open editor is not a writer: it never renews an inactivity deadline.

### When something goes wrong

| Situation | What happens |
|---|---|
| The server rejects the document | Return to the source with diagnostics |
| The network fails, or the reply is lost | Keep the exact request and retry with the same nonce or live request identifier, so there is no second message |
| The author changes the content before sending again | A new request identity |
| A newer revision exists | Reconcile as above |
| The message was deleted | Say so. Let the author copy the source or start a new draft in the same conversation |
| The thread no longer takes replies | Keep the source. Do not post it elsewhere |
| Access to the conversation is lost | Clear its drafts, edits and pending sends |
| Sign-out or a change of account | Follow the existing rules for local data |

Extend the existing unsent-message handling to structured documents. Never turn a failed structured message into Markdown. A recovered document does not inherit question attempts, submissions or attachments from the deleted message.
