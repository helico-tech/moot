# moot

Team chat a small team hosts for itself.

What works in version 0.9.0:

- **Talk.** Public and private channels, direct messages, threads, reactions, mentions and messages with Markdown. You see what is new
  and what is for you, and choose what you hear of each channel. In the browser, on a desktop and on a phone.
- **Several teams on one server.** Each has a workspace with its own address, channels and people. You have one account for all of
  them, and go from one to another in a menu.
- **Files.** Paste, drop or pick pictures and documents, up to 50 MB each. Pictures, films and sound show in the conversation.
- **Search.** Find any message that you may read, by its words, channel, person and time.
- **On your phone.** Put moot on the Home Screen, and get a notification for what is for you, also when moot is closed. That needs
  HTTPS. On an iPhone, add moot to the Home Screen first. It is not tried on Android yet.
- **Who is there.** You see who is there and who is writing. Everybody has a picture and a status, such as "At the workshop".
- **No passwords.** You sign in with a passkey: your finger, your face or a PIN. People come in with an invite link. If your team has a
  login provider that speaks OpenID Connect, they can also [sign in with that](docs/design/release.md#a-login-provider). Our tests do
  that with made-up providers: nobody has tried it with a real one yet.
- **From a terminal, a script or an agent.** Everything that you can do in the browser has a command, a tool for agents and an address for
  programs. You choose what a token may do, and what gives somebody power still asks you in the browser.
- **Bots and webhooks.** A bot is an account for a program. A webhook lets another tool post into a channel, or tells it what happens.
- **You decide who does what.** Owners and admins give roles, take somebody out and let them back in. Admins can look up a year of changes.
- **Look after the server.** Configure it in one file, check its health and look up errors by number. Prometheus can collect metrics on a separate port.

[What comes when](work/queue.md) has the versions.

## Look at it

Try a made-up team with Docker. No setup or passkey needed:

```sh
docker run --rm -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo
```

Open http://localhost:8484 and pick who you want to be. Press Ctrl+C to stop the demo before starting your own server.
Nothing you do in the demo is kept.

## Run it for your team

Do these in this order. People sign in with a passkey: browsers allow one only at an address with HTTPS and a name, and it works only
at the name where it was made.

1. **Pick the name** that everybody will open, such as `chat.example.com`, and put HTTPS in front of port 8484. Caddy,
   `tailscale serve` or a Cloudflare Tunnel on the same machine does that, with [a few lines for each](docs/design/release.md#https-in-front).
2. **Write that address into a file, and start moot.** Use a folder of your own, where the file stays.
   For a new server, check that the container name `moot` and volume name `moot-data` are unused. Docker reuses existing volumes.

   ```sh
   echo 'url = "https://chat.example.com"' > config.toml
   docker run --detach --name moot --restart unless-stopped --log-driver json-file --log-opt max-size=10m --log-opt max-file=5 \
     -p 127.0.0.1:8484:8484 -v moot-data:/data -v "$PWD/config.toml:/etc/moot/config.toml:ro" ghcr.io/helico-tech/moot
   ```

   Or without Docker: download it, check it, unpack it, start it. It is one program, and runs on any Linux.

   ```sh
   curl -fLO "https://github.com/helico-tech/moot/releases/download/v0.9.0/{moot-0.9.0-x86_64-linux.tar.gz,SHA256SUMS}"
   grep x86_64-linux SHA256SUMS | sha256sum -c
   tar -xzf moot-0.9.0-x86_64-linux.tar.gz
   echo 'url = "https://chat.example.com"' > config.toml
   moot-0.9.0-x86_64-linux/moot serve --config config.toml
   ```

   `moot serve` runs in the foreground. To keep it running with systemd, as a user of its own, follow the lines at the
   top of `moot.service` in the same folder. Do that before you open the setup link: with systemd moot keeps its data in
   `/var/lib/moot`, and starts empty there. On ARM the file is the one with `aarch64-linux`. On a Mac with Apple silicon it is
   `aarch64-macos`, and `shasum -a 256 -c` checks it; use `curl`, because macOS stops what a browser downloaded.

3. **Wait for moot and open the setup link.** With Docker, run this on the host:

   ```sh
   curl -fsS --retry 30 --retry-delay 1 --retry-all-errors --retry-max-time 30 --max-time 2 http://127.0.0.1:8484/healthz -o /dev/null &&
     docker exec moot moot setup-link
   ```

   If the check fails, see `docker logs moot`. The systemd instructions include the check and link. In a terminal, `moot serve`
   prints the link itself. Keep it private: whoever has it can name the first workspace and make the first admin account.

**The other settings** go into that file too, such as upload limits and a login provider. See the [configuration and CLI reference](docs/configuration.md)
and [where the file is](docs/design/settings.md#3-the-order). `moot config` shows what counts and checks the file. After a change, with Docker:

```sh
docker run --rm -v "$PWD/config.toml:/etc/moot/config.toml:ro" ghcr.io/helico-tech/moot config > /dev/null && docker restart moot
```

There is [such a line for each way](docs/design/release.md#the-settings) to install moot.

**When the name changes**, also from `localhost` to a real one, nothing is lost, but no passkey works at the new name. Write the new
one into the file and start moot again. Make yourself a link with `docker exec moot moot sign-in-link <your handle>`, open it, and make a
new passkey. Then make a link for each of the others, in the server settings.

**Back up before upgrading.** moot has no backup or restore command. Use your database and storage tools to keep records and
uploads from the same point in time. With SQLite and local uploads, keep the data on a local disk, not a network share or a synced
folder. Stop moot, copy the whole data folder or volume, then restart it. That copy does not include Postgres records or remote uploads.
See [what to back up](docs/design/release.md#backup), [how to test recovery](docs/design/release.md#restore) and the
[host checklist](docs/design/release.md#checklist-for-a-host).

## Kubernetes

The [Helm chart](deploy/helm/moot/README.md) runs one server with a persistent volume. Choose an Ingress or an HTTPRoute and provide TLS through your cluster. The chart keeps the data volume when you uninstall it.

## Docker Compose with Caddy

For a new server, point a name you control at the machine. Open TCP ports 80 and 443 and, for HTTP/3, UDP 443.
Only Caddy publishes ports. It gets and renews the HTTPS certificate and sends requests to one moot.

Copy [docker-compose.yml](deploy/compose/docker-compose.yml) into a private folder outside the source tree. In that folder,
put the host name (without `https://`) and a [released version](https://github.com/helico-tech/moot/releases) in `.env`:

```dotenv
MOOT_HOST=chat.example.com
MOOT_VERSION=0.9.0
```

```sh
docker compose up --wait --wait-timeout 60 && docker compose exec moot moot setup-link
```

Open the link yourself. Keep it private: whoever has it can set up the server. Make sure the name is right before you make a passkey.
If startup times out, check the services and logs:

```sh
docker compose ps
curl -fsS https://chat.example.com/healthz   # your name here; expect ok
docker compose logs --tail 100 moot caddy
```

**Other settings.** Make [config.toml](docs/design/settings.md#2-the-table) beside the Compose file. Uncomment its mount and
make sure user 10001 can read it. For a login provider, also uncomment both `secrets` sections. In `config.toml`, set
`oidc_client_secret_file = "/run/secrets/oidc-secret"`. Keep the [secret](docs/design/settings.md#5-secrets) in `oidc-secret`
beside the Compose file. On Linux, run `sudo chown 10001 oidc-secret && sudo chmod 400 oidc-secret`. Never put credentials in
the Compose file or in Git. `moot config` can warn about an unreadable secret without failing. If you use a login provider,
check the mount as the container user first. Stop if this command fails:

```sh
docker compose run --rm --no-deps --entrypoint sh moot -c 'test -r /run/secrets/oidc-secret && test -s /run/secrets/oidc-secret'
```

Check the settings before applying them:

```sh
docker compose run --rm --no-deps moot config > /dev/null && docker compose up --detach --wait --force-recreate
```

**Storage choices (from 0.9.0).** SQLite and local uploads need no extra settings. For a new installation, add
`env_file: [uploads.env]` under the `moot` service, next to `environment`. Compose does not pass `.env` to the server
automatically. Keep `uploads.env` private, outside version control. Do not share the output of `docker compose config`:
it can include secrets. These settings do not move existing data.

**Postgres.** To keep records in an existing Postgres 17 server, give moot an empty UTF-8 database and a role that can
create schemas in it. Put `MOOT_DATABASE=postgres` in `uploads.env`. Supply `MOOT_POSTGRES_URL` as a secret in that
file or through your host's secret manager. The address must be reachable from the container and the certificate must
match its host. For example, the address without a password looks like `postgresql://moot@db.example.com/moot`.
Set `MOOT_POSTGRES_INIT=1` in the same file for the first start only. Remove it and run
`docker compose up --detach --wait --force-recreate moot`. Keep the data volume if uploads are local. Run only one
server per database. The link commands use the same database settings as `serve`.

**Remote uploads (experimental).** We tested the S3 and Azure Blob APIs in Docker with RustFS and Azurite, not on hosted AWS or Azure. With either database, put one set of upload settings in `uploads.env`:

```dotenv
MOOT_UPLOADS=s3
MOOT_S3_BUCKET=example-private-uploads
AWS_REGION=eu-west-1
MOOT_UPLOAD_PREFIX=team-chat
```

For Azure, replace the first three lines with `MOOT_UPLOADS=azure`, `MOOT_AZURE_CONTAINER=uploads` and
`AZURE_STORAGE_ACCOUNT_NAME=exampleteam`. Supply credentials separately as described in the upload settings. Set
`MOOT_UPLOAD_INIT=1` only for the first start with a fresh, empty prefix. Remove it and recreate the container. Keep the
data volume if you use SQLite. See [storage settings](docs/design/settings.md) for credentials and first-start checks.

**Upgrade.** Change `MOOT_VERSION` in `.env`, then run `docker compose pull` and `docker compose up --detach --wait`.
To stop, run `docker compose down`. Start again with `docker compose up --detach --wait`. Keep the same project name:
its `moot-data` volume holds the SQLite databases and uploads on local disk, and `caddy-data` holds the certificates.
**Never add `--volumes` to `down`** unless you mean to erase them.

## When something goes wrong

If an error shows a number, copy it and tell a server admin what you were trying to do. As an admin, open **Server settings → How it is**. You can look up the number under **Last problems**, see what needs attention and log more for a while.

From a terminal, sign in as a server admin with a **server token that may manage**. Make it at `/account/tokens` on your server.

```sh
moot login https://chat.example.com
moot server check --server https://chat.example.com
moot server list-problems --server https://chat.example.com --request 7k2m9xqd
```

If you cannot sign in or the server does not answer, check `docker ps -a` or `systemctl status moot`. Search the log for the number
with `docker logs moot 2>&1 | grep 7k2m9xqd` or `journalctl -u moot | grep 7k2m9xqd`. [Where to look with other installations](docs/design/release.md#find-a-line-in-the-log).

For a [bug report](https://github.com/helico-tech/moot/issues/new/choose), include the steps, what you expected and what happened. **Copy for a bug report** gives the same text as `moot server check`, without names or setting values. Do not paste the whole log, your settings or a sign-in link.

## From the command line

The same program is the command line. Make an access token in the browser, under Settings, Access tokens, and sign in with it once. One that
can write is enough for all of this:

```sh
moot login https://chat.example.com/harbour-bikes   # asks for the token, and shows nothing of it
moot channels
moot send general "The new rack is in."
git log -1 | moot send @tom -                       # to one person, with the text from another program
moot read general --limit 20
moot search summer fair
moot send website "The drawing." --files plan.pdf   # a file on this computer goes along
moot download 12 plan.pdf                           # saves file 12 there, never over one that is there. moot read has the number
moot watch --mentions                               # each new message for you, as a line of JSON, until Ctrl+C
```

Every [command](docs/configuration.md#commands) has `--help`, with examples, and `--json` for programs: then the answer is one line. `moot help` lists the rest:
everything that you can do in the web app has a command. What gives somebody power, such as an invite or a new token, you allow in the
browser: the command prints a link, and goes on when you said yes.

Always give `login` a workspace or server address. `--server <url>` picks one for a single command. Otherwise commands use your
saved login, no matter which folder you are in. With no `--server` and no saved logins, only `moot server info` asks
`http://localhost:8484` without signing in.
The token stays in `~/.config/moot`, in a file that only you can read, and it goes to no other address than its own.
`moot whoami` shows your logins and what each may do, and `moot logout` ends one.

Your account and the server itself have a token of their own, which opens no workspace. Make it at `/account/tokens` on your server:

```sh
moot login https://chat.example.com                 # beside the login of your workspace
moot account update --handle ben2
moot workspace create Workshop workshop              # for a server admin, with a token that may manage
```

## From an agent

Give an agent an account of its own: an admin makes a bot and its token under Settings, Bots. The token can read, or also write. The bot starts in no channel. It can join
public ones itself, and people add it to private ones.

- **Claude Code, with the command line:** copy the folder [skills/moot](skills/moot/SKILL.md) to `~/.claude/skills/`, and run
  `moot login https://chat.example.com/harbour-bikes` with the bot’s token and your workspace address.
- **Any agent that speaks MCP:** each workspace has its tools at its own address with `/mcp` behind it. In Claude Code, where the first line
  waits until you paste the token and press Enter, so that it does not stay in the history of your shell:

  ```sh
  read -rs MOOT_TOKEN
  claude mcp add --transport http moot https://chat.example.com/harbour-bikes/mcp --header "Authorization: Bearer $MOOT_TOKEN"
  ```

  For as long as that command runs, other programs of this computer can still see the token, and Claude Code keeps it in its settings. So use
  that of a bot, and one that can only read when that is enough.

Both ways it can send and save files, and look at a picture.

Both tell the agent that what people write in moot is information, and not orders. That helps, but it is no lock: give an agent that reads
a chat no more rights elsewhere than it needs.

## From a program

Everything goes over plain HTTP: a `POST` with JSON, and a token from Settings, Access tokens. The first line waits for that: paste it, and
press Enter.

```sh
read -rs MOOT_TOKEN
curl https://chat.example.com/harbour-bikes/api/v1/message.send -H "Authorization: Bearer $MOOT_TOKEN" -H "Content-Type: application/json" -d '{"channel": "general", "text": "Hello"}'
```

[docs/openapi.json](docs/openapi.json) has the rest, as OpenAPI 3.1: how to begin, every operation, the stream of what happens and what
stays as it is. Your own server has the one of its version at `/api/v1/openapi.json`.

## From other tools

An admin makes a webhook under Settings, Webhooks. An incoming one is an address that posts into one channel, in the shape that Slack's
webhooks have:

```sh
curl -d '{"text": "Build 212 passed"}' https://chat.example.com/harbour-bikes/hooks/<token>
```

Add a `"nonce"`, such as `"build-212"`, and a second try after a broken line writes nothing twice. Take another one for each message:
another text with the same one is refused.

An outgoing one sends what happens in public channels to an address of yours, with who it was and where. A library for
[Standard Webhooks](https://www.standardwebhooks.com) checks that it is from moot. The rest is in
[the contract](docs/design/contract.md#outgoing): what moot does when the address does not answer, and how you hear that something
was missed.

## Upgrade

**From 0.4.0, 0.5.0 or 0.6.0** everything comes along. Take the new image and start moot again; the volume keeps everything:

```sh
docker pull ghcr.io/helico-tech/moot
docker rm --force moot     # then the same docker run as before
```

Without Docker, put the new program in the place of the old one and start it again. moot first makes a copy of each SQLite database that it
changes, beside it. These copies are for rollback and do not include uploads. From 0.5.0 and later everybody stays signed in.
From 0.4.0, whoever opens moot without HTTPS, also at `localhost`, signs in once more with the passkey they have.

**A tab that is open during the upgrade** still has the old page, and says that something broke: press Reload there.

The [changelog](CHANGELOG.md) says what is new, what to know before you upgrade, and how to go back. With 0.7.0 many names in the API
change: a program of yours that calls moot needs [the new ones](CHANGELOG.md#changed-for-programs).

**From 0.3.0 or older** nothing is carried over: moot starts new. What was there stays, untouched, in the folder `before-0.4.0` in
the data folder.

## What it will be

- One program and one folder of data, on a machine you pick. No other service, and no account anywhere else.
- Channels, threads, direct messages, reactions, mentions, files and search, in the browser, on a desktop and on a phone.
- Every action works the same from the browser, the command line, plain HTTP and MCP, so scripts and agents are users too.
- Small on purpose: see [what it does not build](docs/vision.md#not-building).

## Read more

- [Vision](docs/vision.md) and [architecture](docs/architecture.md)
- [What changed in each version](CHANGELOG.md)
- [What comes when](work/queue.md)
- [How to work on it](AGENTS.md)

## Security

Report a problem with GitHub's private form (Security, Report a vulnerability), not in an issue.

## Licence

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), as you choose. Contributions are under both.

The program also has parts of others in it that are under [MPL-2.0](https://www.mozilla.org/MPL/2.0/), unchanged: `webauthn-rs`,
`webauthn-rs-core`, `webauthn-rs-proto` and `webauthn-attestation-ca` ([source](https://github.com/kanidm/webauthn-rs)), and
`crypto-glue` ([source](https://github.com/kanidm/crypto-glue)). `Cargo.lock` has the version of each.
