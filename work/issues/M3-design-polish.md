# What the design review of M3 left: minor and polish

**Found in** the review of M3, [M3.md](../design-review/M3.md). **Pick up with** the next story that touches the file.

191 problems: 69 minor and 122 polish. The blocker R2-62 and the major R2-63 (with R1-162) are not here: they are in "Open"
of M3.md.

An id names the round and the finding; several ids are one problem that was found more than once. The table in M3.md
has every finding of the review with its result. Some of these are also in the issues of [M1](M1-design-polish.md),
[M2](M2-design-polish.md) and [M2.5](M2.5-design-polish.md): take the line out of each. Where a line says "Section", that
is the section of ui.md that changes; where the words are those of ui.md, section 8, change the page in the same commit.
When a problem is fixed, take its line out, and delete this file with the last one.

## The release, tests and pages

- **`e2e/speed.spec.ts`** (minor; R1-185). `just speed` ended at 101 ms for "the same while scrolling to the first
  message", with a budget of 100, on a Mac busy with other work. 0.3.0 gave similar times under the same load.
  **Do:** Run it once on a calm machine before the release. Still near 100: an issue of its own. Do not raise the
  budget.
- **M3-06: `release.yml`, the job `program`, `moot.service`** (minor; R1-186). Not verified, only read: the Linux
  programs on the oldest Debian and Ubuntu and on Alpine, the systemd unit with its restart, and that `release.yml`
  makes the archives and SHA256SUMS. **Do:** See `program` green on GitHub before the tag; after it, run the archive
  in the three containers and the unit in a systemd one.
- **sending a message** (minor; R1-187). p95 was 8 ms of the 10 allowed in the best run. **Do:**
  [message-send-speed.md](message-send-speed.md).
- **a reply that was not sent** (minor; R1-188). Nothing in the channel leads to it. **Do:**
  [unsent-reply.md](unsent-reply.md).
- **open files, uploads** (minor; R1-189). A Homebrew service can have 256 open files, and one person can fill the
  disk with uploads. **Do:** [open-files.md](open-files.md) and [upload-quota.md](upload-quota.md), both with M6-03.
- **first screen's JavaScript** (minor; R1-190). 335.2 of the 340 KB are used. **Do:** Load a part of it later before
  M4 adds to it.
- **settings/list, server/workspaces**, phone, both themes (minor; R1-120, R1-134). Two second lines are not in ui.md,
  section 8: "Your handle, passkeys and devices" and "Everyone with an account on this server". **Do:** Add both.
- **`crates/moot/src/cli.rs`, `--server`** (polish; R1-191). The help says "[default: http://localhost:8484]", but in
  a project folder the nearest `.moot` comes first. **Do:** "In a project folder, the moot of that folder; else
  http://localhost:8484", and hide clap's default.
- **docs/architecture.md, `features/`** (polish; R1-192). The list names files and admin, which do not exist, and
  leaves out six that do. **Do:** auth, channels, conversation, invites, kit, palette, people, search, server,
  settings, sidebar, thread, workspaces.
- **work/epics/M3** (polish; R1-193). No "Done when" box is ticked, also not of the six stories that are done. **Do:**
  Tick them in M3-05, once the Linux lines of M3-06 were seen working.

## What the app does

- **search/empty**, desktop, both themes (minor; R1-163, R2-64). What is typed right after Mod+F is lost until the
  search page has loaded, the first time after a page load. **Do:** Load the search page in the background after the
  start, or show its field at once, as the palette does.
- **search/failed, search/empty**, desktop, both themes (minor; R1-164, R2-66). Search opened for the first time while
  offline says "Something broke here", and still does when the network is back. **Do:** "Check your connection and try
  again.", and load it again by itself.
- **palette/empty**, desktop, both themes (minor; R2-67). Mod+K and Mod+F do nothing for up to 100 ms after Esc has
  closed a layer, and the next words go into the message box. **Do:** Count a layer as closed from the press of Esc,
  not from the end of its fade.
- **search/none** (minor; R1-166). Search finds only the start of a run of Japanese: 日本 in 日本語の写真を見る, but not 写真. One
  such character searches nothing. **Do:** Index such text in pieces of one or two characters, or write the limit in
  the docs.
- **channel-leave/undo**, desktop, both themes (minor; R2-65). Undo after leaving a channel does not bring back its
  notify level, and leaves you in #general. **Do:** Put the level back and open the channel again.
- **home/loading** (minor; R1-167). On a slow line the first visit is an empty page for almost 9 seconds. **Do:** The
  still frame in the HTML page itself: the sidebar's ground, the mark, a few lines.
- **every button that opens a dialog** (minor; R1-168). A double click opens the dialog and closes it again. **Do:**
  Take no press on the scrim for the first 400 ms, nor the second click of a double click.
- **conversation/viewer**, desktop, both themes (minor; R2-68). A picture that is still loading in the viewer is only
  a black screen. **Do:** A 20 px spinner after 150 ms, in a place of the picture's shape.
- **server/workspaces**, desktop and phone, both themes (minor; R1-156). The server page counts 10 people in Harbour
  Bikes, and #general there says 11. The one more is the bot. **Do:** Count the same way in both places.
- **every avatar**, desktop and phone, both themes (minor; R1-173, R2-69). The initials of "Mia (cox)" are "M(".
  **Do:** Take initials from letters and numbers only: "MC".
- **conversation, the pill**, desktop (minor; R1-182, R2-75). "New replies in a thread" shows although the message
  with the new reply is on the screen. **Do:** Show it only when that message is out of view.
- **composer/at-channel**, desktop and phone, both themes (minor; R1-71). For @ch the first row is Maximiliane,
  matched inside her surname, and @channel is second. ui.md 5.4 says two things here. **Do:** @channel first when no
  name or handle starts with the text, or write down why it is last.
- **channels/default**, desktop, both themes (polish; R2-71). "Browse channels" opens a page that starts with a search
  field without the focus. **Do:** Give it the focus, but not on a touch screen.
- **settings/account**, desktop, both themes (polish; R2-72). Sign-ins from the same kind of browser look the same:
  "Chrome on Mac, Active now", five times. **Do:** Add when each began, also to the name of the button.
- **composer/emoji**, desktop and phone, both themes (polish; R1-78, R2-13). For :ta, tada is sixth, though it is one
  of the six emoji that moot offers first. **Do:** Recent and standard ones first among names that start with the
  text.
- **emoji/open** (polish; R1-172). While the emoji load, the line at the bottom shows the same emoji twice. **Do:**
  Leave the name empty until it is known.
- **search/empty** (polish; R1-170). One letter, or only signs, leaves the start text of search as it was. **Do:**
  "Type at least two letters."
- **conversation, back from a thread**, phone (polish; R2-76). After a touch and the browser's Back, the focus ring
  stood round the whole message. Seen once. **Do:** Draw no keyboard ring when the focus returns after a touch.
- **invite, the suggested handle** (polish; R2-78). A long name is cut in the middle of a word:
  @liesbeth-van-den-broek-hoogendoo. **Do:** Cut it after the last whole word that fits.
- **`/setup`, "moot is already set up"**, desktop (polish; R2-79). It offers "Sign in" to somebody who is signed in.
  **Do:** "Open moot".
- **the sheet of a message, Invite people** (polish; R1-183). In American English the date has the day first and the
  clock has 12 hours. **Do:** Take the order of the date from the same setting as the clock.

## For somebody new

- **conversation, just joined**, phone (minor; R1-175, R2-74). The first screen after joining on a phone does not say
  in which workspace you are. **Do:** Say it once: "You joined Harbour Bikes.", or the workspace's name below the
  channel's.
- **a message on a phone**, phone (minor; R1-178, R2-73). Nothing says that a message must be held to react or to
  reply in a thread. **Do:** Say it once to a new person on a touch screen.
- **#general, for who made the invite**, desktop (minor; R1-177, R2-77). That an invited person joined shows only in
  the count of people. **Do:** A quiet line in #general, or a notice to who made the invite.
- **invite, a browser without passkeys** (minor; R1-179). The page says "open moot in a new Chrome …" and not that
  this link must be opened there. **Do:** "Open this invite link in …", with a button that copies it.
- **invite-people/local**, desktop and phone, both themes (minor; R1-101, R1-176). The link works only on this
  computer, and the line below it says "Anyone with this link can join". The warning comes only after the link is
  made. **Do:** Warn before "Create link", and say what holds here. Section 8.
- **invite-people/empty**, desktop and phone, both themes (polish; R1-98, R1-180). The dialog does not say that it
  makes a link. **Do:** One line: "Make a link and send it to them."
- **the start of #general** (polish; R1-181). It does not say that everybody is here, and shows somebody who was
  invited two buttons for an admin. **Do:** A first topic, and the buttons only for the owner and admins, or while one
  is alone.
- **home/first-day**, phone, both themes (polish; R1-29, R2-41). On the first day Invite people is one quiet row among
  others on a phone. **Do:** A button below the list while the workspace has one person.

## Set up and sign in

- **signin/empty, signin/signed-out**, desktop, both themes (minor; R1-01, R2-19, R2-29). The line with the command is
  1 px higher, so the gaps of the help are not equal. **Do:** Keep the line of the inline code at 20 px.
- **signin/named**, desktop and phone, both themes (minor; R1-07, R2-18). The command breaks between `--url` and its
  address, and looks like two. **Do:** Break before `--url`.
- **signin/empty**, desktop and phone, both themes (polish; R1-02). The three paragraphs of help have one weight and
  one grey. **Do:** Their first question in `--text`.
- **signin/unknown**, desktop and phone, both themes (polish; R1-03, R2-20). The notice does not say what to do next,
  as that of signin/failed does. **Do:** End with "or see below", in section 8 and in the server.
- **setup/empty, workspace-new/empty**, desktop and phone, both themes (polish; R1-05, R1-27). "The address can’t be
  changed later." stands in the intro and not at the field. **Do:** Make it the hint of Address. Section 8.
- **setup/empty, setup/errors, workspace-new/empty**, desktop and phone, both themes (polish; R2-15, R2-16, R2-43).
  The fixed part "localhost:8484/" looks like a value that is complete, also under "Enter an address." **Do:** Set it
  apart from what is typed, or say below the field what to add.
- **setup/no-token**, desktop, both themes (polish; R1-04). "Run" ends the first line and its command starts the next.
  **Do:** Start the second sentence on its own line, as setup/bad-token does.
- **setup/no-token**, desktop and phone, both themes (polish; R2-17). The one command of the page is small, inside a
  line, and cannot be copied with a press. **Do:** A copy field of its own.
- **setup/passkey-failed**, desktop and phone, both themes (polish; R1-06). After "Make a passkey" the notice of the
  failure is at the other end of the form. **Do:** Consider it right above the button.
- **signin/demo, signin/demo-failed**, desktop and phone, both themes (polish; R1-08, R2-22, R2-23). Mia and Vera both
  have the tag Owner, and nothing says that they own different workspaces. **Do:** Name the workspace in Vera's row.
- **signin/demo**, desktop and phone, both themes (polish; R2-21). Nothing in a row says that a press signs one in.
  **Do:** End it in the chevron of list-row.
- **signin/needs-https**, phone, both themes (polish; R1-09). 40 px stand between the text and "How to do that", more
  than anywhere else on the page. **Do:** Take the empty part of the link's target off the gap.
- **signin/needs-https**, desktop and phone, both themes (polish; R2-24). The address is plain dim text, and the two
  cases (this computer, everybody else) are one paragraph. **Do:** A paragraph for each, and the address as a link or
  as code.
- **signin/other-address**, desktop and phone, both themes (polish; R1-10). `MOOT_URL` is set as plain text. **Do:**
  Inline code.
- **signin/old-browser**, desktop, both themes (polish; R2-25). Only "or Safari." is left on the second line. **Do:**
  Balance the lines.
- **link/ready**, desktop and phone, both themes (polish; R2-26). The title and the button say the same words. **Do:**
  "Sign in" on the button, or name moot in the title.
- **link/passkey**, desktop and phone, both themes (polish; R1-12). "Not on this device" does not say what happens
  next. **Do:** "Not your device? Go on without one." in the sentence above.
- **link/asking**, desktop and phone, both themes (polish; R1-11, R2-27). The spinner stands 4 px from its label.
  **Do:** The same box and gap as an icon has.
- **link/ended**, desktop and phone, both themes (polish; R1-13). "Where you are signed in" does not say where to
  press. **Do:** Name the path: Settings, Account, Add a device.
- **link/ended**, desktop and phone, both themes (polish; R2-28). The page offers nothing to press. **Do:** A quiet
  "Sign in" link. Sections 5.1 and 8.
- **start/none**, desktop and phone, both themes (polish; R1-14, R2-31). The page does not say who is signed in, as
  start/none-admin does. **Do:** "Signed in as {name}.". Section 5.15.
- **start/choose**, desktop and phone, both themes (polish; R1-16, R2-30). The chevron ends 5 px before the edge of
  the hairline and the button. **Do:** Move it by its own empty margin, in list-row.
- **invite/empty**, desktop and phone, both themes (polish; R1-15). The hint speaks of finger, face or PIN and not of
  a passkey. **Do:** "A passkey is your finger, your face or a PIN."
- **invite/empty**, desktop and phone, both themes (polish; R2-32). The sentence about the passkey stands as close to
  the handle's hint as to its button. **Do:** 24 px above it, 16 px below it.
- **invite/handle-taken**, desktop and phone, both themes (polish; R1-22, R2-33). "sign in" in the error is plain
  text; the link is below the button. **Do:** Make it that link.
- **invite/ended**, desktop and phone, both themes (polish; R1-24, R2-34). The page names neither the workspace nor
  who sent the invite. **Do:** Name the workspace when it is known. Section 8.
- **invite/taken-out**, desktop and phone, both themes (polish; R1-23, R2-42). The page does not name the workspace or
  the account, and has nothing to press. **Do:** Name both, with "Not you? Sign out". Section 8.
- **invite/signed-in**, desktop and phone, both themes (polish; R2-35). The title speaks of Harbour Bikes and the
  button of moot. **Do:** "Open Harbour Bikes". Section 8.
- **not-found/workspace**, phone, both themes (polish; R1-137). Title and text are 4 px apart and read as one block.
  **Do:** 8 px.
- **workspace-new/taken**, desktop and phone, both themes (polish; R2-44). The error does not say what to do. **Do:**
  End with "Choose another."
- **workspace-new/taken**, desktop and phone, both themes (polish; R1-28). The error stands 3 px below the focus ring,
  and the ring nearly touches the label. **Do:** Measure the 4 px from the ring, or draw the ring on the border.

## The sidebar and the first page

- **home/failed**, desktop and phone, both themes (minor; R1-17, R2-36, R2-37). The bottom row of the sidebar, and on
  a phone the face at the top, go when loading fails. **Do:** Keep their place with a still placeholder.
- **home/workspace-menu**, desktop and phone, both themes (minor; R1-25, R2-38). The sliders stand for Settings and
  for Server settings, the plus for Invite people and for New workspace. **Do:** An icon of its own for Server
  settings, and for Invite people one of people.
- **home/default**, desktop and phone, both themes (polish; R2-52). "Browse channels" has the magnifier of Search.
  **Do:** Another icon, such as `hash`.
- **home/failed**, desktop and phone, both themes (polish; R1-18). The switcher says "moot" where the workspace's name
  belongs. **Do:** The name when this browser knows it.
- **home/default**, desktop and phone, both themes (polish; R1-19). The dot for news elsewhere stands 15 px behind the
  chevron. **Do:** 8 px.
- **home/default**, desktop, both themes (polish; R1-20). The three dots of ⋯ are fainter than the bell and the people
  icon. **Do:** Draw them a little heavier.
- **home/default**, desktop, both themes (polish; R2-39). The list starts with a thread line whose message is out of
  view. **Do:** Change the demo so that a whole message comes first.
- **home/loading**, phone, both themes (polish; R1-21). The skeleton on a phone ends halfway down the screen. **Do:**
  A second label and a few rows with faces. Section 4.
- **home/loading**, phone, both themes (polish; R2-40). The placeholder of the name is 13 px too narrow on a phone, so
  the chevron moves. **Do:** About 112 px on a phone.
- **home/user-menu**, phone, both themes (polish; R2-45). The sheet does not say whose menu it is. **Do:** Start it
  with the person's name.

## Conversations

- **conversation/long, conversation/thread-open, conversation/thread-scrolled-up, composer/too-long**, desktop, middle
  and phone, both themes (minor; R1-26, R1-42, R1-55, R1-66). The 8 px fade is shorter than a line, so half letters
  show under the header and above the composer. **Do:** 16 to 24 px, or fully covered at the edge. Section 6.
- **conversation/not-sent**, desktop, both themes (minor; R1-60). 4 px of a tinted mention row show under the header
  like a second line. **Do:** Draw no ground of a row of which less than 8 px show.
- **conversation/unread, conversation/scrolled-up, conversation/thread-news**, phone, both themes (minor; R1-32,
  R1-33, R1-59). The pill lies over text on a phone, and half letters stick out around it. **Do:** A 36 px drawing
  inside the 44 px target, or a fade that reaches past the pill.
- **conversation/failed-unsent**, phone, both themes (minor; R1-37). The gaps between "Not sent.", "Try again" and
  "Delete" are not equal. **Do:** Count the padding of the button in the first gap.
- **conversation/editing**, phone, both themes (minor; R1-43). In the edit box on a phone the text starts 16 px in and
  the buttons end 8 px from the edge. **Do:** Padding 8, text 4 further in, as the composer has.
- **direct/deactivated**, phone, both themes (minor; R1-83). The sentence in the bar breaks early, before "any more."
  **Do:** Use the full width inside the padding.
- **conversation/people**, phone, both themes (minor; R1-155, R2-55). The field of the people page starts 12 px under
  the header on a phone, and 24 px on the other pages. **Do:** 24 px.
- **conversation/reconnecting, conversation/unreachable**, desktop, both themes (polish; R1-61, R2-04). Under the page
  bar the fade smudges the top of a tinted row. **Do:** No fade while the bar is there, or a clear gap of 8 px.
- **conversation/reactions**, desktop and phone, dark (polish; R1-30). In dark the bicycle almost disappears in its
  chip. **Do:** A slightly lighter ground for the chips in dark.
- **conversation/mentioned, conversation/code**, desktop and phone, both themes (polish; R1-31, R1-38). Long lines of
  code end hard at the edge of the block. **Do:** Fade the last 16 px while there is more.
- **conversation/private**, desktop and phone, both themes (polish; R1-34). The amounts in the table are left aligned.
  **Do:** `---:` in the demo message.
- **conversation/long-name**, phone, both themes (polish; R1-35). After a cut name the time stands 14 px away and not
  8. **Do:** End the box of the name at its dots.
- **conversation/empty**, desktop and phone, both themes (polish; R1-36). The start of an empty channel does not say
  what to do. **Do:** One dim line in the place of the topic.
- **conversation/archived-member**, phone, both themes (polish; R1-39, R1-160). The sentence in the bar leaves "here."
  alone on a line. **Do:** Balance the lines.
- **conversation/archived-member**, desktop, both themes (polish; R1-40). Without a button the bar looks like a
  message box with text in it. **Do:** Dim text, with the archive icon in front.
- **conversation/failed-unsent**, desktop and phone, both themes (polish; R1-41). "Try again" stands there twice, for
  the list and for the message. **Do:** Consider "Send again" for the message. Section 8.
- **conversation/people, conversation/thread-one, direct/right-to-left**, desktop, middle and phone, both themes
  (polish; R1-44, R1-56, R1-85). Arabic names come in a fallback font that is lighter, smaller and 2 px higher.
  **Do:** Name an Arabic system font with real weights, and one letter in the small avatar.
- **conversation/people**, desktop, middle and phone, dark (polish; R1-45). In dark the circle round the plus of
  "Invite people" almost disappears. **Do:** `--border-strong`, or `--hover` as its ground.
- **conversation/delete**, desktop and phone, both themes (polish; R1-46). The message has 14 replies, and the
  question does not say that they stay. **Do:** Say it when there are replies.
- **conversation/delete**, desktop and phone, dark (polish; R2-05). In dark the bar beside the quoted message is hard
  to see. **Do:** `--control`.
- **conversation/thread-open**, desktop, both themes (polish; R1-47). Nothing marks the message whose thread is open.
  **Do:** `--row-hover` while the pane is open.
- **conversation/hover**, desktop, dark (polish; R1-48). In dark the hovered row is barely lighter than the page.
  **Do:** One step lighter.
- **conversation/thread-deleted**, desktop and phone, both themes (polish; R1-57). The circle of a deleted message is
  that of a skeleton. **Do:** A small bin in it, or only an outline.
- **conversation/thread-loading**, desktop and phone, light (polish; R1-58). The divider of the skeleton is paler than
  the real one and has no label. **Do:** `--border`, with a block in the middle.
- **conversation/unreachable**, desktop and phone, both themes (polish; R1-62). "Try now" does not look as if it can
  be pressed. **Do:** Underline it, or a small secondary button.
- **conversation/thread-not-joined**, desktop, both themes (polish; R1-63). The same sentence stands in the channel
  and in the thread beside it. **Do:** Only the button in the pane, or a shorter sentence.
- **conversation/updated**, desktop, both themes (polish; R1-67). The info bar and the mention row below it have the
  same blue. **Do:** A hairline below the bar.
- **conversation/notify-menu, kit/overlays**, desktop, both themes (polish; R1-68, R1-146). The hint of the menu ends
  in "your list." on a fourth line. **Do:** The full width, or balanced lines.
- **conversation/people-menu**, desktop and phone, both themes (polish; R2-03). "Remove from channel" has the icon of
  leaving. **Do:** Another one, such as `close`.
- **direct/deactivated**, desktop and phone, both themes (polish; R1-84). Only the bar at the bottom says that Noor is
  deactivated. **Do:** The tag "Deactivated" in the header.
- **direct/several**, desktop and phone, both themes (polish; R1-88). A conversation of three has only Priya's face.
  **Do:** Consider two small faces. Section 5.3.

## Files

- **direct/files**, phone (minor; R1-169). The sheet of a file does not say which file it is about. **Do:** Start it
  with the name, and the size below it.
- **conversation/viewer**, desktop and phone, both themes (minor; R1-49). The corners of a picture in the viewer are 4
  px round, and 8 in the conversation. **Do:** 8 px, and none on a phone.
- **conversation/viewer**, phone, both themes (minor; R1-50, R1-51, R1-153, R2-58). On a phone the viewer's title
  starts at 16 px and not at 12, its close button and arrow are not on one line, and a cut name leaves a hole before
  the dot. **Do:** The 12 px gutter, one distance at the right, and a name as wide as its text.
- **direct/files**, desktop and phone, both themes (minor; R1-79, R2-48). The gap above the sound player is 10 px,
  between other files 8. **Do:** Draw the player as a block.
- **direct/files**, phone, both themes (minor; R1-81, R1-151, R2-49). On a phone the browser's ⋮ stands beside moot's
  ⋯, and the player is 45 px narrower than the cards. **Do:** Take download and speed out of the browser's menu, and
  give it the width of a card with ⋯ inside.
- **direct/files**, desktop and phone, dark (minor; R1-80, R1-152, R2-50). In dark the browser's sound player looks
  like a part of another app. **Do:** `--code`, the border and the radius of the cards, as far as the browser allows.
- **kit/messages**, phone, both themes (minor; R1-139, R2-06). The card of a sound that cannot be shown has its ⋯
  outside. **Do:** The normal file card, at full width.
- **kit/messages**, desktop, both themes (minor; R2-07). That card is 1 px narrower than the boxes above it. **Do:**
  400 px.
- **conversation/viewer**, phone, light (polish; R1-52). In light the page behind the viewer shows through on a phone.
  **Do:** Bars that are fully black, or a darker `--scrim-image`.
- **conversation/files-failed, kit/messages, composer/files**, desktop and phone, both themes (polish; R1-53, R1-141,
  R1-158, R2-01, R2-59). A name cut before its ending shows four dots in a row: "frame-pl….pdf". **Do:** Keep a few
  letters before the ending: "frame-p…me.pdf". Section 6.
- **conversation/files-failed**, desktop and phone, both themes (polish; R1-54). The icon stands 4 px above the name.
  **Do:** 8 px.
- **direct/long-name**, desktop, both themes (polish; R1-82). The name is cut while 80 px of the card stay empty.
  **Do:** Use the width, and make room for the buttons only on hover.

## The message box and emoji

- **composer/too-long**, phone, both themes (minor; R1-65). On a phone a text that is too long does not show its end,
  nor that there is more. **Do:** Keep the caret in view, and fade the edge.
- **composer/files**, desktop and phone, both themes (minor; R1-70, R1-149, R2-02, R2-60). In light the square behind
  the type icon can hardly be seen, and the tile is a card in light and only an outline in dark. **Do:** One relation
  to the composer in both themes, and a square that shows, or none.
- **composer/files**, desktop and phone, both themes (minor; R1-150). "Try again" on a file is blue text, and on a
  message a button. **Do:** The same in both places.
- **composer/emoji**, phone, both themes (minor; R1-72). The emoji in the list are 16 px on a phone and stand 2 px to
  the left. **Do:** 20 px, in the middle of the column.
- **emoji/open, emoji/found**, phone, both themes (minor; R1-73, R2-09, R2-61). The grid of emoji ends 22 px before
  the search field on a phone. **Do:** Spread the seven columns over the width.
- **emoji/found, emoji/none**, desktop and phone, both themes (minor; R1-74, R2-46). The search field of the picker
  has no clear button. **Do:** The search variant of `input`.
- **emoji/none**, phone, both themes (minor; R2-10, R2-47). On a phone "nothing found" stands right under the field,
  and on a desktop in the middle. **Do:** The middle, or say why not in section 5.6.
- **composer/files**, desktop, both themes (polish; R1-69). The name of a failed file is short because "Try again"
  stands beside it. **Do:** "Try again" on the second line.
- **kit/messages**, phone, both themes (polish; R2-08). On a phone the corners of the tiles nearly touch the round
  corners of the box. **Do:** A smaller radius for the box while it has files, or a larger one for the tiles.
- **emoji/none**, desktop and phone, both themes (polish; R1-75, R2-11). The strip for the name of the emoji stays,
  with its line, when there is none. **Do:** Keep the room, hide the line.
- **composer/at, composer/emoji**, desktop and phone, both themes (polish; R1-76, R2-12). The list stands 4 px above
  the message box, and its shadow falls on it. **Do:** 8 px, or the shadow only upwards.
- **composer/drop**, desktop and phone, both themes (polish; R1-77). The drop area hides the whole conversation.
  **Do:** Let it show through. The fixer tried it: that needs a new token in section 2 first.
- **composer/at**, desktop, both themes (polish; R2-70). Beside a long name the note is cut to "not in this…". **Do:**
  Cut the name and keep the note.

## Channels, dialogs and people

- **channels/archived**, desktop and phone, both themes (minor; R1-102). The tag beside a name sits 1 px high. **Do:**
  On the baseline of the name.
- **channels/default**, desktop, both themes (minor; R1-154, R2-54). The list starts 12 px under its field, and on
  other pages 16. **Do:** 16 px everywhere, also in the skeleton.
- **message-new/picked, channel-add-people/picked**, phone, both themes (minor; R1-86, R1-93). With people picked the
  sheet on a phone keeps 220 px of empty room, and the field an empty second row. **Do:** A sheet that shrinks when
  its list is closed. Section 4.
- **profile/long-name**, desktop, both themes (minor; R1-89). The tip of the back arrow stands 5 px to the right of
  the face and the name. **Do:** Move it 5 px to the left, as on a phone.
- **invite-people/created, settings/add-device, server/sign-in-link**, desktop and phone, both themes (minor; R1-100,
  R1-126, R1-136). In a copy field "Copy" ends 19 px from the right edge, and the text starts 9 px from the left.
  **Do:** The label to the right inside its reserved width.
- **message-new/empty**, desktop and phone, both themes (polish; R1-87). Nothing says that one can pick several
  people. **Do:** A hint such as "One person, or up to 7."
- **channel-new/taken**, desktop and phone, both themes (polish; R1-90). The red border and the blue ring compete
  round one field. **Do:** The ring in `--danger` when the field is wrong. Section 4.
- **channel-add-people/picked**, desktop and phone, both themes (polish; R1-94). The focus ring ends where the hint
  begins. **Do:** 8 px below a control, or accept it.
- **channel-new/private**, desktop and phone, both themes (polish; R1-96). With Private on, the field Name still has a
  #. **Do:** The lock.
- **channel-edit/default**, desktop and phone, both themes (polish; R1-97, R2-14). The topic is cut in the field where
  one edits it. **Do:** The textarea that grows with its text.
- **invite-people/empty**, desktop, both themes (polish; R1-99). The two choices have different widths. **Do:** The
  same width, as on a phone.
- **channel-leave/undo**, phone, both themes (polish; R1-95). On a phone the toast begins 1 px after the word
  "Channels". **Do:** As wide as the search box.
- **channels/none**, desktop and phone, both themes (polish; R1-103). "Nothing found" has no sentence that helps.
  **Do:** "Try another word, or show the archived ones too."
- **channels/coming**, desktop, both themes (polish; R1-104). One bar stands for the field and the check box. **Do:**
  Two blocks, as on a phone.
- **channels/loading**, desktop and phone, both themes (polish; R1-105). The second line of every skeleton row is 64
  px, and the real ones are 200 to 480. **Do:** Widths from 160 to 280 px.
- **channels/default**, desktop, both themes (polish; R1-159). "New channel" stands in the header, "New invite" and
  "New workspace" above the rows. **Do:** One place on all three pages.
- **profile/deactivated**, phone, both themes (polish; R1-91). Nothing says why there is no button. **Do:** "Noor de
  Vries can’t read messages any more."
- **profile/me**, phone, both themes (polish; R1-92). Your own profile has nothing to press. **Do:** "Edit profile",
  with M4.

## Search, the palette and shortcuts

- **search/filter-open**, phone, both themes (minor; R1-106, R2-56). The list of people stops 16 px above the bottom
  of the sheet and cuts a name in two. **Do:** Let it run to the edge, with the room after its last row.
- **shortcuts/default**, phone, both themes (minor; R1-119). The last row of the sheet is cut at the foot of its
  letters. **Do:** The same: the padding inside what scrolls.
- **search/loading**, phone, both themes (minor; R1-107). Skeleton rows on a phone are 92 px, and results 120 to 144,
  so the page moves. **Do:** Two or three lines of text in each.
- **search/filtered**, desktop and phone, dark (minor; R1-108). In dark a filter that is set hardly differs from one
  that is not. **Do:** `--pressed`, or a `--control` border.
- **search/results**, desktop and phone, both themes (minor; R1-110). The times of results have proportional digits.
  **Do:** `tabular-nums`.
- **search/filter-open**, desktop and phone, both themes (polish; R1-109). An open filter looks like one that is set.
  **Do:** `--pressed` while it is open.
- **search/results**, desktop and phone, both themes (polish; R1-111). A result from a direct message shows the same
  face and name twice. **Do:** "Direct message with Tom Becker", with an icon.
- **search/results**, desktop and phone, both themes (polish; R1-112). The line of the place has 4 px between icon and
  name. **Do:** 8 px.
- **search/results**, desktop and phone, both themes (polish; R1-113). A long text is cut in the middle of a word.
  **Do:** After the last whole word.
- **search/results**, phone, both themes (polish; R1-114). On a phone the three filters take two rows. **Do:** Shorter
  labels while nothing is set.
- **search/filtered** (polish; R1-171). A long channel in the filter moves "When" to a second line. **Do:** Cut it at
  about 200 px, with the full name in the tooltip.
- **search/empty**, desktop and phone, both themes (polish; R1-115). The placeholder and the title are the same words.
  **Do:** "Find a message". Section 8.
- **search/none**, desktop and phone, both themes (polish; R1-116). With a filter set, the sentence blames only the
  words. **Do:** Name the filter.
- **search/filter-open**, phone, light (polish; R2-57). The field in this sheet stands 8 px from the side, and in the
  emoji sheet 16. **Do:** 16 px in both.
- **palette/empty**, desktop, both themes (polish; R1-117). The palette ends exactly after a row, so nothing says that
  there is more. **Do:** A fade, or half a row.
- **palette/empty**, desktop and phone, both themes (polish; R1-118). Unread rows look like recent ones. **Do:** The
  count, as in the sidebar.
- **palette/none**, desktop, both themes (polish; R1-122). The first row starts 4 px below the focus ring. **Do:** 8
  px when no label comes first.

## Settings and server

- **settings/passkey-remove**, desktop, both themes (minor; R1-124). "sign-in" breaks at its hyphen. **Do:** Keep it
  together.
- **settings/workspace**, desktop and phone, both themes (minor; R1-125). The address stands without a label between
  the field and the button. **Do:** The label "Address".
- **server/people-menu**, desktop and phone, both themes (minor; R1-132, R2-51). "Make server admin" has the icon of
  Settings. **Do:** Another one, such as `key`.
- **server/sign-in-link**, desktop, both themes (minor; R1-133). "Noor." stands alone on the second line. **Do:**
  `text-wrap: pretty`.
- **settings/list**, desktop, both themes (polish; R1-121). On a desktop the header says "Settings" and the row "On
  this device". **Do:** The name of the row in the header.
- **settings/invites**, desktop and phone, both themes (polish; R1-123). The page does not say what an invite is.
  **Do:** "Links that let people in." above the button.
- **settings/add-device**, desktop and phone, both themes (polish; R1-127). The warning and "Copy it now." are one
  paragraph. **Do:** Two, with "Copy it now." first.
- **settings/account-link**, desktop and phone, both themes (polish; R1-128). Without a passkey the blue button is
  Save, and not "Make a passkey here". **Do:** Swap the two.
- **settings/account**, desktop and phone, both themes (polish; R1-129). Two lines say that it is the same in all
  workspaces. **Do:** Let the hint say what a handle is for.
- **settings/account**, phone, both themes (polish; R1-130). On a phone the two stacked buttons have different widths.
  **Do:** Both as wide as the column.
- **settings/account**, phone, both themes (polish; R1-131). On a phone the dots of a row end 15 px before the
  hairline. **Do:** Let the target reach past the column.
- **server/people**, desktop, both themes (polish; R1-135). The field is 400 px wide and the list 656. **Do:** The
  same width.
- **server/people**, desktop and phone, both themes (polish; R1-157). The only list of people without faces. **Do:**
  The avatar of 36 px. Section 5.13.

## The kit page and the page without the app

- **kit/lists**, desktop and phone, both themes (minor; R1-142). The skeleton of the sidebar has no ground, no blocks
  and no label. **Do:** As section 4 has it.
- **kit/lists**, desktop and phone, both themes (minor; R1-143). "Browse channels" follows the last channel without
  the 8 px. **Do:** Add them.
- **kit/overlays**, desktop and phone, both themes (minor; R1-144). The palette's field has text and no clear button.
  **Do:** Show it.
- **kit/overlays**, phone, both themes (minor; R1-145). On a phone the palette is a floating card, which never exists.
  **Do:** Draw it as the page it is.
- **kit/overlays**, desktop, both themes (minor; R2-53). "New message" has the speech bubble in the kit and a plus in
  the real palette. **Do:** One icon; the bubble says more.
- **kit/messages**, desktop, both themes (polish; R1-140). The ground of a mention row ends 2 px below its content.
  **Do:** 6 to 8 px, or say in section 6 that it is meant.
- **no-ui/page**, desktop and phone, both themes (polish; R1-147). Inline code has no border here. **Do:** The 1 px
  hairline of section 6.
