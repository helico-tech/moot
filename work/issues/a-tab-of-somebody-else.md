# A tab that slept can go on as somebody else

**Found in** M1-07, by reading the code; not tried. **Pick up with** M1-09, which looks at what a tab does when it comes back.

Mia's tab is asleep when her session ends. Ben signs in to the same browser, in another tab. Her tab wakes up and connects again, now with
Ben's cookie: the server takes it, and nobody tells the tab. It still shows what Mia could read, and what is typed there goes out as Ben.
What M1-07 keeps in the browser is safe: a tab reads and writes there only while the kept `user` is its own.

**Do:** a tab looks at the kept `user` of `lib/kept.ts` (the `storage` event tells of a change, and `connect` can look before it opens). When
it is somebody else, the tab loads the page again. The same when `client.boot` after a `reset` answers with another id.

**Test:** end to end: Mia has a tab open and is offline there, her session ends, Ben signs in in a second tab, and the first one comes back: it
is Ben's, without anything of Mia's.
