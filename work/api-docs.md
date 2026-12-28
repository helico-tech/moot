# API docs that are made from the table

27 December 2026. For the API as it is after [the plan](full-api.md) (72 operations). The stories are M5-18 and M5-22 in [M5](epics/M5-agents-and-admin.md), and M6-08 in [M6](epics/M6-release.md). This page is the how. What was tried here was tried with 0.7.0 as it was then, which has no `sure` and no Allow.

**In short**

- One page for each operation, made by a script of ours from `docs/openapi.json` and a file with real answers. No library is added.
- The row in the table already has its example, as a command (`$ moot …`). A test runs each one on the demo and keeps the answer. So one line gives the CLI, the HTTP and the MCP example, and none is typed by hand.
- They stand on moot.helico.app under `/api`, with six pages written by hand under `/docs`. A moot that somebody hosts has only `openapi.json`, as today.
- 0.7.0 gets the whole document (M5-18) and the examples that run (M5-22). The script and its pages come with the site in 1.0.0 (M6-08).

**What was tried.** The debug program of 0.7.0, as it was then, with `--demo` and a fixed clock, twice: 68 calls (59 answers, 9 refusals) in 0.2 seconds. The two
runs differed in nothing but five secrets and one time ([section 2](#2-the-examples)). A test script of 29 lines made pages from that and from today's
`openapi.json`. No page was looked at in a browser, and the other tools were read about and measured, not installed.

| Measured, for today's 79 rows | |
|---|---|
| Making all pages | 0.4 seconds |
| The page of `message.send` | 9 KB, 2.4 KB packed, readable without JavaScript |
| All pages and their Markdown | 1.1 MB, 92 KB packed |
| `llms.txt`, the search index | 8.5 KB, 6.5 KB |

## 1. What comes from where

| On the page of an operation | From |
|---|---|
| Name, first line, details, group | the row and `NOUNS` |
| Input and output, defaults, maxima | the types. Each field has a text, and a test holds it |
| Who may call it | `Who` |
| Which token | the scope and the word: "A token of the workspace that may write" |
| Does it ask first | the word and the kind: `sure`, a passkey, or the browser |
| Limit | `Op::limit()` and `Op::limit_on_top()` in `moot-api`. The server reads the same ones |
| Errors | **new:** `!` lines in the row, below. What every row can answer follows from the row |
| HTTP, CLI and MCP | the one example of the row |
| The answer, and which events it wrote | the run on the demo |

**The errors.** A row says its own errors, each with a command that causes it:

```rust
/// Create a channel, with you in it
/// $ moot channel create plans --topic "What we build next"
/// ! conflict: moot channel create website
```

- The test runs the command and wants that code. The page shows the sentence that the server really said: "There is already a channel called #website."
- The other way round: the client that all tests of the server use fails when an operation answers a code that its row does not say. So the whole test suite proves the list, with one check in one place.
- An error that the demo cannot cause, such as an invite that expired, stands as `! gone` without a command. The page then shows the code and what it means, without a sentence.

**Three more pages from the same source:**

| Page | From |
|---|---|
| `/api/events` | `EventBody`: each type, its fields, and one that the run really wrote. Who gets it stands in the comment of the variant |
| `/api/errors` | `ErrorCode`: the code, HTTP status, what it means, when to try again, the exit code of the CLI. `x-errors` in the document has them all, and `cli.rs` uses the same. The page says first that more can come |
| `/api/types` | every type that an answer has, each with a link |

The outgoing webhook sends an event, and beside it where that is from: the type `Delivered`. It is under `webhooks` in the document.

**In `openapi.json`** goes all that is not an answer: `description`, one response for each error code of the row (M5-22), and one block `x-moot` with `who`, `right`, `asks`, `limit`, `again`, `command` and
`tool`. A step has `x-step-of`, and the ways that are no operation have no `operationId`: they get a page too, for files, the stream and the incoming webhook. [Contract 1](../docs/design/contract.md#the-document) has the list. A list of values is a plain `string` in an answer, with today's values in `x-values`; the pages read them from there. The answers stay out of it, so the program does not grow.

**By hand**, six pages in `site/docs/*.md`: Start here · Sign in, and which token · Follow what happens · Make a bot · Webhooks · Files. Each is at most two screens. Running moot is at `/deploy`.

- A block `example message.send` is filled in from the run. So most examples on these pages are not typed either.
- A block `sh` or `js` is run, in the order of the page, on a demo server. A block `out` below it has to be what came out; `…` stands for anything. Any other kind of block fails the build.
- `js` runs with Node and no package: checking a webhook's signature, and following the stream.
- A name such as `message.send` or `message.created` that is not in the table fails the build. Numbers that the table has are not repeated: the page links.
- What no test can prove is the prose around it. It is read once at each release that touches it.

## 2. The examples

A test in the crate `moot`, because clap is there, starts the demo inside the test with the clock at 2026-03-12 14:30 UTC and `MOOT_URL` as `https://chat.example.com`. It reads each `$` line with
clap, as the plan does anyway, sends the input as Mia, and writes `docs/api-examples.json`. `just gen` writes that file, and `just ci` fails when it differs, as with `openapi.json`. Each noun gets a demo of its own, so one never breaks another.

| Case | What happens |
|---|---|
| A new row without a `$` line | does not compile |
| An example that stops working | the test fails and says which row |
| An answer that changed | `just gen` shows it in the diff. That is a second look at every change of the API |
| An id | a real one of the demo. Only a message's id moves when the demo gets more messages. Those rows use the one message that the example of `message.send` makes, and the test says the new number |
| A secret | its field has the schema format `secret`. It becomes `moot_not-a-real-token`, and is the only thing in an answer that is changed. One that somebody forgot to mark differs in each run, so the test fails |
| Rows with `sure` | both answers: the one without it, which is `invalid`, field `sure`, with `about`, and the one with it. The example has no `--sure`, for a person in a terminal is asked. The test sends it as it stands, and when that is the answer it adds `sure` and sends it again. `channel.leave` and `channel.add_member` ask only at a private channel, so each has an example for one of those too. A row with `sure` that never asked fails the test |
| `passkey` rows | both answers: the one with `open_url` and `question`, and the one after Allow. The demo asks for no passkey there |
| `browser` rows | the real answer with `open_url`, then only the table of the output |
| `workspace.restore` | the one exception. In the demo a deleted workspace cannot come back (plan, section 5). The page shows the call and the output, and says that no answer is shown. The test names this one row |
| A long list | whole in the file. The page shows two items and "… 9 more" |

**Three things in the code stand in the way.** Each is a line or two.

1. `workspace.created_at` of the demo is the time of day, also with a fixed clock: `migrations/workspace/0001_start.sql:81` uses `unixepoch()`. The demo sets it.
2. `--from 7d` reads the real clock: `args.rs`, `Clock::default()`. It takes the clock as an argument.
3. `scripts/release.sh:88` puts the generated files back when a release fails. The new file goes into that list, because `server.info` has the version.

All examples run, also those with an id, a link or a file ([the plan](full-api.md#the-rule-for-texts), rule 7). The test gives them the file `plan.pdf`, and puts the real secret back where an example says `not-a-real-invite`.

## 3. Where they are

| Address | What |
|---|---|
| `/docs`, `/docs/webhooks` | the six pages |
| `/api` | all operations with their first line, by group. This is also the way without JavaScript |
| `/api/message.send` | one operation. The address is its name, so it stays as long as the operation does |
| `/api/events#message.created`, `/api/errors#conflict`, `/api/types#Message` | the other three |
| the same with `.md` behind it | Markdown, from the same source. The HTML is made from it |
| `/llms.txt` | every page with its first line, as a link to the Markdown |
| `/api/openapi.json` | that of the release |

- **Static.** The three ways to call stand below each other, not in tabs. The only script is the search: it filters names, first lines and fields, and loads its list when one starts typing. The headers of release 9 stay as they are: the list is a module, so `script-src 'self'` covers it.
- **Looks:** `tokens.css`, Inter, and the 1040 px of ui 9. Light or dark follows the visitor. On a phone the groups are above the text, closed.
- **No "try it" button.** It could not work. A browser on moot.helico.app may not read the answers of somebody's own moot: the server sends no CORS headers, on purpose. `moot serve --demo` and `curl` do the same.
- **The released version.** The release script makes the pages from the tag and deploys them. Nobody deploys from `main`. Step 13 now deploys only when `site/` changed. That is wrong from here on: the version and the operations come from elsewhere. It has to deploy at each release.
- **No older versions.** From 1.0.0 on fields and operations are only added ([the promise](full-api.md#15-what-stays-and-the-document)). So the newest pages are right for an older moot too, as long as they say what is new: "Since 1.2.0", worked out from `openapi.json` at each tag. Whoever needs more has their own `openapi.json` and `moot <command> --help`.

**In a moot that somebody hosts: only `openapi.json`.** Its version is always right, and `moot help` and the tools of MCP have the same texts there. The pages would add about 92 KB to a web app of 528 KB, and routes, and a second place to look. Settings, Access tokens gets one link to the site.

**One thing now, because it cannot be done later:** `docs` is not in the list of names that a workspace cannot have (`OURS`, `text.rs:199`; `api` is). An address stays for good. M5-19 reserves it, so that the choice above stays open.

## 4. Our own script, or a tool

Sizes are those of what a visitor loads, packed, on 27 December 2026.

| | Loads | Licence | Without JavaScript | For moot |
|---|---:|---|---|---|
| **Our script** | 2 to 6 KB a page | ours | everything but the search | one page an operation, our look, CLI and MCP, asks and rights, Markdown |
| Scalar 1.89 | 1,409 KB | MIT | yes, with its renderer, which brings Vue | good looks, its own. Its best part is trying calls, which cannot work here |
| Redoc 3.4 | 715 KB | MIT | its docs do not say | one long page with three columns. Takes our examples as `x-codeSamples` |
| Swagger UI 5.36 | 473 KB and 30 KB of CSS | Apache-2.0 | no | made for trying calls. A list of 72 lines that all start with POST |
| Stoplight Elements 9 | 613 KB | Apache-2.0 | no | as Scalar, plainer |
| Starlight 0.43 with `starlight-openapi` | little | MIT | yes | closest to ours for pages by hand. But a second npm project with Astro, a build step, and a theme to bend. Rights, `sure`, CLI, MCP and events need parts of our own |

**One address per action.** All of them can show it: an operation is an operation. But they are built around methods and paths. Here each method is POST and each path ends in the name, so what they make big says nothing. What matters here
they do not know: the command, the tool, the word for the token, whether it asks first, the events. We would make all that ourselves and then pour it into their form.

**Recommended: our script.** `scripts/docs.mjs`, about 200 lines, run with Node. For Markdown it uses `react-markdown`, `remark-gfm` and `react-dom`, which the web app has already (tried: it works outside the app). So there is no ADR for a library.
`shortcut: no highlighting of code and no versions, upgrade when somebody asks`. `openapi.json` is standard, so whoever likes Scalar opens it there.

## 5. What changes in the plans

- release.md 9: "Two pages", "no build step" and the table of files. Section "Not in v1": the line "A docs site" goes. Section 6, step 13. Section 10: README links to `/api`.
- ui.md 9: "Two pages". architecture.md: the generated files. testing.md 2.4 and the project `site`. AGENTS.md: `just gen`, "Generated files", and the recipe "Add an operation" (a `$` line that runs, a `!` line for each error of its own).
- M6: the goal says "no new screen". Its table gets M6-08 before M6-06, and M6-06 depends on it. M5-09 depends on M5-18 and M5-22.
- Which gap of the quality review is closed where: [the review](api-review.md).

## Sources

- Tried or read here: `openapi.rs`, `ops.rs`, `limits.rs`, `text.rs`, `args.rs`, `release.sh`, contract 1, 4, 5, 6, 8, release 6 and 9, ui 9. The two test scripts were not kept.
- Sizes and licences: the npm registry and the files on jsDelivr, packed with `gzip -9`.
- [Scalar without a server](https://scalar.com/products/api-references/server-side-rendering) · [Redocly build-docs](https://redocly.com/docs/cli/commands/build-docs) · [Redoc](https://github.com/Redocly/redoc) · [starlight-openapi](https://github.com/HiDeoo/starlight-openapi) · [Cloudflare, HTML handling](https://developers.cloudflare.com/workers/static-assets/routing/advanced/html-handling/) · [llms.txt](https://llmstxt.org/)
