# Once, a tab did not go to whoever had signed in since

**Found in** M1-10, in one run of `just e2e` on a busy machine. The cause is not known.

`e2e/live.spec.ts`, "a tab goes to whoever has signed in since, at once": Mia's tab did not load again in the 10 seconds after Ben had signed in to the
same browser. Neither the `storage` event nor the next try of the stream, which both look at `isOthers()`, made it leave. The trace is lost. After that it
passed 20 times alone, twice in a run of `live.spec.ts` with 12 workers, and in three runs of `just e2e`.

**A guess:** between the end of Mia's session and Ben's sign-in the page asked the server for something, got a 401, and went to the sign-in page, which
does not load again. Then the page is right and the test has to rule it out.

**Do:** when it fails again, look at the trace first: is there a 401 before the sign-in, and which page is there? If Mia's page is still there, it is a
fault of the app, and serious: her messages stay on the screen of somebody else.
