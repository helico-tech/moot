# Hosting

Where moot can run, what each place needs, and the page that tells people. Why it is so: [ADR 0005](../adr/0005-hosts.md), revised by [ADR 0011](../adr/0011-configurable-storage.md). The disk requirements below describe the SQLite and local-files default. Reassess hosts without persistent disks after testing the remote backends.
How to look after a server (backup, HTTPS, upgrades) is [release.md, section 8](release.md#8-running-it-for-real).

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
| has a Linux server with a name | the compose file with Caddy | 1.0.0 | M6-03 |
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
[`moot.service`](../../deploy/systemd/moot.service) for systemd (its own user, `StateDirectory=moot`, `Restart=on-failure`). No install
script, no `.deb`, no `.rpm`. `just program` makes the one for the machine it runs on, and starts what came out. The workflow of the
release makes them so, beside the image and from the same tag. The release fails when one is missing.

**The settings** are in one file, wherever moot runs: `/etc/moot/config.toml` with systemd and in a container,
`~/.config/moot/config.toml` with Homebrew and by hand. [settings.md, section 3](settings.md#3-the-order) has each place and what comes
before what. The variables work too, for a host that gives a program nothing else, and they beat the file.

With systemd the head of the unit makes that file, with `data` and `url`. So the commands that work beside the server, such as
`moot setup-link`, need no option. They are for root: the user is one that systemd makes (`DynamicUser`), so nobody has to add it, and
only root can look into `/var/lib/moot`. The unit keeps `MOOT_DATA`, so the service has its folder without the file too. After a change:
`moot config --config /etc/moot/config.toml > /dev/null && systemctl restart moot`. A wrong file stops moot with exit code 2, and
systemd does not start it again and again (`RestartPreventExitStatus=2`): `journalctl -u moot` has the reason. The unit of 0.5.0 and
its `/etc/moot.env` go on working with a newer moot. In that one `RestartPreventExitStatus` is missing, so there it tries every 5 seconds.

`deploy/systemd/smoke.sh` does all of that in CI, with the lines as they are written, and with the unit of 0.5.0.

A data folder that moot cannot write stops the start with one line, and exit code 1:

```
moot cannot write in /data. It runs as the user moot (10001). Give the folder and what is in it to that user, or name another folder with --data.
```

For a folder that is still to be made it says "Make the folder and give it to that user", and for a disk that is read-only that.

## 4. Kubernetes

`deploy/helm/moot`, published to `oci://ghcr.io/helico-tech/charts/moot` by the release workflow, with the version of moot.

```sh
helm install moot oci://ghcr.io/helico-tech/charts/moot --namespace moot --create-namespace \
  --set host=chat.example.com --set gateway.name=public --set gateway.namespace=gateway
kubectl -n moot exec moot-0 -- moot setup-link        # open the link that it prints
```

- A StatefulSet with one replica. There is no value for more, and no value `replicas`.
- One volume, `ReadWriteOnce`, at `/data`, that stays when the chart is removed. `fsGroup: 10001`, not root, a read-only root
  file system, no service account token.
- `host` is the one value that must be there. It is the name in the route, and `MOOT_URL` is made of it.
- The way in is an `HTTPRoute` when `gateway.name` is set, an `Ingress` when `ingress.className` is, and otherwise none. TLS belongs
  to the cluster's own gateway or ingress. It must take bodies of 50 MB and keep a socket open: `NOTES.txt` says so.
- `networkPolicy.from`, empty by default, takes the namespace that the gateway's own pods run in, and then only they reach moot.
- Probes on `/healthz`. Other values: `storage.size` (5Gi), `storage.className`, `resources`, `image`. That is all.
- Not on a volume that is a network share, such as NFS or EFS. The page and `NOTES.txt` say it.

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

**Taking your data out.** One command from the package, run by the owner of the account, writes a folder of the same shape as
`moot backup`. `moot serve --data` opens it. Cloudflare also keeps each database for 30 days and can put it back to any moment in
them.

**What it does not do:** `MOOT_MAX_UPLOAD` above 100 MB, Cloudflare's own limit; `moot backup` and the other commands that run
beside the server; the demo.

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
4. **Upgrade** and **Back up**: one line each.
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
