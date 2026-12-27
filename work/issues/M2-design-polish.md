# What the design review of M2 left: minor and polish

**Found in** the review of M2, [M2.md](../design-review/M2.md). **Pick up with** the next story that touches the file.

212 problems: 104 minor and 108 polish, and what three fixes left over. The three open majors and the disputed R3-21 are
not here: they wait for the owner, in "Open" of M2.md.

An id names the round and the finding; several ids are one problem that was found more than once. The table in M2.md has
every finding of the review with its result. Some of these are also in [the issue of M1](M1-design-polish.md): take the
line out of both. Where a line says that ui.md changes, or the words are those of ui.md, section 8, change the page in
the same commit. When a problem is fixed, take its line out, and delete this file with the last one.

## Server

- **`moot-server/src/text.rs`, emoji** (minor; R1-153). A reaction may be made of characters that cannot be seen or that
  turn the direction of text. **Do:** Refuse what `text::line` strips, keep U+200D, U+FE0F and the tag characters, and
  change the row "emoji" in contract.md.
- **docs/design/contract.md, `channel.archive`** (minor; R1-159). It says that all else that writes to an archived
  channel is `conflict`; `channel.set_notify` is allowed there. **Do:** Add "its notify level can be set".

## Tests and pictures

- **docs/design/testing.md, 1 and 11** (minor; R1-160). The browser tests take 5.5 minutes on GitHub, and the page says
  5. **Do:** Split the job in two, or measure again and write the new numbers.
- **`Direct.tsx`, `NewMessage.tsx`** (minor; R1-161). Only one of the texts at the start of a direct message has a test,
  and the bot's hint has none. **Do:** Test it with one person, several, a bot and yourself.
- **`conversation/channels.ts`, takesText** (minor; R1-162). No test has a conversation of several people of whom one is
  deactivated. **Do:** One of two, and two of two, in `directs.test.ts`.
- **`conversation/directs.test.ts`** (polish; R1-173). That the sum leaves out an archived channel has no test. **Do:**
  Add an archived one, and one without `me`.
- **direct/right-to-left**, desktop and phone, both themes (polish; R1-71). The picture has no right-to-left message in
  it. **Do:** Send one or two before the picture, one with a Latin word in it.
- **direct/one**, desktop and phone (minor; R1-169). No picture shows a status text in the header of a direct message.
  **Do:** Open one with Priya, or give Tom a status in the demo.
- **WebKit** (minor; R1-171). The cause of its "ResizeObserver loop" is not known. **Do:**
  [resize-loop-webkit.md](resize-loop-webkit.md)

## For the release and for M3

- **M2-08** (minor; R1-172). moot is not installed on the Mac that the release story upgrades. **Do:** Install it from
  the tap, and check that the data of 0.2.0 is found.
- **work/queue.md** (polish; R1-182). Four issues stood "with M2" and its stories are done. **Do:** Move what stays open
  to M3 in the release commit.
- **first screen's JavaScript** (polish; R1-183). 331.8 of the 340 KB are used, with M3-02. **Do:** Before the picture viewer
  or search load a part later. Not the panes People and Profile with `late`: it saves 1.3 KB, and the pane then does not
  get the focus when it opens.

## What the app does

- **home/loading, signin/empty**, desktop, both themes (minor; R1-129, R2-78, R3-97, R4-92). On a slow line the first
  visit is an empty page for 9 seconds. **Do:** The mark in `index.html` itself, in both themes; load later what the
  signed-out pages do not need.
- **signin/empty**, desktop, light (minor; R1-135, R2-74, R4-93). `/login` shows the form to somebody who is signed in.
  **Do:** Go on to the messages, or the page "You’re already in".
- **setup, "moot is already set up"**, desktop (polish; R4-110). Its button says "Sign in" to somebody who is signed in.
  **Do:** "Open moot".
- **channel-edit/default, channel-new/empty**, desktop, light (minor; R3-96, R4-89). A double click on a button that
  opens a dialog or a menu opens it and closes it again. **Do:** Ignore a press beside it, and a second press on the
  button, in the first 400 ms.
- **channel-new/empty**, desktop, light (minor; R3-101). Back and Esc throw away what was typed in a dialog; a press
  beside it does not. **Do:** Keep it until it is sent or cancelled, or ask.
- **channel-new/private**, desktop, light (minor; R1-131, R4-88). Enter on the switch Private turns it off again and
  does not send the form. **Do:** In a form Space turns a switch or check box and Enter sends.
- **channel-new/taken**, desktop, light (minor; R1-137). With a name and a topic that are both too long only the name
  gets an error. **Do:** Check both before sending.
- **settings/workspace**, desktop, light (minor; R1-132, R2-75). A changed workspace name that is not saved is dropped
  without a word. **Do:** "Leave without saving?", as ui.md, section 8, has it.
- **settings/workspace**, desktop (minor; R2-81). The error of a form pushes its button away from under the mouse.
  **Do:** Put the notice between the fields and the button, or keep room for it.
- **conversation/delete**, desktop, light (minor; R3-98, R4-90). Every failure says "That didn’t work. Try again.",
  three times when three things fail, and the error of a confirmation is outside it. **Do:** Name what failed, say when
  there is no connection, show equal toasts once, and put the error in the confirmation.
- **conversation/editing**, desktop, light (minor; R4-91). When an edit cannot be saved its box says nothing; the toast
  is far away. **Do:** "Not saved." in the box.
- **invite/empty, channel-new/empty**, desktop and phone, light (minor; R1-144, R3-100). Without a connection a form
  says only "That didn’t work." **Do:** "moot didn’t answer. Check your connection and try again."
- **conversation/unreachable**, desktop, light (minor; R3-99). "Try now" does not show that it was taken. **Do:**
  "Reconnecting…" for at least 500 ms.
- **settings/list**, desktop (minor; R2-77). Settings opened without a connection says "Something broke here", and stays
  so. **Do:** The words for a lost connection, and try again when it is back.
- **conversation/scrolled-up**, desktop (minor; R2-79). Nothing says that older messages are on their way. **Do:** A
  spinner or two skeleton messages in room kept for them.
- **channel-leave/undo**, desktop, light (minor; R3-106, R4-87). Leaving a channel shows nothing, or "Join channel",
  until the server answers. **Do:** Go at once, and come back with a toast when it is refused.
- **channel-leave/undo**, desktop, light (minor; R2-76, R4-96). "Undo" after leaving loses the notify level and does not
  open the channel. **Do:** Put both back.
- **channels/default**, desktop, light (minor; R1-133, R3-104, R4-95). "Browse channels" opens with the focus on the
  page. **Do:** The search field gets it, but not on a touch screen.
- **channels/archived**, desktop, light (minor; R3-102). Back to the channel browser turns "Show archived" off. **Do:**
  Keep it and the search in the address.
- **conversation/not-joined**, desktop, light (minor; R3-105). F6 skips the bar with "Join channel". **Do:** Count the
  bar as the area of the message box.
- **profile/other**, desktop (minor; R2-83). "Message" in the profile of whom you are talking to leaves the focus on the
  header. **Do:** The message box gets it.
- **profile/other**, desktop, light (polish; R3-107). A profile opened from a thread has no way back to it but the
  browser's. **Do:** A back arrow, "Back to thread".
- **`People.tsx`, `RightPane.tsx`** (minor; R1-157). After a profile opened from the people list is closed, Back opens
  the list again. **Do:** Go back two entries, or let the row replace its entry.
- **`app/boot.ts`, goHome** (minor; R1-158). On a phone the first Back after leaving a private channel can stay on the
  list. **Do:** Go back one step when the entry came from `/`, and test it with the event first.
- **conversation/thread-open**, phone, light (polish; R2-96). "Reply in thread" does not put the cursor in the reply
  box. **Do:** Give it the focus.
- **conversation/long**, phone, light (minor; R4-94, R4-108). On a touch screen a blue frame stands round a message
  after typing in its thread and going Back. **Do:** No ring when the last thing was a touch; look on a real phone.
- **`conversation/channels.ts`, `Palette.tsx`** (minor; R1-154). Alt+Shift+Down and "Unread" pass over a channel whose
  only news is a reply for you. **Do:** Count it as unread, or write the exception in ui.md, 5.2 and 7.
- **`api/notify.ts`** (minor; R1-155). A notify level that changes while another change is on its way can end up wrong
  in this tab. **Do:** Let `notify.updated` set what the server has, with the tests.
- **`api/messages.ts`, catchUp** (minor; R1-156). A jump during the catching up after a join is undone. **Do:** Cancel
  the queries of that list first, with a test.
- **`NotifyMenu.tsx`** (polish; R1-179). The bell has one name at every level, for a screen reader too. **Do:** Decide
  it in ui.md, for example "Notifications, off".
- **docs/design/ui.md, 5.2, "Quiet"** (polish; R1-180). It does not say whether "New replies in a thread" shows in a
  channel on Nothing. **Do:** One sentence.
- **`conversation/names.ts`** (polish; R1-174). The names are a new object at every render of the list. **Do:** Leave
  it, or `useMemo` once `useChannels` is stable.
- **conversation/thread-news**, desktop, light (polish; R3-116). "New replies in a thread" floats while that thread's
  line is in view. **Do:** Show it only when the line is not.
- **composer/text**, desktop (minor; R2-82). Pasted code loses its indentation, and nothing says how to send code.
  **Do:** A line about ``` in the shortcuts, and keep the spaces at the start of a line.

## For somebody new

- **#general after joining**, phone, both themes (minor; R1-141, R2-89, R3-113, R4-102). The first screen does not say
  which workspace this is, or that joining worked. **Do:** Say it once, or a small second line under the channel's name.
- **#general**, desktop, light (minor; R1-142, R2-91, R3-114, R4-107). The owner is not told that somebody joined.
  **Do:** A quiet line, or a short notice to who made the invite.
- **conversation/long**, phone, light (minor; R1-150, R2-95, R3-112, R4-103). Nothing says that one presses and holds a
  message on a phone. **Do:** Say it once, or let a tap open the sheet.
- **invite-people/empty**, desktop, light (minor; R2-90, R4-104). The dialog does not say that one makes a link and
  sends it oneself. **Do:** One line under the title, and "the link" for "it".
- **invite-people/local**, desktop (minor; R4-105). That the link works only on this computer is said after it is made.
  **Do:** Say it in the first step.
- **invite-people/created**, desktop, light (minor; R1-146). A link that was never copied is lost without a word on Esc.
  **Do:** Ask first, or copy it when it is made.
- **settings/invites**, desktop, light (minor; R1-147, R2-92, R3-115, R4-111). Two open invites look the same, and
  nothing says that a link is shown only once. **Do:** When each was made, and one line about the link.
- **invite/ended**, desktop and phone, both themes (minor; R1-09, R1-145, R2-33, R3-110). There is no way to sign in
  from an invite that ended. **Do:** "Already have an account? Sign in".
- **invite/signed-in**, phone, light (polish; R1-152). The button says "Open moot", a name that somebody invited has not
  heard. **Do:** "Open" and the name of the workspace.
- **invite/handle-taken**, desktop and phone, both themes (polish; R1-08, R2-05). "sign in" in the error is not a link.
  **Do:** Make it one.
- **invite/empty**, phone, both themes (minor; R1-143, R3-109). The hint shows a handle that cannot be, and the error
  does not say that a to z is meant and no spaces. **Do:** Show the handle only when it is allowed, and say exactly what
  is.
- **invite/empty**, phone, dark (polish; R1-151). The suggested handle leaves out ø and the like. **Do:** ø to o, ß to
  ss, æ to ae, ł to l.
- **setup/empty**, desktop and phone, both themes (polish; R2-06, R4-72). "You sign in with it." does not say what a
  handle is. **Do:** An example in the hint.
- **signin/wrong-password**, phone, light (minor; R2-94, R3-111, R4-101). Who types a name in place of a handle is not
  told so, and nothing helps who forgot one of the two. **Do:** A hint, "A handle has no spaces", and one line on whom
  to ask.
- **signin/wrong-password**, desktop and phone, both themes (polish; R2-04). The notice says what is wrong and not what
  to do. **Do:** "Check both and try again."
- **setup/no-token**, desktop and phone, both themes (polish; R1-03, R4-73). It does not say where the server printed
  the link. **Do:** "in its terminal or log".
- **setup/bad-token**, desktop and phone, both themes (polish; R1-04). It does not say what the new link does. **Do:**
  "Open the new link to go on."
- **setup/no-token**, desktop and phone, both themes (polish; R2-34). The command cannot be copied with a press. **Do:**
  A copy field; setup/bad-token too.
- **settings/list**, desktop and phone, light (minor; R1-148, R4-106). One cannot change one's own name or password.
  **Do:** It comes with the account page, M4. Until then the name and handle at the top of your menu.
- **profile/me**, desktop and phone, both themes (polish; R4-46). Your own profile says nothing about being yours.
  **Do:** "This is you.", until "Edit profile" comes with M4.
- **conversation/people**, phone, light (polish; R2-97, R3-117). The list does not mark you, or the owner. **Do:** "You"
  and "Owner" after the name.
- **message-new/empty**, desktop, light (minor; R2-93). Who is alone in the workspace finds nobody and is not told why.
  **Do:** "You are the only one here so far", with "Invite people".
- **message-new/empty**, phone (polish; R4-109). It shows nobody until one types. **Do:** The people of the workspace,
  below the field.
- **message-new/empty**, desktop and phone, both themes (polish; R1-72, R2-28, R4-44). Nothing says that one can pick
  several people. **Do:** A hint below the field.
- **home/first-day**, phone, both themes (polish; R1-11, R2-41). On a phone nothing stands out as the first step.
  **Do:** Let "Invite people" stand out while you are alone.
- **home/first-day**, desktop, both themes (polish; R3-06). The start of #general does not say what it is for. **Do:**
  "Everyone who joins is in this channel."
- **settings/invites-empty**, desktop and phone, both themes (polish; R1-96, R4-64). "Create a link" and "New invite"
  are one thing. **Do:** One word for it, in ui.md, section 8.
- **settings/invites-member**, desktop and phone, both themes (polish; R1-97, R3-82). Nothing says what an invite is, or
  that a member sees only their own. **Do:** "Links that let people in", above or below the button.
- **channel-archive/confirm**, desktop, light (minor; R1-134, R2-80). For a private channel it says "Everyone can still
  read and search it." **Do:** "Nobody can write in it any more. The people in it can still read it.", and no "search"
  before there is any.
- **channel-archive/confirm**, desktop and phone, both themes (polish; R3-60). It does not say that an admin can bring
  the channel back. **Do:** "An admin can bring it back."
- **channel-add-people/picked**, desktop, light (polish; R4-97). The dialog does not say which channel, and nothing says
  who was added. **Do:** "Add people to #money", and a toast.
- **channel-add-people/everyone**, desktop and phone, both themes (polish; R1-88). "Invite people" follows without a
  reason. **Do:** One sentence about somebody new.
- **channels/none**, desktop and phone, both themes (polish; R1-91). No sentence says what to try. **Do:** "Try fewer or
  other words, or show archived channels."
- **shortcuts/default**, desktop and phone, both themes (polish; R3-65). "Next, previous area" is a word of the makers.
  **Do:** "part of the window".
- **direct/deactivated**, desktop and phone, both themes (polish; R1-67). "Only you two can read them." stands above
  "Noor de Vries can’t read messages any more." **Do:** Another start text for somebody deactivated.
- **profile/deactivated**, desktop and phone, both themes (polish; R1-76, R2-30, R3-51). "Deactivated" is not explained.
  **Do:** The line about messages that section 8 has.
- **direct/deactivated**, desktop and phone, both themes (polish; R2-27, R3-44). The header does not say that she is
  deactivated. **Do:** The tag, as "Archived" has.
- **invite-people/local**, desktop and phone, both themes (polish; R1-85, R3-58). "Anyone with this link" stands below
  "works only on this computer". **Do:** Another sentence for this case.
- **conversation/message-menu, invite-people/created**, phone, light (polish; R2-99). The day is written as in Europe
  and the hour as in America. **Do:** One way for both.

## The frame, menus, palette and shortcuts

- **home/default**, desktop, both themes (minor; R1-06, R1-27, R2-98, R3-02, R4-05). The hint in the search box of the
  sidebar never fits. **Do:** A shorter one, such as "Find a channel…", in section 8 too.
- **palette/empty**, phone, light (polish; R1-138). At 320 px the hint of the palette is cut without "…". **Do:** End it
  in "…".
- **home/failed**, desktop and phone, both themes (minor; R3-03). Your row at the foot, and its line, are gone when the
  start fails. **Do:** Keep the still shapes of the loading state.
- **home/first-day**, desktop and phone, both themes (polish; R3-07). "Invite people" looks like the only entry of
  "Direct messages". **Do:** 16 px above it when the list is empty.
- **home/loading**, desktop, both themes (polish; R3-08). The placeholder of the message box is a heavy slab. **Do:** An
  outline with one short line.
- **home/default**, desktop and phone, both themes (polish; R3-10). People next to each other have the same colour of
  face. **Do:** Other ids in the demo, or another rule.
- **home/user-menu**, desktop, both themes (polish; R2-53). The menu ends 3 px before the row that opened it. **Do:** At
  least as wide as its button.
- **home/user-menu**, phone, both themes (polish; R3-09). The sheet does not say whose account it is. **Do:** Name and
  handle at the top.
- **home/workspace-menu**, desktop and phone, both themes (polish; R4-08). The magnifier means "find" and "Browse
  channels". **Do:** An icon of its own for the second, in 5.2 too.
- **palette/empty, kit/overlays**, desktop and phone, both themes (minor; R1-117, R3-62, R4-57, R4-79). "New message",
  "New channel" and "Invite people" have the same plus, and the kit draws the first with a speech bubble. **Do:** The
  bubble, the hash and the people.
- **palette/empty**, desktop, both themes (minor; R1-89, R3-53, R4-56). On a desktop the list ends exactly after a row,
  as if nothing followed. **Do:** Half a row, or a fade.
- **palette/empty**, desktop and phone, both themes (polish; R2-68, R3-61). Rows under "Unread" look like all others.
  **Do:** Weight 600 and the count, as in the sidebar.
- **palette/none**, phone, both themes (minor; R3-63). On a phone the empty state hangs under the field. **Do:** The
  middle of the free room, or say in ui.md that it stands at the top.
- **shortcuts/default**, phone, both themes (polish; R1-93, R4-63). One row wraps, with one word on its second line.
  **Do:** "Previous, next unread", in section 8 too.
- **shortcuts/default**, desktop and phone, both themes (polish; R1-94, R3-66). The keys are small and grey in the one
  place that is about keys. **Do:** `--text`, in a larger size.
- **shortcuts/default**, desktop, both themes (minor; R4-62). The rows repeat every 29 px. **Do:** Draw the line inside
  the 28 px.

## Conversations

- **conversation/back-count, direct/one, direct/several, conversation/mentioned, conversation/long**, phone, both themes
  (minor; R1-48, R1-62, R1-68, R2-40, R3-01, R4-01). On a phone the count of the back arrow stands closer to what
  follows than to its arrow. **Do:** 4 to 6 px from the arrow, 12 or more before the icon or face.
- **conversation/first-message, conversation/long, conversation/code, conversation/thread-open, conversation/not-sent**,
  desktop and phone, both themes (minor; R3-12, R4-02, R4-18, R4-22, R4-27). The fade of 8 px leaves cut letters, and
  slivers of a row, at the top and the bottom of the list. **Do:** About one line high, or fully covered at first;
  change section 6.
- **conversation/unread**, phone, both themes (minor; R1-13, R2-08, R4-04). "99+ new messages" lies over the end of a
  message and over a day label. **Do:** A fade behind the pill.
- **conversation/reactions, conversation/first-message, conversation/thread-scrolled-up**, desktop and phone, both
  themes (polish; R1-19, R1-24, R2-42, R3-24, R4-21). "Jump to latest" covers two lines. **Do:** On a phone draw it 32
  px high in its 44, with a fade behind it.
- **conversation/thread-news**, phone, both themes (minor; R1-43, R2-14, R3-23, R4-25). "New replies in a thread" cuts a
  name in half. **Do:** Start the list below it, or closer to the header with a fade.
- **conversation/unread**, desktop and phone, both themes (polish; R1-14). The pill says "99+" where the number would
  fit. **Do:** The real number.
- **conversation/thread-scrolled-up**, desktop, both themes (polish; R1-34). In a thread "Jump to latest" comes late.
  **Do:** From half the height of the list.
- **conversation/mentioned, kit/messages, conversation/long, conversation/scrolled-up**, desktop and phone, both themes
  (polish; R1-16, R1-178, R2-29, R3-05, R4-11). The tint of a message for you has more room above than below. **Do:**
  The same on both sides, without moving messages; section 6.
- **conversation/reconnecting, conversation/updated, conversation/unreachable**, desktop, both themes (minor; R1-44,
  R1-46, R1-47, R2-15, R3-28, R4-26). The page bar and a tinted message below it are 2 px apart and read as one block.
  **Do:** A 1 px `--border` line at the bottom of the bar.
- **conversation/mentioned, conversation/code, conversation/people-menu, conversation/back-count**, desktop and phone,
  both themes (polish; R1-17, R1-29, R2-39, R3-13, R3-31, R3-75, R4-06, R4-17). A long line of code stops in the middle
  of a letter, and nothing says that there is more. **Do:** A fade of 16 to 24 px at that side.
- **conversation/first-message, conversation/thread-one, conversation/long-name**, desktop and phone, both themes
  (minor; R1-21, R1-36, R2-44). An Arabic name stands 2 px higher than its time. **Do:** One baseline, whatever the
  font.
- **conversation/long-name, conversation/thread-one, conversation/people**, desktop, middle and phone, both themes
  (minor; R2-45, R3-22, R4-14). Arabic initials stand 2 to 3 px below the middle of the face. **Do:** Centre what is
  drawn.
- **direct/right-to-left**, desktop and phone, both themes (polish; R1-70). The two Arabic initials join into one shape.
  **Do:** A zero-width non-joiner, or one letter.
- **conversation/long-name, conversation/people, direct/right-to-left, palette/typed**, desktop, middle and phone, both
  themes (polish; R2-46, R3-19, R3-45, R3-64, R4-15, R4-58). Arabic text is smaller and lighter than the rest. **Do:**
  Name an Arabic font in the font list, with its own `size-adjust`.
- **direct/one, direct/several, direct/deactivated**, desktop and phone, both themes (minor; R1-63, R1-69, R1-168,
  R4-42). The initials in the 28 px face of the header stand 1 px too high. **Do:** Centre the capitals.
- **conversation/long-name, conversation/thread-open**, phone, both themes (minor; R1-22, R1-35, R4-10). After a name
  that is cut the time stands 14 px away, not 8. **Do:** Let the name be as wide as what shows.
- **conversation/private**, desktop and phone, both themes (minor; R1-12, R2-37, R4-12). The amounts in the table do not
  line up by their digits. **Do:** Align that column right in the demo.
- **conversation/reactions**, desktop and phone, dark (polish; R1-18, R2-36, R3-16, R4-07). In the dark the bicycle can
  hardly be seen on its chip. **Do:** A lighter ground for the chips.
- **conversation/reactions**, phone, both themes (minor; R3-11). On a phone the gap below the last row of reactions is
  20 px, elsewhere 11. **Do:** Let the 44 px of the chip reach into the padding.
- **conversation/long**, desktop and phone, both themes (minor; R4-03). A message of one emoji has 6 px above it and 14
  below. **Do:** The same on both sides.
- **conversation/empty**, desktop and phone, both themes (polish; R1-26, R2-43, R3-15). The start of a channel without a
  topic says only its name. **Do:** One dim line that leads to "Edit channel".
- **conversation/loading**, desktop and phone, both themes (polish; R2-47). The skeleton leaves the upper 45% blank.
  **Do:** As many as fill the list; ui.md says 6.
- **conversation/odd-texts**, phone, both themes (polish; R2-12). A long address breaks only at its dashes and takes
  eleven lines. **Do:** `break-all` on a link whose text is its address.
- **conversation/archived-member**, phone, both themes (minor; R2-09, R4-09). The notice leaves "here." alone on its
  second line. **Do:** Balance its lines.
- **conversation/not-joined**, desktop, both themes (polish; R2-13). The text and the button of the join bar are 800 px
  apart. **Do:** Put the button after the text, or keep to the message column.
- **conversation/failed-unsent**, desktop and phone, both themes (polish; R4-13). "Try again" beside "Not sent." does
  not look like a button. **Do:** A border; look at R3-14 first, which took it away.
- **conversation/sending**, desktop and phone, light (polish; R4-28). A message on its way can hardly be told from one
  that was sent. **Do:** A small clock after a few seconds.
- **conversation/unreachable**, desktop and phone, both themes (polish; R2-19). "Try now" does not look like a button.
  **Do:** Underline it, or a small border.
- **conversation/message-menu**, phone, both themes (polish; R4-19). The line of the message in the sheet is cut in the
  middle of a word. **Do:** Two lines, in 5.5 too.
- **conversation/message-menu**, phone, light (minor; R2-88, R4-100). That line shows the marks of bold text. **Do:**
  Plain text.
- **conversation/editing**, phone, both themes (minor; R2-16, R3-17, R4-16). On a phone the text of an edit starts 17 px
  from its border. **Do:** 12 px, as in Anatomy.
- **conversation/delete, kit/confirm**, desktop and phone, both themes (polish; R1-39, R1-113, R4-71). The question and
  the quoted message have the same grey, and in the dark the bar of the quote is faint. **Do:** One of the two in
  `--text`, and a stronger bar.
- **conversation/people**, desktop, middle and phone, dark (polish; R1-38). In the dark the circle round the plus can
  hardly be seen. **Do:** `--border-strong`.
- **conversation/people-menu**, desktop, both themes (polish; R1-45). The menu does not say whom it is about. **Do:**
  Keep the ground behind the row.
- **conversation/people-menu**, desktop and phone, both themes (minor; R1-118). "Remove from channel" has the icon of
  "Leave channel". **Do:** One of its own.
- **conversation/channel-menu**, phone, both themes (polish; R1-52). "5 people" reads as a fact among things to do.
  **Do:** "People" with the number, or change section 3.
- **conversation/notify-menu, kit/overlays**, desktop, both themes (polish; R4-29, R4-61). The hint of the bell's menu
  takes four short lines. **Do:** The full width of the menu.
- **conversation/thread-empty, conversation/people**, desktop, both themes (minor; R2-17, R3-90). The topic is centred
  on the title, "#general" in the pane stands on its baseline. **Do:** The baseline for both.
- **direct/several**, desktop, both themes (minor; R3-41). The title of a group starts 1 px further left than that of
  one person. **Do:** 8 px after the face in both.
- **direct/several**, desktop and phone, both themes (polish; R4-43). Only the first person's face stands for a group.
  **Do:** Faces side by side at the start; ui.md first.
- **conversation/thread-open, conversation/thread-empty**, desktop, both themes (polish; R1-37, R3-20, R4-23). The
  channel does not show which message the open thread belongs to. **Do:** Keep the `--row-hover` ground on it.
- **conversation/thread-not-joined**, desktop, both themes (polish; R4-24). The start of a short channel is cut by the
  header. **Do:** Less room above it when that makes it fit.
- **conversation/thread-empty**, desktop and phone, both themes (polish; R2-20). The first message of a thread has 28 px
  above it. **Do:** About 16.
- **conversation/thread-loading**, desktop and phone, both themes (polish; R3-25). The divider of the skeleton has no
  label in it. **Do:** A short block in the middle.
- **conversation/thread-failed**, desktop and phone, both themes (polish; R3-26). The error hides which thread it is
  about. **Do:** Keep the first message, when it is there.
- **conversation/thread-empty**, phone, both themes (polish; R3-27). A thread without replies is three quarters blank on
  a phone. **Do:** A faint line that says where replies go.

## The message box and emoji

- **composer/text, composer/too-long**, phone, both themes (polish; R1-49, R2-26, R3-29, R3-38, R4-34). On a phone the
  text keeps clear of the buttons on every line. **Do:** From the second line on the full width, with the buttons below.
- **composer/too-long**, desktop and phone, both themes (polish; R1-51, R4-35). Nothing says that a long text goes on,
  and on a phone the box shows its start. **Do:** Keep it at the caret, with a fade where there is more.
- **composer/text**, phone, both themes (minor; R1-50). On a phone the border does not show the focus, if the box has it
  in the picture. **Do:** Look in the running app.
- **composer/text**, desktop, both themes (minor; R1-165). The first button starts 2 px further in than the text.
  **Do:** Move the row, or say in Anatomy that it is meant.
- **composer/at**, phone, light (minor; R1-54, R2-24, R3-39, R4-33). On a phone the shadow of the list of names lies on
  the message box. **Do:** A shadow upward only.
- **composer/at-channel**, desktop and phone, both themes (minor; R1-55, R1-163, R2-25, R3-32, R4-32). "@ch" offers
  somebody with "ch" inside the surname before @channel. **Do:** @channel before who only has it further on; 5.4
  contradicts itself.
- **composer/emoji**, phone, both themes (minor; R1-56, R3-33, R4-31). On a phone the emoji in the list are small and 2
  px left of their column. **Do:** 20 px, in the middle.
- **composer/emoji**, desktop and phone, both themes (polish; R2-85, R3-40, R4-36, R4-99). ":ta" offers "tada" sixth.
  **Do:** The recent and the standard ones first.
- **emoji/open, emoji/found**, phone, both themes (minor; R1-57, R1-166, R2-21, R2-67, R3-34, R3-86, R4-30, R4-38,
  R4-78). On a phone the emoji grid ends 22 px before the search field. **Do:** Share the width over the seven columns.
- **emoji/found, emoji/none**, desktop and phone, both themes (minor; R1-59, R2-60, R3-35, R3-84, R4-39). The search
  field for emoji has no clear button. **Do:** The one of the other search fields.
- **emoji/none**, phone, both themes (minor; R1-61, R2-22, R3-37, R3-85, R4-40). On a phone "No emoji" hangs under the
  field. **Do:** The middle of the free room, or say why not in 5.6.
- **emoji/none**, desktop and phone, both themes (polish; R1-60, R1-176, R2-23, R3-36, R4-41). An empty strip with a
  line stays at the foot when nothing is found. **Do:** Leave out the line, keep the height.
- **emoji/open**, desktop (polish; R1-175, R2-84). Until the names are loaded the foot shows the emoji twice. **Do:** No
  name until it is known.
- **emoji/found**, desktop and phone, both themes (polish; R1-58). The first row of what was found touches the ring of
  the field. **Do:** 8 px between them.
- **emoji/open**, desktop (polish; R1-177). The grid ends on a whole row, as if nothing followed. **Do:** Show a part of
  the next.
- **emoji/open**, phone, both themes (polish; R4-37). On a touch screen the first emoji looks chosen. **Do:** No
  highlight before an arrow key, and no foot.

## Dialogs, forms and profiles

- **setup/errors, invite/handle-taken, channel-new/taken, kit/dialog**, desktop and phone, both themes (polish; R1-02,
  R1-07, R2-07, R3-49, R4-52, R4-70). The focus ring fills the 4 px between a field and its label or error. **Do:** 6 to
  8 px, or a tighter ring, in Anatomy.
- **signin/wrong-password**, phone, both themes (minor; R1-01). On a phone the icon of the notice is 16 px and those of
  the fields 20. **Do:** 20 px, on one column.
- **message-new/picked, message-new/empty**, desktop and phone, both themes (minor; R1-116, R1-167, R2-61, R3-83,
  R4-75). "New message" has no "Cancel", and the other forms have. **Do:** Add it, or say in 5.9 that it is meant.
- **message-new/picked, channel-add-people/picked**, phone, both themes (polish; R1-73, R3-43, R4-45, R4-51). On a phone
  220 px of nothing stand between the hint and the button. **Do:** Use the room, or let the button follow; section 4,
  combobox.
- **channel-add-people/picked**, phone, both themes (polish; R1-79, R3-80). With two people picked the second line of
  the field is empty. **Do:** "Name or handle" in it, or a lower line.
- **channel-new/private**, desktop and phone, both themes (minor; R1-77, R3-46, R4-49). With Private on the field still
  has the #. **Do:** The lock.
- **channel-edit/default**, desktop and phone, both themes (polish; R1-78, R2-55, R3-48, R4-50). The topic does not fit
  in its field of one line. **Do:** The text box that grows, up to three lines.
- **channel-new/empty**, phone, both themes (polish; R3-50). The cross ends 4 px before the edge of the fields. **Do:**
  Move it 4 px out.
- **channel-leave/undo**, phone, both themes (minor; R1-80, R3-47, R4-53). On a phone the toast touches the word
  "Channels". **Do:** As wide as the search box.
- **invite-people/created, kit/controls**, desktop and phone, both themes (minor; R1-81, R3-54, R3-55, R4-55, R4-68).
  "Copy" does not end at the edge of its field, and the link is cut beside empty room. **Do:** The same distance at both
  ends.
- **invite-people/created**, desktop and phone, both themes (polish; R1-82, R3-56). "Copy" is quieter than "Done".
  **Do:** A button edge, or the primary look until it was pressed.
- **invite-people/created**, desktop and phone, both themes (minor; R1-83, R3-92, R4-82). The sentence of this dialog is
  in `--text`, that of the others in `--text-dim`. **Do:** One colour.
- **invite-people/local, kit/overlays**, phone, both themes (minor; R1-84, R1-112, R3-57, R4-54). On a phone the notice
  has more room below than above. **Do:** Let the 44 px of its link reach into the padding.
- **invite-people/local**, desktop, light (polish; R4-98). The ring of the link is as wide as the notice. **Do:** As
  wide as its text.
- **invite-people/empty**, desktop, both themes (polish; R1-86, R3-59, R4-59). The two rows of choices are not equally
  wide. **Do:** One width.
- **profile/long-name, profile/bot**, desktop, both themes (minor; R1-75, R4-47). The back arrow is drawn 5 px inside
  the edge of what is below it. **Do:** On the gutter.
- **profile/bot**, desktop and phone, both themes (polish; R4-48). The tag "Bot" follows the handle, elsewhere the name.
  **Do:** After the name, or say so in 5.8.

## Channel browser, settings and the page without the app

- **conversation/people, channels/archived**, desktop and phone, both themes (minor; R1-120, R2-62, R3-87, R4-74). The
  search field starts 12 px under the header in People and 24 px in Channels. **Do:** One distance, in Anatomy.
- **channels/default**, desktop, both themes (minor; R1-121). The list starts 12 px under the field here, 16 px under
  the button in Invites. **Do:** 16 px.
- **channels/default, settings/invites**, desktop and phone, both themes (polish; R1-87, R2-66, R3-91, R4-83). The
  button for a new one is in the header here and above the list there. **Do:** One place, in 5.10 and 5.13.
- **channels/archived, channels/default**, desktop and phone, both themes (minor; R2-50, R3-79). The numbers in the
  second line of a row are not tabular. **Do:** `tabular-nums` in `list-row`.
- **channels/default**, phone, both themes (minor; R3-78). The word in the tag "Private" stands 2 px too high. **Do:**
  On the line of the name.
- **channels/archived**, desktop and phone, both themes (polish; R2-56). An archived channel looks like the others but
  for its tag. **Do:** `--text-dim` for name and icon.
- **channels/loading**, desktop and phone, both themes (polish; R2-57). The skeleton has no lines between its rows, and
  all second lines are equal. **Do:** Draw the lines, vary the lengths.
- **channels/none**, desktop and phone, both themes (polish; R1-92, R3-81). The empty state hangs under the field, off
  the middle, and repeats "New channel". **Do:** More room above, and a button that takes the typed name.
- **settings/invites**, phone, both themes (minor; R1-95, R1-122, R2-63, R3-77, R3-88, R4-77). On a phone the ⋯ of a row
  stands 12 px further in than the chevrons and the ⋯ of a header. **Do:** Let its 44 px reach past the row.
- **settings/list**, desktop, both themes (minor; R2-64, R3-89, R4-76). The title is "Settings", the row "On this
  device", and a heading says it again. **Do:** "On this device" as the title, without the heading; a phone keeps
  "Settings".
- **settings/list**, desktop and phone, both themes (polish; R2-58). The moon stands further from its word than the sun.
  **Do:** 1 px to the right.
- **settings/workspace**, desktop, both themes (polish; R1-98). The field and the line below it end at different places.
  **Do:** The line as wide as the form.
- **no-ui/page**, desktop and phone, both themes (minor; R1-99, R1-119, R2-69, R4-65, R4-81). The pieces of code have no
  line, and the text is darker than on the other pages. **Do:** A 1 px `--border` line, and `--text-dim`.
- **no-ui/page**, desktop, both themes (polish; R1-100). "moot again." stands alone on the second line. **Do:**
  `text-wrap: pretty`.

## The kit

- **kit/foundations**, desktop and phone, both themes (minor; R1-101). The eight colours of the faces are missing.
  **Do:** A row of them, or say in the catalogue where they are.
- **kit/foundations**, desktop and phone, dark (polish; R1-102). In the dark `--shadow-color` and `--scrim` look the
  same. **Do:** The value beside the name.
- **kit/foundations**, desktop and phone, both themes (polish; R1-103). `--gutter` has no value, and the sizes of the
  icons are not named. **Do:** Write them.
- **kit/foundations**, desktop and phone, both themes (polish; R3-74). It says "Create a channel". **Do:** "Create
  channel".
- **kit/controls**, desktop, both themes (minor; R1-110, R4-66). A loading button without an icon has 4 px at its sides.
  **Do:** The spinner over the hidden label, as in the small one.
- **kit/controls**, desktop, both themes (polish; R1-111). The loose shortcuts stand 2 px too low. **Do:** Centre them.
- **kit/controls**, phone, both themes (minor; R4-67). The choices of a radio group are unevenly spaced after one with a
  hint. **Do:** The same below each.
- **kit/controls**, desktop and phone, dark (polish; R4-69). In the dark the highlighted row of a select can hardly be
  seen. **Do:** `--pressed`.
- **kit/lists**, desktop and phone, both themes (minor; R1-105, R3-68). The skeleton "In the sidebar" is not the one of
  the app. **Do:** On `--sidebar`, with its blocks.
- **kit/lists**, desktop and phone, both themes (minor; R1-106, R3-67, R4-80). No gap above "Browse channels" and
  "Invite people". **Do:** 8 px.
- **kit/lists**, phone, both themes (polish; R3-70). One word stands alone under the title. **Do:** Balance the lines.
- **kit/messages**, desktop and phone, both themes (minor; R1-107, R3-69). There is no joined message, and no message
  box with the focus. **Do:** Add both.
- **kit/messages**, desktop and phone, both themes (polish; R3-73). A rule stands 4 px above the table and looks like
  its border. **Do:** Between two paragraphs, or 8 px round it.
- **kit/overlays**, phone, both themes (minor; R1-109). The sheet writes "09:20", the messages "9:20 AM". **Do:** The
  same formatter.
- **palette/typed, kit/overlays**, desktop and phone, both themes (minor; R2-51, R2-52, R3-71). The palette of the kit
  has no cross and no ring, and another gap than the real one. **Do:** Use the real one.
- **kit/overlays**, desktop and phone, both themes (polish; R2-59). The text of the error toast wraps well before the
  cross. **Do:** Up to 8 px before it.
- **kit/overlays**, desktop and phone, both themes (polish; R3-72). The open combobox has no caption. **Do:** "Many,
  open".
- **kit/overlays**, desktop, both themes (minor; R4-60). On a desktop the menu "Follow" has no caption. **Do:** More
  room below it.

## Left over from the fixes

- **conversation/thread-empty**, desktop, light (after R1-123). The kept text of a reply whose first message was deleted
  comes back only at the old address of that thread. **Do:** Show it once more where one is, or say in ui.md that this
  is enough.
- **invite/empty, setup/empty**, low screens (after R1-140). On a page of 560 to about 600 px high the bar with the
  button still covers a part of the password field. **Do:** Let the bar scroll with the form below 600 px.
- **conversation/archived**, desktop, light (after R1-136). When a channel is archived under your hands, nothing says
  that your text is kept. **Do:** Say so, or show it with Copy.

## Left from the last round before 0.3.0

- **N3.** The same error comes again while the focus is in its notice: the new notice takes the place of the old one, and the focus is lost.
- **R5-02.** On a low phone screen a notice can lie on the emoji sheet.
- **R5-03.** ⌘K while Esc still loads the newest message of a long channel: when the palette closes, the focus is on nothing.
