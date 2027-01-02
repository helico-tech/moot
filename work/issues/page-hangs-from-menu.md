# A page hung twice after a menu opened a dialog

Twice on GitHub a picture of a phone took its whole 90 seconds: `settings/people-make-member`, and `channel-add-people/picked` in run
[53151219220](https://github.com/helico-tech/moot/actions/runs/53151219220). The trace of the second shows that the press on "Add people"
in the menu never came back, and that no script could run in the page after it. So the page itself stood still, not the test.

Not known: whether a script of ours or of Base UI loops, or Chromium stood still. 120 more pictures of these two on a Mac, and some 900 times menu
and dialog in Linux with the processor slowed down up to 20 times, did not hang.

The next time the report says it: "hangs in a script" with the functions, or "in the browser itself" (`e2e/fixtures.ts`). In the first case it is a
bug of moot that blocks a release; fix it before anything else.

**2 January 2027, run 53282095277, `server/people-menu` on a phone.** With the debugger on from the start the report now says "hangs, but not in a script: in the browser itself". So no
code of moot runs at that moment, and the page does not answer a mouse move either.
