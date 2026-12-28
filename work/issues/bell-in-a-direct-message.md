# In a direct message the bell says "Mentions", and one hears of every message

Found in the design review of M5-16. Minor.

The menu of the bell says "As in my settings Mentions", also in a direct message. The settings say "Mentions, direct messages and my threads",
and that is what holds: with the level `mentions` one is notified of every message in a direct message ([contract](../../docs/design/contract.md),
"Who is notified"). Whoever reads the menu for the first time thinks that the other one has to mention them. The choice "Mentions" was there
before too, and does the same as "Every message" there.

**Maybe:** in a direct message what stands behind "As in my settings" is "Every message" for the level `mentions`, and the choice "Mentions" is
left out. Somebody who chose it there before then has "Every message" ticked. [ui.md](../../docs/design/ui.md), section 5.3, "Bell menu", and
section 8, "Bell", change first.
