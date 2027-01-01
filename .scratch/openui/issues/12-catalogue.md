# Which native components earn a place in the catalogue?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 06, 09, 10, 11
```

- [Where, if anywhere, should moot use OpenUI?](06-technology.md)
- [What should a live deployment feel like in a busy channel?](09-deployment.md)
- [How should a working agent share progress and ask for help?](10-agent.md)
- [Can an interactive report stay readable and keep drafts private?](11-report.md)

## Question

What is the smallest reusable set that covers all three reviews and plain chat? For each family, decide properties, allowed children, semantic styling, accessibility, responsive behaviour and state ownership. Which combinations are recipes rather than components? Check how one set of figures can serve a summary, labelled chart and accessible table with the same local filter. How does a private form keep the relevant context visible without moving focus as the figures change? Check the result against a use case none of the prototypes modelled.

## Answer

Start with eight kinds. A new kind must earn its place through behaviour, accessibility or meaning that the existing kinds cannot express together. Deployments, agent replies, reports, polls and approval requests are recipes, not additional kinds.

| Kind | Purpose |
|---|---|
| `markdown` | Authored prose, including links, lists, quotations, code and static tables. Use plain strings for labels and field names. |
| `attachment` | Show a file belonging to this message at a particular point in the reading order. |
| `group` | Organise related components with an optional title, description and expandable details. |
| `status` | Describe an author-reported state in words. |
| `progress` | Show measurable progress or work with no known total. |
| `steps` | Describe ordered work with supporting evidence for each step. Derive compact and detailed views and counts from the same steps. Not editable checkboxes. |
| `table` | Own structured rows. Support a table, horizontal bars, trend lines, totals and extrema. Views share reader-local filtering and sorting. No formulas or independent chart data. |
| `question` | Collect a direct choice or a form submission. Fields and answer buttons belong to the question. Links, disclosures and local filters do not submit answers. |

Authors give reading order and meaning, not layout instructions. Moot owns wrapping, stacking, spacing, colours, icons, contrast, typography and motion. Distinguish neutral, informational, success, warning and failure in words, not just colour. No author-defined grids, dimensions, themes or animations.

Keep author-reported results separate from moot’s own authorship, live state, eligibility, confirmation, validation, private receipts, acknowledgements and delivery errors. Moot manages drafts and presents those facts itself.

### Composition and presentation

The document and groups contain components in reading order. Steps contain ordered items, each with its own supporting components. A step can include a question, but cannot contain more steps, even through a group. No other kind contains components. A table’s columns and rows, and a question’s choices and fields, are data belonging to their parent, not independent components.

- **Markdown** uses moot’s existing Markdown rules. A static checklist describes work; it does not collect answers.
- **Attachment** references a file on this message. Allow a caption and accessible description. Require meaningful alternative text for informative inline images. Use moot’s image viewer, media players and download treatment, never remote embeds.
- **Group** has three modes: `plain` for reading order alone, `section` for a visible heading and optional description, `disclosure` for labelled details. An initial open or closed preference applies only the first time. Indicate a question needing this reader’s attention inside closed details without opening them.
- **Status** has a label and semantic tone. **Progress** has a label and either a value and total or an indication that the total is unknown. A unit such as files or bytes is optional. Moot derives percentages and accessible descriptions. Reaching the total neither asserts success nor finishes the message.
- **Steps** have stable item keys, labels, states, optional descriptions and optional supporting components. Use `pending`, `running`, `waiting`, `succeeded`, `failed`, `skipped` or `cancelled`. Several steps can run together. Authors can revisit earlier steps. A failed step does not stop another, and interruption of updates does not imply failure.

### Tables and views

Columns have stable keys, labels, types and optional display information such as units or decimal precision. Cells contain text, numbers, booleans, calendar dates, Unix millisecond timestamps or explicit missing values. No embedded components or markup.

The author declares available views. Readers can filter on values in declared columns and sort by a declared column. Support grouping by one category or date and the built-in count, sum, minimum, maximum and average. Charts use a category or time column and a numeric measure. No joins, calculated columns, expressions or arbitrary transformation pipelines.

Every chart has a textual summary and a keyboard-accessible table with equivalent figures, labels and units. Derive all three from the same filtered rows. Keep missing observations distinct from zero. Even if the table is sorted differently, draw trends in time order with gaps for missing observations. The author can suggest an initial view. Let the reader change it and prefer the table when the chart would be unreadable. On narrow screens, keep horizontal scrolling local to wide tables and code, reachable by keyboard.

Optional row keys must be unique within the table. Unkeyed rows have no individual continuity guarantee. A row key is not a write target: append rows or replace the table through [How should writers update one live message?](07-live-writes.md).

If the last matching row disappears, keep the filter and show “No matching rows” with a way to clear filters. If a column disappears or changes type, remove only the incompatible filter and explain why. Never silently broaden the results.

### Questions and context

A direct choice may require confirmation with a short explanation of the consequence. A destructive choice always requires it. Moot identifies the recipient and answer, owns confirmation and refuses stale answers. Confirming an answer does not grant external permissions.

A form supports `text`, `textarea`, `number`, `date` (a calendar day without a time zone), `single_choice`, `multiple_choice` and `boolean`. Each field has a stable key, label, optional hint, required flag and constraints appropriate to its type. Moot chooses the control, such as a radio group or select. Leave out file uploads, passwords, dedicated URL fields, rich text, custom regular expressions, dependent fields and fetched choices.

A question may reference one read-only component in the same document. Show its compact representation beside the form, following live changes and that reader’s filters. It must not contain a question. Never automatically submit context or local presentation. Reject the whole update if the final tree contains a missing, circular or otherwise invalid reference. Removing both the question and its context in one batch is valid.

**Context is not what the respondent agrees to.** A change from 40 to 43 bookings updates the summary without invalidating a shift offer. A deployment approval must name the version in the question’s terms, not just in a nearby status. Switching from 2.8.4 to 2.8.5 starts a new question. Moot can check structural changes; the author must identify changes of meaning that cannot be inferred from prose. Follow [Who can act on a message and see each answer?](05-audience.md) for what invalidates a draft or confirmation.

Start new answers blank. Hints, examples and placeholders are not defaults. Unanswered is neither `false` nor zero. When revisions are permitted, start a revision with that respondent’s own previous values.

| Situation | What moot shows |
|---|---|
| A few short choices | Inline buttons. Confirm first when required. |
| Many or long choices, or a form | A native dialog on desktop or a sheet on phones. Show the recipient, intended sharing and relevant context. |
| Submitted answer | A private receipt and permitted follow-up actions. Distinguish storage, acknowledgement and outcome as in [How does an answer reach the right integration?](08-delivery.md). |
| Interrupted or closed | Explain why answering is unavailable. Do not offer a working submit control. Interruption alone keeps a compatible draft. |

### Live changes and accessibility

Preserve each reader’s expansion, view, compatible filters and sorting, keyboard focus and reading position for the same component occurrence. A draft also requires the same question and attempt. Apply author defaults only on first appearance. Refresh a form’s context without remounting its fields. Focus the first invalid field on submission. If a focused control disappears, explain the change and move focus to the nearest relevant surviving control or the message.

In the active conversation, announce a newly available question for this reader, interruption and completion once per transition. Announce submission success or failure and a focused field becoming invalid. Do not announce every fragment of Markdown, progress tick or appended row. Never move focus to a newly arrived question. Accessibility announcements do not add unread counts or push notifications.

### Four checks against the catalogue

| Case | How to compose it | What to check |
|---|---|---|
| [Deployment](09-deployment.md) | Direct approval question, visible status and compact steps. Expand Stages for timings and progress. | A failed stage stays evident when collapsed. Losing contact is not failure. A stale confirmation cannot approve a different version. |
| [Working agent](10-agent.md) | Markdown finding, progress and direct question. Expand Work and code for steps with Markdown evidence. | Stream the written answer in place when that is the main output. Updating a check leaves the focused answer alone. |
| [Workshop report](11-report.md) | Rows give day, job category and count. Filter by category, sum by day and show the total and busiest day. Expand to labelled bars or a table. The shift form references that table and asks for a date, shift and note. | The same reader sees the same filtered figures in the sheet and report. Another reader keeps a separate view and draft. A submission does not change the bookings. |
| Team offsite, not prototyped | Markdown invitation, a comparison table with venue, cost and travel time, a disclosure of attached photos and a private preference question. | Sorting by cost must not change which venue a choice denotes. Removing a venue from the choices starts a new question. The organiser can publish totals separately, never by exposing the submissions. |

No conditional fields, embedded wizards, integration-backed pagination, spreadsheet editing, drag-and-drop ordering or arbitrary links between controls. An integration can receive a submission, process it and post a follow-up through ordinary operations. A shared follow-up must not expose a private answer. Use a DM for private follow-up.

[What exactly can an author put in a versioned message document?](19-document-schema.md) settles the JSON properties and validation cases for these rules.
