# The page where one says yes does not say until when

Found in the review of M5-17. Minor.

`/account/allow` says how long ago a program asked, and that goes on counting. It does not say that the question is over 10 minutes after
that. The terminal does: "The question stays for 10 minutes." Whoever reads the page slowly meets "This question is over." without a warning.
Nothing is lost: the program asks again.

**Maybe:** one sentence behind "Asked 1 minute ago …", from `expires_at`, which `allow.show` has already. The words go into
[ui.md](../../docs/design/ui.md), sections 5.16 and 8.
