# What the design review of M0 left: minor and polish

**Found in** the review of M0, [M0.md](../design-review/M0.md). **Pick up with** M1-01 for the first part, which is due before 0.2.0. The
rest goes with the next story that touches the file.

73 problems. None is a blocker or major: the two majors that are open are in the record, and wait for the owner. An id names the round
and the finding; several ids are one problem that was found more than once. Where a line says that ui.md changes, change the page in the
same commit. When a problem is fixed, take its line out, and delete this file with the last one.

## Before 0.2.0: security

- **`moot-server/src/http.rs`** (minor; R1-57). One client can shut everybody out by holding unfinished requests open: neither
  headers nor bodies have a time limit. With a limit of 256 open files, 300 such requests stopped `/healthz` until the client
  left. **Do:** give up on headers after about 10 seconds and put a timeout around `read()`. `axum::serve` has no setting for the
  headers: it needs hyper-util's connection builder (a new dependency, so an ADR) or a wrapper around the listener. Look at the
  256 open files of the Homebrew service too: event streams count against them.
- **`moot/src/cli.rs`, `Failure::print`** (minor; R1-59). The CLI prints a server's error message as it is, so a hostile server
  can clear the terminal or fake lines. In JSON, U+009B and U+202E get through. **Do:** one function that writes control
  characters, U+202A to U+202E and U+2066 to U+2069 as escapes, valid JSON with `--json`. Use it here now, and for all output with
  M5-04 (testing 9.2).
- **`tests/it/access.rs`** (minor; R1-66, R2-57). The access test has no caller `gone`, the old session of a deactivated person
  (testing 9.1). **Do:** add it with the first operation that needs a sign-in (M1-01).
- **`store/people.rs`, `fn caller`** (minor; R1-65). No test sees whether the role read from the database is the person's own.
  **Do:** store an owner, an admin, a member and a bot, and check the role that `session_caller` and `token_caller` give.

## Tests that miss something

- **`tests/it/contract.rs`** (minor; R1-64, R2-56). A `.fallback(` added to `http.rs` is seen by no test. **Do:** skip `http.rs`
  only for the four route words, and count `.fallback(` there too.
- **`styles/classes.test.ts`** (minor; R1-67, R2-58). Raw values pass: `bg-[#ff0000]`, `text-[13px]`, `bg-(--nope)`. **Do:**
  report a value in square brackets and an unknown `(--name)` too, and allow the few that are meant by name.
- **`e2e/shots/scan.ts`** (minor; R1-70). With a dialog open, `offscreen` and `cut` report what lies below the window behind it.
  **Do:** leave out what is inside `[aria-hidden=true]` or `[inert]`, with that page as a good sample. In a commit of its own
  (testing 7).
- **`e2e/overlays.spec.ts`, "a sidebar row says what one sees"** (minor; R3-43). The test sleeps for 600 ms. **Do:** use
  `page.clock.install()` and `page.clock.runFor(600)`.

## Pages and scripts

- **AGENTS.md** (minor; R1-61, R2-54, R3-42). `just site`, `site/`, the compose file and the commands `backup`, `setup-link`,
  `reset-link` and `watch` are listed as if they were there. **Do:** name the milestone that brings each, as the line of
  `skills/moot/` does.
- **work/queue.md** (minor; R1-62). It says that M0-01 will bring the design pages in line. That is done. **Do:** say that they
  name the same milestones, and drop the link.
- **docs/design/testing.md, 4.4** (minor; R2-55). It puts all E0 scenarios in `e2e/start.spec.ts`, which does not exist. E0-08 and
  E0-10 are in `e2e/shell.spec.ts`. **Do:** name both files.
- **`scripts/release.sh`, `check` and step 4** (minor; R1-87). With a space after "## Unreleased" in the changelog the check
  passes and the heading is not changed. The tag still goes out, and the version number is lost. **Do:** ask for the exact line,
  and check after step 4 that Cargo.toml and CHANGELOG.md have the version.
- **`scripts/release.sh`, the trap before `check`** (polish; R1-90). It puts `work/progress.json` back with a plain `cp`, so a
  reader can see half a file. **Do:** copy beside it and `mv`, and name this exception in release.md, section 6.

## What the app does

- **home/workspace-menu and every dialog**, desktop and phone (minor; R1-48, R2-44, R3-33). Back does not close an open menu,
  sheet or dialog. It changes the page under it, or leaves moot, and typed text is lost. **Do:** close them when the route
  changes; on a phone Back closes the sheet first. Write the rule in ui.md, section 3.
- **kit/dialog and every menu**, desktop and phone (minor; R2-42, R3-34). A double click opens a dialog or a menu and closes it
  again. **Do:** ignore a press beside it, or on its opener, for about 500 ms after it opens.
- **settings/list**, phone, both themes (minor; R3-35). A double tap on the back arrow also opens the workspace menu. **Do:** take
  no press on the new page for about 300 ms.
- **kit/dialog**, desktop and phone (minor; R2-46, R3-36). Esc throws away what was typed in a form, which a press beside it does
  not. **Do:** keep it for the next opening until it is sent or cancelled. Write it in ui.md, section 5.
- **kit/dialog**, desktop light (minor; R1-46). With the focus on the ✕, the first Esc closes only the tooltip. **Do:** close both
  with one press, as toasts do since 6d41c93.
- **settings/list**, desktop light (minor; R1-51). Another open tab does not follow a change of the theme. **Do:** listen to
  `storage` and change the colours and the chosen option.
- **settings/list**, at 700 px (minor; R1-52). The focus is lost when the window crosses from the wide layout to the phone's.
  **Do:** give it to the other way back.
- **kit/overlays**, desktop light (minor; R2-47). A menu with a choice opens on its first row and not on the chosen one. **Do:**
  start at the chosen row, as a select does.
- **settings/list**, desktop and phone (minor; R3-37). The first visit to Settings shows a skeleton until 325 to 355 ms after the
  press, though its files are there after 49 ms. Tab leaves the page meanwhile. **Do:** fetch the files when the workspace menu
  opens, and hold nothing back once it is there.
- **kit/dialog**, desktop and phone (minor; R3-38). After a double click on Create channel the wrong field does not get the focus.
  **Do:** move it whenever an answer brings an error.
- **`/kit/dialogs`, toasts**, desktop, both themes (minor; R3-39). The button of a toast is in the Tab order, which ui.md, section
  7, says it is not. **Do:** `tabindex=-1` until F6 has gone there, or change section 7.
- **`/kit/dialogs`, New message**, desktop light (minor; R2-49). The list covers the error under the field only in part, and the
  field stays red while one puts it right. **Do:** clear the error at the first letter. Goes with R3-32.
- **kit/dialog**, every size and theme (polish; R2-50). An error under a field without a hint makes the dialog grow by 20 px, and
  the button just pressed moves. **Do:** keep a line free under a field that can be wrong.
- **`components/ui/dialog.tsx`**, phone (polish; R3-44). A sheet closed and opened again within 100 ms puts the list above the
  field. Seen only with a script. **Do:** set `here` to false as soon as the dialog is asked to open or close.
- **every sheet**, phone light (polish; R1-54). The grab bar invites a drag, and nothing happens. **Do:** let it close the sheet,
  or drop it from ui.md and the sheets.

## Controls

- **kit/controls**, every size and theme (minor; R1-01, R2-18, R3-05). A loading button of the middle size without an icon has 4
  px at its sides in place of 12. **Do:** lay the spinner over the label, as the small one does, and say so in ui.md, section 4.
- **kit/controls**, every size and theme (minor; R1-02, R1-71, R2-20, R3-03). The error of a single check box stands under the box
  and lower, not where its hint stands. **Do:** the label's column, at the hint's distance.
- **kit/controls**, phone, both themes (minor; R1-03). The options of a radio group are unevenly spaced after one with a hint.
  **Do:** the same space below an option with a hint.
- **`components/ui/choice.tsx`**, phone (minor; R1-74). When a label takes two lines, the hint lies over the second. **Do:**
  `max-sm:py-2.5` beside `max-sm:min-h-11`.
- **kit/controls**, phone, both themes (minor; R1-05, R1-73, R2-17). When copying fails, a phone says "Press ⌘C". **Do:** words
  for touch, such as "Hold to copy", in ui.md, sections 4 and 8, and in the copy field.
- **kit/controls, kit/dialog**, every size and theme (polish; R1-16, R2-11). The ring of a field takes all 4 px between it and its
  label or error. **Do:** draw the ring on the border, or make the gap 8 px.
- **kit/controls**, desktop, both themes (minor; R1-72, R2-19, R3-04, R3-22). The @ in a large field starts 3 px left of the text
  in a large field without one. They stand under each other on the setup page (M1-01). **Do:** the prefix of a large field gets
  the padding of a large field.
- **kit/dialog**, every size and theme (minor; R2-10, R2-29, R3-25). The # in the Name field is a typed character, and an icon
  everywhere else. **Do:** use the hash and at icons as prefixes.
- **kit/controls**, phone, both themes (minor; R3-01, R3-21). The hover of the eye button covers the border of the password field.
  **Do:** keep it 1 px inside the border.
- **kit/controls**, phone, both themes (minor; R3-02, R3-23). The segmented control is as wide as its words in the kit, and as
  wide as a field in Settings. **Do:** put the width into the component.
- **kit/controls**, desktop, both themes (polish; R2-39). The list of a select opens 4 px below its field, that of a combobox 8
  px. **Do:** 8 px for both.
- **kit/controls**, desktop, both themes (polish; R3-41). The focus ring starts in the colour of the text and fades to blue in 100
  ms. **Do:** leave `outline-color` out of the transition.

## Lists, menus and dialogs

- **kit/lists**, every size and theme (minor; R1-06, R3-08). At 28 px the gap around the presence dot touches the initials.
  **Do:** move the dot 2 px out, as at 20 px.
- **kit/lists**, every size and theme (minor; R1-07, R1-34, R2-38, R3-10, R3-26). "Invite people" has the icon of a person, where
  ui.md, 5.2, draws a plus. **Do:** the plus.
- **kit/lists**, every size and theme (polish; R1-08). Arabic initials join into what reads as a word, and look small. **Do:** a
  zero-width non-joiner between them, and a fallback font of Inter's height.
- **`components/ui/list-row.tsx`**, phone (minor; R1-76). A one-line row that is not the first is 43 px high. **Do:** a hairline
  that takes no height, and a second such row in the kit.
- **kit/lists**, every size and theme (minor; R2-31). The first line of a list row has weight 500, where the type table allows it
  only for buttons. **Do:** 400, or add the use to the table.
- **kit/lists**, every size and theme (minor; R3-09). The private channel "money" has a button Join, which cannot exist. **Do:**
  put Join on a public channel.
- **kit/lists**, light, both sizes (polish; R3-11, R3-27). The hover of a sidebar row can hardly be seen (1.05:1), and skeleton
  lines there have the same grey. **Do:** a darker `--hover` in light, or one for the sidebar, with the contrasts checked again.
  Draw that skeleton on `--sidebar`.
- **`/kit/dialogs`, New message**, desktop, both themes (minor; R3-40). The list of people does not say which one is a bot.
  **Do:** the "Bot" tag after the name, as on the chip.
- **kit/overlays**, phone, both themes (minor; R2-05). Chips in a combobox: 5 px to the edge, 12 px between them. **Do:** about 8
  px for all.
- **kit/overlays**, every size and theme (minor; R1-20, R2-04, R3-12). A page bar with a button is 4 px left of the middle.
  **Do:** a negative right margin as wide as the button's padding.
- **kit/overlays**, desktop, both themes (minor; R1-21). The caption "Actions" is closer to the next example than to its own.
  **Do:** 12 px below its own, 32 px above the next.
- **kit/overlays**, every size and theme (polish; R1-27, R1-42, R2-08). The completions hang on a search field, which the app
  never does. **Do:** a plain field, and the composer once it is there (M1-07).
- **kit/overlays**, desktop, both themes (minor; R2-33). The field of the palette is 40 px high, which ui.md keeps for sign-in
  pages. **Do:** 32 px, or name the palette there.
- **home/workspace-menu, kit/dialog**, phone, both themes (polish; R1-40, R2-35, R3-29). Sheets start at 16 px for menus and at 24
  px for dialogs, over a page at 12 px. **Do:** one inset for all sheets, in Anatomy (ui.md, section 4).
- **kit/dialog**, phone, both themes (minor; R2-09, R3-07). 26 px above the switch "Private", where the other fields are 16 px
  apart. **Do:** let its 44 px target reach into the gap.
- **kit/controls**, every size and theme (minor; R1-33). "What is this channel for?" is a placeholder in the kit and a hint in the
  dialog. **Do:** a hint in both, as ui.md, section 8, says.
- **`/kit/dialogs`, New message**, every size and theme (polish; R2-51). New message has no Cancel, New channel has one. **Do:**
  one rule for all forms, in ui.md, section 4.
- **kit/confirm**, desktop, both themes (polish; R2-12, R3-18). The quoted message is louder than the sentence that says what will
  happen. **Do:** the sentence in `--text`, or the quote at 14 px.
- **kit/confirm**, phone, both themes (polish; R3-20). On the page behind, wrapped buttons of one group are hard to tell from the
  next group. **Do:** 8 or 12 px inside a group, 24 px between groups.
- **`/kit/dialogs`, New message**, every size (minor; check after round 3). After erasing what was typed, the first person of the
  list (oneself) is highlighted, and Enter picks them; Tab and Open do not. **Do:** highlight nothing while the field is empty,
  until an arrow key or the mouse chooses a row. Say so in ui.md, section 4. Before M2 builds the real dialog.
- **`/kit/dialogs`, New message**, desktop (minor; check after round 3). A double click on Open sends twice, because the button still
  takes presses while the dialog closes. **Do:** in the shared form, ignore a submit from the moment it is sent until the form is
  gone. Before M1 has its first form.
- **`/kit/dialogs`, New message**, every size (minor; check after round 3). It says "Nobody matches" about somebody who is already
  picked, and holds the form back. **Do:** drop the text and go on, or say "Tom Becker is already picked."
- **`/kit/dialogs`, New channel**, every size (minor; check after round 3). A late answer puts its error under a name that was
  changed in the meantime. **Do:** show a field's error only while the field still holds what was sent.
- **`/kit/dialogs`, New message**, phone with the keyboard open (minor; check after round 3). With five people picked the error is
  cut through by the edge of the scrolling part. **Do:** scroll the field with its error into view.
- **`/kit/dialogs`, New message**, desktop (minor; check after round 3). The open list lies over Open; with three rows there is
  nowhere to press it. **Do:** room for the list in the dialog, or no list on an empty field once somebody is picked.
- **`/kit/dialogs`, New message**, screen readers (minor; check after round 3). While the list is open the title, Close and Open are
  hidden, and two buttons are called "Dismiss". **Do:** do not hide the rest of the dialog: a combobox list is not modal.
- **`/kit/dialogs`, New message**, every size (polish; check after round 3). With everybody picked it says "Everyone is already in
  it." **Do:** "You picked everyone.", in section 8.

## Foundations

- **kit/foundations**, every size and theme (minor; R1-09, R2-26, R3-14). The red dot on the mark touches a bubble and is as light
  as the tile (1.06:1). **Do:** a gap of 2 units around it, and in ui.md, sections 5.2 and 9.
- **kit/foundations, home/default**, desktop, both themes (polish; R1-10). At 16 and 24 px the mark becomes a white blob. **Do:**
  a small drawing with a wider gap and shorter tails.
- **kit/foundations**, every size and theme (minor; R2-25, R3-13). The eight avatar colours are missing. **Do:** a row with their
  values and white initials.
- **kit/foundations**, desktop, both themes (minor; R1-69). Two names in the list of colours sit 8 px higher than the others.
  **Do:** drop `lg:grid-cols-3`.
- **kit/foundations**, every size and theme (polish; R2-27). The three sizes of an icon stand on one bottom line, not one middle
  line. **Do:** centre them.
- **kit/foundations**, desktop, both themes (polish; R2-28). The swatches and the shadows use different columns. **Do:** the same
  gap for both.
- **kit/foundations**, desktop light (polish; R3-15). The caption of the largest shadow lies in that shadow. **Do:** 48 px between
  them.
- **home/default, not-found/page, kit/lists**, every size and theme (polish; R3-30). The icon of an empty state is the heaviest
  line on the page: 2.25 px at 24 px. **Do:** about 1.5 px at every size, in ui.md, section 2.
- **kit/controls, kit/lists**, phone, both themes (polish; R1-17, R2-24, R3-06). The line under the title ends in one word alone.
  **Do:** balance the lines.

## Pages

- **no-ui/page**, every size and theme (minor; R1-13, R1-36, R2-15, R2-34, R3-16, R3-24). The pieces of code have no 1 px line,
  and hardly show in dark. **Do:** the line of ui.md, section 6, in `crates/moot-web/src/not-built.html`.
- **no-ui/page**, desktop, both themes (minor; R3-17). The code stretches its line from 20 to 21 px. **Do:** a line height of 1 on
  the code.
- **home/workspace-menu**, desktop, both themes (polish; R2-14, R3-19). The workspace's name looks the same with its menu open as
  closed. **Do:** keep `--hover` behind it, and say so in ui.md, section 4.
- **home/workspace-menu**, every size and theme (minor; R2-13). The version reads "moot 0.0.0". **Do:** nothing to build: the
  release script sets the version with 0.1.0. Look at the picture after it.
- **not-found/page**, phone, both themes (polish; R3-28). The name beside the back arrow is 16 px, the title of Settings 17 px.
  **Do:** the title size beside every back arrow, in the type table of ui.md.
