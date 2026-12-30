# Logging more when the Server cannot write

M5.9-09. Keep `server.set_log` private until these two cases are settled. The native [contract](../../docs/design/contract.md) still applies.

## A full disk

On the native server an admin can turn up logging even when the disk is full. moot checks the admin again, applies the change in memory and logs `server.log_changed` with `action=missing`. It does not do that for other database errors.

In the Worker, the Server object must be able to sleep. The temporary change and its action commit together. At `183a67d0` on `lane/M5.9-09`, a failed write leaves both unchanged. This is safe, but it does not solve the full-disk case. Even the request allowance normally needs a write before the operation runs.

In local workerd 1.20261217.1, a disposable SQLite object refused `PRAGMA page_count`, `PRAGMA max_page_count` and `PRAGMA max_page_count=16` with `SQLITE_AUTH`. These failures, a duplicate primary key and a missing table all produced `Error` with `message` and `stack` but no `code`. This did **not** fill a database or establish how a hosted quota failure is reported. The binding exposes `databaseSize`, not proof that a particular write failed for lack of space.

Before enabling the operation, establish whether a supported signal distinguishes a full store from other failures and whether logging can still be changed for the requested period. Do not match error text, print exceptions, skip authorization or treat an arbitrary audit failure as a full disk. If the promise cannot be kept, get a decision on the difference. Keep the native behavior and test.

## Before the Server replies

The entry uses the temporary level from the Server reply. A request that ends sooner uses the configured level. Test a wrong method, a body over the limit, an interrupted body and a lost Server reply while `http=debug` is on. Ordinary operation input errors belong **after** admission; do not skip it to return an early error. Do not turn a failed log lookup into a repeated operation or disclose the override to the caller.
