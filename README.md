# moot

Team chat a small team hosts for itself.

What works in version 0.6.0:

- **Talk.** Public and private channels, direct messages, threads, reactions, mentions and messages with Markdown. You see what is new
  and what is for you, and choose what you hear of each channel. In the browser, on a desktop and on a phone.
- **Several teams on one server.** Each has a workspace with its own address, channels and people. You have one account for all of
  them, and go from one to another in a menu.
- **Files.** Paste, drop or pick pictures and documents, up to 50 MB each. Pictures, films and sound show in the conversation.
- **Search.** Find any message that you may read, by its words, channel, person and time.
- **On your phone.** Put moot on the Home Screen, and get a notification for what is for you, also when moot is closed. That needs
  HTTPS. On an iPhone, add moot to the Home Screen first. No real Android phone has tried it yet.
- **Who is there.** You see who is there and who is writing. Everybody has a picture and a status, such as "At the workshop".
- **No passwords.** You sign in with a passkey: your finger, your face or a PIN. People come in with an invite link.

Not there yet: access tokens, which most commands, scripts and MCP need.
[What comes when](work/queue.md) has the versions.

## Look at it

With Docker. It prints a link: open that to name your workspace, choose its address and make your account.

```sh
docker run --rm -p 127.0.0.1:8484:8484 -v moot-data:/data ghcr.io/helico-tech/moot
```

## Run it for your team

Do these in this order. People sign in with a passkey: browsers allow one only at an address with HTTPS and a name, and it works only
at the name where it was made.

1. **Pick the name** that everybody will open, such as `chat.example.com`, and put HTTPS in front of port 8484. Caddy,
   `tailscale serve` or a Cloudflare Tunnel on the same machine does that, with [a few lines for each](docs/design/release.md#https-in-front).
2. **Start moot, and tell it that address:**

   ```sh
   docker run --detach --name moot --restart unless-stopped -p 127.0.0.1:8484:8484 -v moot-data:/data \
     -e MOOT_URL=https://chat.example.com ghcr.io/helico-tech/moot
   ```

   Or without Docker: download it, check it, unpack it, start it. It is one file, and runs on any Linux.

   ```sh
   curl -fLO "https://github.com/helico-tech/moot/releases/download/v0.5.0/{moot-0.5.0-x86_64-linux.tar.gz,SHA256SUMS}"
   grep x86_64-linux SHA256SUMS | sha256sum -c
   tar -xzf moot-0.5.0-x86_64-linux.tar.gz
   MOOT_URL=https://chat.example.com moot-0.5.0-x86_64-linux/moot serve
   ```

   That runs until you close the terminal. To keep it running with systemd, as a user of its own, follow the five lines at the
   top of `moot.service` in the same folder. Do that before you open the setup link: with systemd moot keeps its data in
   `/var/lib/moot`, and starts empty there. On ARM the file is the one with `aarch64-linux`. On a Mac with Apple silicon it is
   `aarch64-macos`, and `shasum -a 256 -c` checks it; use `curl`, because macOS stops what a browser downloaded.

3. **Open the setup link** that `docker logs moot` shows. For a new one: `docker exec moot moot setup-link`. Without Docker it is
   in the terminal where moot started, and a new one needs the address:
   `moot-0.5.0-x86_64-linux/moot setup-link --url https://chat.example.com`. With systemd the link is in `journalctl -u moot`, and
   both this command and `moot sign-in-link` need root and `--data /var/lib/moot`.

**When the name changes**, also from `localhost` to a real one, nothing is lost, but no passkey works at the new name. Stop moot
(`docker rm --force moot`; the volume keeps everything) and start it with the new `MOOT_URL`. Make yourself a link with
`docker exec moot moot sign-in-link <your handle>`, open it, and make a new passkey. Without Docker, add
`--url https://chat.example.com`. Then make a link for each of the others, in the server settings.

[Running it for real](docs/design/release.md#8-running-it-for-real) has the rest: backups, upgrades and a checklist.

To look around first, `docker run --rm -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo` shows a made-up team. Open
http://localhost:8484 and pick who you want to be.

## Upgrade

**From 0.4.0 or 0.5.0** everything comes along. Take the new image and start moot again; the volume keeps everything:

```sh
docker pull ghcr.io/helico-tech/moot
docker rm --force moot     # then the same docker run as before
```

Without Docker, put the new program in the place of the old one and start it again. moot first makes a copy of each database that it
changes, beside it. From 0.5.0 everybody stays signed in. From 0.4.0, whoever opens moot without HTTPS, also at `localhost`, signs in
once more with the passkey they have.

**From 0.3.0 or older** nothing is carried over: moot starts new. What was there stays, untouched, in the folder `before-0.4.0` in
the data folder.

## In a project folder

A moot for one project, for the people at this computer. It has data and a port of its own, beside every other moot there.

```sh
moot init     # makes .moot in this folder. Git does not see it
moot start    # runs it in the background, and prints the address and the setup link
moot stop     # stops it. The messages stay
```

`moot status` says whether it runs, and `moot logs -f` shows what the server says; all of them also work in the folders below. It does
not start again by itself after a restart of the computer. Commands that need a login, such as `moot message send`, come with 0.7.0.

- `git clean -dfx` removes `.moot`, and with it every message.
- Do not use it in a synced folder (iCloud, also its Desktop and Documents, or Dropbox) or on a network share: that can damage the data.
- Put `.moot` in `.dockerignore`, and leave it out when you copy or pack the project: git skips it, other tools do not.

## What it will be

- One program and one folder of data, on a machine you pick. No other service, and no account anywhere else.
- Channels, threads, direct messages, reactions, mentions, files and search, in the browser, on a desktop and on a phone.
- Every action works the same from the browser, the command line, plain HTTP and MCP, so scripts and agents are users too.
- Small on purpose: see [what it does not build](docs/vision.md#not-building).

## Read more

- [Vision](docs/vision.md) and [architecture](docs/architecture.md)
- [What comes when](work/queue.md)
- [How to work on it](AGENTS.md)

## Security

Report a problem with GitHub's private form (Security, Report a vulnerability), not in an issue.

## Licence

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), as you choose. Contributions are under both.

The program also has parts of others in it that are under [MPL-2.0](https://www.mozilla.org/MPL/2.0/), unchanged: `webauthn-rs`,
`webauthn-rs-core`, `webauthn-rs-proto` and `webauthn-attestation-ca` ([source](https://github.com/kanidm/webauthn-rs)), and
`crypto-glue` ([source](https://github.com/kanidm/crypto-glue)). `Cargo.lock` has the version of each.
