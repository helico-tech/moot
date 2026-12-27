# M3 Files and search (0.5.0)

**Goal.** Share a picture or a document as easily as a sentence, and find again what was said. Neither ever shows anything to someone
who may not read it.

**At the end a person can** pick, paste or drop files into a message, look at pictures in place, download the rest, delete a file, and search
every channel they can read by word, channel, person and date. And they can keep a moot in a project folder, started and stopped from there.

"contract 7" means section 7 of [contract.md](../../docs/design/contract.md); the same for
[testing](../../docs/design/testing.md), [ui](../../docs/design/ui.md) and [release](../../docs/design/release.md).
Every story also meets "Done means" in [AGENTS.md](../../AGENTS.md).

| Story | | Screens change |
|---|---|---|
| M3-01 | Files on the server | |
| M3-02 | Add files to a message | yes |
| M3-03 | Files in a conversation | yes |
| M3-04 | Search | yes |
| M3-06 | A program to download | |
| M3-07 | moot in a project folder | |
| M3-05 | Release 0.5.0 | |

M3-06 ([ADR 0005](../../docs/adr/0005-hosts.md)) and M3-07 came later and are built before M3-05, which keeps its number. They need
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
- Screens: `conversation/pictures`, `conversation/viewer`, `conversation/viewer-one`, `conversation/viewer-delete`,
  `conversation/files-failed`, `direct/files`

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

## M3-06 A program to download

**Goal.** A server without Docker needs one file.

**Depends on:** M2.5-08

"hosting 3" means section 3 of [hosting.md](../../docs/design/hosting.md).

**Done when**

- [ ] `release.yml` makes the three archives and `SHA256SUMS` of hosting 3 from the tag, and the GitHub release has them. Without all four
      there is no release. `ci.yml` builds the Linux one on a change of `Cargo.lock` or of the workflow.
- [ ] The Linux programs run on the oldest Debian and Ubuntu that still get updates, and on Alpine.
- [ ] `deploy/systemd/moot.service` starts moot as its own user, keeps its data in `/var/lib/moot`, starts it again after a crash, and stops
      it with nothing lost.
- [ ] A data folder that moot cannot write stops the start with the line of hosting 3.
- [ ] README ("Run it for your team") has the four commands: download, check, unpack, start.

**Test**

- `release.yml` starts each program where it was built: `--version`, then `serve --demo` and `/healthz`.
- `cli.rs`: a folder that cannot be written.
- By hand, on a Linux server: the unit, a restart of the machine, `kill -9`.

## M3-07 moot in a project folder

**Goal.** Someone at a terminal has a moot for one project with two commands, beside every other moot on that computer.

**Depends on:** M2.5-08

Added on 27 December 2026. Homebrew, Docker and `moot serve` stay as they are. "In a project folder" is the part of contract 1 with that
name.

**Done when**

- [ ] `moot init` makes `.moot` as "In a project folder" shows it: modes, `.gitignore`, `settings` with a free port, and the note about
      synced folders and `.dockerignore`. A second time it changes nothing. No other command makes a `.moot`. A port is free when nobody
      answers on 127.0.0.1 and on [::1]; `start` looks in the same way.
- [ ] `moot start` comes back when the server listens, and prints the address and, before setup, a setup link that works. The server
      goes on when the terminal closes. A start that fails prints why and exits 1; a second start says that it runs.
- [ ] `moot stop` stops the server of this folder, also one that `moot serve` started in a terminal, and comes back when the lock is
      free. It sends no signal, and no file has the number of a process that moot would use. It never stops a server that was
      started after it. A server whose project was removed ends by itself, also when a new one is there at once.
- [ ] `moot status` has the texts and exit codes of the table there. `moot logs -f` follows, over a restart too, and Ctrl+C ends only
      the following. `moot.log` moves to `moot.log.1` at a start when it is over 1 MB. After an upgrade, while the server runs the old
      program, `status`, `start` and the two link commands say to stop and start.
- [ ] In the folder and below it every command goes to this moot, in the order of "Which server a command means". Which workspace has still to
      be said: without a login only `moot server info` works, and the login comes with M5-04, which also takes the only workspace by itself.
- [ ] A command goes to the address in `moot.lock` and never to that of `settings`. It sends nothing when no server holds the lock, or
      when there is no address in it yet. `serve` tries for a second to get the lock.
- [ ] A `.moot` that others can look into, that is of another user or has symbolic links is refused, each with its text of "What moot trusts",
      and so are each address but loopback and `settings` without an address.
- [ ] Two moots on `localhost` do not sign each other out: the cookie on plain HTTP has the port in its name (contract 6, "Lifetimes and
      secrets"), also in the OpenAPI document. A new passkey at `localhost` has the port in its name ("Passkeys").
- [ ] No `unsafe` and no new library: `process_group(0)`, `File::try_lock_shared` and a pipe are in std.
- [ ] Without a `.moot` every command does what it did in 0.4.0. The tests from before pass; what changes in them is the cookie's name and the
      working folder, which is now the temporary one.
- [ ] README has "In a project folder" (release 10), with its three warnings: `git clean -dfx`; not in a synced folder or on a network share;
      `.dockerignore`, and leave it out of copies. CHANGELOG says it, that commands which need a login come with 0.7.0, and that whoever
      uses moot at `localhost` signs in once more after the upgrade.

**Test**

- `cli.rs`: `project_folder`, `a_strange_project_folder`, `another_version`. `every_operation_has_a_cli_command` knows the five new commands.
- A unit test of the settings: every line that is refused, with its number.
- `auth.rs`: the row of testing 9.5 about two ports.
- By hand, on a Mac and on Linux: start it, close the terminal window, on Linux end the ssh session too; open it, sign in, and be signed in to the
  moot of Homebrew as well. Restart the machine, then `moot status` and `moot start`.

## M3-05 Release 0.5.0

**Goal.** Version 0.5.0 is out and runs on the owner's Mac.

**Depends on:** M3-01 to M3-04, M3-06, M3-07

**Done when**

- [ ] The gates `ci`, `e2e`, `design` and `security` of M3 are `pass`, and `work/design-review/M3.md` is written.
- [ ] README and CHANGELOG say what works now.
- [ ] `just release 0.5.0` ends without an error (release 6): tag, GitHub release with the programs, image, formula.
- [ ] On the owner's Mac: upgraded with Homebrew, `moot --version` prints `moot 0.5.0`, the service runs, and search finds a
      message written with 0.4.0.
- [ ] There too, in a project folder: `moot init`, `moot start`, a message in the browser, `moot stop`, while the service of Homebrew goes on.
- [ ] `work/progress.json` has M3 as `released`, `v0.5.0`, in Homebrew.

**Test**

- The smoke check of release 6, step 12.
