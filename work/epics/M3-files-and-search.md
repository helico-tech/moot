# M3 Files and search (0.5.0)

**Goal.** Share a picture or a document as easily as a sentence, and find again what was said. Neither ever shows anything to someone
who may not read it.

**At the end a person can** pick, paste or drop files into a message, look at pictures in place, download the rest, delete a file, and search
every channel they can read by word, channel, person and date.

"contract 7" means section 7 of [contract.md](../../docs/design/contract.md); the same for
[testing](../../docs/design/testing.md), [ui](../../docs/design/ui.md) and [release](../../docs/design/release.md).
Every story also meets "Done means" in [AGENTS.md](../../AGENTS.md).

| Story | | Screens change |
|---|---|---|
| M3-01 | Files on the server | |
| M3-02 | Add files to a message | yes |
| M3-03 | Files in a conversation | yes |
| M3-04 | Search | yes |
| M3-06 | One button on Railway and Render | |
| M3-07 | A program to download | |
| M3-05 | Release 0.5.0 | |

M3-06 and M3-07 came later ([ADR 0005](../../docs/adr/0005-hosts.md)) and are built before M3-05, which keeps its number. They need
nothing of M3-01 to M3-04 and go beside them.

## M3-01 Files on the server

**Goal.** Bytes go in and come out safely: never as a page of moot, never to someone who may not read the message, never half.

**Depends on:** M2.5-08

**Done when**

- [ ] The story starts with `node scripts/progress.mjs milestone M3 doing`.
- [ ] `workspace/0002_files.sql` is that of contract 2, whole: `files`, `users.avatar_file_id`, and `messages_fts` with its
      triggers and the rebuild. Only
      M3-04 uses the last.
- [ ] `POST /<workspace>/api/v1/files` follows contract 7 ("Upload"): streamed to `files/tmp` in the workspace's folder, hashed on
      the way, synced, moved, then the row. The limit is
      `MOOT_MAX_UPLOAD`. The size of a picture is what the browser sent; the server decodes none.
- [ ] The server decides the type from the first bytes. Names are cleaned and are never a path.
- [ ] `GET /<workspace>/files/{id}/{name}` has every header of contract 7, answers a `Range` and `If-None-Match`, and is checked
      like `file.show`. It asks for no
      `Origin`.
- [ ] `message.send` takes `files`: up to 10 loose uploads of the sender, then the text may be empty. `Message.files` is filled.
- [ ] `message.delete` removes the rows of its files, and after the commit the bytes that no row names.
- [ ] The hourly clean-up also removes loose uploads after 24 hours, and bytes that no row names after an hour.
- [ ] The rate limit for uploads is in place.

**Test**

- Operations: `file.show`
- `files.rs`: every row of testing 9.3 that needs no `file.delete`; every string of testing 9.2 as a file name; the clean-up, with the clock
  moved.
- `events.rs`: the upload half of `disk_full`.
- `access.rs`: the file route, as testing 9.1 says. `workspaces.rs`: a file's address with the other workspace in it.

## M3-02 Add files to a message

**Goal.** A file is in the message box as soon as it is picked, and nothing typed is lost when an upload fails.

**Depends on:** M3-01

**Done when**

- [ ] The button, pasting, and dropping anywhere on the conversation all work, up to 10 files (ui 5.4, "Files"), in threads and direct
      messages too.
- [ ] Each file uploads at once and shows as a tile with its progress. The browser measures a picture and sends its width and height.
- [ ] A failed upload says so and has "Try again". A file over the limit is never uploaded; the text names the file and the limit.
- [ ] Sending during an upload waits for it: the box is read-only until then, and Esc takes it back.

**Test**

- End to end: E3-01, E3-02, E3-03
- Screens: `composer/files`, `composer/drop`

## M3-03 Files in a conversation

**Goal.** Pictures show in place without moving a line. Everything else is one press away, and what should not run does not.

**Depends on:** M3-02

**Done when**

- [ ] Pictures, video, sound, PDF and other files look as in ui 6 ("Files"). The room for a picture is there before it loads.
- [ ] The viewer is that of ui 5.9: arrows between the message's pictures, Download, Esc.
- [ ] `file.delete` does what contract 4 says: `message.updated`, or `message.deleted` when nothing is left of the message. It rewrites the
      earlier events. The file's ⋯ has Download and "Delete file", which asks.
- [ ] A file whose address no longer works shows "Can't show this file".
- [ ] The demo has the pictures of `#workshop` and the files of the direct messages, under 500 KB in all.

**Test**

- Operations: `file.delete`
- `files.rs`: the same bytes from two people, and one deletes theirs.
- `e2e/crosssite.spec.ts` gets the picture of a private file.
- End to end: E3-04, E3-05, E3-08
- Screens: `conversation/pictures`, `conversation/viewer`, `conversation/files-failed`, `direct/files`

## M3-04 Search

**Goal.** Find a message by a word you remember, and land on it in its conversation.

**Depends on:** M3-03

**Done when**

- [ ] `search.messages` follows contract 6 ("Search queries"): words, phrases, newest first, only what the caller can read. Nothing a person types is
      FTS5 syntax. Its rate limit is in place.
- [ ] Results order and page by `messages_fts.rowid`, not by `m.id`: see rust-stack, "The database".
- [ ] `/search` is that of ui 5.11 with the filters In, From and When. The words found are marked. Mod+F opens it.
- [ ] The palette's last row is "Search messages for “…”".
- [ ] A result opens its message in the middle of the conversation, or in its thread. Going back returns to the same results and the same place.
- [ ] The demo has the word "frame" as testing 5 says.
- [ ] `just speed` has the rows for `search.messages`.
- [ ] Every row up to M3 is in `screens.ts`, and `MILESTONE` is `M3`.

**Test**

- Operations: `search.messages`
- Rust: quotes, `NEAR(`, `*`, accents, archived channels, deleted messages, a private channel; every string of testing 9.2 as a search; the
  index agrees with the table after edits and deletes.
- End to end: E3-06, E3-07, E3-09
- Screens: `search/empty`, `search/results`, `search/filtered`, `search/filter-open`, `search/none`, `search/loading`, `search/failed`

## M3-06 One button on Railway and Render

**Goal.** Somebody without a server has moot at an address with HTTPS in a few minutes.

**Depends on:** M2.5-08. The owner lends an account at both. Render asks for a card.

"hosting 3" means section 3 of [hosting.md](../../docs/design/hosting.md).

**Done when**

- [ ] `MOOT_CLIENT_IP_HEADER` does what hosting 3 says. It is in contract 6, in the settings of architecture.md and in
      `moot serve --help`. A name that cannot be a header stops the start.
- [ ] A data folder that moot cannot write stops the start with the line of hosting 3.
- [ ] `render.yaml` and `deploy/railway/README.md` are there. Until 0.5.0 is out both hosts build the Dockerfile from `main` for the
      trial; what is committed names the released image.
- [ ] On both hosts: the setup link in the log is right and works, a passkey, a second person, a stream for an hour, a file of 50 MB when
      M3-01 is there, a redeploy with the data kept, and the limits count per visitor also when a visitor sends the header themselves.
- [ ] What hosting 3 left open is answered there: Render's header, and whom its disk belongs to.
- [ ] The trials are removed from both accounts.

**Test**

- Rust: the header set and one, none, two and a wrong one in the request; set and an `X-Forwarded-For` beside it; not set, as before.
- `cli.rs`: a folder that cannot be written.
- By hand: the list above. The results go into the story's commit.

## M3-07 A program to download

**Goal.** A server without Docker needs one file.

**Depends on:** M2.5-08

"hosting 4" means section 4 of [hosting.md](../../docs/design/hosting.md).

**Done when**

- [ ] `release.yml` makes the three archives and `SHA256SUMS` of hosting 4 from the tag, and the GitHub release has them. Without all four
      there is no release. `ci.yml` builds the Linux one on a change of `Cargo.lock` or of the workflow.
- [ ] The Linux programs run on the oldest Debian and Ubuntu that still get updates, and on Alpine.
- [ ] `deploy/systemd/moot.service` starts moot as its own user, keeps its data in `/var/lib/moot`, starts it again after a crash, and stops
      it with nothing lost.
- [ ] README ("Run it for your team") has the four commands: download, check, unpack, start.

**Test**

- `release.yml` starts each program where it was built: `--version`, then `serve --demo` and `/healthz`.
- By hand, on a Linux server: the unit, a restart of the machine, `kill -9`.

## M3-05 Release 0.5.0

**Goal.** Version 0.5.0 is out and runs on the owner's Mac.

**Depends on:** M3-01 to M3-04, M3-06, M3-07

**Done when**

- [ ] The gates `ci`, `e2e`, `design` and `security` of M3 are `pass`, and `work/design-review/M3.md` is written.
- [ ] README and CHANGELOG say what works now.
- [ ] `just release 0.5.0` ends without an error (release 6): tag, GitHub release with the programs, image, formula.
- [ ] After it: the owner publishes the Railway template, both buttons are pressed once with the released image, and only then README
      has them.
- [ ] On the owner's Mac: upgraded with Homebrew, `moot --version` prints `moot 0.5.0`, the service runs, and search finds a
      message written with 0.4.0.
- [ ] `work/progress.json` has M3 as `released`, `v0.5.0`, in Homebrew.

**Test**

- The smoke check of release 6, step 12.
