# What should moot build first, and how does each part ship?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 16, 17, 18, 19
```

- [What limits keep documents safe and chat responsive?](16-limits.md)
- [Which operations and events carry the message lifecycle?](17-contract.md)
- [What must survive a restart or missed updates?](18-recovery.md)
- [What exactly can an author put in a versioned message document?](19-document-schema.md)

## Question

Divide the work into milestones that each leave something useful and can be released alone. Where do they stand in the [queue](../../../work/queue.md) relative to 1.0.0? For each give its stories, acceptance checks, documentation and what a server of the version before does with it. Which ADRs are needed, and what has to change in [the vision](../../../docs/vision.md) and the design pages?

## Answer

### Agreed

- **After 1.0.0.** From then on moot only adds to its API, and this design only adds, so waiting costs nothing technically.
- **Four releases, in this order.** Live messages come before questions, because an interrupted message suspends its questions. So questions are built once, with their final behaviour.
- **The JSON editor is in the first release,** in a simple form, because [everything is in the web app, the CLI and MCP](../../../docs/adr/0008-one-table.md).
- **Each release proves itself** for about a week with a real integration in the owner's workspace. If it is not used, stop or change the plan before building the next one.

The versions below are provisional. Nothing here is in the [queue](../../../work/queue.md) yet: that, the epics and the start are the owner's decision.

### Settled without asking

#### Release 1: structured messages (1.1.0)

Someone can post status, steps, progress, groups, attachments and tables from a script, an agent, a webhook or the web app.

| Story | What it leaves |
|---|---|
| The format | Rust types for all kinds but `question`, without `views`; checks, problems and reasons; the [examples](../examples/) as tests, without what comes later |
| Storage | Document, revision, search words; events that refer to a message; the migration on both databases |
| Send, edit, read | `message.send` and `message.edit` with documents, a revision on edits, `include_documents`, `has_document` |
| Discovery | `message.describe_document`, `message.validate_document`, `server.info`, the compact form in MCP |
| Text | The [derived text](15-text.md) in search, pushes, Copy text, the CLI and webhooks; mentions only from passages |
| Rendering | The seven kinds, sorting and filtering tables, folding, placeholders, unknown formats; View document |
| Editor | Source, preview, problems, examples, one saved draft, the conflict notice with View latest and Copy my changes |
| Incoming webhooks | `document` beside `text` |

**Accept when** the same document sent over HTTP, MCP, the CLI, a webhook and the editor gives the same message; every broken example gives its path and reason everywhere; two people who edit one ordinary message in the web app cannot overwrite each other; and scripts that send or edit plain text run unchanged.

**Try it with** build results.

#### Release 2: live messages (1.2.0)

Someone can follow a deployment or an agent in one message while it changes.

| Story | What it leaves |
|---|---|
| Live writes | `message.update`, runs, receipts, batches and the buckets |
| Lifecycle | Deadlines, interruption, `message.resume`, finishing; what happens when the author leaves |
| Events | Only the newest live event, the stored start of the replay window, webhooks that skip live updates |
| Reading | No movement, lost focus, pushes or counts from a tick; `(live)` and `(updates stopped …)`; announcements |
| Managing | Manage live message, Compare and Start from latest in the editor |

**Accept when** the [five cases](18-recovery.md) pass on every host where they apply; a delayed write from an earlier run is refused; a retry never appends twice; a reader who was away sees the newest state; and ten live messages leave chat within its budgets.

**Try it with** a working agent.

#### Release 3: questions (1.3.0)

Someone can approve, vote and fill in a private form.

| Story | What it leaves |
|---|---|
| Questions and terms | The `question` kind, attempts, changed and reworded questions, context |
| Answers | `question.answer`, `question.withdraw`, the three rules, `sure`, `browser` or `token` |
| For the author | `question.list_answers`, `question.acknowledge`, `question.open`, `question.close`, private references and events |
| In the web app | Buttons, dialog and sheet, drafts, receipts, outcomes; the simulation in the preview |
| With live messages | Suspension on interruption, confirming questions on resumption |

**Accept when** two simultaneous approvals give one accepted answer; a stale confirmation never counts for a changed version, while progress elsewhere does not block it; an offline agent finds its answers the next day; and no answer appears in a channel event, webhook, search, text, log or another member's view. Add every operation to the access test, and have the security review look at this release in particular.

**Try it with** a real deployment approval. The integration checks external permissions itself.

#### Release 4: charts (1.4.0)

`views` for tables: figures, bars and trends, with a text summary and the same filtered rows as the table.

**Accept when** summary, chart and table agree under every filter; missing values never show as zero; two readers in different time zones see the same totals; and everything can be read by keyboard, by screen reader and without colour.

**Try it with** the weekly workshop report.

#### In every release

- `just ci`, `just e2e` and the speed budgets, on SQLite, Postgres and Cloudflare. Measure what [the limits](16-limits.md) lists for that release. A number that does not hold changes before the release, never the budget silently.
- Screens in every size and theme, checked against [the UI design](../../../docs/design/ui.md): deployment, agent and report among ordinary messages.
- The size of the MCP tool list before and after.
- Design pages, API examples, changelog, the moot skill for agents and one complete recipe. Release 2 explains that a live update calls nobody, and what an hour of a live message costs on Cloudflare.

#### Mixed versions

| Situation | What happens |
|---|---|
| A new program, an older server | `server.info` lacks the capability. It uses the fallback its author chose, or stops |
| An older program, a new server | It reads `text` and can ignore the rest |
| An open web app from before the upgrade | It shows the text, and offers to reload |
| Something from a later release, such as `views` | Refused with a path and a reason, and not in the catalogue |
| Going back to an older release | Restore the records from before the upgrade, as for any migration |

#### Decisions to record

Write these when the first release that needs them starts, with the next free numbers on `main`:

1. **The message document**, with release 1: one versioned JSON tree that moot validates and renders itself, why not OpenUI, and why the text is derived.
2. **Live updates and answers**, with release 2 and extended by 3: newest state only, runs and revisions, events that refer to messages, private submissions.

Say in [the vision](../../../docs/vision.md) that a message can have native components, and that this is neither a plugin runtime nor a rich-text editor: integrations send data, never code. No new dependency is planned. A chart library would need its own decision; try plain SVG first.

#### What could change this plan

- Browsers or databases cannot hold the limits: lower them before release 1, because raising is easy and lowering is not.
- Models often send invalid documents even with good problems and examples: look again at [the format for authors](06-technology.md), not at moot's rendering.
- Live messages turn out to matter less than approvals: swap releases 2 and 3, and accept a second round of work on questions.
