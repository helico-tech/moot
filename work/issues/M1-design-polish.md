# What the design review of M1 left: minor and polish

**Found in** the review of M1, [M1.md](../design-review/M1.md). **Pick up with** the next story that touches the file.

136 problems are left. None is a blocker or major: the three majors that are open are in the record, and wait for the owner.
An id names the round and the finding; several ids are one problem that was found more than once. Where a line says that
ui.md changes, or the words are those of ui.md, section 8, change the page in the same commit. When a problem is fixed, take
its line out, and delete this file with the last one.

Three have a time: R1-118 and R2-81 before the release of 0.2.0, and R1-99 before replies and reactions (M2) come into a message.

## Server

- **`moot-server/src/ops/message.rs`, send** (minor; R1-99). Who left a private channel gets their own message in it back by
  sending its nonce again to another channel. **Do:** After `message_with_nonce` answer 404 unless `can_read` holds for the
  channel of that message. Do not filter the look-up: the unique index would then give a 500. With a test, and half a
  sentence in contract.md. **Before replies and reactions (M2) and files (M3) come into that answer**
- **`moot-server/src/mcp.rs`, admit** (minor; R1-103). The limit of 30 seconds for a body does not cover `/mcp`: with a valid
  token a request that is never finished stays open. **Do:** Read the body there with the same limit, and add it to
  `an_unfinished_request_is_given_up`.

## Tests and pictures

- **`tests/it/ops/auth.rs`** (minor; R1-104). No test sees that a hash is really made for an unknown handle (testing 9.5).
  **Do:** A test that fails without the hash.
- **`tests/it/ops/auth.rs`** (minor; R1-105). No test sees which cookie wins when one signs in over an older session. **Do:**
  Move the clock over an hour, sign in as somebody else, and look at the cookie.
- **`e2e/live.spec.ts`** (minor; R1-113). Tests leave `/kit/lists` while its scripts load, which can fail in WebKit now and
  then. **Do:** Wait until that page is quiet, as `fixtures.spec.ts` does.
- **`api/connect.test.ts`** (minor; R1-116). Three rules of contract.md, section 5, have no unit test: offline, online, and a
  tab that is shown again. **Do:** One case with those events.
- **`e2e/people.spec.ts`** (minor; R1-117). The test of people that do not load does not look at the filter and the first
  row, which stay. **Do:** Expect both.
- **setup, "moot is already set up"**, every size and theme (minor; R1-119). The state is built, and has no row in the
  catalogue and no picture. **Do:** Add `setup/done` to ui.md, section 10, and to `screens.ts`.
- **conversation/code**, desktop, both themes (polish; R1-135). No picture shows the copy button. **Do:** Put the mouse on
  the block.

## Pages and the release

- **CHANGELOG.md** (minor; R1-118, R2-82). Nothing says that one can edit, delete and copy a message, or that Markdown works,
  and `message.edit` and `message.delete` are not named. **Do:** Two lines, and the two names. **Before the release**: the
  release notes are made from it.
- **GitHub Actions, ci** (minor; R2-81). No run on GitHub has the fixes of this review yet. The last one, on 936c318, failed
  on R1-100 and R1-101. **Do:** Look at the run of the push that brings this record. **Before the release**:
  `scripts/release.sh` stops without a green one.
- **M1-11** (minor; R2-83). moot is not installed on the owner's Mac any more, so the release cannot upgrade it from 0.1.0 as
  the epic says. Homebrew is managed by Nix there, and moot must be on that list. **Do:** Install 0.1.0 again first, or say
  in M1-11 that it was a new install.
- **work/queue.md** (polish; R2-86). M0's issue stands under M1. **Do:** Move it to M2 in the release story, and take out
  what M1 has fixed.
- **docs/design/contract.md, "Line"** (polish; R1-129). It says that white space is joined first and hidden characters go
  next; the code does it the other way round. **Do:** Turn the sentence round.
- **AGENTS.md, docs/architecture.md** (polish; R1-130). They name `files` and `push` as if they were there. **Do:** "from M3"
  and "from M4".
- **docs/design/testing.md, 4.1** (polish; R2-84). It says 4 workers; it is 4 in CI and 2 on one's own machine. **Do:** Say
  so, and why.
- **docs/design/testing.md, 5** (polish; R2-85). The demo writes more than its people straight into the store. **Do:** Name
  `#general`, its members and Noor.

## What the app does

- **every dialog, sheet and menu**, desktop and phone (minor; R2-61, R3-31, R4-31). On the first page of a tab Back leaves
  moot in place of closing what is open, and what was typed is lost. **Do:** An entry in the history when a layer opens.
  `app/back.ts` names this limit.
- **signin/empty, invite/empty**, every size and theme (minor; R1-84, R2-63, R3-39, R4-32). On a slow line the first visit is
  a white page for 8 to 9 seconds. **Do:** The mark in the HTML itself, and the signed-out pages without the rest of the app.
- **settings/workspace**, desktop (minor; R1-87, R2-62, R3-36, R4-37). A changed name that is not saved is dropped without a
  word. **Do:** "Leave without saving?", as ui.md, section 8, has it.
- **settings/workspace**, desktop light (minor; R4-39). A double click on "Save changes" saves twice, with two toasts.
  **Do:** No second press until the field changes; one toast for one text.
- **signin/empty**, every size and theme (minor; R1-86, R2-70, R3-43, R4-38). `/login` shows the form to somebody who is
  signed in. **Do:** Go on to the messages.
- **invite-people/created**, desktop (minor; R2-73, R3-45, R4-51). A link that was never copied is lost without a word on
  Done or Esc. **Do:** Ask first, or make Copy the main button. ui.md says that Esc always closes the top layer: decide
  there.
- **conversation/long, conversation/scrolled-up**, desktop (minor; R1-88, R3-37, R4-34). Home and Page Up scroll and leave
  the focus behind; the next arrow key jumps back. **Do:** Start from the message in view.
- **conversation/scrolled-up**, desktop (minor; R2-64, R3-33, R3-38). After "Jump to latest" the focus is not in the message
  box, also after Esc. **Do:** Give it the focus, but not on a touch screen.
- **conversation/long**, desktop (minor; R2-65). A press on the row of the open channel leaves the focus there. **Do:** The
  message box gets it, as when a channel opens.
- **channel-leave/undo**, desktop (minor; R2-66, R3-40, R4-41). While one leaves, "You’re looking at" and "Join channel" show
  for a moment. **Do:** Go to the other conversation at once, or keep the page as it is.
- **channel-leave/undo**, desktop light (polish; R3-42). "Undo" puts the channel back and does not open it. **Do:** Open it.
- **conversation/unreachable**, every size and theme (minor; R2-67). "Try now" does not show that it was taken. **Do:**
  "Reconnecting…" for at least 500 ms.
- **conversation/not-sent**, every size and theme (polish; R1-89, R3-41). Each unsent message needs its own "Try again", and
  nothing in the sidebar says that some wait. **Do:** One press for all of a channel, and a mark on its row.
- **conversation/archived**, every size and theme (minor; R2-68). When somebody archives the channel you write in, your text
  goes away and nothing says that it is kept. **Do:** Say so, or show it with Copy; the focus to the page.
- **settings/list**, desktop light (minor; R3-32). Settings opened without a connection says "Something broke here", and does
  not come back by itself. **Do:** The words for a lost connection, and try again when it is back.
- **conversation/scrolled-up**, desktop light (minor; R4-33). Nothing says that older messages are on their way. **Do:**
  Skeleton messages after 150 ms, in room kept for them.
- **channel-archive/confirm, conversation/delete**, every size and theme (minor; R4-35). The error of a confirmation is a
  toast over its corner; three of them cover the question. **Do:** A form notice in the confirmation.
- **conversation/hover**, desktop, both themes (minor; R4-40). The header cuts the toolbar of the first message in view in
  half. **Do:** `scroll-margin-top` of 16 px.
- **conversation/code**, desktop, both themes (minor; R4-42). A wide code block or table is a Tab stop without a name of its
  own. **Do:** `role="region"` with "Code" or "Table" on the part that scrolls.
- **`app/boot.ts`, signOut**, every size and theme (minor; R1-107). When the answer to signing out is lost, "You were signed
  out." shows, and drafts stay in the browser. **Do:** Keep `leaving` unless the server refused, with a test.
- **`conversation/channels.ts`**, every size and theme (minor; R1-110). A channel you left shows its old name until the list
  is read. **Do:** Lay what the events know over the list.
- **`conversation/Messages.tsx`, wrote**, every size and theme (minor; R1-111). Who once wrote at the end can later be taken
  away from what they read. **Do:** Clear `wrote` when there is nothing newer.
- **conversation/unreachable**, every size and theme (minor; R1-127). The line shifts while the seconds count down. **Do:**
  `tabular-nums`.

## Signing in and the first minutes

- **signin/wrong-password**, phone (minor; R3-52, R4-45). Nothing says what a handle looks like, or whom to ask when one
  forgot it or the password. **Do:** A hint under Handle, and one line of help.
- **invite/handle-taken**, every size and theme (polish; R2-02, R3-53, R4-10). "That handle is taken." does not say what to
  do. **Do:** "Try another one.", or name a free one. Together with R4-44.
- **invite/empty**, phone (polish; R2-79). "Tom B. Okafor" becomes `tom-b.-okafor`. **Do:** Leave out full stops in
  `lib/handle.ts`.
- **setup/empty**, every size and theme (polish; R4-43). "Ødegård" becomes `degard`. **Do:** ø, æ, ß, ł, đ and þ to o, ae,
  ss, l, d and th.
- **signin/signed-out**, every size and theme (polish; R2-50). One has to type the handle again. **Do:** Fill it in, and give
  Password the focus.
- **channel-new/taken, invite/handle-taken**, every size and theme (polish; R1-40, R2-26). A red border and a blue ring
  compete round one field. **Do:** The ring in `--danger` while there is an error, in ui.md, section 4, too.
- **signin/wrong-password**, phone, both themes (polish; R1-03, R3-20). The icon of the notice is 16 px and those of the
  fields 20 px, so the texts do not line up. **Do:** 20 px on a phone.
- **setup/no-token**, every size and theme (polish; R2-03). It does not say where the server printed the link. **Do:** "in
  its terminal or log".
- **setup/bad-token, setup/no-token**, every size and theme (polish; R2-49, R3-19). The command is as grey as its sentence
  and cannot be copied with a press. **Do:** A copy field.
- **setup/no-token**, desktop (polish; R4-52). The command does not work as written for a server started with `--data`.
  **Do:** One sentence about it.
- **#general after joining**, phone (minor; R2-75, R3-47, R4-46). The first screen does not say which workspace this is, or
  that joining worked. **Do:** Say it once after joining, or a second line under the channel's name.
- **start of #general**, phone (minor; R1-98, R2-77, R3-48, R4-47). "Invite people" is the loudest button for somebody who
  was just invited. **Do:** The blue button only while you are alone.
- **#general**, desktop (minor; R2-78, R3-49, R4-49). The owner does not see that somebody joined. **Do:** A quiet line, or a
  short notice.
- **invite-people/empty**, desktop (polish; R1-96, R4-50). The dialog does not say that one makes a link and sends it
  oneself. **Do:** One line under the title.
- **settings/list**, desktop (polish; R3-54). There is no place for one's own name and password. **Do:** Comes with the
  account page, M4; ui.md says so.
- **composer**, phone (minor; R3-50, R4-48). Typing @ suggests nobody, and one cannot answer a message. **Do:** Comes with
  mentions and threads, M2.

## Home, menus and the palette

- **home/workspace-menu, palette/empty**, every size and theme (minor; R1-16, R2-07, R2-56, R4-13, R4-26). "Keyboard
  shortcuts" has the icon of a notice. **Do:** A small keyboard, in the house style.
- **home/workspace-menu, palette/empty**, phone, both themes (minor; R1-17, R2-34, R3-51, R4-14). "Keyboard shortcuts" is
  offered on a phone. **Do:** Leave it out on a touch screen, in ui.md too.
- **home/default, palette/empty**, every size and theme (polish; R1-46, R2-04, R2-33). The plus means "New channel" and
  "Invite people", the magnifier the search box and "Browse channels". **Do:** One meaning for each icon. ui.md, 5.2, draws
  them so: change it there.
- **home/loading**, phone, both themes (minor; R2-05, R2-52, R4-05, R4-22). The skeleton rows are 4 px further right than the
  rows that come. **Do:** A block of 16 px, the line from x 44.
- **home/failed**, desktop, both themes (polish; R2-08, R4-11, R4-27). The place of your row stays as an empty box under a
  line. **Do:** Leave the line out, or keep the still shapes in it.
- **home/first-day**, phone, both themes (polish; R1-11, R4-15). Nothing stands out as the first step. **Do:** Let "Invite
  people" stand out while you are alone.
- **home/workspace-menu**, phone, both themes (polish; R2-57, R3-26). The words in a menu sheet start at x 48, in the list
  behind it at x 44. **Do:** The same gap of 8 px.
- **shortcuts/default**, every size and theme (polish; R1-49). The keys are small and grey in the one place that is about
  keys. **Do:** `--text`, in a larger size.
- **shortcuts/default**, phone, both themes (polish; R2-43). The cross ends 4 px before the edge of the keys. **Do:** Move it
  4 px out.
- **shortcuts/default**, every size and theme (polish; R2-44). "Next, previous area" is a word of the makers. **Do:** "part
  of the window".

## The conversation

- **conversation/first-message, conversation/scrolled-up, conversation/odd-texts**, desktop, both themes (polish; R1-18,
  R1-21, R2-10, R4-02, R4-18). The list ends in half a line on the border of the message box. **Do:** The 8 px fade of the
  phone, in ui.md, section 6, too.
- **conversation/odd-texts, conversation/first-message**, phone, both themes (polish; R2-15, R4-17). "Jump to latest" covers
  two lines. **Do:** Draw it 32 px high in its 44 px.
- **conversation/first-message**, every size and theme (minor; R1-15, R2-06). An Arabic name stands 2 px higher than its
  time. **Do:** Perhaps a `unicode-range` on "Inter fallback" in `tokens.css`: the letters come from Arial there. Not tried.
- **conversation/long-name**, every size and theme (minor; R2-09). Arabic initials stand 2 px below the middle of the face.
  **Do:** Look at it with R2-06.
- **conversation/people**, every size and theme (polish; R1-28, R2-20). An Arabic name looks smaller and lighter than the
  others. **Do:** Look at it with R2-06.
- **conversation/long-name, kit/messages**, phone, both themes (minor; R3-09, R4-12). After a name that is cut the time
  stands 14 px away, not 8. **Do:** Let the name be as wide as what shows.
- **conversation/empty**, every size and theme (polish; R1-19, R2-12, R4-16). The start of a channel without a topic says
  only its name. **Do:** One dim line that leads to "Edit channel".
- **conversation/not-joined**, phone, both themes (polish; R2-11). The sentence breaks before "at". **Do:** Break before the
  name.
- **conversation/not-joined**, every size and theme (polish; R4-20). The bar does not say what joining gives you. **Do:**
  "Join to write here.".
- **conversation/archived-member**, every size and theme (polish; R4-21). The bar does not say who can bring the channel
  back. **Do:** "An admin can bring it back.".
- **channel-archive/confirm**, every size and theme (polish; R1-41, R2-27). The question does not say that an admin can undo
  it. **Do:** The same sentence.
- **conversation/archived**, light, both sizes (polish; R3-28). The bar has a fainter line than the message box. **Do:**
  `--border-strong`.
- **conversation/message-menu**, phone, both themes (minor; R1-27, R2-16, R3-02). The sheet covers the message that it is
  about. **Do:** Scroll the message clear of it, or show its first line in the sheet.
- **conversation/code, kit/messages**, desktop and phone (minor; R2-14, R3-01, R3-08). A long line of code stops in the
  middle of a letter. **Do:** A fade at the side where there is more.
- **conversation/delete, kit/confirm**, dark, both sizes (minor; R3-03, R3-21). The bar of the quote can hardly be seen.
  **Do:** `--control` in a dialog.
- **conversation/failed-unsent**, every size and theme (polish; R1-23). Two buttons "Try again" look the same and do
  different things. **Do:** A quieter one beside "Not sent.".
- **conversation/not-sent, conversation/failed-unsent**, every size and theme (polish; R2-17, R2-19). "Delete" stands twice
  as far from "Try again" as that from "Not sent.". **Do:** More even gaps.
- **conversation/long**, every size and theme (polish; R3-04). A large emoji stands tight under the name. **Do:** 2 to 4 px
  above it.
- **conversation/reconnecting**, every size and theme (polish; R3-05). The bar ends without a line, through the first
  message. **Do:** A 1 px line below it.
- **conversation/unreachable**, every size and theme (polish; R1-31, R3-06). "Try now" looks like the end of the sentence.
  **Do:** Underline it, in ui.md too.
- **conversation/channel-menu**, phone, both themes (polish; R1-30, R2-24). The ground of the open ⋯ touches the edge of the
  screen. **Do:** 36 px in its 44 px.
- **conversation/crash**, phone, both themes (polish; R1-32). "Reload the page" has no button. **Do:** "Reload" when "Try
  again" has failed once.
- **composer/too-long**, phone, both themes (polish; R2-25). The box shows the start of the text and not where it is too
  long. **Do:** Keep it at the caret; look first whether only the picture differs.
- **conversation header**, phone (polish; R2-76). Nothing shows that the channel's name opens the list of people. **Do:** The
  number of people, or a small arrow.
- **conversation/first-message**, every size and theme (polish; R4-19). People close together have the same colour of face.
  **Do:** Other ids in the demo, or another rule.
- **conversation/people**, dark, all sizes (polish; R1-134, R2-21). The circle round the plus can hardly be seen. **Do:**
  `border-input`.
- **conversation/people, channels/default**, desktop and phone (minor; R1-69, R2-54, R4-23). The search field starts 12 px
  under the header here and 24 px there. **Do:** One distance.
- **conversation/message-menu, invite-people/created**, phone (polish; R2-80). The day is written as in Europe and the hour
  as in America. **Do:** One way for both.

## Channels, invites and settings

- **channel-edit/default**, desktop and phone (minor; R1-35, R2-23, R4-03). The topic does not fit in its field of one line.
  **Do:** The text box that grows, up to three lines.
- **channel-leave/undo**, phone, both themes (minor; R1-36, R2-22, R4-28). The toast touches the word "Channels". **Do:** As
  wide as the search box.
- **invite-people/created, invite-people/local, kit/controls**, every size and theme (minor; R1-33, R2-31, R2-42, R4-01).
  "Copy" does not end at the edge of its field, and the address is cut beside empty room. **Do:** Put it against the edge,
  and give the address the room.
- **invite-people/created**, dark, both sizes (minor; R1-34, R2-32). The field with the link has the ground of the dialog.
  **Do:** `--bg` in a dialog, or another `--code`.
- **invite-people/created**, every size and theme (polish; R1-38). Copy is quieter than Done. **Do:** Copy as the main
  button.
- **invite-people/local**, every size and theme (polish; R1-37). "Anyone with this link" stands beside "works only on this
  computer". **Do:** Another sentence for this case.
- **invite-people/empty**, desktop, both themes (polish; R1-39). The two rows of choices are not equally wide. **Do:** One
  width.
- **invite-people/local, kit/overlays**, phone, both themes (minor; R4-04, R4-07). The notice has more room below than above.
  **Do:** Let the 44 px of its link reach into the padding.
- **kit/overlays**, phone, both themes (polish; R4-08). Two sizes of icon in one notice. **Do:** One size.
- **settings/invites**, desktop (minor; R2-74, R3-46). Two invites of one person look the same. **Do:** When each was made,
  in the row and in the question. Together with R4-30.
- **settings/invites-empty**, every size and theme (polish; R1-54, R3-13). "Create a link" and "New invite" are one thing.
  **Do:** One word for it, in ui.md, section 8.
- **settings/invites**, phone, both themes (minor; R1-52, R1-70, R2-53, R3-12, R3-24, R4-24). The ⋯ of a row stands 12 px
  further in than the chevrons and the ⋯ of a header. **Do:** Let its 44 px reach past the row.
- **settings/list**, desktop, both themes (minor; R1-50, R1-71, R1-133, R2-55, R3-11, R3-25). The title is "Settings", the
  row "On this device", and a heading says it again. **Do:** "On this device" as the title, without the heading; a phone
  keeps "Settings".
- **settings/workspace**, desktop, both themes (polish; R1-55). The row "Workspace" stands under the label "Workspace".
  **Do:** "General", in ui.md too.
- **settings/workspace**, every size and theme (minor; R1-72, R1-125). "Save changes" is 16 px below its field, 24 elsewhere.
  **Do:** 24 px.
- **channels/none**, every size and theme (minor; R1-45, R2-30, R3-29). No sentence says what to try. **Do:** "Try fewer or
  other words.", in ui.md, section 8, too.
- **channels/loading**, every size and theme (polish; R1-47). The skeleton lacks the lines between the rows. **Do:** Draw
  them.
- **channels/archived**, every size and theme (polish; R1-48). An archived channel looks like the others but for its tag.
  **Do:** `--text-dim` for the name.
- **channels/archived**, every size and theme (minor; R2-28). The word in the tag stands 1 to 2 px too high. **Do:** On the
  line of the name.
- **settings/invites, channels/default**, every size and theme (minor; R1-51, R2-29). The numbers in the second line of a row
  are not tabular. **Do:** `tabular-nums` in `list-row`.
- **channels/default, settings/invites**, every size and theme (polish; R2-58, R3-27). The button for a new one is in the
  header here and above the list there. **Do:** One place, in ui.md.

## The kit

- **kit/overlays**, desktop, both themes (minor; R1-57, R2-35, R4-06). The buttons of open menus are drawn at rest. **Do:**
  `--hover` behind them.
- **kit/overlays**, phone, both themes (minor; R1-59). The palette is drawn as on a desktop. **Do:** Draw it as the page that
  it is there.
- **kit/overlays**, desktop, both themes (minor; R2-37). The palette has no cross and no ring, and another gap than the real
  one. **Do:** Use the real one.
- **kit/lists**, every size and theme (minor; R1-61). The captions of the states stand between two rows. **Do:** 4 to 8 px
  under their own.
- **kit/lists**, every size and theme (minor; R2-38). The skeleton "In the sidebar" is not the one of the app. **Do:** On
  `--sidebar`, with its blocks.
- **kit/lists**, every size and theme (minor; R2-39). No gap above "Browse channels". **Do:** 8 px.
- **kit/messages**, every size and theme (polish; R1-66, R2-46). There is no joined message. **Do:** Add one, and spread the
  times under "Your own".
- **kit/messages**, every size and theme (minor; R2-45). A rule stands 4 px above the table and looks like its border.
  **Do:** 8 px round it, and its look in ui.md, section 6.
- **kit/messages**, phone, both themes (polish; R2-47). The text of the edit box starts at 17 px, its buttons end at 8.
  **Do:** 12 px, as in Anatomy.
- **kit/messages**, phone, both themes (polish; R3-10). The tag "Bot" stands 1 px too high. **Do:** 1 px down.
- **kit/confirm**, every size and theme (polish; R1-67). What will happen is as grey as the quote. **Do:** The sentence in
  `--text`.

## Also in M0's issue

These stand in [M0-design-polish.md](M0-design-polish.md) too, with what to do. Take the line out of both.

- **channel-new/empty, invite-people/empty, palette**, desktop (minor; R3-35, R4-36). A double click opens a dialog and
  closes it again. **There:** R2-42.
- **setup/errors, invite/handle-taken, settings/workspace, kit/dialog**, every size and theme (polish; R1-12, R1-64, R1-132,
  R2-01, R3-14). The focus ring fills the 4 px between a field and its label or error. **There:** R1-16.
- **no-ui/page**, every size and theme (minor; R1-53, R1-73, R2-51, R3-15, R3-23, R4-25). The pieces of code have no line,
  and the text starts 4 px lower than on the other pages. **There:** R1-13. The 4 px are new.
- **kit/controls**, desktop, both themes (polish; R2-41, R4-09). A loading button without an icon has 4 px at its sides.
  **There:** R1-01.
- **kit/controls**, every size and theme (minor; R1-62). The error of a check box starts under the box and not under its
  label. **There:** R1-02.
- **kit/controls**, every size and theme (minor; R2-40). The choices of a radio group are unevenly spaced after one with a
  hint. **There:** R1-03.
- **kit/dialog**, phone, both themes (minor; R3-16). The gap above "Private" is larger than the others. **There:** R2-09.
- **kit/confirm**, phone, both themes (polish; R3-22). Wrapped buttons of one group are hard to tell from the next group.
  **There:** R3-20.
- **kit/foundations**, desktop, both themes (polish; R1-65, R3-17). Two notes break early, and their names stand at another
  height. **There:** R1-69.
- **kit/foundations**, every size and theme (polish; R3-18). The eight colours of the faces are missing. **There:** R2-25.
