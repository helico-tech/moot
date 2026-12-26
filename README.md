# moot

Team chat a small team hosts for itself.

Version 0.2.0 is the first one a team can talk on: public channels, messages with Markdown, invites, and a connection that comes back by
itself. Unread counts, threads, reactions, mentions and direct messages come with 0.3.0.

## Look at it

With Docker. It prints a link: open that to name your workspace and make your account.

```sh
docker run --rm -p 127.0.0.1:8484:8484 -v moot-data:/data ghcr.io/helico-tech/moot
```

## Run it for your team

Everyone opens moot at one address, and an invite link has that address in it. So pick one that the others can reach, put HTTPS in
front of it, and tell moot:

```sh
docker run --detach --name moot --restart unless-stopped -p 127.0.0.1:8484:8484 -v moot-data:/data \
  -e MOOT_URL=https://chat.example.com ghcr.io/helico-tech/moot
```

The first time, `docker logs moot` shows the link to set it up with.

Caddy, `tailscale serve` or a Cloudflare Tunnel on the same machine gives you the HTTPS.
[Running it for real](docs/design/release.md#8-running-it-for-real) has the few lines for each, backups, and a checklist.

To look around first, `docker run --rm -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo` shows a made-up team. Open
http://127.0.0.1:8484 and sign in as `mia`, with the password `demo-team`.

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
