# The first screen has 3 KB of JavaScript left

**Found in** M2.5-04. **Pick up with** the first story that `just speed` stops, and at the latest M3.

The budget is 340 KB as sent (testing.md, section 10). With the switcher it is 337.3 KB. Passkeys, joining and the page Account still
come in M2.5.

**Do:** load late what the first screen does not show, with `late()` in `routes.tsx` as the settings do: the dialogs "New workspace",
"New channel" and "Invite people", or the pages of somebody who is not signed in.

**Test:** `just speed` says less than 330 KB, and the dialogs still open at once.
