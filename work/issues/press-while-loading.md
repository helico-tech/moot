# A press on the arrow back can get lost while a page loads

On a phone, in the first moment after a page was opened at its own address. A second press works. Minor.

Found on 2 January 2027 by "a phone shows one pane at a time, and its back works" on the Worker (run 53285109485). In WebKit in the Linux container, with up to 300 ms of delay for
each answer and a press as soon as the arrow is there, 32 of at most 2,400 presses did nothing, and the page stayed where it was.

Until the server has said who one is, `Booted` (`src/app/Shell.tsx`) draws `ConversationFrame`, a page with an arrow "Back to chat". Then `Outlet` draws the real page in its place, with a
new arrow. When the press began on the old one and ends on the new one, the browser makes no click of it.

To do: keep the same arrow. Let the route draw its `Page` at once and have only what is in it wait for the answer, as `loading` does already for a late part. Then the title stands
there earlier too. Test it with a press that begins before the answer and ends after it, which does not depend on speed.
