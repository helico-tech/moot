# One person can fill the disk of the server with uploads

**Fixed on `lane/M5.9-all` at `3ee0dc3a`.** The write that records a file counts each unsent upload at its full size, even if it shares bytes with another file. Tested on native SQLite, PostgreSQL and local Worker SQLite with R2. This does not limit sent history or the cost of storage.

**Found in** the review of 0.5.0. **Story:** [M5.9-07](../epics/M5.9-cloudflare.md#m59-07-private-r2-uploads-and-shared-upload-protection), on all storage backends.

A person can upload 60 files at once and then one a second, of 50 MB each: 3 GB, and 3 GB more every minute. Uploads that are never
sent stay for 24 hours. When the disk is full every workspace of the server answers "The server's disk is full", so one member, or one
bot's token, of one workspace can stop all others. This is from reading the code; nobody filled a disk.

**Do:** allow 1 GB by default in unattached uploads per workspace user, including bots. Refuse an upload that would exceed
it as `too_large` and say what helps. Check the sum in the transaction that writes the row, including when concurrent uploads
finish. Avoid leaving rejected bytes behind or removing bytes another file uses. Keep the 50 MB per-file default and 24-hour
cleanup. No total workspace quota or deletion of sent history. This does not cap storage charges.

**Test:** uploads up to the limit, the next one is refused, and after one is sent or deleted there is room again.
