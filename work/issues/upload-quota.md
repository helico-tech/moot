# One person can fill the disk of the server with uploads

**Found in** the review of 0.5.0. **Pick up with** M6-03, the pages for a host.

A person can upload 60 files at once and then one a second, of 50 MB each: 3 GB, and 3 GB more every minute. Uploads that are never
sent stay for 24 hours. When the disk is full every workspace of the server answers "The server's disk is full", so one member, or one
bot's token, of one workspace can stop all others. This is from reading the code; nobody filled a disk.

**Do:** limit the bytes that one person has in uploads that are not sent, for example to 1 GB, and refuse the next one as `too_large`
with a sentence that says what helps. Sum them in the transaction that writes the row. What was sent has no limit: decide whether a
workspace needs a quota, and whether a server stops taking uploads while it still has room for messages.

**Test:** uploads up to the limit, the next one is refused, and after one is sent or deleted there is room again.
