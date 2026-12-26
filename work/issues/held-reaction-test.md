# Once, a finger that stayed on a reaction did not open the list of who

**Found in** M2.5-04, in one of two runs of `just e2e`. The cause is not known.

`e2e/reactions.spec.ts`, "on a phone the sheet of a message starts with six emoji, and a chip that is held says who": after the chip was held for 400 ms the
dialog "Reactions" did not come in 5 seconds. Then the test passed 20 times alone, and in the next whole run. The trace is lost.

**A guess:** `hold()` in the test measures where the chip is and then sends the finger there. The chip may have moved in between, because Ben's reaction had
just come in and the emoji picker had just closed; then the finger lands beside it.

**Do:** when it fails again, keep the trace first and look at where the finger landed. If it was on the chip, it is a fault of `useHold`, and not of the test.
