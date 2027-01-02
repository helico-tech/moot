# Hosting

Where moot can run, what each place needs, and the page that tells people. Why it is so: [ADR 0005](../adr/0005-hosts.md), revised by [ADR 0011](../adr/0011-configurable-storage.md). The disk requirements below describe the SQLite and local-files default. Reassess hosts without persistent disks after testing the remote backends.
The host handles backup and restore with the tools for the [database and upload store](settings.md#choosing-storage-for-a-new-server). For HTTPS and upgrades see [release.md, section 8](release.md#8-running-it-for-real).

The numbers and rules of hosts were read in their documentation on 26 December 2026. "Tried" below means that somebody did it. A place
that nobody tried is not on the deploy page.

## 1. What moot needs from a host

These requirements are for the native binary. The Worker has [different requirements](#5-cloudflare).

| | Why |
|---|---|
| One process, always on, never two at once | the live streams are in its memory. A lock on the data folder holds a second one off |
| A disk that stays, not a network share | SQLite |
| HTTPS with a name | passkeys ([contract.md](contract.md#where-passkeys-work)) |
| A socket that may stay open, quiet for 30 seconds | live events |
| Bodies as large as `max_upload` | uploads |

256 MB of memory is enough to start with.

If your public addresses lead to services inside your network, [block outbound traffic from moot to them](release.md#keep-outgoing-webhooks-out-of-your-network).

**It does not run on** Cloud Run, AWS App Runner, Fargate, Azure Container Apps, DigitalOcean App Platform, Vercel, Netlify and Deno
Deploy. They have no disk that stays, or only a network share, or start a second copy when they like.

## 2. The places

| For whom | Place | From | Tried by |
|---|---|---|---|
| wants to look | `docker run … serve --demo` | 0.1.0 | README |
| has no server and wants none | Cloudflare: one button | 0.11.0 | [the guide](../../deploy/cloudflare/README.md) |
| has a Linux server with a name | [Docker Compose with Caddy](../../README.md#docker-compose-with-caddy) | 0.9.0 | [M5.5-09](../../work/epics/M5.5-storage.md#m55-09-docker-compose-with-caddy) in CI with a local certificate; public HTTPS trial planned for [M6-03](../../work/epics/M6-release.md#m6-03-compose-with-caddy-and-the-pages-for-a-host) |
| has a server and no Docker | the program to download, with systemd | 0.5.0 | M3-06 |
| has a machine at home or in an office | the same, or Docker, with Tailscale or a Cloudflare Tunnel in front | 1.0.0 | M6-03 |
| has a Kubernetes cluster | the chart | 0.9.0 | M5.5-06 |

Railway, Render, Fly.io, Northflank, Sliplane, Zeabur, Coolify and Dokploy should run the image as it is. Nobody tried,
so the page does not name them. Add one when somebody with an account there tries it. What is known about the first two is in
[an issue](../../work/issues/railway-and-render.md).

## 3. A program to download

Each GitHub release has, from 0.5.0:

| File | |
|---|---|
| `moot-<version>-x86_64-linux.tar.gz`, `moot-<version>-aarch64-linux.tar.gz` | linked with musl, so it runs on any Linux |
| `moot-<version>-aarch64-macos.tar.gz` | not notarized: fine with `curl`; a browser's download is stopped by macOS |
| `SHA256SUMS` | |

In each, in a folder with the name of the file: `moot`, both licences, and on Linux
[`moot.service`](../../deploy/systemd/moot.service) and its [`moot-admin`](../../deploy/systemd/moot-admin) helper for systemd. No install
script, no `.deb`, no `.rpm`. `just program` makes the one for the machine it runs on, and starts what came out. The workflow of the
release makes them so, beside the image and from the same tag. The release fails when one is missing.

**The settings** are in one file, wherever moot runs: `/etc/moot/config.toml` with systemd and in a container,
`~/.config/moot/config.toml` with Homebrew and by hand. [settings.md, section 3](settings.md#3-the-order) has each place and what comes
before what. The variables work too, for a host that gives a program nothing else, and they beat the file.

For systemd, follow the commands at the top of `moot.service` as root. The unit sets `MOOT_CONFIG=/etc/moot/config.toml` unless `/etc/moot.env` selects another file. It sets `MOOT_DATA=/var/lib/moot` for the writable state directory. Keep `/etc/moot.env` even when empty. Use the `LoadCredential` and `Environment` pairs in the unit for secrets, not paths into another unit’s private directory.

Use `moot-admin config > /dev/null && systemctl restart moot` after changes. Wait for `/healthz` before running `moot-admin setup-link` or `moot-admin sign-in-link <handle>`. The helper asks systemd to run the existing commands with the service’s inputs. Root’s shell might otherwise choose another database. See `journalctl -u moot` if startup fails. Invalid settings exit with code 2 and the unit does not retry.

Older units still work with the binary. Follow the upgrade notes in the new unit before using its helper. A custom unit needs its own matching administrative commands.

`deploy/systemd/smoke.sh` does all of that in CI, with the lines as they are written, and with the unit of 0.5.0.

A data folder that moot cannot write stops the start with one line, and exit code 1:

```
moot cannot write in /data. It runs as the user moot (10001). Give the folder and what is in it to that user, or name another folder with --data.
```

For a folder that is still to be made it says "Make the folder and give it to that user", and for a disk that is read-only that.

## 4. Kubernetes

The [chart](../../deploy/helm/moot/README.md) runs one moot with SQLite and local uploads. From 0.9.0 the release workflow
publishes it after the image, with the same version. The first time, the owner must make the `charts/moot` package public on GitHub.

```sh
helm install moot oci://ghcr.io/helico-tech/charts/moot --namespace moot --create-namespace \
  --set host=chat.example.com --set gateway.name=public --set gateway.namespace=gateway \
  --set networkPolicy.from=gateway --wait &&
  kubectl -n moot exec moot-0 -- moot setup-link        # open the link that it prints
```

**The way in.** Set `host` to the name people open. Choose a Gateway (`gateway.name` and optionally `gateway.namespace`) for an
`HTTPRoute`, or set `ingress.className` for an `Ingress`. With neither, supply your own route to the `moot` Service on port 8484.
The cluster handles HTTPS. [The proxy](release.md#https-in-front) must allow uploads of 50 MB by default and WebSockets that are
quiet for 30 seconds. Set `networkPolicy.from` to the namespace where the proxy pods run (`gateway` above), not necessarily the
Gateway's namespace. With HTTPS configured, moot trusts the last `X-Forwarded-For` address from private IPs for sign-in limits.
On a shared cluster, enforce NetworkPolicy and keep untrusted pods out of the proxy namespace: a pod with direct access to port
8484 could supply a false address.

**The data.** The StatefulSet has one replica. There is no `replicas` value. The pod runs as user and group 10001 with `fsGroup: 10001`,
a read-only root file system and no service account token. The `ReadWriteOnce` volume at `/data` needs a writable disk, **not NFS,
EFS or another network share**. Choose `storage.className` and `storage.size` (default `5Gi`) at install time. `helm uninstall` keeps
the claim `data-moot-0`; deleting the namespace does not. To take a copy, stop the pod by scaling the StatefulSet to zero, wait for it
to finish, snapshot the whole volume, then scale back to one.

**The settings.** `config` takes [settings](settings.md#2-the-table) as strings. The chart writes them into a ConfigMap mounted at
`/etc/moot/config.toml`. A change through Helm restarts moot. `log_format` defaults to `json`. The chart writes `url` from `host`,
not `MOOT_URL`. The image sets `addr` and `data`. Do not put these three settings or `metrics` in `config`. `image` and `resources`
override the default image and the container's resource requests and limits. For a login provider, set `secretName` to an existing
Secret. Its keys appear as files under `/run/secrets/moot` with mode `0440`. Set `config.oidc_client_secret_file` to the file's path,
not its contents. Restart the pod after changing the Secret alone.

**Checks and links.** The startup probe checks `/healthz` every five seconds for up to an hour during upgrades. Readiness and
liveness use the same path. The setup link is not in the log. `kubectl -n moot exec moot-0 -- moot sign-in-link daan` makes a
one-time link for `daan`. Restrict access to `exec`: someone who can make these links can sign in as anyone.

**Prometheus.** Use a cluster that enforces NetworkPolicy. Set `metrics.enabled=true` and `metrics.from` to the namespace of
Prometheus. This opens `0.0.0.0:9464` in the pod and port 9464 on the Service, never on the route. Scrape
`http://moot.moot.svc:9464/metrics` without signing in. The policy allows that port only from `metrics.from`, independently of
`networkPolicy.from`. Check that no other policy grants wider access.

## 5. Cloudflare

How to install it is in [the guide](../../deploy/cloudflare/README.md); this is how it works. [ADR 0015](../adr/0015-native-cloudflare.md)
keeps one application. A Worker runs the Rust handlers compiled to WebAssembly and serves the same web app. This is not a
Cloudflare Tunnel to a machine running `moot serve`.

| In the binary | On Cloudflare |
|---|---|
| `server.db` | one Durable Object, `Server` |
| `workspaces/<id>/moot.db` | one Durable Object, `Workspace`, for each |
| `files/` | a private R2 bucket, with scoped keys and the [remote upload rules](../adr/0012-remote-uploads.md) |
| the broadcast | [WebSockets on `Server`](../adr/0019-worker-streams.md), which may sleep; `Workspace` checks each reader |
| the hourly clean-up, timers | alarms |
| reqwest | Cloudflare's `fetch` |
| `PRAGMA user_version` | a table with one number |

**How it fits.** A Worker takes the request. `/api/v1/…` goes to `Server`. `/<workspace>/…` asks `Server` who this is and which
workspace the address means, and goes on to that `Workspace`, which looks up the user as in the binary. Nobody can reach a `Workspace`
from outside past that. The actions that need both databases
([contract](contract.md#when-a-write-needs-both-databases)) are calls from one object to another, in the same order; an alarm of
`Server` does the repair that the binary does at each start.

**While somebody signs in or answers a question.** `Server` keeps passkey and login provider attempts, approval
questions and their answers in memory only. One timer keeps it awake through ordinary idle periods. It ends with the
last item: each attempt has five minutes, a question has ten minutes and its answer has another ten. Checking again
never extends those times. No alarm wakes a sleeping object for this.

Cloudflare can charge for that active time, even while the browser is away. Repeated starts can keep `Server` active.
The timer cannot prevent eviction, a restart or a deployment from losing these steps. Start sign-in again. For a lost
answer check what happened before asking again: an approved change may already have taken effect.

**When a workspace role changes.** `Workspace` saves the role, token changes, audit entry and `user.updated`
together. `Server` ends that person's unanswered management questions for this workspace after a confirmed change.
A lost reply is not permission to repeat the write. Check the same workspace generation, account, user, role and
remaining management grants. If the check fails, keep the questions but check authority again before acting.
Account identifiers and grant checks stay between the objects, never in the public preview, user or event.

The remaining host integrations must use that same boundary:

- **Live events (06):** charge the outside request at `PrepareApproval`, not the internal calls. Publish the saved
  event after commit. On demotion to member, recheck the person's sockets and those of the bots named by `Out.check`
  before sending more data. If a commit may have happened but the list was lost, force a fresh grant check for bot
  readers in this workspace, including on wake. Do not treat a failed lookup as a sign-out or send while uncertain.
- **Files (07):** recheck grants for those bots before more bytes go out, also after a lost reply. End access for
  removed tokens, not for a person's otherwise valid token that can now write but no longer manage.
- **Delivery (08):** check that the maker is still an active admin or owner before accepting an incoming webhook or
  sending an outgoing one, including retries. Use the committed event for delivery, never the approval request.

**Installer.** The bundled package pins Wrangler 4.177.0 and overrides Miniflare’s `ws` to 8.23.4. An update archive chooses its own exact pins. The installer checks the archive against `release.txt` before reading those pins and checks that the lock agrees. This does not change whom you trust: anyone who can replace both the archive and the line already chooses the code that runs. Only copies made from 0.11.0 need the [one-time installer update](../../deploy/cloudflare/README.md#update).

**Monitoring.** `/healthz/full` checks that the Server database can be written. With at most ten open or reserved workspaces, it checks the open databases too. It does not check R2. The private server check includes retained workspaces only when their number fits within the open workspace cap; otherwise it reports only open workspaces. See [health checks](../references/worker.md#health-checks).

**Host differences.** [ADR 0020](../adr/0020-worker-host-differences.md) covers dead connections, temporary logging and repeated warnings. [ADR 0021](../adr/0021-worker-outbound-boundary.md) trusts Cloudflare's documented isolation, proxy and connection reuse. Web Push uses a ten-second total deadline. [ADR 0022](../adr/0022-worker-public-https.md) trusts Cloudflare to authenticate public HTTPS destinations even on internal routes. Require `global_fetch_strictly_public`. Worker webhooks use [Cloudflare’s network restrictions](contract.md#where-it-may-send) rather than the native server’s DNS and subnet checks.

**Install.** The [official button](https://developers.cloudflare.com/workers/platform/deploy-buttons/) points to the
[prebuilt release](release.md#cloudflare-distribution). The owner needs a Cloudflare account with [R2 enabled](https://developers.cloudflare.com/r2/get-started/)
and GitHub or GitLab. Cloudflare copies the template to the owner's account and provisions the bindings. No local tools,
credentials sent to moot's maintainers or automatic updates. Prove the whole flow before advertising it.

**Address and settings.** Default the Worker name to `moot`. Choose one trusted HTTPS address: the deployment's
`workers.dev` address or a custom domain. Prefer the final name before setup. Require `MOOT_URL` unless the deployment
can supply the address from trusted configuration. Never infer it from request headers. [Passkeys](contract.md#where-passkeys-work)
and cookies do not move to a new name. After a change, recover an administrator, register a new passkey and issue sign-in
links to the others. Test this before recommending a move.

Use the existing settings table for Worker variables and secrets. Keep the 50 MB upload default, `info` logging and no login
provider by default. Storage comes from the bindings. Don't offer process, disk or listener settings. Send structured log
rows to Workers Logs. Keep server checks, recent problems, temporary logging and admin actions in moot. Use Cloudflare for
infrastructure metrics, alerts and charges, not a second billing dashboard in moot.

For recent problems and temporary logging, “since start” on the Worker means since the Server last recorded a change
of its own deployment version. Eviction keeps both. A different Server version, even a rollback, starts fresh.
Keep the 50 most recently seen problems per event, not a copy of the log. Resolve a place in the web app against the
current build before writing a count. Omit it if its file is gone. See the [private checks and remaining gaps](../references/worker.md#private-logging-checks).

**Setup.** Require a fresh, strong random `MOOT_SETUP_KEY` as a Worker secret in the deploy form. Without proof of the key
nobody can claim an empty installation. Use the existing setup steps to create the first passkey, administrator and workspace.
The first successful setup disables the key permanently, including after redeployment. The owner can remove it.

**Emergency access.** Off by default. The operator sets a fresh `MOOT_RESCUE_KEY` through the dashboard for a named,
existing server administrator, uses it once through the sign-in link flow and removes it. Check the target is still an
administrator at redemption. Bind a short expiry to activation, not to the first attempted login. Persist consumption
across eviction and redeployment. Never reactivate an old key. Audit recovery without recording the key. Neither mechanism
adds a standing password. Rate-limit attempts, compare secrets in constant time and keep them out of source, logs, query
strings and browser history. The binary keeps its existing commands.

**Make a key without a terminal.** Open `https://helico-tech.github.io/moot/key` in a private browser window on a trusted device. It is
[`deploy/cloudflare/operator-key.html`](../../deploy/cloudflare/operator-key.html), put online by
[key-page.yml](../../.github/workflows/key-page.yml) with each release: one static file, no requests, no analytics. Its policy
blocks every connection. It makes keys at that address and as a downloaded file, not in a frame or on another site. moot itself
never serves it: a server must not hand out the page that makes the key to it. Whoever wants to trust no web page can select
**Download raw file** in the repository and open the file offline. Disable clipboard history and sync first and check the clock. Choose **Make setup key**, or enter the
server administrator’s handle and choose **Make rescue key**. Use **Copy Worker secret** for the Cloudflare dashboard,
then **Copy key for moot** for the masked field. Keep the tab open between copies. Clear the clipboard and close the tab
when done. Closing the tab does not revoke a key or clear the clipboard. Remove the secret as described below.

For both keys generate 32 random bytes and use unpadded base64url (43 characters). Never reuse the random part.
For rescue set the dashboard secret to `handle:activation:random`. The handle is that of an existing server admin.
Activation is the UTC Unix millisecond at which the operator generates the key, **before** editing the deployment.
It expires ten minutes later even if nobody opens moot. Paste just the random part into the masked field at `/link`,
not into the address bar. An admin or handle change retires the key. Setup takes just the random part at `/setup`.

**Confirm deployment changes.** Bind Worker version metadata as `VERSION`. After deploying the rescue key, open
`/link` in a fresh tab without a fragment. Check that the ID under the rescue field matches the intended Worker version ID. It comes from `Moot-Deployment` on the `server.info` response.
The Server object sends this receipt after it commits the settings, even if the key is invalid. The receipt is not
proof that a key works. After use or cancellation, remove the secret, deploy and repeat the check against the **new**
version ID. A missing or mismatched receipt is inconclusive. A dashboard edit followed by a rollback before moot saw
the edit is not a completed retirement. Do not roll back until removal is confirmed. Once the Server has seen a new
version, a retired or used rescue key stays dead, including after a rollback.

**Upgrades and data.** The owner explicitly applies a release to the existing installation in the browser. Preserve object
identities, R2 bindings, settings, secrets, domains, sessions and data. Migrate each object transactionally before use.
Rolling back Worker code does not undo migrations. Refuse newer schemas and document which rollbacks work. The operator
handles backup and restore of both records and uploads. Restoring a database alone does not restore R2. No export or
cross-host migration command.

**Limits.** Publish [measured workloads](testing.md#cloudflare-checks), not a promise of free hosting. Account-wide daily
limits can prevent even reads. R2's included usage is not a spending cap. Explain how to check both in Cloudflare. When
possible, identify the failure and continue serving reads. Preserve drafts, bound retries and resume after recovery. No
special read-only edition and no automatic deletion of conversation history to make space.

## 6. The deploy page

`https://moot.helico.app/deploy`: "Put moot somewhere". From 1.0.0, made in M6-07. One file more in `site/`, with the look, the
word rules and the checks of the rest of the site ([release 9](release.md#9-the-product-site)).

The reader has one question: what do I do with what I have? So the page starts with that, and each answer is short enough to
follow without another tab.

| Section | Holds |
|---|---|
| Top | wordmark; link home; GitHub |
| Headline | "Put moot somewhere." · "Pick what you have. Your messages stay in the place that you pick." |
| Just looking? | the demo command in a copy field: a made-up team, nothing is kept |
| What do you have? | one link to each place below, with what it asks for: "No server" · "A Linux server and a name" · "A computer that stays on" · "A Kubernetes cluster" |
| No server (after M5.9 ships) | Cloudflare: the button, required accounts, R2, supported plan and measured limits |
| A Linux server and a name | three lines for the compose file; below it the program with systemd |
| A computer that stays on | Docker or the program, then Tailscale, or a Cloudflare Tunnel |
| A Kubernetes cluster | the `helm install` line |
| The first five minutes | use the setup link or Worker key, make a passkey, add a second device, invite people |
| Where it does not run | the list of section 1, with the reason in one sentence |
| Footer | as on the front page |

Every place has the same parts, in this order, so that two of them can be compared:

1. **You need**: an account, a card or not, a name or not.
2. **Do this**: numbered steps, commands in copy fields. The name of the server comes before the setup link.
3. **Setup**: where to find the link or use the Worker key.
4. **Upgrade** and **Back up**: one line each. Say what the host must save for both records and uploads.
5. **Good to know**: only what surprises people: it sleeps, it is away during an upgrade, what the free plan stops.

Rules beside those of the site:

- A place is on the page only when the newest release was put there by following the page, word for word, up to a message that a second
  person got live. The page says on which day.
- No prices, because they change. "Free to start", "needs a card", and a link to the host's own prices.
- No place is called the best. The order is by how little one needs.
- No script but the Copy button. The buttons are links with our own look, not pictures from another host: the site asks no other
  host for anything.
- The front page's "How to run it" becomes one command and a link to this page. The README's "Run it for your team" links to it too.
- Each place has an address of its own, `/deploy#cloudflare`, `/deploy#kubernetes`, so a link can point to it.

`just site` photographs `/deploy` too, and fails when a command on it is not the same as in the file it comes from (the compose file,
the chart's README, `moot.service`).

**Later:** before each release that changes `deploy/`, the settings or the image, the places it touches are done again. Of the others the
day on the page may be at most half a year old, or the place goes.
