# Logging more when the Server cannot write

**Fixed in M5.9-09** on `lane/M5.9-all` at `bf05f36b`. The default Worker implements [ADR 0020](../../docs/adr/0020-worker-host-differences.md). Local checks covered failed allowance, override and audit writes, early errors and lost replies. No hosted quota was exhausted. Native behavior stays unchanged.

## A full disk

On the native server an admin can turn up logging even when the disk is full. moot checks the admin again, applies the change in memory and logs `server.log_changed` with `action=missing`. It does not do that for other database errors.

In the Worker, the Server object must be able to sleep. The temporary change and its action commit together. At `183a67d0` on `lane/M5.9-09`, a failed write leaves both unchanged. This is safe, but it does not solve the full-disk case. Even the request allowance normally needs a write before the operation runs.

In local workerd 1.20261217.1, a disposable SQLite object refused `PRAGMA page_count`, `PRAGMA max_page_count` and `PRAGMA max_page_count=16` with `SQLITE_AUTH`. These failures, a duplicate primary key and a missing table all produced `Error` with `message` and `stack` but no `code`. This did **not** fill a database or establish how a hosted quota failure is reported. The binding exposes `databaseSize`, not proof that a particular write failed for lack of space.

Refuse the change if it cannot be saved together with its audit action, including on a full store. Do not match error text, print exceptions, skip authorization or treat an arbitrary audit failure as a full disk.

## Before the Server replies

The entry uses the temporary level from the Server reply. A request that ends sooner uses the configured level. Test a wrong method, a body over the limit, an interrupted body and a lost Server reply while `http=debug` is on. Ordinary operation input errors belong **after** admission; do not skip it to return an early error. Do not turn a failed log lookup into a repeated operation or disclose the override to the caller.
