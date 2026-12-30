# Counting repeated warnings without storing an address

M5.9-09. The native [log](../../docs/design/log.md#the-same-again-and-a-flood) warns after 20 wrong keys from one address in ten minutes. It counts across kinds, including keys refused by a limit, but not a wrong site. Its clock starts with the first wrong key. The next window begins on the first wrong key at or after ten minutes. IPv6 uses the first 64 bits. The first warning and later counted lines can name the address, never with a person or a request number.

The native server can keep a pending line in memory. A Worker can sleep before the counted line is due. Its address limits already store a digest of the grouped address, not the address itself. This is still identifying data. It cannot supply the address for the delayed line.

Decide whether the Worker may show the grouped address on the first warning but leave it out of later counts. Keep the last `tries`, `count` and `since`. Never print the digest, invent a missing address or keep a second copy of the log. Check `http.limited` against the same rule for address limits. No change to native logging.

Before enabling this, verify that separate addresses never get added together, including at the storage limit. Test the twentieth attempt, expiry, an intervening deployment, sleep, time going backwards and a failed diagnostic write. The ordinary allowances and replies must not depend on diagnostic storage.
