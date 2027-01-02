# moot on Cloudflare — deployment candidate

**Not a release.** This is a prebuilt Worker and the web app, not an installer for a server you already run.
The [official Deploy to Cloudflare button](https://developers.cloudflare.com/workers/platform/deploy-buttons/),
provisioning, stored logs, hostname change and browser upgrade still need checks on an approved, isolated account.
Use only made-up data there. No button or upgrade path is approved for a live team yet.

## Before publication — isolated test only

No tag or published release is needed for this trial. The browser tester needs no local build tools.

1. Get the approved **full integrated source commit** from the coordinator. It must include the key helper
   from `0264a819`. The coordinator runs `just build-cloudflare` locally twice from that same tracked source
   and schema. **A** changes only the workspace version and corresponding lockfile versions to `0.0.1` in a
   temporary copy. **B** uses the unchanged workspace version. A must be higher than the pin test's `0.0.0`
   baseline and lower than B. Get the approved A template, B archive,
   exact checksum line from B's build and `deploy/cloudflare/operator-key.html` from that exact commit directly
   from the coordinator. Record both versions and the commit. Do not look for a release tag or `SHA256SUMS`.
2. Follow **First installation to test** with A. For either key, use the supplied helper offline instead of
   downloading it from a tag. After setup and any domain or recovery checks, confirm the final domain and
   settings. Check the setup secret is gone and confirm any rescue secret removal as described below. Record
   the resulting A Worker version ID. Make some test history and a private upload. Keep a signed-in session.
3. For this approved same-schema pair only, use the supplied B archive and checksum instead of a published
   release and upgrade guide. Follow the repository checks in update step 1 below, then steps 3–5 with those
   files. Compare the pin against the coordinator's line before merging. Record B's Worker version ID.
4. Test rollback **only** to the recorded compatible A version using Cloudflare's previous Worker versions.
   Stop if settings, secrets, bindings or domain differ, or if rescue secret removal is unconfirmed. Keep B's
   pin and archive in the repository. Verify A, then redeploy the recorded B version in Cloudflare and verify
   again. Each time check the deployment ID, reported version, domain, settings, bindings, sessions, passkeys,
   history and private upload. This trial does not establish rollback safety for a different release.

## First installation to test

1. You need a Cloudflare account with Workers, SQLite Durable Objects and [R2 enabled](https://developers.cloudflare.com/r2/get-started/),
   a GitHub or GitLab account, and a browser that can make a passkey. Check the plan and the account's usage and
   billing limits first. Limits can stop even reads. Included R2 usage is not a spending cap.
2. Use the official button for the **approved candidate template**, not the main source repository. Check the
   version in `package.json`, the destination account and the new repository for your copy. Leave `release.txt`
   at `bundled` and its version. Check Workers Builds: **no build command**, **deploy command `npm run deploy`**.
   Leave automatic dependency installation on. [Workers Builds uses `npm ci` with `package-lock.json`](https://developers.cloudflare.com/workers/ci-cd/builds/troubleshoot/#npm-ci-reports-that-packagejson-and-package-lockjson-are-out-of-sync).
   Keep the supplied lockfile and `.npmrc` unchanged. If installing locally, use `npm ci`, not `npm install`.
   Stop if the command is missing or bypasses the script. Choose a new Worker (default `moot`) and a private,
   empty bucket. Never expose the bucket publicly.
   Stop if the form does not offer both prompts in `.dev.vars.example` as **Worker secrets**, or suggests reusing
   another installation's data. Do not put secret values in Git, build variables, URLs, logs or screenshots.
3. Set `MOOT_URL` to the exact public HTTPS origin you control. For example, for the Worker `moot` on the
   subdomain `team`, use `https://moot.team.workers.dev`. Use lowercase, without a trailing slash, path, query
   or fragment. Prefer the final custom domain before setup. Never derive the address from request headers.
   Choose your own value for the Worker secret `MOOT_SETUP_KEY`. Use **Make setup key**
   [below](#make-a-key-in-the-browser), or generate 32 fresh random bytes with a trusted local generator and
   encode them as unpadded base64url (43 characters). Do not set `MOOT_RESCUE_KEY`.
4. Check `SERVER` and `WORKSPACES` use the `Server` and `Workspace` SQLite classes, `FILES` is the new private
   R2 bucket, `ASSETS` is the built app and `VERSION` is Worker version metadata. Keep public Fetch routing and
   Worker-first asset handling. Leave application logs on, invocation logs and traces off, and query redaction on.
   Before trusting logs, test that stored metadata also omits webhook paths, file keys and provider credentials.
5. Deploy. Copying the template can take more than five minutes before the build goes on. The address on `workers.dev`
   works after the first build that succeeds; reload the dashboard if it shows no domain. Immediately after provisioning, **before setup**, open `wrangler.json` in the cloned repository.
   Compare `name` and the `FILES` binding's `bucket_name` with the actual Worker and private bucket in Cloudflare.
   Stop if either is missing or different. Do not create another bucket or start setup. The button also gives
   `package.json` the name of the Worker, and adds the same bucket as `preview_bucket_name`. Leave both.
6. Visit `/setup` at that address. Choose **Use a setup key**, paste the key in the masked field, make a passkey
   and create the first administrator and workspace. Check you can sign out and back in. Successful setup disables
   that key permanently. Remove the secret in the dashboard and deploy again. Keep `MOOT_URL`.
   If you lose the key before setup, set a new `MOOT_SETUP_KEY`, deploy, and use the new key.

## Make a key in the browser

Optional, for either key: disable clipboard history and sync and check the system clock. In the official
[main source repository](https://github.com/helico-tech/moot), select your release tag and open
`deploy/cloudflare/operator-key.html`. Choose **Download raw file**. Open the saved file offline in a private
browser window. Choose **Make setup key**, or enter the existing administrator's handle and choose **Make rescue
key**. Copy the **Worker secret** into Cloudflare, then the **key for moot** into the masked field in moot when
asked. Clear the clipboard and close the helper tab. Never use an online key generator.

## Lost access or a new address

Changing the hostname does not move passkeys or cookies. For a move, attach the domain to the **same Worker**,
update `MOOT_URL` and deploy. Recover an existing server administrator, add a passkey on the new hostname and
issue short-lived sign-in links to the others so they can add theirs. Never share an operator key.
The old address answers 404 from then on, `/healthz` too. Change it in webhooks, monitors, the command line and agents.

For recovery use [Make rescue key](#make-a-key-in-the-browser) or generate a different 32-byte random value
as above. At generation, before editing the deployment, record the current UTC Unix time in **milliseconds**.
Set the Worker secret `MOOT_RESCUE_KEY` to `handle:activation:random`, using the administrator's handle,
that timestamp and the new 43 characters. Deploy.
Open `/link` in a fresh tab with no fragment. Check the ID under the rescue field against the new Worker version ID in Cloudflare.
This confirms the server saw the change, not that the key works. In the masked field, paste only the 43 characters
that follow the last colon in the Worker secret. It works once and expires ten minutes after generation. Register a passkey.

After use or cancellation, remove the rescue secret, deploy and repeat the `/link` check against the **new** ID.
Do not roll back with an unconfirmed removal. A missing or wrong ID is not confirmation. Never reuse a key.

## Updating an existing copy — published releases only

The generated repository does not update your copy. Do not press the installation button again. First check the
release's migration and rollback notes and arrange recovery of **both** object records and R2 uploads. If there is
no tested upgrade from your version, stop. Record the Worker, namespace and bucket identities, domains and setting
names. Never copy secret values into a change request.

1. In Workers Builds, confirm the repository, production branch, same Worker and **`npm run deploy`**. Disable
   non-production branch builds and preview deployments before uploading anything. If you forget, the change request
   gets a red check from `wrangler preview`: moot has no previews, and the live Worker is not touched. A direct `wrangler deploy`
   bypasses the pin. Confirm `wrangler.json` in your copy has the actual Worker `name` and `bucket_name` of
   `FILES`. These, and `preview_bucket_name` with the same bucket, are the only supported changes to this file. Confirm that dashboard domains, variables and
   secrets are retained. If anything is uncertain, stop. Do not add a setup key.
2. In your browser, choose an [official moot release](https://github.com/helico-tech/moot/releases). Check
   the upgrade guide for your **running** version and the proposed one. The script checks the package format,
   bindings, dependency lock and Wrangler version, not database or protocol compatibility. It requires a normal `X.Y.Z` newer
   than the bundled version in `package.json`. It cannot tell if you picked an older version than the one
   running now. Never use that as a way to downgrade.
3. Download `moot-X.Y.Z-cloudflare.tar.gz` intact. On a new branch in your deployment repository, upload it at
   the top level, beside `release.txt`. Do not unpack or rename it. Open `SHA256SUMS` from the **same release**.
   Replace the entire contents of `release.txt` with just that archive's line: 64 lowercase hex digits, **two
   spaces**, then the filename. The checksum checks the download, not the publisher. Use only the official files.
4. Review the change request. Only the uploaded archive and `release.txt` should change, except for the one-time
   update below. Compare the line with the official one again. Merge to the production branch to deploy. Each
   deployment checks the pinned archive and installs its locked dependencies with `npm ci` before deploying its
   Worker and web files with your existing configuration. Leave the pin and archive in place. A failed check
   stops deployment; do not switch back to `bundled` or bypass it.
5. Verify the deployment ID, reported version, names and bindings, domains, variables and secrets, existing
   sessions, passkeys, private uploads and history. After interruption check which version and data are present
   before retrying. Each object migrates on use. A code rollback does not undo migrations. Older code can refuse
   a newer database. Only follow a tested rollback guide for this exact change.

### One-time update from a copy without `package-lock.json`

In Workers Builds, set the build variable [`SKIP_DEPENDENCY_INSTALL=1`](https://developers.cloudflare.com/workers/ci-cd/builds/build-image/#skip-dependency-install)
so Cloudflare does not run an unlocked install from the old copy. The deploy script installs from the pinned
archive instead. In the same change request as the archive and pin, replace only `tools/deploy.mjs`,
`tools/package.mjs` and `tools/release.mjs` with the files from the verified new release. Keep the existing
`package.json` and `wrangler.json`. Do not merge the tool changes without the new pin and archive.

## Licences and source

moot is under MIT or Apache-2.0. See `LICENSE-MIT`, `LICENSE-APACHE` and `NOTICE.txt`. The Worker copies of
WebAuthn, including the clock changes, are in `third_party/worker` with the MPL-2.0 licence. The other covered
packages are in `third_party/registry` as the locked source archives (`.crate` is a gzip-compressed tar file).
Only `assets/` contains public web files. Keep the licences and corresponding source with both copies of the package.
