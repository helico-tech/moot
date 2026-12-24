# M2 Conversations (0.3.0)

**Goal.** People see at a glance what is new and what is for them, and can talk aside: in a thread, in a private channel, or
one to one.

**At the end a person can** see which channels have something new and which have something for them, mention someone, answer in
a thread, react with an emoji, write a direct message, keep a channel private, and choose per channel what counts.

"contract 5" means section 5 of [contract.md](../../docs/design/contract.md); the same for
[testing](../../docs/design/testing.md), [ui](../../docs/design/ui.md) and [release](../../docs/design/release.md).
Every story also meets "Done means" in [AGENTS.md](../../AGENTS.md).

| Story | | Screens change |
|---|---|---|
| M2-01 | Unread counts and read marks | yes |
| M2-02 | Private channels and their people | yes |
| M2-03 | Mentions | yes |
| M2-04 | Threads | yes |
| M2-05 | Reactions and the emoji picker | yes |
| M2-06 | Direct messages and profiles | yes |
| M2-07 | Notify levels | yes |
| M2-08 | Release 0.3.0 | |

## M2-01 Unread counts and read marks

**Goal.** A channel with something new is bold, and opening it leads to the first message you have not seen.
Reading in one tab clears the others.

**Depends on:** M1-11

**Done when**

- [ ] The story starts with `node scripts/progress.mjs milestone M2 doing`.
- [ ] `channel.mark_read` does what contract 4 says and writes `read.updated` to that person only. The mark moves forward only.
- [ ] `unread_count` is worked out with the query of contract 6. Your own messages never count. The app changes counts in the three ways of
      contract 5 ("What a client must do") and in no other.
- [ ] The app marks a channel read when its newest message is on screen in a visible, focused window, at most once a second (ui 6).
- [ ] The unread line "New" stands above the first new message and stays until you leave. Opening follows ui 6 ("Opening"): at the
      bottom, at the line, or at the message of `?m=`.
- [ ] Sidebar rows look as in ui 5.2: read, unread, selected. Alt+Shift+Up and Down go to the next unread one. The palette has the group
      "Unread".
- [ ] The demo has 128 unread in `#deploys` and 3 in `#website`.

**Test**

- Operations: `channel.mark_read`, also `twice`
- Vitest: `applyEvent` for `read.updated` and for the counts of contract 5, in either order.
- End to end: E1-05, E1-06
- Screens: `conversation/unread`

## M2-02 Private channels and their people

**Goal.** A channel can be kept to the people in it. Nobody else learns that it exists, not even an admin.

**Depends on:** M2-01

**Done when**

- [ ] `channel.add_member` and `channel.remove_member` do what contract 4 says and write `member.joined` with `read.updated`, and
      `member.left`.
- [ ] The dialog "New channel" has the switch "Private" with its hint. A lock stands before the name of a private channel.
- [ ] "Add people" is in the menu ⋯ and in the people pane, with the dialog of ui 5.9. A person's ⋯ in the pane has "Remove from channel", for
      admins and the channel's creator.
- [ ] Leaving a private channel asks first, and says that you can come back only when someone adds you.
- [ ] Someone who is taken out while reading goes to `/` with a toast. The channel, its messages and its name are gone from their browser.
- [ ] A new member can read all of the past.
- [ ] The demo has the private channel `money`.

**Test**

- Operations: `channel.add_member`, `channel.remove_member`
- `access.rs`: `outsider` finds no trace of a private channel through any operation, `client.boot`, the stream or MCP (testing 9.1).
- End to end: E1-08
- Screens: `conversation/private`, `conversation/people-menu`, `channel-new/private`, `channel-add-people/picked`,
  `channel-add-people/everyone`, `channel-leave/confirm`

## M2-03 Mentions

**Goal.** `@ben` reaches Ben: his channel shows a number and the message stands out. Everyone else sees only that there is something new.

**Depends on:** M2-02

**Done when**

- [ ] `0003_threads.sql` is that of contract 2, whole: `reactions` and `mentions`.
- [ ] `message.send` and `message.edit` work out who a message is for by contract 6 ("Mentions in text", "Who a message is for") with the
      reasons `user` and `channel`, and fill `mentions` and `notifies`. `message.delete` removes its rows.
- [ ] `mention_count` is worked out with the query of contract 6. The channel's row shows it as a pill, "99+" above 99. The tab's title has the sum
      of all pills, and the favicon its dot (ui 5.2).
- [ ] A message for you has its own background and bar. Chips are those of ui 6 ("Mentions"): only people the server names; `#name` of a channel
      you may see is a link.
- [ ] The composer completes `@` and `#` as in ui 5.4, with `@channel` last, and has the button `@`.
- [ ] Inside code nothing is a mention.

**Test**

- The table of contract 6 ("Mentions in text"), in Rust and in Vitest (`lib/mentions`), the row `\@anna` in Rust only.
- Rust: the counts for `@channel`, for someone who is not in the channel, and after an edit that adds or removes a name.
- End to end: E2-03
- Screens: `conversation/mentioned`, `composer/at`, `composer/at-channel`, `composer/hash`

## M2-04 Threads

**Goal.** An answer sits beside its question, not in everybody's way. The people in a thread hear about new replies.

**Depends on:** M2-03

**Done when**

- [ ] `message.send` and `message.list` take `thread`. A reply to a reply goes to its root. `reply_count`, `last_reply_at` and `reply_user_ids`
      follow, also after a delete.
- [ ] Events of a reply carry `ThreadState`. A reply counts for the people with the reason `thread` (contract 6), and never makes a channel
      unread.
- [ ] `unread_thread_ids` is worked out with the query of contract 6. "New replies in a thread" leads to them (ui 6, "Threads").
- [ ] The thread pane is that of ui 5.7, at `/c/<channel>/t/<root>`, with a composer and drafts of its own. Between 700 and 1099 px it covers the
      conversation. On a phone it is a page, and going back returns to the same place in the channel.
- [ ] A deleted root with replies stays as "This message was deleted.", and its thread goes on. When its last reply goes, so does the root.
- [ ] "Reply in thread" is in the message actions, and T on a message opens it.
- [ ] The demo has its threads of 14 and of 1, and the one whose root was deleted.

**Test**

- Rust: replies in `message.send`, `message.list` and `message.delete`: root gone, reply to a reply, a thread of another channel, the counts.
- Vitest: `applyEvent` for replies.
- End to end: E2-01, E2-08, E2-09
- Screens: `conversation/thread-open`, `conversation/thread-one`, `conversation/thread-empty`, `conversation/thread-scrolled-up`,
  `conversation/thread-deleted`, `conversation/thread-loading`, `conversation/thread-news`

## M2-05 Reactions and the emoji picker

**Goal.** Say "seen" or "well done" without a message.

**Depends on:** M2-04

**Done when**

- [ ] `message.react` and `message.unreact` do what contract 4 says and write `reaction.added` and `reaction.removed`. Doing it twice writes
      nothing. At most 20 different emoji on one message. Deleting a message removes its reactions.
- [ ] Chips are those of ui 6 ("Reactions"): yours stand out, the names are readable, and on a phone a long press lists them.
- [ ] The picker is that of ui 5.6, opened from the toolbar, the "add" chip and the composer. The whole set loads when it is first needed.
- [ ] The composer completes `:ta` (ui 5.4).
- [ ] The phone sheet of a message starts with its six emoji. R on a message opens the picker.
- [ ] The demo has the message with 12 reactions, two of them Mia's.

**Test**

- Operations: `message.react`, `message.unreact`, also `twice`
- Vitest: `applyEvent` for `reaction.added` and `reaction.removed`, each also twice; `lib/emoji`: search by name, order of results.
- End to end: E2-02, E2-10
- Screens: `conversation/reactions`, `emoji/open`, `emoji/found`, `emoji/none`, `composer/emoji`

## M2-06 Direct messages and profiles

**Goal.** Write to one person or a few, and see who somebody is.

**Depends on:** M2-05

**Done when**

- [ ] `dm.open` does what contract 4 and contract 6 ("Direct messages") say. The same people always get the same conversation, also when two
      open it at once. A new one writes `channel.created` and `read.updated`.
- [ ] Every message in a direct message is for the others in it (reason `dm`), so it shows as a pill.
- [ ] The sidebar has "Direct messages" with the order and the limit of ui 5.2. Others see a new one once it has a message. "New message" is the
      dialog of ui 5.9 and has Mod+Shift+K.
- [ ] The profile pane is that of ui 5.8. A name, an avatar or a mention anywhere opens it. Presence in it comes with M4-02, "Edit profile" with
      M4-01.
- [ ] The palette finds people, and opens the conversation with them.
- [ ] On a phone the back arrow carries the sum of the other pills.
- [ ] The demo has the direct messages of testing 5, without files.

**Test**

- Operations: `dm.open`, also `twice`
- `access.rs`: a direct message does not exist for anyone who is not in it.
- End to end: E2-04
- Screens: `direct/one`, `direct/several`, `direct/long-name`, `direct/right-to-left`, `message-new/empty`, `message-new/picked`,
  `profile/other`, `profile/me`, `profile/long-name`, `profile/bot`, `profile/deactivated`, `conversation/back-count`

## M2-07 Notify levels

**Goal.** A busy channel can be made quiet without leaving it.

**Depends on:** M2-06

**Done when**

- [ ] `channel.set_notify` does what contract 4 says and writes `notify.updated` to that person only.
- [ ] The bell in the header has Every message, Mentions and Nothing. Its icon is bell-off for Nothing.
- [ ] A channel on Nothing shows neither pill nor bold (ui 5.2, "Quiet"). The server still counts.
- [ ] The rule of contract 6 ("Who is notified") is one function in the server, with its table as its test. M4-03 sends pushes by it.
- [ ] Every row up to M2 is in `screens.ts`, and `MILESTONE` is `M2`.
- [ ] The demo has `#random` on Nothing, with new messages.

**Test**

- Operations: `channel.set_notify`
- Vitest: `applyEvent` for `notify.updated`, also twice.
- End to end: E2-07
- Screens: `conversation/notify-menu`

## M2-08 Release 0.3.0

**Goal.** Version 0.3.0 is out and runs on the owner's Mac.

**Depends on:** M2-01 to M2-07

**Done when**

- [ ] The gates `ci`, `e2e`, `design` and `security` of M2 are `pass`, and `work/design-review/M2.md` is written.
- [ ] README and CHANGELOG say what works now.
- [ ] `just release 0.3.0` ends without an error (release 6): tag, GitHub release, image, formula.
- [ ] On the owner's Mac: upgraded with Homebrew, `moot --version` prints `moot 0.3.0`, the service runs, and the messages from 0.2.0 are there.
- [ ] `work/progress.json` has M2 as `released`, `v0.3.0`, in Homebrew.

**Test**

- The smoke check of release 6, step 12.
