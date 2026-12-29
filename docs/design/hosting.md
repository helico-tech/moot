# Hosting

Where moot can run, what each place needs, and the page that tells people. Why it is so: [ADR 0005](../adr/0005-hosts.md), revised by [ADR 0011](../adr/0011-configurable-storage.md). The disk requirements below describe the SQLite and local-files default. Reassess hosts without persistent disks after testing the remote backends.
The host handles backup and restore with the tools for the [database and upload store](settings.md#choosing-storage-for-a-new-server). For HTTPS and upgrades see [release.md, section 8](release.md#8-running-it-for-real).

The numbers and rules of hosts were read in their documentation on 26 December 2026. "Tried" below means that somebody did it. A place
that nobody tried is not on the deploy page.

## 1. What moot needs from a host

| | Why |
|---|---|
| One process, always on, never two at once | the live streams are in its memory. A lock on the data folder holds a second one off |
| A disk that stays, not a network share | SQLite |
| HTTPS with a name | passkeys ([contract.md](contract.md#where-passkeys-work)) |
| A socket that may stay open, quiet for 30 seconds | live events |
| Bodies as large as `max_upload` | uploads |

256 MB of memory is enough to start with.

**It does not run on** Cloud Run, AWS App Runner, Fargate, Azure Container Apps, DigitalOcean App Platform, Vercel, Netlify and Deno
Deploy. They have no disk that stays, or only a network share, or start a second copy when they like.

## 2. The places

| For whom | Place | From | Tried by |
|---|---|---|---|
| wants to look | `docker run … serve --demo` | 0.1.0 | README |
| has no server and wants none | Cloudflare: one button | deferred | original trial only; not a supported deployment |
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
liveness use the same path. The setup link is not in the log. `kubectl -n moot exec moot-0 -- moot sign-in-link tom` makes a
one-time link for `tom`. Restrict access to `exec`: someone who can make these links can sign in as anyone.

**Prometheus.** Use a cluster that enforces NetworkPolicy. Set `metrics.enabled=true` and `metrics.from` to the namespace of
Prometheus. This opens `0.0.0.0:9464` in the pod and port 9464 on the Service, never on the route. Scrape
`http://moot.moot.svc:9464/metrics` without signing in. The policy allows that port only from `metrics.from`, independently of
`networkPolicy.from`. Check that no other policy grants wider access.

## 5. Cloudflare

This section records the old design for the [production Cloudflare follow-up](../../work/epics/M5.5-hosting.md). The storage milestone runs a small native Worker proof, not a production deploy. Recheck the design against ADR 0011 and the proof before resuming the port.

| In the binary | On Cloudflare |
|---|---|
| `server.db` | one Durable Object, `Server` |
| `workspaces/<id>/moot.db` | one Durable Object, `Workspace`, for each |
| `files/` | an R2 bucket, with the same names under the workspace's id |
| the broadcast | the object's own WebSockets, which may sleep |
| the hourly clean-up, timers | alarms |
| reqwest | Cloudflare's `fetch` |
| `PRAGMA user_version` | a table with one number |

**How it fits.** A Worker takes the request. `/api/v1/…` goes to `Server`. `/<workspace>/…` asks `Server` who this is and which
workspace the address means, and goes on to that `Workspace`, which looks up the user as in the binary. Nobody can reach a `Workspace`
from outside past that. The actions that need both databases
([contract](contract.md#when-a-write-needs-both-databases)) are calls from one object to another, in the same order; an alarm of
`Server` does the repair that the binary does at each start.

**The package.** People do not compile Rust. The release workflow builds the package and puts it on the GitHub release and in a small
repository of its own, `helico-tech/moot-cloudflare`: the wasm, the web app's files, `wrangler.jsonc`, a README. The button points
there. Cloudflare then copies that repository to the person's own account at GitHub or GitLab, makes the objects and the bucket, and
deploys. An upgrade is a new version of those files in the copy. M5.5-05 finds the shortest way that is safe, and writes it here.

**The setup link.** There is no terminal to print it in. The person types a secret of their own choice in Cloudflare's form,
`MOOT_SETUP_KEY`, at least 20 characters, and opens `/setup#<that>`. It is worth nothing once there is an account.
`moot sign-in-link` has no terminal either: with a new `MOOT_RESCUE_KEY` set, `/link#<that>` signs in one server admin, once for each
value. Both are compared in constant time, and count as tries.

**Taking your data out.** The original design proposed exporting a local data folder that `moot serve --data` could open.
Cloudflare offered point-in-time recovery for each database for 30 days. That did not cover the R2 uploads.

**What it does not do:** `MOOT_MAX_UPLOAD` above 100 MB, Cloudflare's own limit; commands that run beside the server; the demo.

**What it costs a team.** Cloudflare's free plan allows 100 000 requests and 100 000 written rows a day. A message wrote 5 rows in the
trial. So a small team fits, and one that does not gets errors until midnight UTC, unless it pays (from $5 a month). The page says
both. M5.5-05 measures it again with what M3 to M5 added.

**Known from the trial, and open:** a tab had not heard after 15 seconds that the server closed its stream. A ping every 20 seconds
kept streams open for as long as was tried, half a minute. MCP never ran; the free plan's limit of 10 ms of computing for each request may
be too little.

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
| No server (only after the Cloudflare follow-up ships) | Cloudflare: the button, and what moot does not do there |
| A Linux server and a name | three lines for the compose file; below it the program with systemd |
| A computer that stays on | Docker or the program, then Tailscale, or a Cloudflare Tunnel |
| A Kubernetes cluster | the `helm install` line |
| The first five minutes | the same everywhere: open the setup link, make a passkey, add a second device, invite people |
| Where it does not run | the list of section 1, with the reason in one sentence |
| Footer | as on the front page |

Every place has the same parts, in this order, so that two of them can be compared:

1. **You need**: an account, a card or not, a name or not.
2. **Do this**: numbered steps, commands in copy fields. The name of the server comes before the setup link.
3. **Your setup link**: where it is.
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
