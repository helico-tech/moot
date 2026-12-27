# The review of the whole API

27 December 2026. Five readers: names and shapes; rights and secrets; errors, repeats and change; an outside developer who saw only the documents; events, webhooks, files and MCP. Their findings were checked again in the code of 0.7.0, as it was before M5-19, by reading it. Nothing was compiled for this page. Paths below start at `crates/`.

The plan with everything in it is [full-api.md](full-api.md), and how the documentation is generated is in [api-docs.md](api-docs.md). The stories are in the epics [M5](epics/M5-agents-and-admin.md) and [M6](epics/M6-release.md).

## The verdict

**The base is good and stays.** One table, one address per action, one form of error, events in the same transaction as the change, every operation in all three. No finding asks for another structure.

**It is not ready to be promised to others.** Six things are major. All are in 0.7.0, because nobody outside has a program for moot yet: a name can change now for free.

| Aspect | Verdict |
|---|---|
| Names and shapes | Regular in most places. About 25 names say something else than they mean, and the address of a file does not work outside the web app |
| Rights and secrets | The levels of the plan are right. One hole: a member can take the handle of a bot, and its messages with it. Webhooks give away their address, and can reach the network of the host |
| Errors and repeats | One form, readable sentences. But the list of codes is closed, and so is each other list of values, so none can be added later, and a reused nonce loses a message without a word |
| Change | No promise yet about what stays, and no test for it |
| For an outside developer | With the document alone one cannot upload, follow the stream or check a webhook |
| Events and webhooks | The stream is sound. An outgoing webhook can stand still for 30 days for one event and then lose the rest unseen |
| Files | Work. Three rough edges for programs: forms, ranges, slow lines |
| MCP | Works. The check of `Origin` that the specification asks for is missing, and hints are too few |
| Documentation from the table | Possible, and it can be proved: see api-docs.md |

## What is accepted: major

| # | What | Evidence | Story |
|---|---|---|---|
| 1 | **The address of a file does not work.** `File.url` is `/files/12/plan.pdf` without the workspace. At the root that gives the page of the web app with 200, so a program saves HTML as the file. Three readers found it | `moot-server/src/store/files.rs:38`; the only route is `/{workspace}/files/{id}/{name}` in `http.rs` | M5-19 |
| 2 | **A reused nonce loses a message.** The second message is not written, and the answer is 200 with the first one, whatever the text or channel. Two readers found it | `moot-server/src/ops/message.rs:31-36` | M5-20 |
| 3 | **The list of codes is closed.** The command line takes an unknown code for a server that is not moot. Old command lines stay in use, so after 1.0.0 no code could ever be added | `moot-api/src/error.rs`, "The list is closed"; an `enum` in `docs/openapi.json`; `moot/src/cli.rs` | M5-19, M5-20 |
| 4 | **The types of events are closed in the document,** in 21 branches without names. A client made from it refuses a whole page at the first new type, and calls (1.1.0) bring some. The same holds for the lists of values inside them: kinds of channels and users, roles, levels. From now on no list is closed in an answer | `docs/openapi.json`, `Event`, `ChannelKind`, `UserKind`, `Role`, `Notify` | M5-19 |
| 5 | **An outgoing webhook stands still and then loses events.** One event is tried again without end; the ones behind it go after 30 days, unsaid. The contract says none is lost. Two more ways to lose some are as silent: a maker who is no admin for a while, and a backup that is put back | `moot-server/src/hooks.rs`; `moot-server/src/store/webhooks.rs:126-147` | M5-21 |
| 6 | **Anybody can take the handle of a bot.** The bot is renamed, and mentions and direct messages for it go to the person. A test holds this on purpose today | `account.update`, `free()` in `moot-server/src/ops/invite.rs`; `tests/it/ops/account.rs` | M5-13 |

## What is accepted: minor

**Names and shapes (M5-19).** An id says `_id`, an address says `url`, `_at` is a time, `_by` is an id. "Mention" means one thing. `account.sign_in_link` takes a handle and no id, for the id of an account and of a user look alike. `truncated` leaves the page of messages. `Workspace` says its address. The whole list is in section 12 of the plan.

**Rights and secrets**

- `webhook.list` shows the host and not the address, which is often a secret itself (M5-21).
- A webhook reaches anything but the open internet only when a server admin made it (M5-21).
- Adding somebody to a private channel needs a token that may manage (M5-12).
- Following the stream and downloading count as use of a token. Else `moot watch` is cut off after 90 days (M5-12).
- A limit on making channels, bots and new direct messages (M5-12).
- What others wrote cannot sound like the server in a question of `sure` or Allow (M5-12, M5-17).
- AGENTS.md:55 and ADR 0003:24 say that a server admin has no way into a workspace. Contract 4 says the truth: with a sign-in link they do (M5-13).

**Errors and repeats**

- `needs_person` and `no_operation` are codes of their own (M5-20, M5-17).
- Wrong input names its field, in our words and not those of a library (M5-20).
- The answer after Allow stays for 10 minutes. Fetched only once, a new token could get lost on the way (M5-17).
- Each row says what a second call does (M5-11).
- An event from before an upgrade can lack a field that came later, and a new field does not throw the stored events away (M5-19).
- `moot send` makes its own nonce. `--json` gives the whole error. `moot watch --since` (M5-20).

**Webhooks, files and MCP**

- The headers of Standard Webhooks, and a body that says which workspace and who (M5-21). A `nonce` for incoming ones (M5-21).
- A form at the upload is refused with a sentence. An unknown `Range` unit gives the whole file. No clock of 30 seconds on a whole file. A text goes into an answer up to 40,000 characters, for that is what an agent can take (M5-15).
- MCP: `Origin`, `idempotentHint`, the destructive hint on `message_edit`, a list of tools that may be kept (M5-11).

## The seven gaps that an earlier look had found

| Gap | Where it is now |
|---|---|
| 1. Rights, limits and errors are not in the document | M5-18; the errors of each row M5-22 |
| 2. No promise about change, no test | M5-18, section 15 of the plan |
| 3. Nothing says what a second call does | M5-11, section 13 |
| 4. Two ways of paging | stays, and the contract says why: messages go two ways |
| 5. No pages for readers | M6-08, 1.0.0 |
| 6. Events are missing in the document | half true: they are there, without names and without addresses. M5-19 |
| 7. No number for a request | M5.3-02, 0.8.0 |

## What does not change, and why

| Finding | Why not |
|---|---|
| `server.info` becomes `server.show` | `moot status` asks it of servers of any version, and 0.5.0 is out with it |
| A `reason` in each error | `open_url`, `needs_person` and `prove` say it already |
| A code `needs_sure` | `sure` is an input. `invalid` with field `sure`, and `about`, is enough |
| `webhook.create` as two operations | the mix-up was the word `url`. `post_url` solves it without a new row |
| `account.show` gets another name, `account.update` a `name` | `user.update` changes the name already |
| `handle` and `name` beside each member of a channel | `user.list` has them. A field can be added later |
| Stop a webhook at 410 or another 4xx | one rule is enough: 3 days, then the next event |
| A setting of the host that lets webhooks into its own network | it would open the network for the admins of every workspace, also of later ones, and that is what the rule keeps out. A server admin who is an admin of that workspace too answers for one address. The sentence says so |
| Some lists named as closed for ever, such as the roles | vision.md says today that there are no more roles. It said the same of calls. An open list costs a client one line |
| 405 in place of 404 for GET | the sentence "Call it with POST" is what helps |

**Later, by name.** Each only adds, so waiting breaks nobody.

| What | Version |
|---|---|
| Who archived, deleted or changed it; who made a sign-in link for you | 0.8.0, M5.3-08 |
| That a webhook fails, since when and why | 0.8.0, M5.3-04 |
| A number for each request | 0.8.0, M5.3-02 |
| The documentation on moot.helico.app | 1.0.0, M6-08 |

## The order

1. M5-19, alone: it renames in every file.
2. M5-11, M5-20 and M5-21, side by side.
3. M5-12.
4. M5-17 and M5-15, side by side.
5. M5-13, then M5-14. M5-15 can go on beside them.
6. M5-16 and M5-18, side by side.
7. M5-22, the examples that run. When it is late, 0.7.0 goes without it.
8. M5-09, the release of 0.7.0. M6-08 in 1.0.0.

It is still 72 rows. New options: `nonce` for an incoming webhook, and `--since` for `moot watch`. Both are there because something is sent twice or lost without them.

## What this review did not do

The code was read and the document was checked. No server ran for this last step, and no test. That the renames are small enough for one story is a guess from counting them.

## What a second reader objected to

They made 13 objections, one of them major. Each was looked up in the code, in the plans or on the page that it names. All 13 describe something true, and all changed the plan. In four the plan does not do what they proposed, or does more:

| Objection | They proposed | What is in the plan, and why |
|---|---|---|
| Lists of values stay closed in the document (major) | decide it for each list, name those that never grow, such as the roles, and let a test fail when one of those does grow. In M5-18 | no list is closed in an answer. That is one rule, one place in the code and one test, and nobody has to foresee which list grows. It is in M5-19, because it changes the types of the web app, and M5-16 is built beside M5-18 |
| Webhooks into the network of the host | the setting, or a sentence that is true and a reason | the sentence and the reason. No setting: see above |
| A false conflict for a nonce when a file was deleted | compare files only when the message still has all, or name the message | both, but without a new column: moot does not know how many files a message had. A file that is there no more counts as the same |
| The limit of a text over MCP | 40,000 characters, or tell Claude Code that more is fine | both. By characters alone a Japanese text of that length would still be more than 25,000 tokens. And it holds for every file that is no picture: a PDF in base64 had the same problem |

Tried for this: on macOS a connection to 0.0.0.0 reached what listened on 127.0.0.1, and one to `[::]` what listened on `[::1]`. The limits of Claude Code are from [its page about MCP](https://code.claude.com/docs/en/mcp), read on 27 December 2026.
