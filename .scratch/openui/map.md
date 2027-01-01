# Live, interactive messages in moot

Label: wayfinder:map

## Destination

An implementation-ready specification and phased plan for one message model, from ordinary Markdown to live, interactive documents. A developer or agent can discover, send and update a message and receive answers without installing anything in moot.

## Notes

- This is a plan, not a release commitment. Use `/wayfinder` with this file. Read [architecture](../../docs/architecture.md), [the contract](../../docs/design/contract.md), [UI](../../docs/design/ui.md) and [the vocabulary](../../GLOSSARY.md). Use grilling and domain-modeling for decisions, research for external facts, prototype for live design reviews.
- Keep ordinary text as easy to send as today. One message has one author and a stable place in a channel, DM or thread. Its document can mix Markdown with nested, native components. Preserve files, replies and reactions.
- Investigate Thesys OpenUI first, not as a foregone conclusion. Moot owns its contract. Serve deterministic programs and language models with a discoverable, versioned catalogue. Keep web, HTTP, CLI and MCP in step. Include optional advanced authoring and preview without complicating the ordinary composer.
- Integrations push self-contained content. Include replacement, targeted changes and streaming. Live progress is not a correction: no edit marker, unread bump, notification or scroll jump per tick. Test recovery when a writer disappears or a reader reconnects.
- Include buttons and forms. Distinguish shared content, individual submissions and local presentation. An agent without a public endpoint must be able to receive an answer through moot events. Consider polling, live connections and outgoing webhooks.
- Review throwaway prototypes with the human, among ordinary messages, on desktop and phone in both themes. Use native styling, semantic emphasis, keyboard navigation and accessible alternatives. Record the observed trade-offs, not just screenshots.
- Local tracker: scan [child issues](issues/) in number order. Take the first open, unassigned issue whose `Blocked by` entries are all resolved. Set `Status: claimed` and `Assignee:` first. Resolve under `## Answer` and link it below. One non-research decision per session.
- From [What limits keep documents safe and chat responsive?](issues/16-limits.md) on, ask the human only about real trade-offs. Settle the rest from earlier decisions and list it under “Settled without asking” in the ticket, for review.

## Decisions so far

- [What can moot reuse from Thesys OpenUI?](issues/01-openui.md): Local React rendering is possible, but the catalogue does not validate saved documents in Rust.
- [How do published protocols update a live message?](issues/02-update-precedents.md): Slack streams and A2UI replacements differ; neither settles retries and stale writes for moot.
- [What can an MCP client discover and receive without a callback?](issues/03-mcp.md): Tools can expose a catalogue and poll for answers; moot must keep the history.
- [What belongs to a message document?](issues/04-document.md): Every message has one replaceable component tree. Attachments belong to the message; drafts and submissions stay separate.
- [Who can act on a message and see each answer?](issues/05-audience.md): Eligible members answer privately to the author. Moot enforces submission rules; the author publishes results and the integration checks external permissions.
- [Where, if anywhere, should moot use OpenUI?](issues/06-technology.md): Rust validates one versioned JSON tree for scripts and models. Moot renders it directly, without OpenUI.
- [How should writers update one live message?](issues/07-live-writes.md): Writers stream through revision-checked, retry-safe operations. Readers recover the latest state, not every tick.
- [How does an answer reach the right integration?](issues/08-delivery.md): Private events point to submissions kept with the message. Authors can acknowledge receipt and report an outcome separately.
- [What should a live deployment feel like in a busy channel?](issues/09-deployment.md): Lead with the decision and a compact stage sequence. Let each reader expand the detailed stage list.
- [How should a working agent share progress and ask for help?](issues/10-agent.md): Keep findings and questions visible, with task details behind “Work and code”. Show Markdown directly when the writing is the answer.
- [Can an interactive report stay readable and keep drafts private?](issues/11-report.md): Lead with the summary and action. Expand to a chart or table. Open the private form separately and keep each reader’s filter and draft local.
- [Which native components earn a place in the catalogue?](issues/12-catalogue.md): Combine Markdown, attachments, groups, status, progress, steps, tables and questions. Charts are table views. Only questions collect answers.
- [How do authors discover a compatible document format?](issues/13-discovery.md): Advertise readable and writable formats. Offer catalogue details, examples and validation on demand. Known documents need no extra calls, and unsupported input is never silently downgraded.
- [How can people author and preview documents without slowing down chat?](issues/14-composer.md): The message box stays as it is. An optional JSON editor adds reference, simulated preview and separate drafts. Never merge or overwrite a newer version automatically.
- [What text represents a structured message outside the conversation?](issues/15-text.md): Moot derives one text from the shared document for search, notifications, copying and the CLI. Live updates never call anyone. Programs ask for the document when they need it.
- [What limits keep documents safe and chat responsive?](issues/16-limits.md): 64 KB a document and about one live write a second, the same on every server. Webhooks skip the updates in between, and tall messages fold.
- [What exactly can an author put in a versioned message document?](issues/19-document-schema.md): The exact JSON, with checked examples. A changed question is a new one unless the author calls it cosmetic. Totals are the same for every reader.
- [Which operations and events carry the message lifecycle?](issues/17-contract.md): Existing operations grow and ten are added. Plain edits keep working. Live runs stop delayed writes, and answers say whether they came by browser or token.
- [What must survive a restart or missed updates?](issues/18-recovery.md): Keep only the newest document. Events of structured messages refer to it, and everything about one change commits together.
- [What should moot build first, and how does each part ship?](issues/20-plan.md): After 1.0.0, in four releases: structured messages, live messages, questions, charts. Each must prove itself in use before the next.

## Not yet specified

Nothing. The way is clear. Next, the owner decides when to put [the four releases](issues/20-plan.md) in the queue.

## Out of scope

- Compatibility with pre-launch text-only editors. Keep ordinary Markdown easy to edit without losing richer content.
- Production implementation, dependency adoption and shipping integrations. Deployment, agent and report examples are design tests, not built-in products.
- Third-party executable components, arbitrary HTML, JavaScript or CSS, and fetching external data on render. Integrations supply data, not code.
- Dashboards outside messages, application tabs, a plugin runtime, a rich-text editor and a drag-and-drop UI builder.
