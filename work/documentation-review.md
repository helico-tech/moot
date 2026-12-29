# First use: hosting moot and bringing a team online

**Hosting is part of the product.** Start with someone who wants to run moot but has not installed it. Finish with a working HTTPS address, two people talking and the same messages there after a restart. The docs are a fallback, not the setup interface.

[Hosting experience](#proposed-hosting-experience) · [First-use check](#proposed-release-check-from-an-empty-machine) · [README draft](#proposed-opening-for-github-and-the-site) · [Browser copy](#browser-onboarding) · [Documentation review](#documentation-after-first-use)

## Proposed hosting experience

**Start with intent.** Keep the [one-command demo](epics/M6-release.md#m6-05-the-product-site-and-the-readme) and put **Host moot for my team** beside it. Give the demo a visible exit to hosting: “This is a demo. Your team will start with an empty workspace.” An invite goes straight to the team. No one should have to set up a local account to get to hosting.

**Make the deploy page useful before moot exists.** Ask “What do you have?” on [the planned deploy page](../docs/design/hosting.md#6-the-deploy-page). Show just the chosen method. Start with one complete path: **Linux server + Docker + a domain → Compose with Caddy**. Offer the binary with systemd, an existing HTTPS proxy and Kubernetes separately. If the host has no public name, explain the prerequisite and point to private-network options where verified. Don’t imply moot provides a server or a domain.

| Host’s question | What the product should do |
|---|---|
| What do I need? | Show a persistent local disk, a DNS name pointing at this machine, and TCP 80/443 for Caddy. Ask for the host name once, e.g. `chat.example.com`. Preview the resulting HTTPS address. Explain that passkeys belong to that name. |
| What do I install? | Offer the [shipped Compose file](../deploy/compose/docker-compose.yml) and a copyable `.env` with the validated name and released version. Keep the name in the browser, never ask for credentials. Say where to save both files. Use SQLite and local uploads by default; link to other storage **before** first start. No config file for the default. |
| Did it work? | Give one start command. Distinguish “moot is running” from “your team can reach it”. Have the host open the public `/healthz` address from another device and expect `ok`. Don’t infer public readiness from a healthy container, or send a request from the product site to a private server. |
| How do I become the owner? | After HTTPS works, show `docker compose exec moot moot setup-link` **in the Compose folder**. “Open this link yourself. It creates the first server admin. Don’t send it to your team.” Never collect it on the site or print it in logs. |
| Can my team use it? | The private link opens [setup](../crates/moot-web/ui/src/features/auth/Setup.tsx). Confirm the server name separately from the permanent workspace path. Make a passkey, write a welcome message and share an **invite link**. Verify the reply on another device. |
| Can I leave it running? | Show how to restart with the same volumes, where records and files live, and how to [back them up together](../docs/design/release.md#backup). Explain how to recover access before the host signs out. Keep these instructions available after setup. |

**Carry the same experience into the binary.** On 0.10.1 a bare `moot` exits 2 and starts with “Chat”. Put **Try it**, **Host it** and **Connect to a workspace** before the long [command list](../crates/moot/src/help.rs). Keep `moot serve` as the only server command. No new process manager, automatic public exposure or silent configuration changes.

**Fix the point where each host gets stuck.** These are proposed changes to existing messages, not new setup screens:

- **Local terminal:** [startup](../crates/moot/src/serve.rs#L274) printed a localhost setup link. Say “Only this computer can open this address. Hosting for others? Set up HTTPS before creating your passkey.” The [current invite warning](../crates/moot-web/ui/src/features/invites/InvitePeople.tsx#L25) comes after that decision. Keep local-only setup available.
- **Background service:** my non-terminal start logged “moot setup-link makes the link.” The [unconfigured browser](../crates/moot-web/ui/src/features/auth/Login.tsx#L26) also suggests a bare command. Offer “Get your setup link” with the host’s chosen method: Compose as above, [systemd](../deploy/systemd/moot.service) `moot-admin setup-link` as root, [Helm](../deploy/helm/moot/templates/NOTES.txt) `kubectl exec` in the right pod. Don’t guess how moot was installed. Keep the command’s stdout to one URL.
- **Public address fails:** if the container is unhealthy, show how to read its logs. If it’s healthy but the public address fails, check DNS, firewall and Caddy. If a link expired or was replaced, generate a new one with the same service settings. Never restart from scratch or initialize storage to fix a link.

**Scope decision:** a host-name form with tailored output goes beyond the current [copy-only deploy page](../docs/design/hosting.md#6-the-deploy-page). Test the flow first with the static file and one editable `.env` example. Add the form only if it removes a real stumbling block. Neither option needs a new backend or a browser that can change host settings.

## Proposed release check: from an empty machine

Test the demo separately. Give a newcomer a Linux machine with Docker, a domain they control and no moot installation. Ask them to host a team, invite a colleague and find out what they’re working on. Give the colleague only the invite. Don’t coach either person. Record time spent on prerequisites separately.

| Start | Pass when |
|---|---|
| Visitor on GitHub, Docker installed | They send a demo message, know it won’t be saved and can stop the demo. They can tell how to start a permanent team instead. |
| Host with a Linux server, DNS and Docker | They reach a workspace in [ten minutes](epics/M6-release.md#m6-07-the-deploy-page). Time the [setup-link portion](../docs/design/testing.md#84-the-interaction-designer) separately: under two minutes to create the workspace, find **Invite people** and write a welcome message. |
| Teammate on a phone | They know who invited them and where they’re joining. They sign in or make an account, see the welcome message and answer. The host sees the reply without reloading. |
| Returning host | After recreating the service with the same volumes, they can sign in, read the conversation, download a previously shared file and identify what to back up. They can recover access without reinstalling. |
| Returning teammate | They can get back in on a second device. With an expired invite, they know whom to ask. With a lost passkey, they don’t create another account. |

Use [missions 1 and 2](../docs/design/testing.md#84-the-interaction-designer) together. Record elapsed time, every hesitation and the exact words that caused it in the [M6 review](epics/M6-release.md#m6-04-the-full-design-pass). “Done with help” is a major finding. Fix the step where someone stopped and repeat it with someone new. The [invite test](../crates/moot-web/ui/e2e/invites.spec.ts#L73) checks delivery, not whether people can find their way. No product tracking is needed.

## After hosting: the first conversation

- **Visitor:** the [README](../README.md) spends about 400 words on features before the demo command. Start with one thing to try.
- **Host:** today the instructions end at the setup link and switch to settings. Continue to the first reply. In an empty [#general](../crates/moot-web/ui/src/features/conversation/Conversation.tsx#L150), replace “This is the start of #general.” with “Everyone in this workspace joins #general. Write a welcome message, then invite a teammate.” Keep **Invite people** primary. Show this prompt only to the host starting an empty workspace, not at the top of an established conversation.
- **Teammate:** the [invite page](../crates/moot-web/ui/src/features/auth/Invite.tsx) already names the workspace and, when available, the inviter. Keep that. Explain the passkey at the button. After joining, show the conversation, not a tour. Try a real welcome question like “What are you working on today?” from the host, not an automatic message from moot.

## Proposed opening for GitHub and the site

> **Team chat you run yourself.**
>
> Chat in channels and threads, share files and search messages from your browser.
>
> **Try it with Docker.** No account or passkey needed.
>
> ```sh
> docker run --rm --pull=always -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo
> ```
>
> Open http://localhost:8484. Pick **Priya Nair**, open **#general** and send a message. Press Ctrl+C to stop the demo and discard your changes.

Show [the real thread screenshot](epics/M6-release.md#m6-05-the-product-site-and-the-readme) next. [Priya has one workspace](../crates/moot-server/src/demo.rs#L122); Mia and Tom have two, so a [fresh browser can ask again](../crates/moot-web/ui/src/app/Entrance.tsx). The extra `--pull=always` is a proposed change to M6’s demo command. The local `latest` image here ran **0.1.0**, not 0.10.1. That says nothing about the remote tag. Refresh only the disposable demo; pin the release for a server people keep.

## Browser onboarding

Use these words where the person takes the step. The host guide should lead straight from the setup command to the first conversation. An invited teammate shouldn’t need the guide.

**Set up your team.** Distinguish the server’s HTTPS name, which passkeys depend on, from the [workspace address](../crates/moot-web/ui/src/features/auth/Setup.tsx) after the slash. “Open the setup link yourself. Name your workspace and check the suggested address. You can’t change that part later. Enter your name, check your @handle and choose **Make a passkey**. Follow your browser’s prompts.” The [first-start test](../crates/moot-web/ui/e2e/start.spec.ts#L21) expects #general.

**Invite someone.** “Post a welcome message in #general. Choose **Invite people**. For one teammate, set the number of people to 1. Choose **Create link**, then **Copy** before **Done**. Send it privately.” The [dialog](../crates/moot-web/ui/src/features/invites/InvitePeople.tsx) shows the link once, but by default up to ten people can use it over seven days. A localhost link works only on that computer. Copy from the dialog, not the opened page: moot [removes the secret from the address bar](../crates/moot-web/ui/src/features/auth/token.ts).

**Got an invite?** “Open the link. Already have an account on this server? [Sign in if needed, then choose Join](../crates/moot-web/ui/e2e/workspaces.spec.ts#L206). New here? [Enter your name and check your handle](../crates/moot-web/ui/src/features/auth/Invite.tsx), then make a passkey or use the login provider if offered. Answer the welcome message in **#general**. Press Enter or [tap Send on your phone](../crates/moot-web/ui/e2e/live.spec.ts#L43).”

**Another device.** “No passkey there? On your signed-in device, choose [Settings → Account → Add a device](../crates/moot-web/ui/src/features/settings/Account.tsx#L201). Send the one-use link only to yourself. Within an hour, open it on the new device, choose [Sign in on this device](../crates/moot-web/ui/src/features/auth/Link.tsx), then make a passkey.” Lost access? Ask a [server admin](../docs/architecture.md#signing-in) for a sign-in link, not an invite.

Keep host commands out of the main [sign-in instructions](../crates/moot-web/ui/src/features/auth/Login.tsx). Link hosts to the right method instead: `moot-admin` with the supplied systemd unit, `docker compose exec moot moot …` with Compose. A bare command can use [another database](../docs/adr/0014-startup-settings.md#exceptions). The `prototype/member-welcome` variants (`a55edf0d`) are undecided. M6’s command-first decision is for visitors, not invitees.

## Documentation after first use

Aim for two screens and 300–400 words in the README, down from about 2,600 including commands. Keep security reporting, licence notices and a link to [limits](../docs/vision.md#not-building), especially that the server can read messages. Drop the roadmap and “What it will be”: most of it already ships. Link to the changelog once.

| Reader | Where to send them |
|---|---|
| Teammate | A shareable “Got an invite?” section with sign-in help. No installation steps. |
| Host | “Run it for your team” → [Compose](../deploy/compose/README.md) for a Linux host with DNS and ports 80/443, [systemd](../deploy/systemd/moot.service) without Docker, [Helm](../deploy/helm/moot/README.md) for a cluster. Keep manual downloads with existing-proxy instructions. |
| Returning operator | [Configure moot](../docs/guide.md) for settings. Move [recovery, upgrades and troubleshooting](../docs/design/release.md#8-running-it-for-real) from the release specification to a host guide. Leave links in their place. |
| Developer or agent | Keep one CLI example. Move HTTP, bots, MCP and webhooks to the [planned task guides](api-docs.md#1-what-comes-from-where). Until the site exists, link to checked-in Markdown. |
| Contributor | Rust, Node 24+, `just` → [just dev](../justfile) → `http://localhost:5173` → `just ci` → [project rules](../AGENTS.md). `cargo run` alone can [lack the built UI](../crates/moot-web/build.rs). Keep specs, ADRs, library notes and work history out of the user path. |

### Fix before shortening

1. **One default setup.** The [Compose file](../deploy/compose/docker-compose.yml) starts with two commands. The [guide](../deploy/compose/README.md) puts five configuration examples before the start commands. Lead with DNS, ports, a private folder, a pinned version, the default SQLite/local path, a health check and the private link. Put “Using Postgres or remote uploads? Choose storage **before** starting” above it. Keep the experimental warning, first-start rules, volume protection and [backup steps](../docs/design/release.md#backup) beside the relevant actions. Settings do not move data.
2. **Distinguish examples from defaults.** I ran `moot config --config docs/config.example.toml` without overrides. The [sample](../docs/config.example.toml) sets port **9000** and **100 MB**; the defaults are **8484** and **50 MB**. Label the sample as changing both or make the [generator](../crates/moot-server/src/settings.rs#L1564) emit default values for active lines. The manual path only needs `url` behind HTTPS. Compose takes that from `MOOT_HOST`.
3. **Make upgrades current.** The [upgrade heading](../README.md#upgrade) names 0.4–0.6. Lead with backup, installed version, target version, restart and verification. Link to [version-specific changes](../CHANGELOG.md), notably the removed commands in 0.9 and stricter configuration in 0.10. Preserve the pre-0.4 data warning. Don’t promote the [1.0 upgrade claim](../docs/design/release.md#upgrades) before [M6-02](epics/M6-release.md#m6-02-upgrade-a-whole-day-and-speed) verifies it.
4. **Show who is sending.** For a person: **Settings → Access tokens → New token → Write**. Use the workspace URL printed by the [dialog](../crates/moot-web/ui/src/features/settings/Tokens.tsx#L257). Run `moot login https://chat.example.com/harbour-bikes` with your own workspace URL, then `moot whoami`, `moot send general "Hello"`, `moot read general --limit 1`. Stop there. Save file IDs, other channels and server admin examples for later.
5. **Give bots their own path.** [Logging in at the same address replaces the saved identity](../crates/moot/src/login.rs#L140). Use a separate CLI configuration for the bot. A new Write bot returned `Join #general first.` (exit 3); `moot channel join general` fixed it. The [skill](../skills/moot/SKILL.md) also says all `workspace` commands take server tokens. [Update and list-actions](../docs/commands.md#moot-workspace-list-actions) take workspace tokens with Manage and a workspace admin. Keep the skill’s safeguards for untrusted text, secrets and approvals.
6. **Make examples safe to copy.** Bash rejects the [webhook example](../README.md#from-other-tools) because `<token>` is shell redirection. Prompt privately for the whole webhook URL and use a quoted variable; warn that expanded arguments can be visible. Show the full workspace path in [file uploads](../docs/architecture.md#files-and-search), `POST /{workspace}/api/v1/files`, as in the [router](../crates/moot-server/src/http.rs). The [contract](../docs/design/contract.md#addresses) explicitly uses shorthand; standalone examples shouldn’t require that context.

## One voice, one source

Use **you**, a specific verb and the visible button name. Say what changes, then what to do. Keep warnings where a mistake costs access or data. Apply [the existing wording rules](../docs/design/ui.md#8-wording) rather than adding a style guide.

| Today | Proposed |
|---|---|
| “Which file and value count?” | “Which settings does moot use?” |
| “The most that one file can have.” | “Maximum upload size per file.” |
| “Whoever runs it sets the address with MOOT_URL.” | “Open moot at {address}.” Give hosts a separate [settings link](issues/address-names-the-variable.md). |
| “What gives somebody power …” | “To create an invite or token, open the link and approve the request in your browser.” |
| “Server → How it is” in the [bug form](../.github/ISSUE_TEMPLATE/bug.yml) | “Server settings → How it is → Copy for a bug report”. Keep the warning not to paste logs or secrets. |

[Commands](../docs/commands.md) has 110 entries and no group index. Generate links using the [six CLI help groups](../crates/moot/src/help.rs), as [Configuration](../docs/configuration.md) already does by setting group. Link straight to `login`, `send`, `serve` and `config`. Change shared wording at the operation or setting, navigation in the [generator](../crates/moot/src/reference.rs), then run `just gen`. Don’t shorten checked reference tables by hand.

## Rollout and checks

- **Before editing the README:** correct the examples and agree on the demo command. Reconcile [release §10](../docs/design/release.md#10-the-readme), which puts the screenshot first, with [M6-05](epics/M6-release.md#m6-05-the-product-site-and-the-readme), which puts the command first. Keep native Cloudflare hosting off the list; a tunnel is different.
- **Then:** put host and member steps in place before cutting the README. Preserve `#run-it-for-your-team` and `#docker-compose-with-caddy` for existing links, including [in-app help](../crates/moot-web/ui/src/components/ui/out-link.tsx). Move the [curl check](../crates/moot-server/tests/it/contract.rs#L372), [CLI example checks](../crates/moot/src/cli.rs#L909), [TOML checks](../crates/moot/tests/cli/configuration.rs#L249), [Compose checks](../deploy/compose/smoke.mjs#L12) and [release substitutions](../scripts/release.sh#L124) with the content. Don’t drop coverage.
- **Verify:** run the first-conversation check above. Separately, verify a bot can post without changing the person’s login. Run `just ci`, relevant browser scenarios and screenshot checks when implementing.

**Review scope:** `78ae4e58`. Inventoried 106 tracked Markdown files and scanned relative links; no confirmed broken local Markdown links. Reviewed entry points, linked specs, UI source, existing phone screenshots and tests. Checked Compose syntax and the cached image on a separate port. Ran 0.10.1 in a temporary data folder with terminal and non-terminal output and checked setup-link generation. Used an isolated 0.10.1 demo and temporary CLI home to send as Priya and a bot and read both messages as Mia. No fresh browser run, public deployment, real login provider, external link check or usability study. The site is planned, not present on main.
