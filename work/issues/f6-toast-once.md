# F6 twice did not go to a new toast, in WebKit on GitHub

`overlays.spec.ts`, "F6 goes to the button of the newest toast, and back", failed twice in the repeated runs on the Worker: the focus was not on Undo while the toast was there.

What is known on 2 January 2027: it passed 180 times in the Linux container, and 250 presses on an overloaded machine all went right. A press of F6 in the
next microtask after the button already works, so a person cannot be too fast for it. That does not say why it failed.

On recurrence, read the trail in the report: the last keys with a name, how many toasts there were, and where the focus went.
