# moot on Cloudflare — deployment candidate

**Not a release.** This is a prebuilt Worker and the web app, not an installer for a server you already run.
The [official Deploy to Cloudflare button](https://developers.cloudflare.com/workers/platform/deploy-buttons/),
provisioning, stored logs, hostname change and browser upgrade still need checks on an approved, isolated account.
Use only made-up data there. No button or upgrade path is approved for a live team yet.

## First installation to test

1. You need a Cloudflare account with Workers, SQLite Durable Objects and [R2 enabled](https://developers.cloudflare.com/r2/get-started/),
   a GitHub or GitLab account, and a browser that can make a passkey. Check the plan and the account's usage and
   billing limits first. Limits can stop even reads. Included R2 usage is not a spending cap.
2. Use the official button for the **approved candidate template**, not the main source repository. Check the
   version in `package.json`, the destination account and the new repository for your copy. Leave `release.txt`
   at `bundled` and its version. Check Workers Builds: **no build command**, **deploy command `npm run deploy`**.
   Stop if the command is missing or bypasses the script. Choose a new Worker (default `moot`) and a private,
   empty bucket. Never expose the bucket publicly.
   Stop if the form does not offer both prompts in `.dev.vars.example` as **Worker secrets**, or suggests reusing
   another installation's data. Do not put secret values in Git, build variables, URLs, logs or screenshots.
3. Set `MOOT_URL` to the exact public HTTPS origin you control. For example, for the Worker `moot` on the
   subdomain `team`, use `https://moot.team.workers.dev`. Use lowercase, without a trailing slash, path, query
   or fragment. Prefer the final custom domain before setup. Never derive the address from request headers.
   For `MOOT_SETUP_KEY`, generate 32 fresh random bytes with a trusted local generator. Use unpadded base64url
   (43 characters). Or use **Make setup key** [below](#make-a-key-in-the-browser). Do not set `MOOT_RESCUE_KEY`.
4. Check `SERVER` and `WORKSPACES` use the `Server` and `Workspace` SQLite classes, `FILES` is the new private
   R2 bucket, `ASSETS` is the built app and `VERSION` is Worker version metadata. Keep public Fetch routing and
   Worker-first asset handling. Leave application logs on, invocation logs and traces off, and query redaction on.
   Before trusting logs, test that stored metadata also omits webhook paths, file keys and provider credentials.
5. Deploy. Visit `/setup` at that address. Choose **Use a setup key**, paste the key in the masked field, make a
   passkey and create the first administrator and workspace. Check you can sign out and back in. Successful setup
   disables that key permanently. Remove the secret in the dashboard and deploy again. Keep `MOOT_URL`.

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

For recovery use [Make rescue key](#make-a-key-in-the-browser) or generate a different 32-byte random value
as above. At generation, before editing the deployment, record the current UTC Unix time in **milliseconds**.
Set the Worker secret `MOOT_RESCUE_KEY` to `handle:activation:random`, using the administrator's handle,
that timestamp and the new 43 characters. Deploy.
Open `/link` in a fresh tab with no fragment. Check **Deployment** against the new Worker version ID in Cloudflare.
This confirms the server saw the change, not that the key works. Paste only the last 43 characters in the masked
field. It works once and expires ten minutes after generation. Register a passkey.

After use or cancellation, remove the rescue secret, deploy and repeat the `/link` check against the **new** ID.
Do not roll back with an unconfirmed removal. A missing or wrong ID is not confirmation. Never reuse a key.

## Updating an existing copy — procedure to verify

The generated repository does not update your copy. Do not press the installation button again. First check the
release's migration and rollback notes and arrange recovery of **both** object records and R2 uploads. If there is
no tested upgrade from your version, stop. Record the Worker, namespace and bucket identities, domains and setting
names. Never copy secret values into a change request.

1. In Workers Builds, confirm the repository, production branch, same Worker and **`npm run deploy`**. Disable
   non-production branch builds and preview deployments before uploading anything. A direct `wrangler deploy`
   bypasses the pin. Confirm `wrangler.json` in your copy has the actual Worker `name` and `bucket_name` of
   `FILES`. These are the only supported changes to this file. Confirm that dashboard domains, variables and
   secrets are retained. If anything is uncertain, stop. Do not add a setup key.
2. In your browser, choose an [official moot release](https://github.com/helico-tech/moot/releases). Check
   the upgrade guide for your **running** version and the proposed one. The script checks the package format,
   bindings and Wrangler version, not database or protocol compatibility. It requires a normal `X.Y.Z` newer
   than the bundled version in `package.json`. It cannot tell if you picked an older version than the one
   running now. Never use that as a way to downgrade.
3. Download `moot-X.Y.Z-cloudflare.tar.gz` intact. On a new branch in your deployment repository, upload it at
   the top level, beside `release.txt`. Do not unpack or rename it. Open `SHA256SUMS` from the **same release**.
   Replace the entire contents of `release.txt` with just that archive's line: 64 lowercase hex digits, **two
   spaces**, then the filename. The checksum checks the download, not the publisher. Use only the official files.
4. Review the change request. Only the uploaded archive and `release.txt` should change. Compare the line with
   the official one again. Merge to the production branch to deploy. Each deployment checks the pinned archive
   before unpacking it and uses only its Worker and web files, with your existing configuration. Leave the pin
   and that archive in place. A failed check stops deployment; do not switch back to `bundled` or bypass it.
5. Verify the deployment ID, reported version, names and bindings, domains, variables and secrets, existing
   sessions, passkeys, private uploads and history. After interruption check which version and data are present
   before retrying. Each object migrates on use. A code rollback does not undo migrations. Older code can refuse
   a newer database. Only follow a tested rollback guide for this exact change.

## Licences and source

moot is under MIT or Apache-2.0. See `LICENSE-MIT`, `LICENSE-APACHE` and `NOTICE.txt`. The Worker copies of
WebAuthn, including the clock changes, are in `third_party/worker` with the MPL-2.0 licence. The other covered
packages are in `third_party/registry` as the locked source archives (`.crate` is a gzip-compressed tar file).
Only `assets/` contains public web files. Keep the licences and corresponding source with both copies of the package.
