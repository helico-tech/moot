# What exactly can an author put in a versioned message document?

```text
Type: grilling
Label: wayfinder:grilling
Status: resolved
Assignee: Arjan van Wieringen
Blocked by: 12, 13
```

- [Which native components earn a place in the catalogue?](12-catalogue.md)
- [How do authors discover a compatible document format?](13-discovery.md)

## Question

Turn the agreed catalogue into a precise JSON contract, not a second schema to maintain alongside the [Rust definitions](06-technology.md). What are the required and optional properties, keys, defaults, allowed values and cross-component checks? Distinguish author input from server-assigned facts. Specify how to validate the final document after a batch, including references and nested children.

Work through three cases:

- Show the same workshop rows as a summary, chart, table and question context. Specify grouping and sorting order, ties, missing values versus zero, empty groups, units, numeric precision, dates and timestamps. Which invalid views must be rejected?
- Show a deployment approval where changing the version invalidates the question but changing the progress count does not. Which terms can moot compare structurally and which changes must the author declare? Specify keys, constraints and answer values for each field kind, including omitted versus false.
- Show an agent appending Markdown and replacing a step’s evidence. Which identities are local keys and which are targets for [live writes](07-live-writes.md)?

Give representative valid and invalid examples that the generated contract and renderer can be tested against. Include JSON Pointer paths and stable reasons for nested failures. Show how selected definitions describe allowed children without expanding the whole recursive schema. What makes an added property safe for older readers to ignore, especially on a question or its context? Which changes must advance the catalogue revision? Leave request envelopes, events and rights to [Which operations and events carry the message lifecycle?](17-contract.md).

Specify the exact text that each kind contributes under [What text represents a structured message outside the conversation?](15-text.md), including a table, a missing value and nested steps, and which of those words are moot’s own and stay out of search.

## Answer

The Rust types become the contract. This ticket fixes what they say. Three valid documents show it in use: the [deployment](../examples/deployment.json), the [agent](../examples/agent.json) and the [report](../examples/report.json). [Broken variants](../examples/invalid.json) name one change each, with the path and reason it must give. A throwaway script confirmed that the examples and these errors agree with the rules below; the implementation turns them into tests.

### Agreed

- **A changed question is a new question** unless the author says that the change is cosmetic.
- **Rows name their columns.** In a sample of 500 rows with five columns that took 45 KB against 23.5 KB. In return a wrong name is refused, where two swapped values would go unnoticed.
- **Everyone sees the same totals.** Group by a category or a calendar date from the author, never by the reader's day.
- **Numbers are JSON numbers.** The author sets the decimals shown, also for totals.

### Settled without asking

#### Form

A document is `{"version": 1, "components": […]}`. Every component has a `kind`. Names are lower case with underscores. `key` is the identity an author chooses, a string, because an `id` in moot is a number from the server.

- A component's `key` is unique in the whole document. It is required on a question and on whatever [live writes](07-live-writes.md) or a `context` name. Keys of steps, columns, views, choices, options and fields are local to their parent and are not targets of a write.
- Unknown properties are refused. `null` means the same as leaving an optional property or value out, and is not stored.
- A document that was read can be sent back unchanged. Revisions, occurrences, attempts and whether a question is open stand beside it, never in it.
- Check the document as it is after the whole batch, not after each change in it.

| Kind | Required | Optional |
|---|---|---|
| `markdown` | `text` | |
| `attachment` | `file_id`; `description` for an image | `caption`, `description` |
| `group` | `children`; `title` unless plain | `mode`: `plain` (default), `section`, `disclosure`; `description`; `open`, for a disclosure only |
| `status` | `label` | `tone`: `neutral` (default), `info`, `success`, `warning`, `failure` |
| `progress` | `label` | `value` and `total` together, or neither when the total is unknown; `unit` |
| `steps` | `items`, each with `key`, `label`, `state` | `title`; for an item `description`, `children` |
| `table` | `title`, `columns`, `rows` | `row_key`, `filter_by`, `views`, `first_view` |
| `question` | `key`, `prompt`, `rule`, and either `choices` or `form` | `description`, `sharing`, `can_revise`, `can_withdraw`, `respondent_user_ids`, `context` |

Groups and steps contain components. Steps never contain steps, also not through a group. An empty group is allowed, so that a writer can append to it, but does not count as something to show.

#### Tables

- **Columns** have `key`, `label` and `type`: `text`, `number`, `boolean`, `date` (`2027-03-02`) or `time` (Unix milliseconds). Numbers can have a `unit` and `decimals`, 0 to 6. Refuse whole numbers beyond 9 007 199 254 740 991, which JavaScript cannot hold. Long identifiers are text.
- **`row_key`** names the column whose values identify rows. They must be present and unique.
- **Views** have `key`, `label` and `type`. The table itself is always there and is not listed. `first_view` is the one shown first, or else the first in the list, or else the table.

| View | What it takes |
|---|---|
| `figures` | `figures`, each with `label`, `calculate` and `column`. With `group_by` and `pick` (`highest` or `lowest`) it names a group, such as the busiest day |
| `bars` | `group_by` a text, boolean or date column; `calculate`, `column`; `order`: `given` (default) or `value` |
| `trend` | `group_by` a date column, or a time column for exact moments; `calculate`, `column` |

- **`calculate`** is `count`, `sum`, `min`, `max` or `average`. All but `count` need a number column.
- **Missing is not zero.** Calculations leave missing values out. `count` counts rows, or the values present when it has a column. A group with only missing values is missing. In the report 4 March has 0 bookings, 3 March has no bar and no point, and the total notes that one value is missing.
- **Order.** Dates and times always run forward. Other groups stand as they first appear, or from high to low with `value`. Rows without a category come last, as “No value”; rows without a date are left out of a trend, which says how many.
- **Ties** go to the group that stands first, and the figure says so. In the report 1 and 2 March both have 13 bookings: “1 March, and 1 more”.
- **Rounding** is for display only, half away from zero. Calculate with the values as sent.
- **No rows** is a valid table. Its figures are missing, but a count is 0.

#### Questions

A choice has `key` and `label`, and can have `confirm`, the consequence in words, and `destructive`, which requires `confirm`. A form has `fields` and can have `submit_label`. A field has `key`, `label` and `type`, and can have `hint` and `required`.

| Field type | Constraints | Answer |
|---|---|---|
| `text`, `textarea` | `min_length`, `max_length`: at most 200 and 8 000 | string |
| `number` | `min`, `max`, `decimals`, `unit` | number |
| `date` | `min`, `max` | `"2027-03-02"` |
| `single_choice` | `options` with `key` and `label` | key |
| `multiple_choice` | `options`, `min_count`, `max_count` | list of keys |
| `boolean` | none | `true` or `false` |

An answer is `{"choice": "deploy"}` or `{"values": {"day": "2027-03-02", "shift": "early"}}`. Leaving `keys` out means unanswered, never `false`. Show a boolean as Yes and No with neither chosen, not as a check box. Spaces alone do not fill a required text. Without `sharing`, moot says that the author has not said what they will share.

**What makes it a new question**

| Change | What moot does |
|---|---|
| `prompt`, `description`, `sharing`, a label or a `confirm` | New question, unless the write names this question as only reworded |
| Choices, options or fields added or removed; a field's type, constraints or `required`; `destructive`, `rule`, `can_revise`, `can_withdraw` | New question. Cannot be called cosmetic |
| `hint`, `submit_label`, `context`, `respondent_user_ids`, the order of choices or fields, its place in the document | The same question |

A new question replaces the old one under the same key and ends drafts and confirmations. When the old one had an accepted answer or was closed, the new one starts closed until the author opens it. In the deployment, 2.8.4 becoming 2.8.5 in the prompt invalidates the approval; 311 tests becoming 340 does not.

`context` names one component with a key that neither is nor contains a question. The author must put what someone agrees to in the question itself.

#### Live writes in the agent example

The writer appends to `finding`, a passage, and replaces `evidence`, the passage inside a step. Both are components with a key. `measure` is the key of a step, so the writer changes that step's state by replacing `checks` whole. `evidence` keeps its occurrence, because its key and kind return.

#### Errors

Give the JSON Pointer of the property, or of where a missing one belongs. Only these reasons, and more can come:

`unknown_version`, `unknown_kind`, `unknown_property`, `missing`, `wrong_type`, `not_in_list`, `out_of_range`, `too_long`, `too_many`, `duplicate_key`, `not_allowed_here`, `one_of`, `unknown_column`, `invalid_view`, `unknown_reference`, `invalid_reference`, `nothing_to_show`.

Each has a sentence for people, such as “`total` is more than 0.” Do not report what only follows from another problem: an unknown kind gives one error, not one for each property.

#### Discovery and later additions

A definition of one kind says which kinds its children can be, by name, without including them. So asking for `steps` gives `steps` only, with the sentence that it takes every kind but `steps`.

- The catalogue revision is a hash of the definitions as published, so any change to them changes it.
- **A new optional property** is safe when a reader who ignores it still understands the component correctly. The writer's server must know it; else it is refused. A property that changes the meaning of an old one needs a new format version.
- **A reader that finds an unknown property** ignores it, except on a question or its context. There it shows the question and offers no answer.

#### Text

What each kind adds to the [derived text](15-text.md). Words in italics are moot's own and stay out of search.

| Kind | Text |
|---|---|
| `markdown` | its source |
| `attachment` | caption, then description |
| `group` | title, description, children |
| `status` | *Status:* label. A tone other than neutral or info adds *(success)*, *(warning)* or *(failed)* |
| `progress` | label: 311 *of* 412 tests. Without a total, label: *in progress* |
| `steps` | title: 1 *of* 3 *done*; then a list with label: *state*, description, and the children indented under it |
| `table` | title, the figures of its `figures` views, then a Markdown table of all rows. A missing value is *–*. Bars and trends add nothing, because the rows hold their figures |
| `question` | *Question:* prompt, description; *Choices:* labels, or *Form:* field labels |
