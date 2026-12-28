# The log

What moot writes about itself, and what to do about each line. Why it is so: [ADR 0009](../adr/0009-log.md), and [the plan](../../work/logging.md) with
what was tried, what it costs and what is not followed. The sections have the numbers that they have there, so 7, 9, 10 and 12 are missing.

The table, both forms, `log`, `log_format`, `log_slow`, the number of a request and the rules against a flood are built. What comes with a later story says so.

## 1. The log

### A line

For a person (`text`, the default):

```
2026-12-27 16:25:13.340Z WARN  server.unclean_stop The last run did not end well: a crash, a kill, or the power. started="2026-12-26 08:01:00.000Z"
2026-12-27 16:25:13.340Z INFO  server.starting  moot starts. version=0.8.0 process=4711 place="settings in ~/.config/moot/config.toml, data in ~/moot"
2026-12-27 16:25:13.340Z INFO  server.ready     moot is ready. version=0.8.0 address=127.0.0.1:8484 workspaces=2 ms=412.0
2026-12-27 16:25:13.340Z ERROR http.failed      Failed. This is a bug. ms=3.1 db_ms=2.4 waited_ms=0.1 cause="JSON, line 1, column 15" op=message.list workspace=1 via=mcp user=4 request=a9m5mjpd
2026-12-27 16:25:13.340Z WARN  http.unavailable Could not be done now. ms=212.0 db_ms=1.9 waited_ms=0.1 cause="No space left on device (os error 28)" op=file.upload workspace=1 via=web user=4 request=pz2s8ed8
2026-12-27 16:25:13.340Z WARN  http.slow        Answered, but slowly. ms=1840.2 db_ms=212.0 waited_ms=1620.7 held_by=client.boot op=message.search workspace=1 via=cli user=4 request=hsfq93gw
2026-12-27 16:25:13.340Z WARN  auth.wrong_site  Refused as from another site. Often a proxy that changes Host. host=10.0.0.5:8484 origin=chat.example.com
2026-12-27 16:25:13.340Z WARN  push.failed      A push did not go out. workspace=1 service=fcm.googleapis.com reason=timeout
2026-12-27 16:25:13.340Z WARN  hook.failed      A webhook did not arrive. moot goes on trying. workspace=2 webhook=3 seq=812 reason=status status=502 tries=1 again_seconds=5
2026-12-27 16:25:13.340Z WARN  app.failed       The web app broke in a browser. kind=crash page=/c/:channel error=TypeError at=Message-Bx3k.js:1:20418 version=this
2026-12-27 16:25:13.340Z INFO  action.done      Done. op=account.set_admin by=4 token=12 on=account id=9
```

The same again is one line that counts:

```
2026-12-27 16:23:16.312Z WARN  http.slow        Answered, but slowly. ms=1840.0 db_ms=212.0 waited_ms=1620.0 op=message.search workspace=2 count=39 since="2026-12-27 16:23:15.903Z"
```

For a machine (`json`), one flat object on a line:

```json
{"time":"2026-12-27T16:25:13.343Z","level":"error","event":"http.failed","message":"Failed. This is a bug.","ms":3.1,"db_ms":2.4,"waited_ms":0.1,"cause":"JSON, line 1, column 15","op":"message.list","workspace":1,"via":"mcp","user":4,"request":"08r5x2nk"}
{"time":"2026-12-27T16:25:13.344Z","level":"warn","event":"http.slow","message":"Answered, but slowly.","ms":1840.2,"db_ms":212.0,"waited_ms":1620.7,"held_by":"client.boot","op":"message.search","workspace":1,"via":"cli","user":4,"request":"8kng2t0x"}
{"time":"2026-12-27T16:25:13.344Z","level":"info","event":"action.done","message":"Done.","op":"account.set_admin","by":4,"token":12,"on":"account","id":9}
```

- `message` is a fixed sentence, always the same for one event. So it can be searched for, and nothing private is in it.
- Colour only on a terminal, and not with `NO_COLOR`.
- In the journal of systemd each line starts with `<3>` to `<7>`, JSON too: then `journalctl -p warning` works, and systemd takes the sign off. The text line has no time there, because the journal has one.
  moot compares the two numbers in `$JOURNAL_STREAM` with those of its own stderr. That the variable is there says nothing: a program inherits it ([manual](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#%24JOURNAL_STREAM)).
- **Only the signs of ASCII that one can see**, and spaces. All else is written as `\u009b`, in both forms. So nobody can begin a line of their own, colour a terminal or turn the direction of the text.

### Levels

| Level | When | How many |
|---|---|---|
| `error` | something is broken or lost, and a person has to act | none on a good day |
| `warn` | it went wrong once, or will if this goes on | a few a week |
| `info`, the default | what a host wants to find later: start, stop, upgrade, sign-in, what an admin did to the server, and one line an hour with numbers | 21 in a simulated day: 13 active hours, three sign-ins, one admin action and four lines for starting and stopping |
| `debug` | each request, push, webhook and stream | many |

Who reads only `warn` and `error` misses nothing that they have to act on. There is no `trace`: libraries write whole messages there.

**Parts** are the word before the dot: `server`, `http`, `auth`, `db`, `files`, `stream`, `push`, `hook`, `app`, `action`. Each can have a level of its own, and one reads its name in the line.

`info,http=debug` is the access log. It is not a setting of its own, and it does not say who asked ([6](#6-privacy)).

**Writing them:** `info,push=debug`. The word alone is for all parts that are not named, wherever it stands.

### The table

In `moot-server/src/log/table.rs`, in the way of `operations!`:

```rust
events! {
    push {
        /// A push did not go out.
        failed: Warn per workspace service reason { workspace: i64, service: Option<&'static str>, reason: &'static str, status: Option<i64>, cause: Option<Cause> }
        /// Pushes go out again.
        works_again: Info { service: &'static str, failed: i64 }
    }
}

event::push::failed { workspace, service, reason: "status", status: Some(403), cause: None }.log();
```

- A field is a number, a word that stands in the code (`&'static str`), an IP address, or one of four small types. A `String` does not compile, and the inside of the four is private to `log/values.rs`. An `Option` that is `None` is left out.
  - `Cause`: why it failed, in words that cannot be of a person. **It is never the text of an error, but words that we choose.** A list of what to cut out would forget something.
    - SQLite: the fixed name of the code (`sqlite3_errstr`), and for a broken statement `no such column`, `no such table` or `syntax error`. Never what rusqlite prints: that has the whole statement in it (rusqlite 0.44, `error.rs:351`). For a value that does not fit: the number of the column and its type.
    - JSON: line and column only. A file: what the system says to its number. An HTTP client: `timeout`, `connect`, `tls` or the status, never the URL.
    - `store::Error::Other` holds a `Cause`. The sentences for whoever starts moot, which have folders in them, are `store::Error::Start`, and no line has one.
  - `Host`: the letters of a host name out of a header, at most 100.
  - `Who`: a user, an account, a token, a webhook **or** an IP address. So a line cannot say where a known person is.
  - `Own`: moot's own address, folder, time, the name of a setting, a place in the code, or a fixed sentence with those in it. A folder below the home folder begins with `~`, because the home folder is the name of a person. A place in the code has no folder of the machine that built it: `hyper-1.8.1/src/lib.rs:7`.
- One failure is one line, written where it is answered. The places in between give their cause upwards, and log nothing.
- A panic is a line with its place. Its text only when it stands in the code as it is: a text that was put together can have a piece of a message in it.
- Libraries speak through `tracing`. A small ear hears their `warn` and `error`, and logs crate and line as `server.library`, never their words. A few libraries (`tungstenite`, `rustls-platform-verifier`) speak through `log` instead. That is left out on purpose: the only bridge takes their words along.
- `log::tell()` is for the commands that speak to a person at a terminal. It is no line of the log.
- A field has at most 2,000 letters.
- [Section 11](#11-the-events) has each event and what to do about it. A test holds it against the table.

**Common fields** (the full list for each event is in [section 11](#11-the-events)): `time level event message` · `request op via workspace user account token` · `code field status step reason cause` · `ms db_ms waited_ms held_by` · `count others since seq` · `service webhook way file` · `bytes free open most` · `ip host origin` · `version address`. Times end in `_ms` or `_seconds`. A channel is not among them.
Ids and never names: a name can change, and is of a person. In a workspace `user` and `token` are its own; without `workspace` a `token` is one of the server.
`op` is the operation; for what is no operation it is the pattern of the route, `/{workspace}/hooks/{token}`, never the path.
`via` is `web`, `cli`, `mcp`, `hook` or `api`.

### The same again, and a flood

`per workspace service reason` holds back the same again. The first line comes at once, then one with `count` after a minute, after ten, and each hour. The rules:

1. **A counted line** has the time at which it was written, `since` when it counts, and the numbers of the last one. It has no `request`, `user` or `via`: it is of many. The line of the others has nothing but `others` and `since`.
2. **What says where it happened is in the key, or it is not in the counted line.** So a slow workspace does not hide behind another one.
3. **A key never has a text from outside in it.** `auth.wrong_site` and `auth.wrong_address` have one key each, and the last host as an example.
4. **Each event may write 60 lines a minute**, whatever its key is, also one without `per`. What is more is one line with `others=99940`. A line that counts is one of the 60 too, and waits when there is no room. This holds from `info` up. At `debug` the host asked for each.
   **`action.done` is not held back** (`all true` in the table). Else whoever has a key that may manage something could do 60 harmless things, and what is done next, by them or by others, would be a number without a name. Nobody can cause one without a key, and what may be done with a key has limits of its own.
5. **moot holds 1,000 keys at most.** What does not fit counts as `others`.
6. `http.failed` is not held back below those 60, because somebody may quote its number.
7. It is held back before the queue and not behind it. The thread that writes looks for what is due by the clock, not with each line. When something is held back that had no line, it hears of that, so the count is told in time on a quiet server too.
8. The queue has 8,192 places. The last thousand are never for `debug`, so an error always gets in. What does not fit is lost, and the thread itself writes how many (`server.lines_lost`), past the queue.

A test sends 100,000 lines with a new host and a new address each, and 50 real failures between them: all 50 are there, the log is under 100 KB, and memory grows by less than 2 MB.

**Wrong keys.** A wrong token, a session that ended, a link that does not work, a wrong address of a webhook and a wrong site each take one from a bucket that their address has for that kind (as large as `Others`: 300, one back each 50 ms). When that is empty the answer is 429.
It is asked **after** the look-up and only for a key that is wrong. Else one script with an old token would shut out a whole office behind one address. For the same reason the bucket is not the one of who has no key: the page for signing in needs that. And each kind has its own: a browser whose session has ended has to hear 401 to get to that page.
20 wrong ones from one address in ten minutes are `auth.guessing`, `warn`, once and then with a count. Mostly it is a script with an old key. A secret has 32 random bytes, so nobody guesses one.
A wrong site has no key, so it takes from that bucket and is not counted as guessing. The address for the bytes of one file has a key of its own that ends by itself: a wrong one is refused, and no more.

### The number of a request

1. **The server makes it**, for each request and each call of an MCP tool: 8 letters and digits without i, l, o and u, so one can read it out. It is random and says nothing. One that a client sends does not count: it could be a text.
2. It is in every line that the request leads to, also from the thread that writes the database, and from what goes on after the answer, such as its pushes. Those lines have the number and nothing else of the request.
   **But not in a line with an IP address.** Else the number would lead from the address to the person in another line.
3. **It goes back**: header `x-request-id` on each answer, and `request` in the error: `{ "error": { "code": "internal", "message": "…", "request": "7k2m9xqd" } }`.
4. Who sees it:

| Where | How |
|---|---|
| Web app | small under the sentence, "Number 7k2m9xqd", and a press copies it. Only for `internal` and `unavailable`, and not for a full disk: that sentence says why already |
| CLI | on stderr, "Something went wrong on the server. Number 7k2m9xqd". With `--json` the field `request`, for every error |
| MCP | `request` in the error of the tool |
| A tool that posts to `/hooks/…` | the same header and field |
| The host | the number in the search field of the page "How it is", `moot server list-problems --request 7k2m9xqd`, or the log ([where](#moot-logs)) |

**Which numbers can be found.** Of a failure that is a bug: all, up to 60 a minute, and the last 20 of each kind after that. Of `unavailable`: the first in the log, and the last 20 of each kind in "How it is". Of a refusal and of what went well: only while `http=debug` is on.

A request that wrote something also has `seq`, the number of its last event, in its line at `debug`. The lines for a push and a webhook delivery carry `seq` too, and the one who gets the webhook has it already. That is the thread from "sent" to "arrived".

When no answer came back there is no number, and the app does not make one up.

**One line for one request**, when it ends: `http.failed` or `http.unavailable` when something went wrong, else `http.slow` when it was slow, else `http.refused` or `http.request`. `code` of `http.request` is `ok`, or `broke_off` when whoever asked did not wait for the answer. It is `internal` or `unavailable` when another line, such as `files.not_read`, has said why. The request of a stream ends when it begins, and that of a download when its first bytes go out.

## 2. The settings

Six rows of [the table of settings](settings.md#2-the-table). Each is an option of `serve`, a variable and a line in `config.toml`, in that order.

| Key | Values | Default |
|---|---|---|
| `log` | `error`, `warn`, `info`, `debug`, then `part=level`, with commas: `info,push=debug` | `info` |
| `log_format` | `text`, `json` | `text` |
| `log_file` | a path | none: stderr |
| `log_size` | what all files may have together, `5MB` to `100GB` | `50MB` |
| `log_slow` | `200ms`, `2s`, `off` | `1s` |
| `metrics` | an address, `127.0.0.1:9464` | none: off |

So `log_slow` is also `--log-slow` and `MOOT_LOG_SLOW`.

- The table reads them and checks sizes, times and levels. A wrong word ends `serve` with exit 2 and says what is allowed. Never silence: `"pish" is no part. There are server, http, …`.
- **`.moot/config.toml`** takes `log`, `log_format`, `log_size`, `log_slow`, and `metrics` with a loopback address. In a project the variables of the shell do not count. An option does.
  **Not `log_file`:** the file is `.moot/moot.log` unless you type `serve --log-file` yourself. A `.moot` that came with somebody else's project must not make moot write elsewhere.
- `RUST_LOG` is not read. It would reach the libraries.
- At the start there is a `server.setting` warning when something looks wrong, such as metrics on an address that the whole internet reaches, a variable that beats a line in the file, a secret that others can read, or a variable that is nearly a setting ([settings 3 and 5](settings.md#3-the-order)). Not for `0.0.0.0`: in a container that is the right one, and a warning that is always there teaches people not to read warnings.

**While it runs:** `moot server set-log push=debug --slow 200ms --for 30m`, an operation ([3](#3-how-the-server-is), M5.3-06). It goes back by itself. No restart, no signal, no port for admins. For good, one changes the setting and restarts.

### Where it goes, and how it stays small

Without a file every line goes to stderr. `serve --demo` always uses stderr, even when the real server has a file.

With a file, moot writes `moot.log`, and `moot.log.1` to `.4`: each a fifth of the size, mode 0600, in a folder that moot makes with 0700. The chat never waits for the log: a thread of its own writes.

- **A new file at a fifth of the size, and with each new month.** A file that nobody has written in for 60 days goes. **So no line is older than three months**, on a quiet server too. Without that 50 MB would be ten years on a small team, with everybody's sign-ins in it.
- **What is there at the start counts.** When a file is too large, moot keeps the newest whole lines that fit. A file that others could read gets 0600. Give the log a name of its own: moot refuses links and files that do not look like moot logs.
- **When the file cannot be written**, moot says so once on stderr, goes on there, and tries again each minute. It keeps the last 200 lines. When there is room again it writes `server.log_away since=…`, then those 200. Half a line is cut off, so no line is broken.
  With Homebrew stderr is a file on the same disk, so there the 200 lines are what is left of that evening.
- **When somebody removes the file**, the first thing people do on a full disk, moot sees within a minute that it is another file than its own, lets go of it, and makes a new one. The space comes back.

| Where moot runs | Output | What keeps it small |
|---|---|---|
| `moot serve` in a terminal | stderr | nothing to keep. With a file too, both |
| Homebrew | the formula sets `MOOT_LOG_FILE` to `var/log/moot/moot.log`, **a new name**. It beats `log_file` in `config.toml`, and the start says so. What launchd itself catches goes to `moot.out.log`: a few lines a start. Release 5 names that file for when moot does not start | moot. The old `var/log/moot.log` stays as it is; the CHANGELOG says to remove it, and one's own newsyslog rule with it |
| `.moot` | `.moot/moot.log` | moot. The rename at `moot start` goes |
| Docker | stderr | Docker does not by itself. Our compose file gets `max-size: 10m`, `max-file: 5`, and the page for hosts says it for `docker run` |
| systemd | stderr, to the journal | the journal. How long it keeps is the host's choice, here and in the next two: release 8 says so |
| Kubernetes | stderr. The chart sets `json` | the kubelet |
| Cloudflare | `console.log` of the same fields | Cloudflare. Only the level counts there |

**The setup link** makes whoever has it the first server admin. Under Docker, systemd, Kubernetes and Homebrew stdout is the log, so there that secret would lie in the log, and go to wherever logs are collected. **So `serve` prints it only at a terminal.** Else it writes `server.waits_for_setup`: "Nobody has set up this moot yet. moot setup-link makes the link."
`moot start` prints it too, because it makes the link itself. For the others it is one command: `docker exec moot moot setup-link`, `kubectl exec moot-0 -- moot setup-link`.
With `json`, no terminal and no project, `Listening on …` is not printed either, so that each line is JSON. Only a start that fails ends with a sentence for a person, after its line.

### `moot logs`

It reads the files of this project, the older ones too. Without a project it reads `log_file`, when `config.toml` names one. `--file <path>` reads any other, and `--file -` reads what another program pipes in.

```
moot logs 7k2m9xqd                       # each word must be in the line
moot logs push.failed workspace=1        # also when the file is JSON
moot logs --level warn --since 2h        # a counted line fits when its end or its since does
moot logs -f                             # follows, over a restart and over a turn of the file
moot logs -n 50                          # the last 50. 200 if not said
```

Lines that it cannot read, such as those of an older moot, are shown when no filter is given and passed over otherwise. Control characters and signs that turn the direction are shown as escapes, with `--file` too: the file may be somebody else's.

**Else there is a file only with Homebrew and `.moot`.** With Homebrew the path is in the formula, and a terminal does not see that. So this page, release 8 and `moot logs --help` have this table, and without a file `moot logs` prints the fitting line of it instead of an error:

| moot runs in | Find the number |
|---|---|
| a project | `moot logs 7k2m9xqd` |
| Homebrew | `moot logs --file "$(brew --prefix)/var/log/moot/moot.log" 7k2m9xqd` |
| systemd | `journalctl -u moot -o cat \| grep 7k2m9xqd` |
| Docker | `docker compose logs --no-log-prefix moot \| grep 7k2m9xqd` |
| Kubernetes | `kubectl logs moot-0 \| grep 7k2m9xqd`, and after a restart once more with `--previous`. It gives only the newest file, 10 MB at most: with `http=debug` that is soon gone |

`grep` is everywhere, and a number is on one line. Who has moot on that machine can pipe it into `moot logs --file - --level warn --since 2h`.

It is about a file on this machine, so it stays a command and no operation, as contract 1 has it.

## 3. How the server is

The admin page, `moot server check`, the offline `moot status` report and the optional metrics page use the same numbers.

### Five operations

In the form of [the table of operations](contract.md). None is for a member. Each is a command, a tool and a place in the web app. As every row they need an example that runs, and a `!` line for each error of their own, and the names of the fields in their answers follow [contract 1](contract.md#names).

```rust
/// Show how the server is
/// Version, since when, disk, databases, workspaces, people connected, pushes, webhooks, the login provider, and what is wrong now. It has ids and no names, so you can paste it into a bug report.
/// $ moot server check
server.check(): Query, ServerAdmin, manage, same, Nothing => ServerCheck;

/// List the last warnings and errors
/// Since moot started, the same again as one with a count. Give the number that somebody saw under an error to find what happened.
/// $ moot server list-problems --request 7k2m9xqd
server.list_problems(): Query, ServerAdmin, manage, same, ListProblems => List<Problem>;

/// Log more for a while
/// It goes back to the setting by itself, and it can only add. No level shows what people write.
/// $ moot server set-log push=debug --slow 200ms --for 30m
server.set_log(log): Edit, ServerAdmin, manage, another, SetLog => LogLevels, noted;

/// List what was done to the server
/// $ moot server list-actions
server.list_actions(): Query, ServerAdmin, manage, same, ListActions => Page<Action>;

/// List what admins did in this workspace
/// $ moot workspace list-actions --user tom
workspace.list_actions(): Query, Admin, manage, same, ListActions => Page<Action>;
```

**`server.set_log`** gives each part the louder one of the setting and the wish. So nobody, also not a stolen token, can make the log silent with it. `slow` works in the same way: the smaller one counts. `for` is 15 minutes if not said, at most a day. A second call starts the time again. A restart or `moot server set-log` without arguments ends it. With `http=debug` there is one line per request, including the operation and how long it took, but not who asked.
**It always works.** It leaves a line and an action, but on a full disk the action cannot be written, and just then one needs it. So here, and only here, the action is written when it can be, and the line says that it is missing.

**`server.list_problems`** has its own memory and does not depend on the level. One entry for the same event with the same key: first time, last time, count, the last line, and the last 20 numbers of requests. At most 50 entries for each event. So a full disk with a thousand failed writes is one entry, and it cannot push out the line that says why.

**`server.check`** answers from memory and a few numbers that a clock takes each minute:

| | |
|---|---|
| Disk | free, and **what takes the room**: for each workspace its database, its `-wal` and its files; `server.db`; the log; copies from upgrades (`.v<n>`), `before-0.4.0` and backups in the folder, with "can be removed" where that is so |
| Workspaces | by id: the slowest operation of the last hour with its time, and the longest wait for the database |
| Pushes, for each service | sent, failed, and not sent with the reason; the last that went well; how many browsers have them on |
| Webhooks | by id: sent, failed, waiting |
| Login provider | sign-ins begun, come back, done and failed; the last that went well |
| `settings` | the file that counts, and for each setting that is not the default its name and where it came from. No values: they have addresses, and people paste this into a bug report |
| `wrong` | fixed words with a sentence each on what to do |

`wrong` has: `disk_low`, `disk_full`, `not_writable` (a write failed for another reason), `no_https`, `push_fails`, `webhook_fails`, `webhook_busy`, `provider_fails`, `log_not_written`, `last_stop_unclean`.

**Without an account, or when signing in needs a disk that is full:** `moot status --data /data`. Each minute moot writes the text of `server.check` and the last 20 problems into `server.state` in the data folder, 0600. That file is made at the start with 16 KB and always overwritten in place, never made anew.
On a full APFS disk that went well 200 times of 200, where a new file got no room. The command also looks at the disk itself and says how old the answer is. So whoever comes in with `docker exec` or `kubectl exec` has it, also after a crash and also when they are nobody in moot, as with `moot sign-in-link`.
`moot status` is about the program on this machine, like `serve`; it is in the closed list of contract 1 already, and gets `--data` and `--config`. In a project, and where a `config.toml` names the folder, it needs neither. It is no way around the rule that all three can do the same: what it shows is what `server.check` shows.

**`webhook.list`** shows workspace admins the last success (`arrived_at`), the last failure (`failed_at`, `reason`) and how many went through in the last hour (`last_hour`), in either direction. `waiting` counts events still to go out. `token.list` has `last_hour` too.

**Web app.** `/server/health`, "How it is", beside "Workspaces" and "People": on top what is wrong, or "All is well."; then the numbers; then the last problems with a field for the number; then "Log more for a while". "Copy for a bug report" copies the answer as text.
`account.show` gets `server_wrong: bool`, and only for a server admin: then there is a mark at "Server". A person with one Mac reads no log, so moot has to come to them. What was done to the server stands at `/server/actions`.

### Yesterday

A look shows now. "Since when?" needs a line that is always there. So each hour, at `info`:

```
server.hour  The last hour, in numbers. requests=412 failed=0 slowest_ms=88.0 slowest_op=message.search longest_wait_ms=12.1 pushes=31 pushes_failed=0 webhooks=9 webhooks_failed=0 webhooks_waiting=0 refused=2 open=6 free=… memory=…
```

`pushes` and `webhooks` count attempts, including failures but not skipped pushes. `webhooks_waiting` counts events still to go out. `open` counts open event streams, not files. `free` is available space on the data disk in bytes. `memory` is resident memory in bytes, only when Linux reports it.

Quiet hours get no line, except for one every 24 hours. `moot logs server.hour` shows the history of the whole server, not of a person or workspace.

### When it goes wrong

**Pushes.** Only a push accepted by the service counts as sent. `push.skipped` says why moot sent nothing: `looking` (active in that workspace in the last two minutes), `resting` (after three timeouts), `no_subscription`, `deleted` (no longer for this browser), `signed_out`, `gone` (404 or 410), `too_many` (only the newest 20 subscriptions per person in a workspace stay).

A service is **down** after ten minutes without a success if pushes failed in that time for at least three different browsers, or for all of them if there are fewer. This counts across workspaces. `not_allowed`, `broken_key` and `database` do not count against the service. The first success clears `push_fails` and logs `push.works_again`.

For an error from Apple, moot checks at most 1 KiB of the reply. It logs only `BadJwtToken`, `VapidPkHashMismatch` or `other` as the reason.

**The login provider.** `auth.provider_failed` says [where and why](#why-something-did-not-go-out). Three failures on the provider's side since the last valid ID token turn on `provider_fails`. The step `answer` and the reason `invalid_grant` do not count: a browser can make them up. A valid ID token ends the run, even if moot has no account for that person. A cancelled sign-in is `auth.not_signed_in`, not a provider failure.

If many sign-ins begin and nobody comes back, check that the provider has moot's exact return address (`url` followed by `/oidc/callback`). A provider that rejects that address cannot send the browser back to tell moot.

**Webhooks.** If delivery fails when the event is more than 3 days old, moot skips it. `hook.lost` counts only events for that webhook (public channels and events for everyone), whether skipped this way or removed by the clean-up. After a database copy leaves a gap that moot cannot count, it omits `events`. The next delivery says [`missed`](contract.md#what-was-missed).

**A loop.** An outgoing webhook tells a tool, the tool posts to an incoming one, and that message is an event again. Each step goes well, so nothing is a failure. `hook.busy` warns after more than 200 successful deliveries in ten minutes on one webhook, incoming or outgoing. `http.busy` does the same for one token that writes messages, for two bots that answer each other. A loop slower than one round in three seconds stays under that. It shows in `last_hour`.

**Disk.** moot checks the data disk at the start and each minute. `disk_low` means less than 5% **and** less than 5 GB free, or less than 500 MB in any case. It warns once, then daily while space stays low. `disk_full` means a write ran out of space. It appears at most once a day.

**Killed from outside.** `server.unclean_stop` cannot say by whom. [Section 11](#11-the-events) does: in Kubernetes `kubectl describe pod` (OOMKilled), on a Mac the Console app.

### Health

| | Says | For |
|---|---|---|
| `/healthz`, unchanged | "ok": moot answers | restarts and readiness: Docker, Kubernetes |
| `/healthz/full`, new | 200 "ok", or 503 "not well" when the disk is full or a database cannot be written, and nothing else | an uptime check from outside. Never for restarts: a restart does not cure a full disk |

Readiness is `/healthz` too. There is one moot, so "not ready" would take the chat away from everybody, also from those who only want to read.

**A trap:** moot answers only after its databases are upgraded. A long upgrade would be killed by the liveness probe of the chart, again and again. The chart needs a **startup probe** (each 5 s, up to an hour), and the image a `--start-period` of an hour. That costs nothing: the first good answer ends it.

### Slow

Each request counts three times: `ms` in all, `db_ms` in the database, `waited_ms` waiting for its turn there. Over `log_slow` it is `http.slow`. So one sees at once whether it was the search or the queue. **The one that waits is not the one to blame:** when the wait is the larger part, `held_by` names the operation that had the database before it. It is one word kept in the lock. The time in which somebody uploads, downloads or listens does not count.
A slow query outside a request is `db.slow`, with a fixed name for what it was. **No SQL in the log.**

The budgets are around 10 ms and the limit is 1 s, so a workspace where everything takes 700 ms has no line. For that evening there is `set-log --slow 200ms`, without a restart, and the slowest operation of each workspace in `server.check`.

### Metrics

Off by default. `metrics = "127.0.0.1:9464"` opens a second port with `/metrics` and nothing else, in the text form of Prometheus. Who can reach that port may read it: there is no name and no text in it. It is never on the port of the chat, so no proxy shows it to the world by mistake. A port that is taken ends the start, as with `--addr`.
The port has the guards of the first one: only GET, the same time for a slow head, 8 connections at most, so that it never eats the open files of the chat. On loopback it answers only when `Host` is an IP address or `localhost`: else any web page could read it with a name that points there.

| Name | Kind | Labels |
|---|---|---|
| `moot_info` | 1 | `version` |
| `moot_wrong` | 0 or 1 | `what`: the words of `wrong` |
| `process_start_time_seconds`, `process_open_fds`, `process_max_fds`, `process_resident_memory_bytes`, `process_cpu_seconds_total` | the names of Prometheus. The last two come from `/proc/self`, and are left out on a Mac, as Prometheus asks | |
| `moot_requests_total` | counter | `op`, `code` |
| `moot_request_seconds` | histogram, 8 steps from 5 ms to 10 s | `kind`: query, edit, destructive, other |
| `moot_db_wait_seconds` | histogram | `kind`: read, write |
| `moot_streams`, `moot_connections` | now | |
| `moot_data_bytes` | now | `what`: databases (including write-ahead logs), files, copies (including backups and data from before 0.4.0), log |
| `moot_disk_free_bytes` | now | |
| `moot_push_total` | counter | `service`, `result`: sent, failed, or the reason it was skipped |
| `moot_webhook_total` | counter | `way`, `result` |
| `moot_webhook_oldest_waiting_seconds` | now | |
| `moot_sign_in_total` | counter | `with`, `result` |
| `moot_wrong_keys_total` | counter | `kind`: token, session, invite, sign_in_link, setup_link, webhook |
| `moot_log_lines_total`, `moot_log_lost_total` | counter | `level`; none |

`op` is an operation, a step or a route pattern, and `code` is the answer (`ok`, `broke_off` or an error code).
Overwrites count as edits. Steps and routes count as `other`. The two histograms have steps at 5, 10, 25, 100, 250,
1,000, 2,500 and 10,000 ms. `moot_connections` counts HTTP connections to the chat, not streams or scrapes.

`moot_sign_in_total` counts the events `signed_in`, `not_signed_in` and `provider_failed` as separate results, even
when the log leaves them out. `with` is `passkey`, `link`, `provider` or `demo`. A wrong link counts as a wrong key.
`moot_log_lines_total` counts lines after grouping repeats; `moot_log_lost_total` counts those that did not fit in the queue.
The counters start again at each start. [How to collect them, and four alerts](release.md#prometheus).

About a thousand series if every operation ever gave every code, so far fewer in a real moot. No label for a person, a channel or a workspace: that would say who talks how much. **So Prometheus cannot say which workspace is slow. `moot server check` can.** It has the same numbers, so a small team needs no Prometheus.

**Traces: none.** moot is one program. The three times in one line say what a trace would. The first thing to add, when somebody has moot behind a proxy that traces, is to take `traceparent` over into the line.

## 4. What breaks in the web app

A step, `client.report`, beside `presence.set`: it is something that a page says by itself, so it is no operation. It is the 20th in the closed list. It becomes `app.failed`, `warn`, on the host's own server. Nothing goes to us or to a third party.

| Field | What, and what the server lets in |
|---|---|
| `kind` | `crash` (the error screen), `uncaught`, `asset` (a file did not load), `answer` (an answer that the app cannot read) |
| `page` | the pattern of the route, from the list of the app's routes: `/c/:channel` |
| `error` | the name of the error, one of the 8 of JavaScript, else `other`. **Never its message:** that can quote what somebody typed |
| `location` | file, line and column when known, as `/assets/index-example.js:1:42`. The file must be in this moot. In the log this is `at` |
| `build` | the name of the page's entry script, when built. Never logged. If it is from another build, the server drops `location` and says `older`, even before a tab reconnects |
| `version` | `this` or `older`: a tab that is open since before an upgrade is the usual reason |
| `request` | the number of the request, for `answer`. In the log this is `answer_request`, beside the number of the report itself |

Once per place in the code, at most 5 for a page and 20 in any hour for an account. Without a session it is refused. The error screen still says "Something broke here".
A failed request is not reported: the server knows it already. A lost connection is not one either. A crash still gets one try when the browser says it is offline: moot can be on the same computer.

## 5. Who did what

Server admins read `/server/actions`. Workspace admins read Settings → “Who did what”. Both lists are kept for one year. Filter by handle or id, or ask `moot server list-actions` or `moot workspace list-actions --user tom`. A token needs `manage` to read either list. Changing the log level is a server action too.

**Yes, and not in the log.** The log goes when its files turn, and the admins of a workspace cannot read it. A server admin has no rights inside a workspace, so what happened there belongs to those who run it.

A table `actions` in `server.db` and in each `moot.db`: `time`, `by_id` (account or user), `key` (session, token or command line), `token_id`, `asked_by` (the token of an agent, when a person pressed Allow for it), `op`, `on` and `target_id`, and for a role the new one. `owner_id` and `channel_id` say whose and where. `seq` orders actions, even within a millisecond. Names come from the same database when read, not from saved text. When the token is gone its id stands in for its name. Setup is recorded when the first server admin is made, even if the first workspace cannot be made.

**Which.** What somebody does with power over others, and not what they do with their own things. That nobody has to know, and a server admin could else read for a year when somebody removed a passkey. This is the whole list:

| | Always | Only when it is somebody else's |
|---|---|---|
| Server | `account.set_admin`, `workspace.create`, `workspace.delete`, `workspace.restore`, `server.set_log`, the first setup; `moot setup-link`, `moot sign-in-link` on the server's own machine | `account.sign_in_link` |
| Workspace | `workspace.update`, `user.create_bot`, `user.set_role`, `user.deactivate`, `user.reactivate`, `channel.remove_member`, `channel.archive`, `channel.unarchive`, `invite.create`, `invite.revoke`, `webhook.create`, `webhook.delete` | `user.update`, `token.create` and `token.revoke` (those of a bot), `message.delete`, `file.delete` |

Not written, though the row has `manage`, `passkey` or `browser`: `auth.revoke_session`, `account.create_token`, `account.revoke_token`, `passkey.create`, `passkey.delete`, `provider.connect`, `provider.disconnect`, `push.subscribe`, `invite.join`. All of them are about one's own account. Where one is signed in and which tokens one has stand in one's own settings.

- **How:** the row in the table has a word for it, `noted` or `noted_for_others`. The action is written in the same transaction, through `Out`, as events are. The handler says only what it was done to. Who, the key and the operation come from the request. (`server.set_log` is the one exception, for a full disk.)
- **A test** goes through all rows. One with the word writes one action when it works, and none when it is refused. One with `manage`, `passkey` or `browser` that changes something and has no word must stand in the list of nine above, by name. So a new one cannot be forgotten.
- **To read:** `workspace.list_actions` for its admins, Settings → "Who did what"; `server.list_actions` for server admins. "Tom took Ben out, with the token deploy, 27 December 16:08."
- **Private stays private:** never a text. For a message or a channel that is private: "a message in a private channel", unless whoever asks is in it.
- **Kept a year**, then removed by the clean-up. It is of people, so the page and the docs say so. On from the start, and nobody can turn it off or remove a line.
- **A sign-in link that somebody else made for you** stands in your own account too, by whom and when: a server admin with such a link can sign in as you. It is a part of `account.show`, so all three have it.
- **In the log** is `action.done`, and only for what was done to the server. Only `serve` writes the log. It picks up `setup-link` and `sign-in-link` from the server database each minute, at a stop and at the next start. What admins do in a workspace is not the host's business, so it is in the workspace alone. This takes the place of the line in the log for every row that a token calls, of M5-12, M5-14 and M5-17.

## 6. Privacy

**Never, at any level:** what people write or search for · names, handles, e-mail · names of files, channels and workspaces · passwords, tokens, cookies, links with a secret, passkeys · the address of a push or a webhook · the body of a request or an answer · the path of a request · the sentence of a refusal, since it quotes the input · SQL and its values · the browser's name · the home folder and the user of the machine.

**Who asks for what, all day, is not in the log either.** The web app calls by itself when somebody opens a channel, reads or searches. With a person in each line the access log would be a diary: when Mia is awake, when she reads. So `http.request`, `http.refused`, `stream.closed`, `push.sent` and `push.skipped` name no person, no account and no token.
They have the number of the request, which is enough to follow one failure. A person (an id) stands only where something failed, was slow, or hit a limit; at a sign-in; when a browser gets no more pushes; and at an action on the server.
`debug` still says how much goes on and when. In a team of two that says a lot, so the page and the help of `set-log` say it: "With http=debug the log says what is asked and when, and not by whom."

**IP addresses** are in two events only: `auth.guessing`, after 20 wrong keys from one address in ten minutes, and `http.limited`, when the limit counted by address. Not for somebody who mistypes once, not beside a person, and not in the access log. An IPv6 address is cut to its /64, and written as one. No setting: a switch for it would be one more thing to explain. They go with the log, after three months at most.
What stands there is what the proxy in front said. Release 8 says that it must overwrite `X-Forwarded-For`.

**Four locks:**

1. **It does not compile.** An example in the docs of `log.rs` that must not compile, with its twin beside it that must: a text that somebody typed, as a field.
2. **No way around.** `clippy.toml` forbids `println!`, `eprintln!`, `dbg!`, the macros of `tracing`, `io::stderr`, `String::leak` and `Box::leak`. The few places that may have an `#[allow]` say why. `ci` has clippy with `-D warnings`.
3. **What libraries say below `warn` is not in the program:** `release_max_level_warn` of `tracing`. `rmcp` writes whole messages at `trace`, `webauthn-rs` a credential at `debug`, and nothing of moot goes through `tracing`. It works in a release only, so CI runs the fourth lock on a release build too.
4. **The test `nothing_private_is_logged`**, with the real program at `debug`, once in text and once in JSON. It goes over **all rows and steps of the table**, by itself: each text field gets a marker of its own, once in a good call and once in a broken one. Then uploads, downloads, a stream, webhooks both ways, a push, the login provider, MCP, a database that lost a column, one with a JSON that has an unknown word and one with a text where a number belongs, and an answer that breaks off.
   Then it looks for each marker in stdout, stderr, the files, `server.state`, `server.list_problems`, `server.check`, the metrics and the actions: as it is, percent-encoded, escaped for JSON, and in base64. The home folder and the user name of the machine are markers too, and so is `SELECT`. It must find none, and must find one known line for each event it caused, so that a silent log does not pass. No line below `warn` names a person for something that they read. A new operation is in the test without anybody thinking of it. `just private` runs it on a release build. The state, the problems and the check come with M5.3-06.

Beside it `no_secret_is_written_down` in `crates/moot/tests/cli.rs` looks for the secrets that moot made.

## 8. What moot does not build

| Not | Because |
|---|---|
| Sending to OpenTelemetry (OTLP) | A collector reads the JSON and the metrics with what it has. The plan has what was tried, for the day somebody has a collector and cannot read stderr |
| Traces | One program. Three times in one line say it |
| Several outputs, filters for each, syslog, sending over the network | The journal, Docker and collectors do that better |
| Own formats, templates, time zones | Two forms are enough. Times are UTC, as everywhere in moot |
| The log in the database, or read over the web | One more thing that writes when the disk is full. The last problems are there, from memory |
| Sentry, crash reports or numbers for us | People host moot themselves so that nobody else hears of it |
| A switch that shows texts, secrets, or who asked | It would stay on one day |
| Leaving lines out by chance (sampling) | The same again is counted instead |
| Profiling over HTTP | `http.slow` says where the time went |
| Mail or a push when something is wrong | moot has no mail. The mark at "Server" and `/healthz/full` for an uptime check are there |
| A filter for fail2ban | [The plan, 10](../../work/logging.md#10-objections-not-followed) |
| Numbers for a person | That is watching people. A workspace has two, for who runs the server: its room on the disk and its slowest operation |
| Exporting who did what, or rules for keeping it | [Vision](../vision.md) says no to that |
| A test push | A good idea, and one for people, not for the log: [an issue](../../work/issues/test-push.md) |

## 11. The events

All 69. The words of the first column never change without a line in the CHANGELOG. "Says" is `message` in JSON, and always the same. A field in bold is a part of the key by which [the same again](#the-same-again-and-a-flood) is counted.
The last column has the story that writes the event, when it is not written yet.
Beside its fields a line has `op`, `workspace` and `via` of the request that led to it, and at `warn` and `error` the `user` or `account` who asked.

A test in `log/tests.rs` compares names, levels and sentences with the table in the code, both ways.

### `server`

| Event | Level | Says | Fields | What to do | |
|---|---|---|---|---|---|
| `server.starting` | info | moot starts. | `version`, `process`, `place` | `place`: the file with the settings and the data folder that count. `process`: the number to end it by, when it hangs |  |
| `server.ready` | info | moot is ready. | `version`, `address`, `workspaces`, `ms` | Nothing. `ms` is long after an upgrade |  |
| `server.not_started` | error | moot could not start. | `reason`, `folder` | The sentence behind the line says why. `reason`: `settings` (a setting is wrong), `folder` (moot cannot use the data folder), `in_use` (another moot has it), `port` (another program has the port, or the address is not of this machine), `data` (the databases), `other` |  |
| `server.stopping` | info | moot stops. | `reason` | `reason`: `signal` (Ctrl+C, or what runs moot stopped it), `told` (`moot stop`), `folder_gone` (somebody removed or moved the `.moot`) |  |
| `server.stopped` | info | moot has stopped. | `ms`, `up_seconds` | Nothing. A stop that has no such line was cut off from outside: give moot 10 seconds |  |
| `server.cut_off` | warn | Stopping took too long, and something was cut off. Nothing that was saved is lost. | `what`, `connections`, `streams` | `what`: `clients` (a request or a page did not end in 8 seconds) or `databases` (they did not close in 9.5 seconds, often because of a slow disk). The next start puts right what is left |  |
| `server.unclean_stop` | warn | The last run did not end well: a crash, a kill, or the power. | `started` | In Kubernetes `kubectl describe pod` says it (`OOMKilled`), with systemd `journalctl -u moot`, on a Mac the Console app |  |
| `server.setting` | warn | A setting may be wrong. | `what` | Do what it says, and restart moot |  |
| `server.waits_for_setup` | info | Nobody has set up this moot yet. moot setup-link makes the link. | none | `moot setup-link` on that machine, `docker exec moot moot setup-link`, or `kubectl exec moot-0 -- moot setup-link` |  |
| `server.upgraded` | info | A database was brought to this version. As it was before, it is in the copy. | `workspace`, `from`, `to`, `ms`, `copy` | When all is well, remove the file in `copy`. To go back to the older version, stop moot and put it in the place of the database |  |
| `server.old_data` | warn | Data from before 0.4.0 was put aside. This moot starts new and does not use it. | `folder` | Remove `folder` when nobody needs what is in it |  |
| `server.repaired` | info | The start put something right. | `what`, `workspace`, `account` | Nothing. `what`: `workspace_ready`, `workspace_removed`, `workspace_place`, `workspace_name`, `handle`, `is_in` or `is_out` |  |
| `server.strange_folder` | warn | A folder in the data is of no workspace of this server. It stays as it is. | `folder` | Look whose it is. moot never touches it: move it away, or remove it |  |
| `server.no_account` | warn | People in a workspace have no account on this server, so they cannot sign in. | `workspace`, `people`, `users` | `users`: their numbers in that workspace. Mostly it is a database that came from another server. Invite them again |  |
| `server.workspace_goes` | info | A deleted workspace goes for good then, unless a server admin restores it. | `workspace`, `goes` | To keep it: `moot workspace restore`, or the server settings, before `goes` |  |
| `server.workspace_gone` | info | A deleted workspace is gone for good, and its address is free. | `workspace` | Nothing |  |
| `server.not_removed` | warn | A workspace that was not finished could not be removed. The next start tries it again. | `workspace`, `cause` | `cause` says why. Look who may write in the data folder |  |
| `server.cleaned` | debug | The hourly clean-up is done. | `sessions`, `events`, `files`, `bytes`, `ms` | Nothing |  |
| `server.not_cleaned` | warn | The clean-up could not do all of it. It tries again in an hour. | **`what`**, `workspace`, `cause` | `what`: `accounts`, `workspace`, `files`, `pushes`, `deleted_workspaces` or `deleted_workspace`. When it comes back each hour, `cause` says what to look at |  |
| `server.restarted` | error | Something that runs all the time ended, and was started again. | **`what`**, `workspace` | Report it, with the lines before it |  |
| `server.disk_low` | warn | The disk is nearly full. | **`what`**, `free` | Make room on the data disk. Move old backups or remove upgrade copies (`.v<n>`) you no longer need |  |
| `server.disk_full` | error | The disk is full. Nothing new can be written. | **`what`**, `free` | Make room now. If `free` still shows spare bytes, check quotas and database size limits |  |
| `server.hour` | info | The last hour, in numbers. | `requests`, `failed`, `slowest_ms`, `slowest_op`, `longest_wait_ms`, `pushes`, `pushes_failed`, `webhooks`, `webhooks_failed`, `webhooks_waiting`, `refused`, `open`, `free`, `memory` | Look here for when a problem began. `open`: event streams. `free`: disk bytes available. `memory`: resident bytes, Linux only |  |
| `server.few_files` | warn | moot may open few files at once, so few people fit in. | `most` | The limit stayed below 1,024. Raise the service's open file limit and restart moot |  |
| `server.log_changed` | info | The level of the log was changed for a while. | `account`, `minutes`, `action` | It goes back by itself. `action=missing` means the disk was too full to record the change |  |
| `server.library` | warn | A library of moot says that something is wrong. | **`library`**, **`line`** | Report it, with `library`, `line` and the version of moot |  |
| `server.log_away` | warn | The log could not be written for a while. What was kept of it follows. | `since` | Make room, or give moot the folder of its log | M5.3-03 |
| `server.panic` | error | A part of moot broke. This is a bug. | **`at`**, `said` | Report it, with `at` and the version of moot. moot goes on |  |
| `server.lines_lost` | warn | These lines did not fit, and are not in the log. | `lines` | Whatever reads the log is too slow, or a part is at `debug`. Set it back to `info` |  |

### `http`

| Event | Level | Says | Fields | What to do | |
|---|---|---|---|---|---|
| `http.request` | debug | Answered. | `code`, `ms`, `db_ms`, `waited_ms`, `seq` | Nothing. `broke_off`: whoever asked did not wait |  |
| `http.refused` | debug | Refused. | `code`, `field` | Nothing. `code` is that of the answer |  |
| `http.slow` | warn | Answered, but slowly. | `ms`, `db_ms`, `waited_ms`, `held_by`; **`workspace`**, **`op`** of the request | When `waited_ms` is the larger part, look at `held_by`: that had the database. Else it is `op` itself, or a slow disk |  |
| `http.busy` | warn | One token writes very many messages. Perhaps two programs answer each other. | **`workspace`**, **`token`**, `messages`, `minutes` | Ask whose token it is. Two bots that answer each other need a rule for when to stop |  |
| `http.failed` | error | Failed. This is a bug. | `ms`, `db_ms`, `waited_ms`, `held_by`, **`cause`**; **`workspace`**, **`op`** of the request | Report it, with `op`, `cause` and the version of moot |  |
| `http.unavailable` | warn | Could not be done now. | `ms`, `db_ms`, `waited_ms`, `held_by`, **`cause`**; **`workspace`**, **`op`** of the request | `cause` is a disk that is full or a database that another program holds: end a backup or a tool that has it open |  |
| `http.limited` | warn | Too many tries. | **`limit`**, **`who`**, `behind_proxy`; **`workspace`** of the request | When it is everybody at once, the proxy in front does not say who asks: release 8 |  |
| `http.not_accepted` | error | Nobody new gets in. | **`cause`**, `open`, `most` | Check `cause`. If open files (`open`) reached the limit (`most`), raise the service's limit and restart moot |  |

### `auth`

| Event | Level | Says | Fields | What to do | |
|---|---|---|---|---|---|
| `auth.signed_in` | info | Signed in. | `account`, `with` | Nothing |  |
| `auth.not_signed_in` | info | Did not get in. | **`with`**, **`reason`** | `with` is `passkey` or `provider`. For a passkey `reason` is `another_address` (it was started, or made, at another address of moot), `another_challenge` (the page was open for too long), `nobody_confirmed`, `used_before` (a copy of the passkey may be in use), `long_id`, `no_passkey`, `unknown` (moot does not know this passkey), `late`, or `does_not_fit`. For a provider: `unknown` (nobody here has that login), `cancelled` (at the provider), `late`, `taken` (somebody else here has it), `other` (another person signed in there), `stale` (they were asked too long ago), or the code with which moot refused it |  |
| `auth.bad_key` | info | A key that does not work. | **`kind`** | A program has an old token, or a link was used twice |  |
| `auth.guessing` | warn | Many wrong keys come from one address. Often a script with an old one. | **`ip`**, `tries` | Mostly a script with an old key at that address. Give it a new one, or stop it |  |
| `auth.provider_failed` | warn | The login provider did not let moot finish a sign-in. | **`step`**, **`reason`**, `status`, `cause` | By its `reason`, below |  |
| `auth.provider_works_again` | info | The login provider works again. | `failed` | Nothing. `failed` counts provider failures before the first valid ID token since the outage |  |
| `auth.wrong_site` | warn | Refused as from another site. Often a proxy that changes Host. | `host`, `origin` | Let the proxy pass `Host` and set `X-Forwarded-Proto`: release 8 |  |
| `auth.wrong_address` | warn | Opened at an address where passkeys do not work. | `host` | Open moot at the address in `url`, or change that one |  |

### `db`

| Event | Level | Says | Fields | What to do | |
|---|---|---|---|---|---|
| `db.slow` | warn | Slow, outside of a request. | **`what`**, **`workspace`**, `ms`, `waited_ms`, `held_by` | Look at the disk, and at `held_by` |  |
| `db.not_copied` | warn | A workspace and the server do not agree. The next start puts it right. | `what`, `workspace`, `account`, `user`, `cause` | Restart moot when it suits you: the start puts it right. `what`: `is_in`, `is_out`, `handle`, `name` or `workspace_name` |  |
| `db.not_noted` | warn | It could not be noted that a key was used. The key still works. | **`what`**, `workspace`, `cause` | Nothing for one line. `what`: `session`, `token`, `server_token` or `webhook`. When it goes on, `cause` is the reason: a full disk, or another program that holds the database |  |

### `files`

| Event | Level | Says | Fields | What to do | |
|---|---|---|---|---|---|
| `files.not_read` | error | A file could not be read. | **`workspace`**, `file`, **`cause`** | `No such file or directory`: put the file back from a backup, into `files/` of that workspace. Else look at the disk |  |
| `files.strange_name` | error | A file has a name that moot never gives, so it stays where it is. | **`workspace`** | The database did not come from moot alone. Look where it is from |  |

### `stream`

| Event | Level | Says | Fields | What to do | |
|---|---|---|---|---|---|
| `stream.closed` | debug | Closed. | `reason`, `seconds`, `sent` | Nothing |  |
| `stream.cut` | warn | Closed by moot, and not by who reads it. | **`reason`**, **`workspace`**, **`user`**, `cause` | `too_many`: close unused tabs or streams. For repeated `silent`, `write_timeout` or `too_slow`, check the network and the reader. For `read_failed` or `encode_failed`, check `cause` |  |
| `stream.not_told` | warn | The open pages were not told who is there. | **`workspace`**, `cause` | `cause` says why. When it goes on, treat it as `http.failed` |  |

### `push`

| Event | Level | Says | Fields | What to do | |
|---|---|---|---|---|---|
| `push.sent` | debug | Sent. | `service`, `ms` | Nothing |  |
| `push.skipped` | debug | Not sent. | `reason` | Nothing. See [why moot skipped it](#when-it-goes-wrong) |  |
| `push.failed` | warn | A push did not go out. | **`workspace`**, **`service`**, **`reason`**, `status`, `cause` | By its `reason`, below |  |
| `push.service_down` | warn | No push gets through to this service. | **`service`**, `reason`, `browsers` | Check `push.failed` for this service. `browsers=3` means three or more different browsers failed |  |
| `push.works_again` | info | Pushes go out again. | `service`, `failed` | Nothing. The first success after `push.service_down` says how many pushes failed |  |
| `push.dropped` | warn | Pushes were dropped, because too many wait. | **`workspace`**, `pushes` | The service of a browser is slow or away. Look for `push.failed` before it |  |
| `push.ended` | info | A browser gets no more pushes. | `workspace`, `user`, `reason` | `signed_out`, `gone`, `too_many`, `not_allowed` or `broken_key`: sign in and turn notifications back on in that browser if needed |  |

### `hook`

| Event | Level | Says | Fields | What to do | |
|---|---|---|---|---|---|
| `hook.sent` | debug | Sent. | `workspace`, `webhook`, `seq`, `ms` | Nothing |  |
| `hook.failed` | warn | A webhook did not arrive. moot goes on trying. | **`workspace`**, **`webhook`**, `seq`, `reason`, `status`, `cause`, `tries`, `again_seconds` | By its `reason`, below. `again_seconds` is the delay before the next try |  |
| `hook.works_again` | info | A webhook works again. | `workspace`, `webhook`, `tries`, `waiting` | Nothing. `tries` counts failed attempts before this success. `waiting` counts events still to go out |  |
| `hook.busy` | warn | Very much goes through a webhook. Perhaps it hears itself. | **`workspace`**, **`webhook`**, `way`, `deliveries`, `minutes` | See whether its tool posts back into moot, and break the circle |  |
| `hook.lost` | error | Events are lost for a webhook. They were left out after 3 days, or are not stored any more. | `workspace`, `webhook`, `events` | `events` counts only events for this webhook. It is absent if a database copy left an unknown gap. On `missed`, [refresh the receiver's copy](contract.md#what-was-missed) |  |
| `hook.stopped` | warn | A webhook sends nothing. | `workspace`, `webhook`, `reason`, `cause` | `database`: fix `cause` and restart moot. `not_admin`: its maker is no longer an active workspace admin. Ask a current admin to make a new webhook |  |
| `hook.refused` | info | What another tool posted was refused. | **`workspace`**, **`webhook`**, `code` | Look at `code`, and at what that tool sends |  |

### `app`

| Event | Level | Says | Fields | What to do | |
|---|---|---|---|---|---|
| `app.failed` | warn | The web app broke in a browser. | **`kind`**, `page`, `error`, **`at`**, `version`, `answer_request` | `version=older`: a page from before the upgrade, nothing. Else report it |  |

### `action`

| Event | Level | Says | Fields | What to do | |
|---|---|---|---|---|---|
| `action.done` | info | Done. | `op`, `by`, `token`, `on`, `id` | Nothing, when you know of it. `by`: the account. Only actions on the server are here. `token`: which one, when it was a program or somebody said yes for one. `on` and `id`: what it was done to |  |

### Why something did not go out

`reason` of `push.failed`, `hook.failed` and `auth.provider_failed`:

| `reason` | What to do |
|---|---|
| `timeout` | It did not answer in time. Look whether it is up |
| `connect` | Nobody answers there, or this machine has no way out. A firewall can keep moot from the internet |
| `tls` | Check the other side's certificate. If this machine has no trusted certificates, install `ca-certificates` on Linux and restart moot |
| `status` | Check the HTTP status. 401 or 403: check credentials. 404 or 410: check the address. 5xx: check the other service |
| `silent` (push) | Three timeouts in a row. moot waits 5 minutes before sending to that browser again |
| `BadJwtToken` (Apple push) | Check the server clock and the workspace's push signing key |
| `VapidPkHashMismatch` (Apple push) | The browser subscribed with another key. Turn notifications off and on in that browser |
| `no_host` (webhook) | Check the host name and DNS. `cause` says why the lookup failed |
| `not_allowed` (webhook) | Check [where it may send](contract.md#where-it-may-send). For the server's own network the maker must still be a server admin too |
| `no_address`, `broken_key` (webhook) | Make the webhook again and give the receiver the new signing key |
| `not_allowed`, `broken_key` (push) | The address is not a known push service or a key is bad. Turn notifications off and on in that browser. If many fail, check the workspace's push key |
| `database` (push or webhook) | Check `cause` and the data disk |
| `other` | Check the other service's log and `status` if present. moot keeps only known reasons, not the reply |

For the login provider, `step` says where it failed. `answer` comes through the browser and can be made up. Check repeated errors against the provider's log before changing settings. `access_denied` here is `auth.not_signed_in` with `reason=cancelled`.

| `step` | `reason` | What to do |
|---|---|---|
| `discovery`, `answer`, `id_token` | `wrong_issuer` | Match `oidc_issuer` exactly to the provider's issuer, including any final slash |
| `discovery` | `own_address` | Check moot's public `url` and the address the proxy passes on |
| `discovery` | `no_token_endpoint` | Check that the provider advertises a token endpoint for OpenID Connect |
| `discovery`, `token` | `no_answer_of_one`, `too_large` | Check that the provider returns the expected OpenID Connect reply, not an error page, and at most 1 MiB |
| `answer` | `no_code` | Check that the provider returns a code and the proxy passes the query through |
| `answer`, `token` | `invalid_client` | Check `oidc_client_id` and the client secret. Replace an expired secret and restart moot |
| `answer`, `token` | `invalid_grant` | Try a fresh sign-in. Codes expire and work once. If it persists, check the return address and both clocks |
| `answer`, `token` | `unauthorized_client`, `unsupported_grant_type`, `unsupported_response_type`, `invalid_scope` | Check that the client may use the authorization code flow and the `openid` scope |
| `answer`, `token` | `invalid_request`, `invalid_request_uri`, `invalid_request_object`, `request_not_supported`, `request_uri_not_supported` | Check the provider's request requirements and whether a proxy changed the request |
| `answer`, `token` | `interaction_required`, `login_required`, `account_selection_required`, `consent_required` | Sign in again, choose the account and approve access at the provider |
| `answer`, `token` | `server_error`, `temporarily_unavailable` | Check the provider's status and try later |
| `id_token` | `expired` | Check both clocks and try a fresh sign-in |
| `id_token` | `wrong_audience` | Check `oidc_client_id` against the client registered at the provider |
| `id_token` | `bad_signature` | Try again. moot fetches fresh signing keys. If it persists, check the provider's published keys |
| `id_token` | `wrong_nonce` | Start a new sign-in. If it persists, check that the provider returns the nonce it received |
| `id_token` | `missing`, `wrong_subject` | Check that the provider returns an ID token with a nonempty `sub` of at most 255 bytes |
