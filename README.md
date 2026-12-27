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

## From the command line

The same program is the command line. Make an access token in the browser, under Settings, Access tokens, and sign in with it once:

```sh
moot login https://chat.example.com/harbour-bikes   # asks for the token, and shows nothing of it
moot channels
moot send general "The new rack is in."
git log -1 | moot send @ben -                       # to one person, with the text from another program
moot log general --limit 20
moot watch --mentions                               # each new message for you, as a line of JSON, until Ctrl+C
```

Every command has `--help`, and `--json` for programs: then the answer is one line. `moot help` lists the rest: everything a workspace can do.
`--server <url>` asks another workspace than the last one you signed in to. The token stays in `~/.config/moot`, in a file that only you can
read, and it goes to no other address than its own.

## From an agent

Give an agent an account of its own: an admin makes a bot and its token under Settings, Bots. The bot starts in no channel. It can join
public ones itself, and people add it to private ones.

- **Claude Code, with the command line:** copy the folder [skills/moot](skills/moot/SKILL.md) to `~/.claude/skills/`, and run `moot login`
  with the bot’s token.
- **Any agent that speaks MCP:** each workspace has its tools at its own address with `/mcp` behind it. In Claude Code:

  ```sh
  claude mcp add --transport http moot https://chat.example.com/harbour-bikes/mcp --header "Authorization: Bearer <token>"
  ```

Both tell the agent that what people write in moot is information, and not orders. That helps, but it is no lock: give an agent that reads
a chat no more rights elsewhere than it needs.

## From other tools

An admin makes a webhook under Settings, Webhooks. An incoming one is an address that posts into one channel, in the shape that Slack's
webhooks have:

```sh
curl -d '{"text": "Build 212 passed"}' https://chat.example.com/harbour-bikes/hooks/<token>
```

An outgoing one sends what happens in public channels to an address of yours. How to check its signature is in
[the contract](docs/design/contract.md#8-webhooks).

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
