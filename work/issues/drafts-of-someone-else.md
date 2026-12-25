# Someone else who signs in must not see the drafts

**Found in** M1-02. **Pick up with** M1-07, which brings drafts and unsent messages.

Whoever signs out takes what the browser kept along, all but the theme. Whoever *was signed out* (a session that ended, an account that is
deactivated) keeps it, so that nothing typed is lost. Then ui.md, 5.14, wants a new person's sign-in to clear it. Today the browser does not
know who was there before, and nothing kept is private yet: `moot.last` is the only one.

**Do:** keep whose it is (the user's id) beside the drafts. When `client.boot` answers with another id, call `forget()` of `lib/kept.ts`
before anything kept is read.

**Test:** end to end: Mia types, her session ends, Ben signs in in the same browser and sees no draft. When it is Mia herself who signs
in again, hers is there.
