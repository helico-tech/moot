# moot on Cloudflare

Team chat that you run yourself, in your own Cloudflare account, without a server. This is the same web app and the same program as
[moot](https://github.com/helico-tech/moot) for a server, built for Cloudflare Workers. It is not an installer for a server that you already run.

[![Deploy to Cloudflare](https://deploy.workers.cloudflare.com/button)](https://deploy.workers.cloudflare.com/?url=https://github.com/helico-tech/moot-cloudflare)

Read the steps below before you press it. You need two things: a setup key that you make yourself, and the address that moot will have.

**What it costs.** Use the **Workers Paid** plan, $5 a month for your whole account. moot is tested on that one, not on the Free plan. What comes on top,
calculated from a sample of made-up work on 2 January 2027, with the prices of that day:

| Team | Messages and uploads a day | On top, a month |
|---|---|---|
| 3 people | 100 and 5 | nothing, and $12.50 when moot never sleeps |
| 20 people in 2 workspaces | 1,000 and 50 | $0.75, and $13.25 when moot never sleeps |
| 50 people in 5 workspaces | 5,000 and 250 | $15.65, and $28.15 when moot never sleeps |

moot sleeps when nobody has a page open. This is an estimate, not your bill, and it leaves out what else you run in the account.
[Check the prices](https://developers.cloudflare.com/workers/platform/pricing/) and set a [usage notification](https://developers.cloudflare.com/notifications/).

## Install

You need a Cloudflare account on Workers Paid with [R2 switched on](https://developers.cloudflare.com/r2/get-started/), a GitHub or GitLab account, and a
browser that can make a passkey. It takes about ten minutes, mostly waiting.

1. **Make the setup key** with [the key page](https://helico-tech.github.io/moot/key) and keep it at hand. Whoever has it can make the first account.
2. **Choose the address.** Without a domain of your own it is `https://<Worker>.<your subdomain>.workers.dev`. Your subdomain is in Cloudflare under
   Workers & Pages. Passkeys only work at the address where they were made, so if you want your own domain, decide now.
3. **Press the button above.** Choose a name for the Worker, a **new** bucket, and fill in both secrets:
   - `MOOT_URL`: the address, such as `https://moot.team.workers.dev`. Small letters, no slash at the end.
   - `MOOT_SETUP_KEY`: the key of step 1, 43 characters.

   Leave the build command empty and the deploy command at `npm run deploy`. Never put a secret in Git or in a build variable.
4. **Wait.** Cloudflare first makes a repository with your copy, which can take more than five minutes, and then builds it. The address works after
   the first build that succeeds. Reload the dashboard if it shows no domain.
5. **With your own domain:** add it to this Worker under Settings, Domains & Routes.
6. **Open `/setup`** at your address. Press **Use a setup key**, paste the key, and make your account and the first workspace with a passkey.
   The key never works again after that, so you can delete the secret `MOOT_SETUP_KEY` in Cloudflare. Keep `MOOT_URL`.

Did you lose the key before step 6? Put a new one in `MOOT_SETUP_KEY`, press Deploy and use that.

**Keep these as they are** in your repository: `name` and `bucket_name` in `wrangler.json` are your Worker and your bucket. The button also writes the name into
`package.json` and the bucket as `preview_bucket_name`. The deploy command refuses other changes. Never make the bucket public, and leave invocation logs and
traces off: the paths of webhooks have a key in them.

For monitoring, `/healthz/full` checks that the server database can be written. It checks the workspace databases too if ten or fewer are open. It does not check uploaded files.

## Make a key in the browser

Open [the key page](https://helico-tech.github.io/moot/key). It makes the key in your own browser, and the page is not allowed to connect to anything. Choose **Make setup key**, or type the
handle of a server admin and choose **Make rescue key**. **Copy Worker secret** is for Cloudflare, **Copy key for moot** for the field in moot. Close the tab when you
are done, and clear the clipboard if it keeps a history. Use no other key maker on the internet.

Would you rather not trust a web page with this? Open [the same page in the source](https://github.com/helico-tech/moot/blob/main/deploy/cloudflare/operator-key.html), press
**Download raw file** and open that file. It works without a network.

## Lost your passkey

Another server admin can make you a sign-in link. If nobody can get in any more:

1. On [the key page](https://helico-tech.github.io/moot/key) type your handle and press **Make rescue key**. You have ten minutes from now.
2. In Cloudflare open the Worker, Settings, Variables and Secrets. Add the secret `MOOT_RESCUE_KEY`, paste what **Copy Worker secret** gave, and press Deploy.
3. Open `/link` at your address in a new tab. "Running version" is the version ID that Cloudflare shows for your last deployment once moot has seen the change.
4. Paste what **Copy key for moot** gave, sign in and make a new passkey. The key works once.
5. Delete the secret `MOOT_RESCUE_KEY`, press Deploy, and check `/link` again for the **new** version ID. Do this too when you did not use the key, and
   before you go back to an older version: until moot has seen that the secret is gone, the key may still count.

## Another address

Passkeys and sign-ins do not move along. Add the domain to the **same** Worker, set `MOOT_URL` to the new address and make a rescue key, all before you press
Deploy. Get in at the new address as above and make a passkey. Then make a sign-in link for each of the others, so that they can make theirs.
The old address answers 404 from then on, `/healthz` too. Change it in webhooks, monitors, the command line and agents.

## Update

moot never updates your copy by itself, and the button makes a second installation, not an update. Everything below works in the browser.

1. **Once, before the first update:** in Cloudflare open the Worker, Settings, Build, and switch off builds for branches other than `main`. If you forget, the
   change request gets a red check from `wrangler preview`. That is harmless: moot has no previews, and the live Worker is not touched.
2. Read the notes of the [release](https://github.com/helico-tech/moot/releases) that you want, and of those in between. Do not skip what they say about going back.
3. Download `moot-X.Y.Z-cloudflare.tar.gz` and open `SHA256SUMS` of the **same** release.
4. In your repository make a new branch. Put the archive next to `release.txt`, without unpacking or renaming it. Replace everything in `release.txt` with the line
   of that archive from `SHA256SUMS`: 64 characters, two spaces and the name.
5. Open a change request. Only those two files are in it, except for the one-time Wrangler update below. Merge it, and Cloudflare deploys it in about a minute. People stay signed in.

The deploy command checks the archive against the line first and deploys nothing when they differ. Leave both files where they are afterwards, and do not put
`release.txt` back to `bundled`. Do not run `wrangler deploy` yourself: that skips the check.

**If your copy still uses Wrangler 4.168.0**, update its installer in the same change request. The old installer refuses an archive with a different pin.

1. Copy `tools/package.mjs` and `package-lock.json` from the official [moot Cloudflare release repository](https://github.com/helico-tech/moot-cloudflare) at the release tag you are installing. Do not copy tools from a downloaded archive.
2. In your `package.json`, set `devDependencies.wrangler` to `"4.177.0"` and add `"overrides": { "ws": "8.23.4" }` at the top level. Keep the existing name and version.
3. In `package-lock.json`, set `version` at the top level and in `packages[""]` to your existing `package.json` version, not the version you are upgrading to. Leave `wrangler.json`, including your bucket name, unchanged.

**Going back** to an older version in Cloudflare changes the code and not the data. An older version can refuse data that a newer one has changed. Only go back
when the release notes say that it works.

**Backups.** There is no copy of your data that you can download yet. Messages and accounts are in Durable Objects, files in the R2 bucket. Cloudflare stores both
safely, but moot cannot take them back to an earlier moment. If you need your own backups, run [moot on a server](https://github.com/helico-tech/moot#run-it-for-your-team).

## Licences and source

moot is under MIT or Apache-2.0. See `LICENSE-MIT`, `LICENSE-APACHE` and `NOTICE.txt`. The Worker copies of
WebAuthn, including the clock changes, are in `third_party/worker` with the MPL-2.0 licence. The other covered
packages are in `third_party/registry` as the locked source archives (`.crate` is a gzip-compressed tar file).
Only `assets/` contains public web files. Keep the licences and corresponding source with both copies of the package.
