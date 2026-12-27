# moot

Team chat a small team hosts for itself.

What works in version 0.4.0:

- **Talk.** Public and private channels, direct messages, threads, reactions, mentions and messages with Markdown. You see what is new
  and what is for you, and choose what you hear of each channel. In the browser, on a desktop and on a phone.
- **Several teams on one server.** Each has a workspace with its own address, channels and people. You have one account for all of
  them, and go from one to another in a menu.
- **No passwords.** You sign in with a passkey: your finger, your face or a PIN. People come in with an invite link.

Not there yet: files and search, notifications while moot is closed, and access tokens, which most commands, scripts and MCP need.
[What comes when](work/queue.md) has the versions.

**From 0.3.0 or older** nothing is carried over: 0.4.0 starts new. What was there stays, untouched, in the folder `before-0.4.0` in
the data folder.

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

3. **Open the setup link** that `docker logs moot` shows. For a new one: `docker exec moot moot setup-link`. Without Docker, add
   the address: `moot setup-link --url https://chat.example.com`.

**When the name changes**, also from `localhost` to a real one, nothing is lost, but no passkey works at the new name. Stop moot
(`docker rm --force moot`; the volume keeps everything) and start it with the new `MOOT_URL`. Make yourself a link with
`docker exec moot moot sign-in-link <your handle>`, open it, and make a new passkey. Without Docker, add
`--url https://chat.example.com`. Then make a link for each of the others, in the server settings.

[Running it for real](docs/design/release.md#8-running-it-for-real) has the rest: backups, upgrades and a checklist.

To look around first, `docker run --rm -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo` shows a made-up team. Open
http://localhost:8484 and pick who you want to be.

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
