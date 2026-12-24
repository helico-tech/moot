# M1 Core chat (0.2.0)

**Goal.** A team can talk in public channels. Everything a person does shows on the others' screens at once, and a
broken connection never loses a message.

**At the end a person can** open the setup link and name the workspace, invite people, sign in and out, make and browse public
channels, write, edit and delete messages in Markdown, and do all of it on a phone or with the keyboard alone.

"contract 5" means section 5 of [contract.md](../../docs/design/contract.md); the same for
[testing](../../docs/design/testing.md), [ui](../../docs/design/ui.md) and [release](../../docs/design/release.md).
"web-stack" is [this reference](../../docs/references/web-stack.md). Every story also meets "Done means" in
[AGENTS.md](../../AGENTS.md).

| Story | | Screens change |
|---|---|---|
| M1-01 | Setup link and the first owner | yes |
| M1-02 | Sign in and out | yes |
| M1-03 | People and the workspace's name | yes |
| M1-04 | Invites | yes |
| M1-05 | Public channels | yes |
| M1-06 | Messages and the list | yes |
| M1-07 | Write and send | yes |
| M1-08 | Message text, edit and delete | yes |
| M1-09 | A connection that breaks | yes |
| M1-10 | Command palette, keyboard and plain HTTP | yes |
| M1-11 | Release 0.2.0 | |

**What the types hold before their milestone.** `Boot`, `Channel` and `Message` have the whole shape of contract 3 from the
start, so no client breaks later. Until M2: `reactions`, `mentions`, `notifies`, `reply_user_ids` and `unread_thread_ids` are empty,
and `mention_count` is 0. Until M3 `files` is empty, and until M4 `active_user_ids` is. The inputs `thread` (M2) and `files` (M3) of
`message.send`, and `thread` of `message.list`, join with their milestone. Until then they are unknown fields.

**Private channels** are M2 for people. The server knows them from M1-05: the rule "can read" of contract 4 goes into the first
query that reads a channel, and never has to be added later.

## M1-01 Setup link and the first owner

**Goal.** The person who starts moot opens the printed link, names the workspace and is in, as its owner, in `#general`.

**Depends on:** M0-10

**Done when**

- [ ] The story starts with `node scripts/progress.mjs milestone M1 doing`.
- [ ] While there is no user, `moot serve` prints `Set up moot: <url>/setup#<token>` at each start. `moot setup-link` makes a new link and
      the earlier one stops working. After setup it says that moot is set up. Without a `moot.db` in the folder it does what release 5
      ("What the formula … need from `moot`") says.
- [ ] `setup.complete` does all of contract 4 in one transaction: the workspace's name, the owner, `#general` with the owner in it, the setup
      row removed. It writes `workspace.updated`, `user.created`, `channel.created`, `member.joined` and `read.updated`.
- [ ] Passwords are argon2id with the numbers of contract 6, at most 4 at a time, never inside a transaction. The link is looked up
      before hashing and again inside the transaction.
- [ ] The session cookie has the form of contract 6, for HTTP and for HTTPS. The table `sessions` holds its hash only.
- [ ] `auth.login` does what contract 4 says: one answer for a wrong handle and a wrong password, the same time for both, the check of the
      hash again inside the write, at most 50 sessions. It is here because the screenshots sign in over the API (testing 6). Its page and
      its limits come with M1-02.
- [ ] `client.boot` answers the whole `Boot` in one read transaction, so that `seq` fits the rest.
- [ ] `/setup` has every state of ui 5.1. The token is read from the `#` part and then gone from the address bar. The handle is suggested
      from the name.
- [ ] `app/boot.ts` and `api/events.ts` follow web-stack ("Events and the cache"): boot first, then the stream, then lists. `applyEvent`
      handles the workspace, user, channel, member and read events.
- [ ] The sidebar shows the real channels. `/` goes to the last conversation, else `#general`; on a phone it is the list. `#general` has its
      header and its start block. The text "moot is running" of 0.1.0 is gone, and so is its row in ui 8.
- [ ] The demo has `#general` with everyone in it, and Mia can sign in over the API.

**Test**

- Operations: `setup.complete`, `auth.login`, `client.boot`
- `cli.rs`: `setup_link`, and the `setup-link` part of `one_server_per_folder`.
- `events.rs`: `ends_with_its_session`, for `auth.login` past 50 sessions. Each later operation that ends a session or a token adds its own
  case.
- Rust: the setup token after setup, a wrong one, two at once; an unknown handle against a wrong password (testing 9.5).
- Vitest: `applyEvent` for the workspace, user, channel and member events, each also twice (testing 3).
- End to end: E0-01, E0-02. The fixture gets `server.setup()`.
- Screens: `setup/empty`, `setup/errors`, `setup/no-token`, `setup/bad-token`, `home/loading`, `home/failed`, `home/first-day`. From here on
  the rows of M0 are Mia's: `home/default`, `home/workspace-menu`, `settings/list`.

## M1-02 Sign in and out

**Goal.** People come back with their handle and password and stay signed in. Someone who guesses gets nowhere, and another
website can do nothing in their name.

**Depends on:** M1-01

**Done when**

- [ ] `auth.logout` does what contract 4 says. It closes that session's streams with 4401 at once, also in another tab, clears the cookie, and
      writes no event.
- [ ] The rate limits of contract 6 are in place for every operation that exists. `rate_limited` carries `retry_after`, and the address of a
      caller behind a proxy is worked out as written there.
- [ ] A `POST` with a cookie, and the upgrade to the stream, are refused from another site. The right `Origin` without `Sec-Fetch-Site` is
      accepted.
- [ ] `/login` has every state of ui 5.1. After signing in a person is where they were going. "Forgot your password?" is not there yet: reset
      links come with M5-03.
- [ ] Your menu at the bottom of the sidebar has Settings and Sign out. Signing out clears what the browser kept, but the theme.
- [ ] Any call that answers `unauthorized` leads to `/login` with "You were signed out. Sign in to go on."
- [ ] `moot serve --demo` prints `Sign in as mia, password demo-team`.

**Test**

- Operations: `auth.logout`
- `events.rs`: `auth.logout` in `ends_with_its_session`.
- Rust: the rows of testing 9.5 about cookies, a hundred wrong passwords and `X-Forwarded-For`; the headers of testing 9.4.
- Rust: the last row of testing 9.5. After all this the bytes of `moot.db` and `moot.db-wal` and the server's log hold no password, cookie
  or setup link in clear text, apart from the setup link in the log. M1-04, M5-03, M5-04 and M5-07 each add their own secret.
- `e2e/crosssite.spec.ts` (testing 9.4). The picture of a private file joins in M3-03.
- End to end: E0-03, E0-04, E0-05, E0-06, E0-07
- Screens: `signin/empty`, `signin/wrong-password`, `signin/limited`, `signin/signed-out`, `home/user-menu`

## M1-03 People and the workspace's name

**Goal.** Everyone can see who is here. An admin can put the workspace's name right.

**Depends on:** M1-02

**Done when**

- [ ] `workspace.update` is for admins and writes `workspace.updated`.
- [ ] `user.list`, `user.show` and `channel.members` answer as in contract 4. People of other channels show in `user.list` too.
- [ ] The people pane opens from the header and lists people by name. Its row "Invite people" comes with M1-04, "Add people" and ⋯ with M2-02,
      presence with M4-02.
- [ ] In settings the sidebar becomes the navigation of ui 5.13, with the pages that exist.
- [ ] `/settings/workspace` is that of ui 5.13. A member who opens it gets the not-found page.

**Test**

- Operations: `workspace.update`, `user.list`, `user.show`, `channel.members`
- `Events::up_to_now()` works from here (testing 2.2): use it to show who did not get an event.
- Screens: `home/member`, `conversation/people`, `settings/workspace`

## M1-04 Invites

**Goal.** One link brings a new person in. Everyone can see which links they made, and an admin sees all of them.

**Depends on:** M1-03

**Done when**

- [ ] The five `invite` operations do what contract 4 says. Of two people racing for the last use, one gets `gone`. A taken handle costs no use.
      At most 100 are open.
- [ ] `invite.accept` writes `user.created`, then `member.joined` and `read.updated` for `general`.
- [ ] The rate limit of `invite.show` and `invite.accept` (contract 6) is in place.
- [ ] `/invite` has every state of ui 5.1. The dialog "Invite people" is that of ui 5.9, with the warning when the link works only on this
      computer. `README.md` has the section "Run it for your team" that the warning names: one address with HTTPS in front, linking to release 8.
- [ ] "Invite people" is in the sidebar, in the workspace menu, and in the people pane and the start block of `#general`.
- [ ] `/settings/invites` is that of ui 5.13.
- [ ] The demo has 2 open invites, one made by Priya.

**Test**

- Operations: `invite.create`, `invite.list`, `invite.revoke`, `invite.show`, `invite.accept`
- Rust: the invite row of testing 9.5. An invite link joins the test of the bytes and the log (M1-02).
- End to end: E1-02, E1-03. The fixture gets `server.join()`.
- Screens: `invite/empty`, `invite/handle-taken`, `invite/ended`, `invite/signed-in`, `invite-people/empty`, `invite-people/created`,
  `invite-people/local`, `settings/invites`, `settings/invites-member`, `settings/invites-empty`

## M1-05 Public channels

**Goal.** People make a channel for a subject, find the ones that exist, and join and leave them. A channel can be renamed and archived.

**Depends on:** M1-04

**Done when**

- [ ] `channel.create`, `channel.list`, `channel.show`, `channel.update`, `channel.archive`, `channel.unarchive`, `channel.join` and
      `channel.leave` do what contract 4 says, with the names of contract 6 ("Channel names").
- [ ] They write `channel.created`, `channel.updated`, `channel.archived`, `channel.unarchived`, `member.joined`, `member.left` and
      `read.updated`, to the people of contract 5 ("Stored events"). Joining twice, or renaming to the same name, writes nothing.
- [ ] `general` cannot be archived or left.
- [ ] A private channel made over the API does not exist for anyone who is not in it, an admin included: the same 404 body as for an id that
      does not exist, and nothing of it in `channel.list`, `client.boot` or the stream.
- [ ] The dialogs "New channel" and "Edit channel" are those of ui 5.9. The switch "Private" comes with M2-02.
- [ ] `/channels` is that of ui 5.10, and the menu ⋯ that of ui 5.3, without "Add people".
- [ ] Leaving happens at once, with a toast and "Undo". Archiving asks first.
- [ ] `/c/<name>` works and is replaced by the id. A channel that does not exist, or that you may not see, shows "There's nothing here for you".
- [ ] The demo has the other public channels of testing 5, made by calling the operations.

**Test**

- Operations: `channel.create`, `channel.list`, `channel.show`, `channel.update`, `channel.archive`, `channel.unarchive`, `channel.join`,
  `channel.leave`
- `channel.join` also has `twice`.
- End to end: E1-07
- Screens: `channels/default`, `channels/archived`, `channels/none`, `channels/loading`, `channel-new/empty`, `channel-new/taken`,
  `channel-edit/default`, `channel-leave/undo`, `channel-archive/confirm`, `conversation/channel-menu`, `not-found/conversation`

## M1-06 Messages and the list

**Goal.** What someone writes is on the others' screens at once, in the same order. A long conversation opens at the newest message and never
jumps. The box to write in is M1-07: until then messages come in over the API.

**Depends on:** M1-05

**Done when**

- [ ] `0002_messages.sql` is that of contract 2.
- [ ] `message.send`, `message.list` and `message.show` do what contract 4 and contract 6 ("message.list") say. `message.send` writes
      `message.created`, over HTTP and over MCP. The same nonce twice gives the first message and writes nothing.
- [ ] The rate limit of `message.send` (contract 6) is in place.
- [ ] The message list is that of web-stack ("The message list"), with the parts that are still open in its table: reading downward after a
      jump, new messages while newer pages are missing, and the focused message staying in the page. Build these first.
- [ ] Order, grouping, times, the day line and scrolling follow ui 6. The unread line and opening at it come with M2-01.
- [ ] A public channel you are not in shows its messages and "Join channel". An archived one shows its note, and "Bring it back" for admins.
- [ ] `lib/format` writes all times, days and counts, always in the browser's zone.
- [ ] The demo has the messages of testing 5 for the public channels, as far as this milestone can make them.

**Test**

- Operations: `message.send`, `message.list`, `message.show`
- `events.rs`: `boot_then_stream_misses_nothing`, `a_failed_operation_writes_nothing`.
- Vitest: `applyEvent` for `message.created`, also twice; `lib/format` (testing 3).
- End to end: E1-12
- Screens: `conversation/long`, `conversation/first-message`, `conversation/scrolled-up`, `conversation/empty`, `conversation/long-name`,
  `conversation/not-joined`, `conversation/archived`, `conversation/archived-member`, `conversation/loading`, `conversation/failed`

## M1-07 Write and send

**Goal.** Write, press Enter, and the message is there. Nothing typed is ever lost.

**Depends on:** M1-06

**Done when**

- [ ] The composer is that of ui 5.4, without completions, files and the emoji button. Drafts are kept per conversation.
- [ ] Sending follows ui 6: your message is there at once; "Not sent." with "Try again" and "Delete" after a failure; unsent ones are back after
      a reload.
- [ ] Text over the limit stays in the box, with the count of ui 5.4 under it, and is not sent.
- [ ] A channel you are not in, and an archived one, have no composer: the bars of M1-06 stay in its place.

**Test**

- Vitest: my own message by event and by answer shows once, in either order (testing 3).
- `just speed`: the rows measured in a browser: Enter to shown, my own message, opening the address, switching a channel, the longest task.
- End to end: E1-01, E1-04, E1-09, E1-16, E1-18, E1-19
- Screens: `conversation/sending`, `conversation/not-sent`, `composer/text`, `composer/too-long`. The rows of M1-06 now have the composer in
  them: look at them again.

## M1-08 Message text, edit and delete

**Goal.** Markdown reads well, nothing that a person types can run or crash the page, and a message can be put right or taken back.

**Depends on:** M1-07

**Done when**

- [ ] `message.edit` and `message.delete` do what contract 4 and contract 6 ("Deleting a message") say, and write `message.updated` and
      `message.deleted`. Both also rewrite the message inside its earlier stored events. Reactions, `mentions` and files join that rule with
      their milestones.
- [ ] `lib/markdown` is that of web-stack ("Markdown"), with the marks, sizes and links of ui 6. HTML shows as typed. A picture from
      elsewhere is a link. `:tada:` becomes the character.
- [ ] Message actions are those of ui 5.5: a toolbar on hover and on focus, a sheet after a press of 400 ms on a phone. React and Reply come
      with M2.
- [ ] Editing happens in place: Up in an empty box edits your last message, Enter saves, Esc cancels. Delete asks first. On a
      message with the focus, Up and Down move, E edits and Delete deletes.
- [ ] Others see "(edited)" and the removal at once. Nobody has Edit on another person's message; an admin has Delete.

**Test**

- Operations: `message.edit`, `message.delete`
- Vitest: `lib/markdown` with the table of marks, every string of testing 9.2 and the long runs that must end in 500 ms; `applyEvent` for
  `message.updated` and `message.deleted`.
- Rust: every string of testing 9.2 as a message, a channel name and topic, a handle, a name and a workspace name. A file name (M3-01), a
  search (M3-04), a status (M4-01) and the text of a webhook (M5-07) join with their stories; what the CLI prints with M5-04.
- End to end: E1-10, E1-11
- Screens: `conversation/odd-texts`, `conversation/code`, `conversation/hover`, `conversation/hover-joined`, `conversation/message-menu`,
  `conversation/message-menu-other`, `conversation/editing`, `conversation/delete`, `kit/messages`

## M1-09 A connection that breaks

**Goal.** Wi-Fi that drops, a server that restarts, a laptop that slept for a month: moot says what is going on, comes back by itself
and loses nothing. An accepted message is on disk.

**Depends on:** M1-08

**Done when**

- [ ] The client does all of contract 5 ("What a client must do"): waiting between tries, 35 seconds of silence, `reset` and the
      close codes. The rules for counts are for M2-01.
- [ ] The bars of ui 5.14 show after 3 and after 30 seconds, with "Try now", and "moot was updated." with "Reload" when the version in a
      `ping` differs.
- [ ] A crash in one pane shows "Something broke here" there; the rest goes on.
- [ ] The hourly clean-up of contract 2 removes old events, sessions and invites. The other two rows join in M3-01.
- [ ] Before it migrates a database that has tables, `serve` makes the copy `moot.db.v<number>` as release 8 ("Upgrades") says, with its events
      started over. If the copy fails, nothing changes.
- [ ] `just speed` has the "large" data set, and the rows for the start on it, `client.boot`, `message.send`, `message.list`, the 50 streams and
      the memory.

**Test**

- `events.rs`: `reset`, `disk_full` (its upload half joins in M3-01). `crates/moot`: `kill_9`.
- Rust: the copy before a migration, and going back to it.
- End to end: E0-09, E1-13, E1-14, E1-15
- Screens: `conversation/reconnecting`, `conversation/unreachable`, `conversation/updated`, `conversation/crash`

## M1-10 Command palette, keyboard and plain HTTP

**Goal.** Everything built so far can be done without a mouse, and just as well on `http://` inside an office as on localhost.

**Depends on:** M1-09

**Done when**

- [ ] The palette of ui 5.12 opens with Mod+K; on a phone it is a full page. It has channels, the actions that exist, and "Recent". "Unread"
      comes with M2-01, people with M2-06, and the row that searches messages with M3-04.
- [ ] The keys of ui 7 work for everything that is built. "Keyboard shortcuts" lists those and no others.
- [ ] The focus order, F6, the "Skip to the conversation" link, the names and roles, and the live regions of ui 7 are there.
- [ ] Away from localhost on plain HTTP everything works. "Copy" puts the link on the clipboard, or selects it and says which keys to press.
- [ ] Every row up to M1 is in `screens.ts`, and `MILESTONE` is `M1`.

**Test**

- Vitest: `app/keys` has no two shortcuts that clash in one place.
- End to end: E1-17, E1-20 (its upload step joins in M3-02)
- Screens: `palette/empty`, `palette/typed`, `palette/none`, `shortcuts/default`

## M1-11 Release 0.2.0

**Goal.** Version 0.2.0 is out and runs on the owner's Mac: the first moot that a team can talk on.

**Depends on:** M1-01 to M1-10

**Done when**

- [ ] The gates `ci`, `e2e`, `design` and `security` of M1 are `pass`, and `work/design-review/M1.md` is written.
- [ ] README and CHANGELOG say what works now.
- [ ] testing 11 says how long a pull request waits: measured now, and the goal from here on.
- [ ] `just release 0.2.0` ends without an error (release 6): tag, GitHub release, image, formula.
- [ ] On the owner's Mac the upgrade from 0.1.0 worked: `moot.db.v1` is there, `moot --version` prints `moot 0.2.0`, the service runs, and the
      setup link opens. This is the first real migration.
- [ ] `work/progress.json` has M1 as `released`, `v0.2.0`, in Homebrew.

**Test**

- The smoke check of release 6, step 12.
- By hand on the owner's Mac: set up, invite a second person from another browser, exchange messages.
