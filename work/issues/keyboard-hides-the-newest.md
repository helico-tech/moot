# With the keyboard of a phone open, the newest message is sometimes not in view

**Found in** M5-19, by `e2e/phone.spec.ts`, "with the keyboard open the composer sits on it", in Chromium. It was there before that story: at one worker 9 of 24 runs failed
without it, and 11 of 24 with it.

Somebody is at the end of a channel, and the keyboard opens and closes a few times. The box for a message goes up with it, but the messages do not always follow: the newest one
stays behind the box, or is not drawn. One can scroll to it.

**Perhaps** (not proven): in `MessageList.tsx` a scroll to the end that is still on its way calls `onScroll`, which finds the list not at its end and forgets `pinned`. The next
change of height then leaves the list where it is.

**Do:** find out which of the steps forgets the place, put it right, and run the test with `--repeat-each=12`.
