# Move `last_used_at`, and send the cookie again

**Found in** M0-02. **Pick up with** M1-01, which makes the first session.

Contract 6 ("Lifetimes and secrets"): using a session or a token moves its `last_used_at`, at most once an hour, and a session's
cookie is then sent again. No story names it. `auth::identify` ends a session 90 days after `last_used_at`, but nothing moves
that yet. So without this a person is signed out 90 days after they signed in, even when they use moot every day.

**Do:** move it where an operation has let its caller in, not inside `auth::identify`. The event stream calls `identify` at every
ping and has no way to send a cookie: if it moved the time, no answer would ever see that the hour is over, and the browser would
drop the cookie after 90 days. When the write fails, log it and go on.

**Test:** with the clock moved 89 days and one call, and again 89 days, the person is still signed in; the second answer has the
cookie. A token's `last_used_at` moves too.
