# M6 Release (1.0.0)

**Goal.** Someone who has never spoken to us finds moot, runs it for their team, and trusts it with their messages. No new operation and no new
screen.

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
| M6-06 | Release 1.0.0 | |

M6-07 came later and is built before M6-06, which keeps its number.

## M6-01 Backup and restore

**Goal.** One command makes a whole copy of every workspace while people chat. Put back, it is the same server.

**Depends on:** M5.5-07

**Done when**

- [ ] The story starts with `node scripts/progress.mjs milestone M6 doing`.
- [ ] `moot backup <folder>` does the five steps of release 8 ("Backup"), beside a running server: each workspace, then
      `server.db`, which is always the last copy. It prints the folder, a line per workspace with the number of messages and
      files, and the size.
- [ ] It refuses a folder that exists. A folder without `.part` is always a whole backup.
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

- [ ] `deploy/compose/docker-compose.yml` is that of release 7. `ci.yml` checks it: the last line of the job `docker`.
- [ ] On a machine with a public name, the comment at the top of the file is all it takes to get a certificate, the setup link and a working chat.
      The owner lends the name.
- [ ] The image is built from `main` on that machine, because the newest released one, 0.8.0, has no `moot backup`:
      `docker build -f deploy/docker/Dockerfile -t ghcr.io/helico-tech/moot:next .`, and `.env` has `MOOT_VERSION=next`. On a Mac, where a
      command names the `moot` of Homebrew, `target/release/moot` from `main` takes its place.
- [ ] Every other command of release 8 was run as written, or put right: the nightly backup with cron and with Docker, both restores, going
      back to an older version, `tailscale serve`, the Cloudflare Tunnel. Only `docker compose pull` waits for M6-06: `next` is in no registry.
- [ ] Behind Caddy these work: sign in with a passkey, the `__Host-` cookie, the stream for an hour, an upload of 50 MB, a push,
      and the rate limit per
      visitor.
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
- [ ] The site is ready and not yet public: M6-06 deploys it. The newest release is still 0.8.0, and it has no `moot backup`.

**Test**

- `e2e/shots/site.spec.ts`, through `just site`. The site has no rows in the catalogue.

## M6-07 The deploy page

**Goal.** Somebody who wants moot finds the shortest way for what they have, and is there without asking us.

**Depends on:** M6-03, M6-05

"hosting 6" means section 6 of [hosting.md](../../docs/design/hosting.md).

**Done when**

- [ ] `site/public/deploy.html` is that of hosting 6: the sections, the same five parts for each place, and the rules. The front page and the
      README link to it.
- [ ] Each place on it was done by following the page and nothing else, up to a message that a second person got live: Cloudflare,
      compose, the program with systemd, Tailscale, the tunnel, the chart. The page has the day.
- [ ] Somebody new to moot, given only the page and a Cloudflare account, has a workspace within 10 minutes. The same for "a Linux server and a
      name". Where they stopped to think, the page is changed.
- [ ] `just site` photographs `/deploy` in both sizes and themes, scans it, and finds a command that differs from its file, a dead link and a
      request to another host.
- [ ] The visual designer read the pictures. No blocker and no major is open.

**Test**

- `e2e/shots/site.spec.ts`, through `just site`.
- By hand: the places above. The results go into the story's commit.

## M6-06 Release 1.0.0

**Goal.** moot 1.0.0 is out, runs on the owner's Mac, and is ready for others.

**Depends on:** M6-01 to M6-05, M6-07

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
