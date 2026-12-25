# moot

Team chat a small team hosts for itself.

**You cannot chat with it yet.** 0.1.0 is the first version: the server, and the empty app with its settings, light and dark.
Channels and messages come with 0.2.0.

## Look at it

With Docker, then open http://127.0.0.1:8484:

```sh
docker run --rm -p 127.0.0.1:8484:8484 -v moot-data:/data ghcr.io/helico-tech/moot
```

## What it will be

- One program and one folder of data, on a machine you pick. No other service, and no account anywhere else.
- Channels, threads, direct messages, reactions, mentions, files and search, in the browser, on a desktop and on a phone.
- Every action works the same from the browser, the command line, plain HTTP and MCP, so scripts and agents are users too.
- Small on purpose: see [what it does not build](docs/vision.md#not-building).

## Read more

- [Vision](docs/vision.md) and [architecture](docs/architecture.md)
- [What comes when](work/queue.md): 0.2.0 is the first version you can chat with
- [How to work on it](AGENTS.md)

## Security

Report a problem with GitHub's private form (Security, Report a vulnerability), not in an issue.

## Licence

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), as you choose. Contributions are under both.
