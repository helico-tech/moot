# M6 Release (1.0.0)

**Goal.** Someone who has never spoken to us finds moot, runs it for their team, and trusts it with their messages. No new operation, and no new
screen in moot itself.

**At the end a person can** read what moot is at moot.helico.app, find there how to run it with what they have, start it behind HTTPS with one compose file, back it up while it runs, put a
backup back, and upgrade without losing a message.

"release 8" means section 8 of [release.md](../../docs/design/release.md); the same for
[contract](../../docs/design/contract.md), [testing](../../docs/design/testing.md) and [ui](../../docs/design/ui.md).
Every story also meets "Done means" in [AGENTS.md](../../AGENTS.md).

| Story | | Screens change |
|---|---|---|
| M6-01 | Backup and restore | |
| M6-02 | Upgrade, a whole day, and speed | |
| M6-03 | Compose with Caddy, and the pages for a host | |
| M6-04 | The full design pass | yes |
| M6-05 | The product site and the README | yes |
| M6-07 | The deploy page | yes |
| M6-08 | The docs and the API on the site | yes |
| M6-06 | Release 1.0.0 | |

M6-07 and M6-08 came later and are built before M6-06, which keeps its number. How the pages of M6-08 are made is in
[the API docs](../api-docs.md).

## M6-01 Backup and restore

**Goal.** For SQLite and local files, one command makes a whole copy of every workspace while people chat. Put back, it is the same server. Remote backup and recovery stay a separate [follow-up](../queue.md#follow-ups).

**Depends on:** M5.5-07

**Done when**

- [ ] The story starts with `node scripts/progress.mjs milestone M6 doing`.
- [ ] `moot backup <folder>` does the five steps of release 8 ("Backup"), beside a running server: each workspace, then
      `server.db`, which is always the last copy. It prints the folder, a line per workspace with the number of messages and
      files, and the size.
- [ ] It refuses a folder that exists. A folder without `.part` is always a whole backup.
- [ ] A [deleted workspace](../../docs/design/contract.md#a-deleted-workspace) is in the copy too, as a deleted one, and can be restored there. One whose folder is
      gone already stops nothing.
- [ ] The events of the copy are started over, as in contract 5. The code is that of the copy before a migration (M1-09).
- [ ] A workspace that is made, and a person who joins, while it runs are whole in the copy or not in it.
- [ ] Without a `server.db` it does what release 5 says.
- [ ] Restoring by the commands of release 8 works. Open tabs load everything again by themselves.

**Test**

- `cli.rs`: `backup`, and the `backup` part of `one_server_per_folder`.
- End to end: E6-02

## M6-02 Upgrade, a whole day, and speed

**Goal.** Proof that it holds together: an old folder, a long day, a full room and a large history.

**Depends on:** M6-01

**Done when**

- [ ] A folder from every version since 0.4.0 opens with this one, and nothing is missing. One from before is put aside.
- [ ] Going back as release 8 says works, also with a workspace that was made after the upgrade.
- [ ] E6-03 finds the last released binary by itself, in this order:

      | | The binary |
      |---|---|
      | `MOOT_LAST_BIN` is set | that one, on every system |
      | macOS | the installed Homebrew one, `$(brew --prefix)/bin/moot`: the last released version until step 10 of the next release |
      | Linux, CI | `/usr/local/bin/moot` out of `ghcr.io/helico-tech/moot:latest`, with `docker create` and `docker cp` |

      With none of them the test is not skipped (testing 11). It fails with one line: "E6-03 needs the last released moot. Set
      MOOT_LAST_BIN to it, or leave this test out: just e2e --grep-invert E6-03". AGENTS.md ("Build, run, test") says the same beside
      "no Docker". Nothing else needs either.
- [ ] After a day of 40 steps on three devices, everyone's screen equals a fresh `client.boot`.
- [ ] `just speed` measures every row of testing 10, on the demo and on "large", and all are within budget.
- [ ] `every_operation_is_in_the_spine` now wants the table and the code to be equal.

**Test**

- `contract.rs`: `old_databases_open` over every version in `tests/data/`.
- `just speed`, whole, on the owner's Mac.
- End to end: E6-01, E6-03, E6-04

## M6-03 Compose with Caddy, and the pages for a host

**Goal.** One file and one name give a team a server with HTTPS. What the pages tell a host has been done, not only written.

**Depends on:** M6-02

**Done when**

- [ ] Use the Compose file shipped in [M5.5-09](M5.5-storage.md#m55-09-docker-compose-with-caddy). Verify the instructions for mounting `config.toml` and a secret, including `chown`, and for changing settings on the public host.
- [ ] On a machine with a public name, the comment at the top of the file is all it takes to get a certificate, the setup link and a working chat.
      The owner lends the name.
- [ ] The image is built from `main` on that machine, because the newest released one, 0.9.0, has no `moot backup`:
      `docker build -f deploy/docker/Dockerfile -t ghcr.io/helico-tech/moot:next .`, and `.env` has `MOOT_VERSION=next`. On a Mac, where a
      command names the `moot` of Homebrew, `target/release/moot` from `main` takes its place.
- [ ] Every other command of release 8 was run as written, or put right: the nightly backup with cron and with Docker, both restores, going
      back to an older version, `tailscale serve`, the Cloudflare Tunnel. Only `docker compose pull` waits for M6-06: `next` is in no registry.
- [ ] Behind Caddy these work: sign in with a passkey, the `__Host-` cookie, the stream for an hour, an upload of 50 MB, a push,
      and the rate limit per
      visitor.
- [ ] A server can have more than 10 open workspaces: since M5.3-04 moot asks for more open files at the start, and now `MOST` in `ops/workspace.rs` goes up
      ([issue](../issues/open-files.md)).
- [ ] Each point of the "Checklist for a host" is true and can be checked by a host.

**Test**

- `MOOT_HOST=chat.example.com docker compose -f deploy/compose/docker-compose.yml config --quiet`, in CI.
- By hand, on that machine: the list above. The results go into the story's commit.

## M6-04 The full design pass

**Goal.** Every screen of the product, looked at as one family, by people who see it for the first time.

**Depends on:** M6-03

**Done when**

- [ ] All rows of the catalogue were read in all four pictures by new designers, with the four overview sheets, against all 40 items of the quality
      bar (testing 8, ui 11). Not a sample: every row.
- [ ] All 12 missions of testing 8.4 ran, and each is `done`.
- [ ] No blocker and no major is open. Each minor and polish finding from M0 to M5 that is still in `work/issues/` is fixed, or the owner said
      to leave it.
- [ ] The texts on the screens are those of ui 8. Where the page was wrong, the page is changed.
- [ ] `work/design-review/M6.md` has a verdict for every row.

**Test**

- `just shots`, whole: "nothing found".
- `just e2e`, whole.

## M6-05 The product site and the README

**Goal.** A visitor knows in half a minute what moot is, what it is not, and how to run it. Every sentence is true.

**Decision: command first (A).** Use this order on both the public site and the GitHub README, not in the invite flow. Start with “Team chat you run yourself.”, one sentence, then a copyable `docker run --rm -p 127.0.0.1:8484:8484 ghcr.io/helico-tech/moot serve --demo`. Open `http://localhost:8484`, pick a person, and press Ctrl+C to discard the demo. Show the real thread screenshot next. Keep permanent hosting separate.

Design source: variant A and its repository view in `site/prototype/README.md` and `site/prototype/prototype.js` on local branch `prototype/project-welcome` at `53561214`. Implement afresh, without merging the prototype. At integration verify the released commands, links, feature and hosting claims and storage defaults on both surfaces. Regenerate desktop and phone pictures in both themes after M6-04.

**Depends on:** M6-04, because the pictures come from the finished screens

**Done when**

- [ ] `site/` has the files, the words, the pictures and the headers of release 9, and the look of ui 9. No framework, no build step, no request to
      another host.
- [ ] `just site` makes the pictures, photographs `/` and `/nothing` in both sizes and themes into `target/shots/site/`, and runs the scan. It fails
      on a request to another host and on a dead link inside the page.
- [ ] The visual designer read those pictures. No blocker and no major is open.
- [ ] README.md is that of release 10, at most two screens, with its pictures. Someone who follows it from an empty machine has a running
      moot.
- [ ] Every sentence of both was checked against the product. No Homebrew command in either, as long as the tap is private.
- [ ] The site is ready and not yet public: M6-06 deploys it. The newest release is still 0.9.0, and it has no `moot backup`.

**Test**

- `e2e/shots/site.spec.ts`, through `just site`. The site has no rows in the catalogue.

## M6-07 The deploy page

**Goal.** Somebody who wants moot finds the shortest way for what they have, and is there without asking us.

**Depends on:** M6-03, M6-05

"hosting 6" means section 6 of [hosting.md](../../docs/design/hosting.md).

**Done when**

- [ ] `site/public/deploy.html` is that of hosting 6: the sections, the same five parts for each place, and the rules. The front page and the
      README link to it.
- [ ] Each place on it was done by following the page and nothing else, up to a message that a second person got live: compose, the program
      with systemd, Tailscale, the tunnel, the chart. The page has the day. The native Cloudflare deploy is not on the page until it ships.
- [ ] Somebody new to moot, given only the page and "a Linux server and a name", has a workspace within 10 minutes. Where they stopped
      to think, the page is changed.
- [ ] `just site` photographs `/deploy` in both sizes and themes, scans it, and finds a command that differs from its file, a dead link and a
      request to another host.
- [ ] The visual designer read the pictures. No blocker and no major is open.

**Test**

- `e2e/shots/site.spec.ts`, through `just site`.
- By hand: the places above. The results go into the story's commit.

## M6-08 The docs and the API on the site

**Goal.** Somebody who wants to build something with moot reads how on moot.helico.app, and nothing there is untrue for the newest release.

**Depends on:** M5-22, M6-05, M6-07

**Done when**

- [ ] release 6, 9 and 10 and ui 9 have it before the code, in the first commit.
- [ ] `scripts/docs.mjs` makes `/api`, a page for each operation, `/api/events`, `/api/errors` and `/api/types` from the document and the examples into `site/public/`. They are not in git. `just ci` runs it, and it fails on a link that leads nowhere. Front page, `/deploy`, "Docs" and "API" link to each other.
- [ ] `/api/message.send` works as an address on Cloudflare, with the dot. This is tried first. If it does not, each page gets a folder of its own.
- [ ] `/docs` has the six pages: start here, sign in, follow what happens, make a bot, webhooks, files.
- [ ] Every command and program on them runs in `just e2e`, against the real program.
- [ ] Each page is there as Markdown too, and `/llms.txt` lists them all. They are enough: an agent that gets only that address sends a message to a demo server, and makes a bot that answers in a channel.
- [ ] Everything but the search works without JavaScript. The search finds an operation by its name, by a word of its text and by a field.
- [ ] A page says of which version it is, and "Since" at what came after 1.0.0.
- [ ] The release script makes the pages from the tag and deploys the site at every release.
- [ ] Settings, Access tokens links to `/api`.
- [ ] The visual designer read the pictures. No blocker and no major is open.

**Test**

- `e2e/docs.spec.ts`: the blocks of the six pages, in order. Seen to fail with a wrong command, a wrong `out`, a name that is not in the table and a block of another kind.
- `e2e/shots/site.spec.ts`, through `just site`: `/docs`, `/docs/webhooks`, `/api`, `/api/message.send`, `/api/workspace.delete` and `/api/events` in both sizes and themes; no dead link on any page; no request to another host; the page of `message.send` with JavaScript off.
- `scripts/docs.mjs`, a unit test of "Since" with two documents.
- Screens: `settings/tokens` again
- By hand, before the release: an agent in an empty folder, with nothing but the address of `/llms.txt`, that of a demo server and a token. It sends a message, and then makes the bot of "Make a bot", which answers somebody else. What it asked, tried and got wrong stands in the story, and what the pages lacked is added.
- By hand: after the deploy, `curl` of `/api/message.send`, its `.md` and `/llms.txt`.

## M6-06 Release 1.0.0

**Goal.** moot 1.0.0 is out, runs on the owner's Mac, and is ready for others.

**Depends on:** M6-01 to M6-05, M6-07, M6-08

**Done when**

- [ ] The gates `ci`, `e2e`, `design` and `security` of M6 are `pass`. The security review covers the whole tree, not only this milestone.
- [ ] CHANGELOG has the lines of 1.0.0.
- [ ] The owner is signed in to Cloudflare (`npx wrangler@4 login`) before the script runs: its step 13 deploys the site for the first time.
- [ ] `just release 1.0.0` ends without an error (release 6): tag, GitHub release, image, formula, site. `https://moot.helico.app/` answers 200.
- [ ] On the owner's Mac: upgraded with Homebrew, `moot --version` prints `moot 1.0.0`, the service runs, `moot backup` makes a backup.
- [ ] Every place on the deploy page was done once more with 1.0.0, by following the page. What failed is off the page before anybody is told.
- [ ] The compose file with `MOOT_VERSION=1.0.0` pulls the public image on a machine that is not signed in anywhere. There the Docker backup of
      release 8 runs once more, now with the released image.
- [ ] `work/progress.json` has M6 as `released`, `v1.0.0`, in Homebrew, and the phase is `done`.

**Test**

- The smoke check of release 6, step 12.
