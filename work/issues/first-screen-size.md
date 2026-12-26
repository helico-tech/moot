# The first screen has 1 KB of JavaScript left

**Found in** M2.5-04. **Pick up with** the first story that `just speed` stops, and at the latest M3.

The budget is 340 KB as sent (testing.md, section 10). With the switcher it is 337.3 KB, and with passkeys and joining
(M2.5-05) 338.7 KB. The page Account still comes in M2.5.

**Do:** load late what the first screen does not show, with `late()` in `routes.tsx` as the settings do: the dialogs "New workspace",
"New channel" and "Invite people", or the pages of somebody who is not signed in.

**Test:** `just speed` says less than 330 KB, and the dialogs still open at once.
