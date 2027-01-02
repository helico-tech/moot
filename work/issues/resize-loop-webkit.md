# WebKit now and then reports a ResizeObserver loop in the message list

**Found in** the merge of M2-01, in the end-to-end test "the keys on a message" (`e2e/edit.spec.ts`), in WebKit only: twice in some 60 runs.

The browser's console had `ResizeObserver loop completed with undelivered notifications.`, and nothing on the page was wrong. The message
is an error event on the window, so the test fails. It means that a row changed its height, and that what was drawn because of it changed
an observed height once more in the same frame. TanStack Virtual draws at once (`flushSync`) when a row changes while the list scrolls, which
could be it, but nobody has seen the step in which it happens. Not known: whether 0.2.0 has it too.

**Fixed in M5.9-10.** This was not a scroll or an older page arriving. With only four messages, Enter saved the edit of “three”.
The answer gave focus back to the article but left the close waiting for React. WebKit reported row 3 at 86 px. During that very
observer callback the list flushed the pending close and the same row shrank to 26 px. The other rows and the list box kept
their heights. WebKit could not report the second height in that frame.

To catch it, record the row heights and whether the editor is there before and after each observer callback. One of 80 runs
caught it. Repeating E, ! and Enter 20 times in the same test caught it in 3 of 12 runs. Closing at once on the answer alone
can show the old text for a frame. The editor now closes in one synchronous render after the cache has told the page about
the save. In 20 more runs of 20 saves, no callback closed the editor and no frame showed the old text. The browser error
check stays in place.

**Once more on 2 January 2027**, in "leaving happens at once, and Undo brings one back" on the Worker (run 53274685587). 150 repeats of that test and 288 rounds of leaving and
coming back in the Linux container did not bring it again, and nothing on the page was wrong. Since then the report says which sizes were told just before, and what changed
during that (`e2e/trail.ts`). Start there when it comes back.

**One cause found the same day.** The recorder told it at once, in Chromium too, where Playwright had never reported it: a toast was measured in a ResizeObserver, and
there it made the room that an open dialog leaves free. The dialog, which is observed as well, got lower during that. `toast.tsx` now makes the room before the browser draws
the toast, and the observer only follows later changes. All 508 cases in Chromium and the 121 in WebKit pass with the recorder on. In the test that failed on GitHub no dialog was
open, so that one can have another cause. The recorder stays.

**And a second cause, also on 2 January 2027** (run 53290915179). What comes in while one is away gets the line "New" above it. React set that line in an effect after
drawing, so now and then the list drew it while it measured the new message: the row went from 26 to 84 px inside the observer. Repeating that test gave it in 2 of 60 runs in
Chromium. `Messages.tsx` now sets the line before the browser draws, and 400 more runs did not give it.

The browser's sentence is an error event on the window, so the page also sent it to the server as a failure of the app. That is the likely cause of the extra `client.report`
in the reconnect check of the same run, which did not say what the report was; now it does. The page no longer reports this sentence, because nothing is broken: the sizes come a
frame later. In Chromium the recorder writes it in the trail of a test that fails, and does not fail a test by itself. In WebKit Playwright still fails the test.
