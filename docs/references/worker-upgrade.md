# Checking a Worker upgrade locally

There was no 0.10.1 Worker release. This is a local check for the first release, not evidence of an upgrade
from the binary or of a browser deployment. See [hosting](../design/hosting.md#5-cloudflare) and the
[release checks](../design/release.md#cloudflare-distribution).

## Run it

From the repository root, after the [local Worker tools](worker.md#local-check) and pinned packages from
[`check-worker.sh`](../../scripts/check-worker.sh) are in `target/tools` and `target/check-worker`, run:

```sh
sh scripts/check-worker-upgrade.sh
```

Run it in sequence with the other Wasm builds. It uses their Cargo cache, builds offline with the lock file and
needs neither Chromium nor a Cloudflare account. It starts workerd on an ephemeral loopback port. All isolates
refuse outbound Fetch and the check fails on any attempt. Each run uses fresh synthetic data in a temporary
Miniflare directory. Do not supply credentials, an existing database or a real bucket.

## What the two builds mean

Both builds use the current Rust handlers, default features and the same Worker JavaScript. **A** is built from
a temporary copy of tracked build inputs under `target/`. Only there, the workspace version and its entries in
`Cargo.lock` get the suffix `-upgrade-test`. **B** is the ordinary build from the checkout. For example, on
`4c1d7a8d` these are `0.10.1-upgrade-test` and `0.10.1`. Neither is a published Worker. The check prints both
Wasm SHA-256 digests, requires different bytes and checks the actual versions reported by the running objects.

The [test](../../scripts/check-worker-upgrade.mjs) restarts workerd between steps with the same namespaces,
private R2 bucket and HTTPS origin. It runs the entry, `Server` and `Workspace` in separate local isolates so
it can choose the build of each. It uses the real private bindings, not simulated object replies.

- A creates two accounts with software passkeys, two workspaces, a private channel, messages, an attached file
  and a workspace token. The check compares account, session, passkey, workspace, user and channel identities,
  membership, read access and denials, the R2 key, byte count and content. Another origin is refused.
- It tries entry/Server/Workspace **B/A/B** and **A/B/A**. `server.info` and `Moot-Deployment` must identify
  Server, `client.boot` the Workspace. An unfinished sign-in must start again. The old passkey still works.
  After discarding a send result, read the committed message event after restart **before** retrying. The same
  nonce must return that message ID and leave the original event as the only creation.
- It runs **B**, rolls back to **A**, then returns to **B**. Each reads writes from the previous build. The
  upload limit, slow log threshold and configured provider remain available. A Server version change ends the
  temporary log setting. Setup stays closed. Even restoring the old binding after confirmed removal cannot
  revive a used rescue key. The test supplies the same synthetic provider secret; it checks configuration,
  not provider sign-in or Cloudflare's handling of secrets. It checks responses for exposed settings and the
  captured workerd log for private markers. A failure reports the phase and source line, not the contents.

## Schema boundary

The two builds have the **same schema and private protocol**. Only this combination is checked for mixed calls
and code rollback. A code rollback never rolls back a database. Do not assume compatibility when a migration,
private message or binding changes. Test the actual pair before recommending an upgrade or rollback.

Separately, a [local inspection module](../../crates/moot-server/src/store/check-worker-upgrade.mjs) replaces
the stopped application. It has no public handler and is not part of either app build. It uses the existing
[storage fixture](../../crates/moot-server/src/store/check-storage.mjs) to interrupt the migration transaction
before commit on populated Server and Workspace prefixes (21 and 24). After restart the old state must match,
then the real migration must succeed twice and retain the sampled data. On `4c1d7a8d` the resulting stamps
are **22 and 26**, in [registration order](../../crates/moot-server/src/store/migrations.rs).

Finally it advances just the schema stamp of the populated Workspace and then Server, one at a time. A must
return HTTP 503, and the store must explicitly require a newer moot. The other workspace remains usable while
only the first is incompatible. The test compares digests of the affected object's schema, rows and key-value
data before and after refusal, and checks the private bytes. It never lowers a stamp.

### Alarms during rollback

The inspection module also runs fresh application objects on that storage. Calling the alarm handler directly
must leave a pending alarm at exactly the same time. For a real workerd delivery the platform consumes the
alarm. The fixture catches the refusal so the platform does not retry it. Neither object may change application
data, including saved deadlines, or set a replacement alarm for an incompatible database.

`Server` checks the stamp in its constructor. A cold `Workspace` alarm skips an empty or removed object and
opens a populated database before consuming deadlines. If storage fails **after** confirming compatibility,
the one-minute retry guard still applies and an earlier wake still wins. The check interrupts the open on both
sides of that decision, retries on compatible storage and delivers an alarm after removal. If the stamp cannot
be checked, moot leaves scheduling alone and propagates the failure. Platform retries are finite. A prolonged
failure can leave cleanup waiting for the next admitted request on a compatible build.

The official button, browser-only upgrade, real deployment metadata and logs, secret and domain retention,
custom-domain recovery, hosted rollout and platform rollback still need separate, authorized verification.
