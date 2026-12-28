# A `null` with a question can hide the answer from a token that has ended

**Found in** M5-22.

`passkey.delete` and `provider.disconnect` end the token that asked. The same call with `question` still gets the answer. But when that call also has a field that the row does not have, with `null` in it, the answer is `unauthorized`. Everywhere else such a `null` counts as a field that is left out: `ops::call` takes them out, and `allow::answered` looks before that.

**Do:** take the `null` fields out in `allow::answered` too, with a line in `it_goes_with_what_it_asked_for`.
