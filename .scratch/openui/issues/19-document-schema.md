# What exactly can an author put in a versioned message document?

```text
Type: grilling
Label: wayfinder:grilling
Status: open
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
