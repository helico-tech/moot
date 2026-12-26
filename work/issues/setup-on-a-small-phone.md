# On the smallest phone the button of Setup lies over a bit of Handle

**Found in** M2.5-05, when M2.5-03 and M2.5-04 came together. **Pick up with** the designer review of M2.5.

At 320×568 the bar with "Make a passkey" covers the lower 14 px of the field Handle, until one taps that field: then it scrolls
clear. At 390×600 and larger nothing is covered.

M2.5-04 let the button of Setup scroll with the fields on every phone, because there were five. With passkeys there are four, and
the merge in M2.5-05 made it stay at the bottom again. Both cannot be had: the form is 140 px longer than that screen, and E0-07
(testing.md) says that the button stays in view there.

**Do:** choose. Make what is above Handle 14 px lower on such a screen, or let the button go along and change what E0-07 asks.

**Test:** 320×568 is one of the sizes of "on a low screen no button of a form lies over a field" (`e2e/invites.spec.ts`), and E0-07
says what was chosen.
