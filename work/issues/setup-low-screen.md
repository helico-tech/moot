# On a low phone the button of Setup covers the password

**Found in** M2.5-02, when the review of M2 (R1-140) and M2.5-01 came together. **Pick up with** M2.5-03, which takes that field away.

R1-140 keeps "Start moot" at the bottom of a phone that is 560 px high or more, where it covers no field. M2.5-01 gave the page one
field more, the address of the workspace. So at 390×600 the button stands at 544 to 588 px and the password at 552 to 596.
"on a low screen no button of a form lies over a field" in `invites.spec.ts` fails for it.

**Do:** nothing before M2.5-03. Without the password the last field ends at 492 px, so the test should pass again as it is. When it does
not, fix the page and not the test.
