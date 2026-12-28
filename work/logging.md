# A log that one can use, and a look at how moot is

**Historical 0.8.0 plan, recovered from `lane/M5.3-all` at `f0aaf4cd`.** Implementation is integrated on that branch, not main. The original build-status statements and later-milestone assumptions below record when this plan was written. Use [the reconciliation record](reconciliation.md) for branch status and [the storage epic](epics/M5.5-storage.md) for current 0.9.0 scope. The authoritative design page arrives with the 0.8.0 implementation.

27 December 2026, second version, after two readers. This is the plan for logging and observability in 0.8.0, milestone M5.3. It was written on the
code of 0.7.0 and [the plan for the whole API](full-api.md), and none of it is built yet. [The plan for the settings](config.md) is built before it, and what that changes is
in here. The stories are in [the epic](epics/M5.3-observability.md).

**Since M5.3-01 [docs/design/log.md](../docs/design/log.md) is what counts.** This page says why.

**[tried]** means: seen in a small program that was made for this plan, or on a server that was started for it. That program is not in the repository.

**In short**

- **One table of events, as moot has one table of operations.** A line that is not in the table cannot be written, and a field that could hold what somebody wrote does not compile.
- **Every request has a number.** It stands in the line and under the error on the screen, so somebody can say "7k2m9xqd" and the host finds it.
- **Nobody has to set anything.** Text to read, `info`, files that stay under 50 MB and go after three months. Six settings for who wants more.
- **A stranger cannot fill it.** 300,000 made-up requests are 18 KB, and the real failures between them are all there [tried].
- **What a server admin can do about it is an operation**, so it is in the web app, the command line and MCP alike: how the server is, the last problems, more for a while, who did what. Who only has a shell gets the same answer without an account.
- **It costs** 0.22 MB, half a millionth of a second for a line, and one new library.

What was tried stands in [7](#7-what-it-costs). The rest is a design. What the readers said and this plan does not follow stands in [10](#10-objections-not-followed), the whole table of events in [11](#11-the-first-table), and what nobody hears of in 0.7.0 in [12](#12-what-nobody-hears-of-in-070).

## 1. The log

### A line

Ten events, as the trial wrote them.

For a person (`text`, the default):

```
2026-12-27 16:25:13.340Z WARN  server.unclean_stop The last run did not end well: a crash, a kill, or the power. started="2026-12-26 08:01:00.000Z"
2026-12-27 16:25:13.340Z INFO  server.ready     moot is ready. version=0.8.0 address=127.0.0.1:8484 workspaces=2 ms=412.0
2026-12-27 16:25:13.340Z ERROR http.failed      Failed. This is a bug. ms=3.1 cause="JSON, line 1, column 15" op=message.list workspace=1 via=mcp user=4 request=a9m5mjpd
2026-12-27 16:25:13.340Z WARN  http.unavailable Could not be done now. ms=212.0 waited_ms=0.1 cause="No space left on device (os error 28)" op=file.upload workspace=1 via=web user=4 request=pz2s8ed8
2026-12-27 16:25:13.340Z WARN  http.slow        Answered, but slowly. ms=1840.2 db_ms=212.0 waited_ms=1620.7 held_by=client.boot op=message.search workspace=1 via=cli user=4 request=hsfq93gw
2026-12-27 16:25:13.340Z WARN  auth.wrong_site  Refused as from another site. Often a proxy that changes Host. host=10.0.0.5:8484 origin=chat.example.com
2026-12-27 16:25:13.340Z WARN  push.failed      A push did not go out. workspace=1 service=fcm.googleapis.com reason=no_answer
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
{"time":"2026-12-27T16:25:13.343Z","level":"error","event":"http.failed","message":"Failed. This is a bug.","ms":3.1,"cause":"JSON, line 1, column 15","op":"message.list","workspace":1,"via":"mcp","user":4,"request":"08r5x2nk"}
{"time":"2026-12-27T16:25:13.344Z","level":"warn","event":"http.slow","message":"Answered, but slowly.","ms":1840.2,"db_ms":212.0,"waited_ms":1620.7,"held_by":"client.boot","op":"message.search","workspace":1,"via":"cli","user":4,"request":"8kng2t0x"}
{"time":"2026-12-27T16:25:13.344Z","level":"info","event":"action.done","message":"Done.","op":"account.set_admin","by":4,"token":12,"on":"account","id":9}
```

- `message` is a fixed sentence, always the same for one event. So it can be searched for, and nothing private is in it.
- Colour only on a terminal, and not with `NO_COLOR`.
- In the journal of systemd each line starts with `<3>` to `<7>`, JSON too: then `journalctl -p warning` works, and systemd takes the sign off. The text line has no time there, because the journal has one.
  moot compares the two numbers in `$JOURNAL_STREAM` with those of its own stderr. That the variable is there says nothing: a program inherits it [the manual of systemd says so; tried with one that fits and one that does not].
- **Only the signs of ASCII that one can see**, and spaces. All else is written as `\u009b`, in both forms. So nobody can begin a line of their own, colour a terminal or turn the direction of the text [tried].

### Levels

| Level | When | How many |
|---|---|---|
| `error` | something is broken or lost, and a person has to act | none on a good day |
| `warn` | it went wrong once, or will if this goes on | a few a week |
| `info`, the default | what a host wants to find later: start, stop, upgrade, sign-in, what an admin did to the server, and one line an hour with numbers | tens a day [a guess, to be counted] |
| `debug` | each request, push, webhook and stream | many |

Who reads only `warn` and `error` misses nothing that they have to act on. There is no `trace`: libraries write whole messages there.

**Parts** are the word before the dot: `server`, `http`, `auth`, `db`, `files`, `stream`, `push`, `hook`, `app`, `action`. Each can have a level of its own, and one reads its name in the line.

`info,http=debug` is the access log. It is not a setting of its own, and it does not say who asked ([6](#6-privacy)).

### The table

In `moot-server/src/log.rs`, in the way of `operations!`:

```rust
events! {
    push {
        /// A push did not go out.
        failed: Warn per workspace service reason { workspace: i64, service: &'static str, reason: &'static str, status: Option<i64>, cause: Option<Cause> }
        /// No push gets through to this service.
        service_down: Warn per service { service: &'static str, reason: &'static str, browsers: i64 }
        /// Pushes go out again.
        works_again: Info { service: &'static str, failed: i64 }
    }
}

event::push::failed { workspace, service, reason: "refused", status: Some(403), cause: None }.log();
```

- A field is a number, a word that stands in the code (`&'static str`), an IP address, or one of four small types. A `String` does not compile, and the inside of the four is private to `log.rs`.
  - `Cause`: why it failed, in words that cannot be of a person. **It is never the text of an error, but words that we choose.** A list of what to cut out would forget something.
    - SQLite: the fixed name of the code (`sqlite3_errstr`), and for a broken statement `no such column`, `no such table` or `syntax error`. Never what rusqlite prints: that has the whole statement in it, `no such column: lost in SELECT lost FROM messages WHERE …` (rusqlite 0.44, `error.rs:351`). For a value that does not fit: the number of the column and its type [all seven kinds tried].
    - JSON: line and column only. A file: what the system says to its number. An HTTP client: `timeout`, `connect`, `tls` or the status, never the URL.
    - `store::Error::Other(String)` of today holds words of serde, of panics and of files. It becomes `Other(Cause)`.
  - `Host`: the letters of a host name out of a header, at most 100.
  - `Who`: a user, a token, a webhook **or** an IP address. So a line cannot say where a known person is.
  - `Own`: moot's own address, folder, time, or a place in the code. Four named functions make one. A folder below the home folder begins with `~`, because the home folder is the name of a person. A place in the code has no folder of the machine that built it: `hyper-1.8.1/src/lib.rs:7` [tried].
- One failure is one line, written at the end of the request. The places in between give their cause upwards, and log nothing.
- A panic is a line with its place. Its text only when it stands in the code as it is: a text that was put together can have a piece of a message in it [tried].
- Libraries speak through `tracing`. An ear of 15 lines hears their `warn` and `error`, and logs crate and line as `server.library`, never their words [tried]. What to do about it: report it with that line and the version of moot. A few libraries (`tungstenite`, `rustls-platform-verifier`) speak through `log` instead. That is left out on purpose: the only bridge takes their words along.
- `log()` of today does two things. It becomes the table, and `tell()` for the commands that speak to a person at a terminal.
- `docs/design/log.md` has the list of events and what to do about each. A test holds it against the table.

The whole first table is in [11](#11-the-first-table): 60 events. It takes in what [12](#12-what-nobody-hears-of-in-070) found unheard: connections not accepted, a task that died, an unclean end, a full disk, events lost for a webhook, a proxy that changes the address, a login provider that fails.

**Fields**, a closed list with one meaning each: `time level event message` · `request op via workspace user account token` · `code field status step reason cause` · `ms db_ms waited_ms held_by` · `count others since seq` · `service webhook way file` · `bytes free open most` · `ip host origin` · `version address`. Times end in `_ms` or `_seconds`. A channel is not among them.
Ids and never names: a name can change, and is of a person. `op` is the operation; for what is no operation it is the pattern of the route, `/{workspace}/hooks/{token}`, never the path.
`via` is `web`, `cli`, `mcp`, `hook` or `api`.

### The same again, and a flood

`per workspace service reason` holds back the same again. The first line comes at once, then one with `count` after a minute, after ten, and each hour. The rules, in `log.md` too:

1. **A counted line** has the time at which it was written, `since` when it counts, and the numbers of the last one. It has no `request`, `user` or `via`: it is of many.
2. **What says where it happened is in the key, or it is not in the counted line.** So a slow workspace does not hide behind another one [tried with two].
3. **A key never has a text from outside in it.** `auth.wrong_site` and `auth.wrong_address` have one key each, and the last host as an example.
4. **Each event may write 60 lines a minute**, whatever its key is, also one without `per`. What is more is one line with `others=99940`. This holds from `info` up. At `debug` the host asked for each.
5. **moot holds 1,000 keys at most.** What does not fit counts as `others`.
6. `http.failed` is not held back below those 60, because somebody may quote its number.
7. It is held back before the queue and not behind it. The thread that writes looks for what is due by the clock, not with each line.
8. The queue has 8,192 places. The last thousand are never for `debug`, so an error always gets in. What does not fit is lost, and the thread itself writes how many (`server.lines_lost`), past the queue.

| A flood [tried] | First version | Now |
|---|---|---|
| Sent | 60,000 new hosts in about 45 s | 300,000 new hosts and addresses in 1.6 s |
| Real lines that survived | 10 of 60 | 50 of 50 |
| Memory | from 3 to 36 MB | 0.6 MB more |
| Processor | 30 s | 0.14 s |
| Log | megabytes | 18 KB |

**Wrong keys.** Today a wrong token, a wrong address of a webhook and a wrong site are refused before any limit is asked, so nobody is ever told to slow down. From now on each takes one from a bucket that its address has for that kind (as large as `Others`: 300, one back each 50 ms; not `Others` itself, which who signs in needs). When that is empty the answer is 429.
It is asked **after** the look-up and only for a key that is wrong. Else one script with an old token would shut out a whole office behind one address.
20 wrong ones from one address in ten minutes are `auth.guessing`, `warn`, once and then with a count. Mostly it is a script with an old key. A secret has 32 random bytes, so nobody guesses one.

### The number of a request

1. **The server makes it**, for each request and each call of an MCP tool: 8 letters and digits without i, l, o and u, so one can read it out. It is random and says nothing. One that a client sends does not count: it could be a text.
2. It is in every line that the request leads to, also from the thread that writes the database [tried].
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

A request that wrote something also has `seq`, the number of its last event, in its line at `debug`. Pushes and webhooks have that `seq`, and so does the one who gets the webhook. That is the thread from "sent" to "arrived".

When no answer came back there is no number, and the app does not make one up.

## 2. The settings

Six rows of [the table of settings](config.md#2-the-table). Each is an option of `serve`, a variable and a line in `config.toml`, in that order.

| Key | Values | Default |
|---|---|---|
| `log` | `error`, `warn`, `info`, `debug`, then `part=level`, with commas: `info,push=debug` | `info` |
| `log_format` | `text`, `json` | `text` |
| `log_file` | a path | none: stderr |
| `log_size` | what all files may have together, `5MB` to `100GB` | `50MB` |
| `log_slow` | `200ms`, `2s`, `off` | `1s` |
| `metrics` | an address, `127.0.0.1:9464` | none: off |

So `log_slow` is also `--log-slow` and `MOOT_LOG_SLOW`.

- The table reads them and checks sizes, times and levels. A wrong word ends `serve` with exit 2 and says what is allowed. Never silence: `"pish" is no part. There are server, http, …` [tried].
- **`.moot/config.toml`** takes `log`, `log_format`, `log_size`, `log_slow`, and `metrics` with a loopback address. In a project the variables of the shell do not count. An option does.
  **Not `log_file`:** the file is always `.moot/moot.log`. A `.moot` that came with somebody else's project must not make moot write elsewhere.
- `RUST_LOG` is not read. It would reach the libraries.
- `server.ready` is followed by a `server.setting` warning when something looks wrong, such as metrics on an address that the whole internet reaches, a variable that beats a line in the file, a secret that others can read, or a variable that is nearly a setting ([settings 3 and 5](config.md#3-the-order)). Not for `0.0.0.0`: in a container that is the right one, and a warning that is always there teaches people not to read warnings.

**While it runs:** `moot server set-log push=debug --slow 200ms --for 30m`, an operation ([3](#3-how-the-server-is)). It goes back by itself. No restart, no signal, no port for admins. For good, one changes the setting and restarts.

### Where it goes, and how it stays small

With a file, moot writes `moot.log`, and `moot.log.1` to `.4`: each a fifth of the size, mode 0600, in a folder that moot makes with 0700. The chat never waits for the log: a thread of its own writes.

- **A new file at a fifth of the size, and with each new month.** A file that nobody has written in for 60 days goes. **So no line is older than three months**, on a quiet server too. Without that 50 MB would be ten years on a small team, with everybody's sign-ins in it.
- **What is there at the start counts.** The oldest go until all fit, and a file that others could read gets 0600 [tried with one of 60 MB and with one of October].
- **When the file cannot be written**, moot says so once on stderr, goes on there, and tries again each minute. It keeps the last 200 lines. When there is room again it writes `server.log_away since=…`, then those 200. Half a line is cut off, so no line is broken [tried on a disk that was really full and then had room].
  With Homebrew stderr is a file on the same disk, so there the 200 lines are what is left of that evening.
- **When somebody removes the file**, the first thing people do on a full disk, moot sees within a minute that it is another file than its own, lets go of it, and makes a new one [tried]. The space comes back.

| Where moot runs | Output | What keeps it small |
|---|---|---|
| `moot serve` in a terminal | stderr | nothing to keep. With a file too, both |
| Homebrew | the formula sets `MOOT_LOG_FILE` to `var/log/moot/moot.log`, **a new name**. It beats `log_file` in `config.toml`, and the start says so. What launchd itself catches goes to `moot.out.log`: a few lines a start. Release 5 names that file for when moot does not start | moot. The old `var/log/moot.log` stays as it is; the CHANGELOG says to remove it, and one's own newsyslog rule with it |
| `.moot` | `.moot/moot.log` | moot. The rename at `moot start` goes |
| Docker | stderr | Docker does not by itself. Our compose file gets `max-size: 10m`, `max-file: 5`, and the page for hosts says it for `docker run` |
| systemd | stderr, to the journal | the journal. How long it keeps is the host's choice, here and in the next two: release 8 says so |
| Kubernetes | stderr. The chart sets `json` | the kubelet |
| Cloudflare | `console.log` of the same fields | Cloudflare. Only the level counts there |

**The setup link** makes whoever has it the first server admin. Under Docker, systemd, Kubernetes and Homebrew stdout is the log, so today that secret lies in the log, and goes to wherever logs are collected. **From now on `serve` prints it only at a terminal.** Else it writes `server.waits_for_setup`: "Nobody has set up this moot yet. moot setup-link makes the link."
`moot start` goes on printing it, because it makes the link itself. For the others it is one command: `docker exec moot moot setup-link`, `kubectl exec moot-0 -- moot setup-link`. README, release 8 and hosting 4 change with it.
With `json` and no project, `Listening on …` is not printed either, so that each line is JSON.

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

**Else there is a file only with Homebrew and `.moot`.** With Homebrew the path is in the formula, and a terminal does not see that. So `log.md`, release 8 and `moot logs --help` have this table, and without a file `moot logs` prints the fitting line of it instead of an error:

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

### Five operations

In the form of [the table of 0.7.0](full-api.md). None is for a member. Each is a command, a tool and a place in the web app. As every row they need an example that runs, and a `!` line for each error of their own, and the names of the fields in their answers follow [contract 1](../docs/design/contract.md#names).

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
server.set_log(log): Edit, ServerAdmin, manage, same, SetLog => LogLevels;

/// List what was done to the server
/// $ moot server list-actions
server.list_actions(): Query, ServerAdmin, manage, same, ListActions => Page<Action>;

/// List what admins did in this workspace
/// $ moot workspace list-actions --user tom
workspace.list_actions(): Query, Admin, manage, same, ListActions => Page<Action>;
```

**`server.set_log`** gives each part the louder one of the setting and the wish [tried]. So nobody, also not a stolen token, can make the log silent with it. `slow` works in the same way: the smaller one counts. `for` is 15 minutes if not said, at most a day. In memory, so a restart ends it.
**It always works.** It leaves a line and an action, but on a full disk the action cannot be written, and just then one needs it. So here, and only here, the action is written when it can be, and the line says that it is missing.

**`server.list_problems`** has its own memory and does not depend on the level. One entry for the same event with the same key: first time, last time, count, the last line, and the last 20 numbers of requests. At most 50 entries for each event. So a full disk with a thousand failed writes is one entry, and it cannot push out the line that says why [tried].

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

`wrong` has: `disk_low`, `disk_full`, `no_https`, `push_fails`, `webhook_fails`, `webhook_busy`, `provider_fails`, `log_not_written`, `last_stop_unclean`.

**Without an account, or when signing in needs a disk that is full:** `moot status --data /data`. Each minute moot writes the text of `server.check` and the last 20 problems into `server.state` in the data folder, 0600. That file is made at the start with 16 KB and always overwritten in place, never made anew.
On a full APFS disk that went well 200 times of 200, where a new file got no room [tried]. The command also looks at the disk itself and says how old the answer is. So whoever comes in with `docker exec` or `kubectl exec` has it, also after a crash and also when they are nobody in moot, as with `moot sign-in-link`.
`moot status` is about the program on this machine, like `serve`; it is in the closed list of contract 1 already, and gets `--data` and `--config`. In a project, and where a `config.toml` names the folder, it needs neither. It is no way around the rule that all three can do the same: what it shows is what `server.check` shows.

**`webhook.list`** gets what is missing today: when it last arrived, when it last failed and why, how many wait, and `last_hour`, for both ways. So the admins of the workspace see it, and not the host. `token.list` gets `last_hour` too: which of our five agents does all this.

**Web app.** `/server/health`, "How it is", beside "Workspaces" and "People": on top what is wrong, or "All is well."; then the numbers; then the last problems with a field for the number; then "Log more for a while". "Copy for a bug report" copies the answer as text.
`account.show` gets `server_wrong: bool`, and only for a server admin: then there is a mark at "Server". A person with one Mac reads no log, so moot has to come to them. What was done to the server stands at `/server/actions`.

### Yesterday

A look shows now. "Since when?" needs a line that is always there. So each hour, at `info`:

```
server.hour  The last hour, in numbers. requests=412 failed=0 slowest_ms=88.0 slowest_op=message.search longest_wait_ms=12.1 pushes=31 pushes_failed=0 webhooks=9 webhooks_failed=0 webhooks_waiting=0 refused=2 open=6 free=… memory=…
```

An hour in which nothing happened has none, but there is one a day in any case: a log with nothing in it must not look like a log that is broken. `moot logs server.hour` is the history of a small team without Prometheus. It is of the whole server, and of no person and no workspace.

### When it goes wrong

What each of these is, so that a story cannot build it in two ways.

**Pushes.** `attempt` of today answers "Ok" also when nothing was sent. It becomes `Sent`, `Skipped(reason)` or `Failed(reason)`. Skipped: `looking`, `resting`, `no_subscription`, `deleted`, `signed_out`, `gone`, `too_many`. Only `Sent` counts as sent.
A service is **down** when nothing was sent there for ten minutes and three different browsers failed in that time, or all it has. That is `push.service_down` and `push_fails`. One dead browser among nine that work is `push.failed`, and no more. The first push that goes through ends it.
Apple names its reason in the answer (`BadJwtToken`, `VapidPkHashMismatch`): it is taken when it is in our list, else `other`. moot reads 1 KB of it at most.

**The login provider.** `auth.provider_failed: Warn per step reason`, with the step (`discovery`, `token`, `id_token`, `answer`) and a reason out of a closed list: the words of [RFC 6749](https://www.rfc-editor.org/rfc/rfc6749#section-5.2) (`invalid_client`, `invalid_grant`, …), or `expired`, `wrong_audience`, `wrong_issuer`, `bad_signature`, `timeout`, `connect`, `tls`, else `other`. In `log.md` each has what to do: `invalid_client` is a secret that ran out, `expired` is a wrong clock.
`provider_fails` is on when the last three sign-ins failed on the provider's side and none went well since. The step `answer` and `invalid_grant` do not count there: a browser brings them, so a stranger can make them up. What a person does (`cancelled`, `late`, `unknown`, `taken`) is `auth.not_signed_in`, `info`.
**One cause moot can never hear of:** a redirect address that changed. The provider shows that on its own page and must not send the browser back. That is why `server.check` has "begun" and "come back": 12 begun and none back is that.

**Webhooks.** Since 0.7.0 an event that fails is tried for 3 days, then left out, and the next delivery says `missed`. Each time that events are left out is `hook.lost`, with how many. A receiver in the server's own network, made by who is no server admin any more, fails like any other: the reason is `not_allowed`.

**A loop.** An outgoing webhook tells a tool, the tool posts to an incoming one, and that message is an event again. Each step goes well, so nothing is a failure. `hook.busy: Warn per workspace webhook` comes over 200 in ten minutes, one way or the other, with the id and the count; `http.busy` in the same way for one token that writes messages, for two bots that answer each other. A loop slower than one round in three seconds stays under that. It shows in `last_hour`.

**Disk.** `disk_low` is under 5 in 100 **and** under 5 GB, or under 500 MB in any case. So a disk of 4 TB with 199 GB free is well, and the 5 GB volume of the chart warns at 500 MB. Once, and once a day while it lasts. `disk_full` is `error`, when a write failed for it.

**Killed from outside.** `server.unclean_stop` cannot say by whom. `log.md` does: in Kubernetes `kubectl describe pod` (OOMKilled), on a Mac the Console app.

### Health

| | Says | For |
|---|---|---|
| `/healthz`, unchanged | "ok": moot answers | restarts and readiness: Docker, Kubernetes |
| `/healthz/full`, new | 200 "ok", or 503 "not well" when the disk is full or a database cannot be written, and nothing else | an uptime check from outside. Never for restarts: a restart does not cure a full disk |

Readiness is `/healthz` too. There is one moot, so "not ready" would take the chat away from everybody, also from those who only want to read.

**A trap in what we have:** moot answers only after its databases are upgraded. A long upgrade would be killed by the liveness probe of the chart, again and again. The chart needs a **startup probe** (each 5 s, up to an hour), and the image a `--start-period` of an hour. That costs nothing: the first good answer ends it.

### Slow

Each request counts three times: `ms` in all, `db_ms` in the database, `waited_ms` waiting for its turn there. Over `log_slow` it is `http.slow`. So one sees at once whether it was the search or the queue. **The one that waits is not the one to blame:** when the wait is the larger part, `held_by` names the operation that had the database before it. It is one word kept in the lock. The time in which somebody uploads, downloads or listens does not count.
A slow query outside a request is `db.slow`, with a fixed name for what it was. **No SQL in the log.**

The budgets are around 10 ms and the limit is 1 s, so a workspace where everything takes 700 ms has no line. For that evening there is `set-log --slow 200ms`, without a restart, and the slowest operation of each workspace in `server.check`.

### Metrics

Off. `metrics = "127.0.0.1:9464"` opens a second port with `/metrics` and nothing else, in the text form of Prometheus. Who can reach that port may read it: there is no name and no text in it. It is never on the port of the chat, so no proxy shows it to the world by mistake. A port that is taken ends the start, as with `--addr`.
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
| `moot_data_bytes` | now | `what`: databases, files, copies, log |
| `moot_disk_free_bytes` | now | |
| `moot_push_total` | counter | `service`, `result`: sent, failed, or the reason it was skipped |
| `moot_webhook_total` | counter | `way`, `result` |
| `moot_webhook_oldest_waiting_seconds` | now | |
| `moot_sign_in_total` | counter | `with`, `result` |
| `moot_wrong_keys_total` | counter | `kind`: token, session, invite, sign_in_link, setup_link, webhook |
| `moot_log_lines_total`, `moot_log_lost_total` | counter | `level`; none |

About 900 series if every operation ever gave every code, so far fewer in a real moot. No label for a person, a channel or a workspace: that would say who talks how much. **So Prometheus cannot say which workspace is slow. `moot server check` can.** It has the same numbers, so a small team needs no Prometheus.

**Traces: none.** moot is one program. The three times in one line say what a trace would. The first thing to add, when somebody has moot behind a proxy that traces, is to take `traceparent` over into the line.

## 4. What breaks in the web app

A step, `client.report`, beside `presence.set`: it is something that a page says by itself, so it is no operation. It is the 20th in the closed list. It becomes `app.failed`, `warn`, on the host's own server. Nothing goes to us or to a third party.

| Field | What, and what the server lets in |
|---|---|
| `kind` | `crash` (the error screen), `uncaught`, `asset` (a file did not load), `answer` (an answer that the app cannot read) |
| `page` | the pattern of the route, from the list of the app's routes: `/c/:channel` |
| `error` | the name of the error, one of the 8 of JavaScript, else `other`. **Never its message:** that can quote what somebody typed |
| `at` | file, line and column, and the file must be one that is in this moot |
| `version` | `this` or `older`: a tab that is open since before an upgrade is the usual reason |
| `request` | the number of the request, for `answer` |

At most 5 for a page and 20 an hour for a person. Without a session it is refused. The error screen says "Something broke here. Load again", as today.
A failed request is not reported: the server knows it already. A lost connection is not one either: nobody could send it.

## 5. Who did what

**Yes, and not in the log.** The log goes when its files turn, and the admins of a workspace cannot read it. A server admin has no rights inside a workspace, so what happened there belongs to those who run it.

A table `actions` in `server.db` and in each `moot.db`: `time`, `by` (account or user), `key` (session, token id, command line), `asked_by` (the token of an agent, when a person pressed Allow for it), `op`, `on` and `id`, and for a role the new one.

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
- **In the log** is `action.done`, and only for what was done to the server. What admins do in a workspace is not the host's business, so it is in the workspace alone. This takes the place of "[a line in the log](full-api.md#7-what-the-rule-costs) for every row that a token calls" of M5-12, M5-14 and M5-17.

## 6. Privacy

**Never, at any level:** what people write or search for · names, handles, e-mail · names of files, channels and workspaces · passwords, tokens, cookies, links with a secret, passkeys · the address of a push or a webhook · the body of a request or an answer · the path of a request · the sentence of a refusal, since it quotes the input · SQL and its values · the browser's name · the home folder and the user of the machine.

**Who asks for what, all day, is not in the log either.** The web app calls by itself when somebody opens a channel, reads or searches. With a person in each line the access log would be a diary: when Mia is awake, when she reads. So `http.request`, `http.refused`, `stream.closed`, `push.sent` and `push.skipped` name no person, no account and no token.
They have the number of the request, which is enough to follow one failure. A person (an id) stands only where something failed, was slow, or hit a limit; at a sign-in; when a browser gets no more pushes; and at an action on the server.
`debug` still says how much goes on and when. In a team of two that says a lot, so the page and the help of `set-log` say it: "With http=debug the log says what is asked and when, and not by whom."

**IP addresses** are in two events only: `auth.guessing`, after 20 wrong keys from one address in ten minutes, and `http.limited`, when the limit counted by address. Not for somebody who mistypes once, not beside a person, and not in the access log. An IPv6 address is cut to its /64, and written as one. No setting: a switch for it would be one more thing to explain. They go with the log, after three months at most.
What stands there is what the proxy in front said. Release 8 says that it must overwrite `X-Forwarded-For`.

The exception of today, handles in `account.set_admin` and in a repair, goes: ids.

**Four locks:**

1. **It does not compile.** An example in the docs of `log.rs` that must not compile, with its twin beside it that must: a text that somebody typed, as a field [tried].
2. **No way around.** `clippy.toml` forbids `println!`, `eprintln!`, `dbg!`, the macros of `tracing`, `io::stderr`, `String::leak` and `Box::leak` in `moot-server` [tried: it found each]. `ci` has clippy with `-D warnings`.
3. **What libraries say below `warn` is not in the program:** `release_max_level_warn` of `tracing`. `rmcp` writes whole messages at `trace`, `webauthn-rs` a credential at `debug`, and nothing of moot goes through `tracing`. It works in a release only, so CI runs the fourth lock on a release build too.
4. **The test `nothing_private_is_logged`**, with the real program at `debug`, once in text and once in JSON. It goes over **all rows and steps of the table**, by itself: each text field gets a marker of its own, once in a good call and once in a broken one. Then uploads, downloads, a stream, webhooks both ways, a push, the login provider, MCP, a database that lost a column, one with a JSON that has an unknown word and one with a text where a number belongs, and an answer that breaks off.
   Then it looks for each marker in stdout, stderr, the files, `server.state`, `server.list_problems`, `server.check`, the metrics and the actions: as it is, percent-encoded, escaped for JSON, and in base64. The home folder and the user name of the machine are markers too, and so is `SELECT`. It must find none, and must find one known line for each event it caused, so that a silent log does not pass. No line below `warn` names a person for something that they read. A new operation is in the test without anybody thinking of it.

It takes over the test of M1-02 in `crates/moot/tests/cli.rs`, which looks for a list of secrets.

## 7. What it costs

Tried on 27 December 2026 on a Mac, with the small program and with a copy of moot from the end of 0.7.0 that has it built in.

| | |
|---|---|
| The module | 380 lines and 140 for the table, before comments and tests. The first version had 270: what the readers found costs 110 |
| A line, for who says it | 420 ns, in a burst that does not fit whole |
| A line that is off | 1 ns |
| The program | from 15,578,384 to 15,794,480 bytes: **0.22 MB**, with rustix. The budget is 20 MB |
| New in the program | **`rustix` 1.1.7** |
| 24,000 lines from 8 threads | all of them are in the file. Into files of 200 KB: five files, no line broken, the oldest gone |
| 200,000 lines at `debug` as fast as it goes, with 20 warnings between them | all 20 are there |
| 400 half-open connections under `ulimit -n 256` | today the 400th is in after 10.3 s. With the limit raised: at once |

**Not measured: a request of moot with all of this in it.** An earlier trial with a library had 0.03 ms for `message.send` at `info`, with more code than here. M5.3-01 measures it, on the budget of testing 10, **before** the ADR counts as accepted. The budgets stay as they are, and `just speed` runs with `info`.

**Dependencies**, looked up on crates.io on 27 December 2026:

| Crate | Version | Licence | |
|---|---|---|---|
| `tracing` | 0.1.45 | MIT | in the program already, through axum, rmcp and webauthn-rs. Now by name, for `release_max_level_warn` and the ear |
| `rustix` | 1.1.7 | Apache-2.0 WITH LLVM-exception, Apache-2.0 or MIT | new in the program; until now only the tests bring it. `fs` for the free disk, `process` for the limit of open files. std has neither, and `unsafe` is forbidden |

### The ADR

```md
# ADR 0009: moot's own log, and rustix

Status: proposed, 27 December 2026. (0010, that of the settings, is built before it.)

## Context

moot writes about 50 kinds of lines to stderr: no time, no level, and most failures not at all. Hosts ask why nobody gets a push,
and moot cannot say. A log is also the easiest way for what people wrote to get out: `rmcp` writes whole messages at `trace`.
And a stranger can fill it: whoever sends a new `Host` with each request makes a new line each time.

## Decision

- `moot-server` has one table of events, as it has one of operations. A line is a row of it with typed fields. A field cannot be a
  text that came from outside. One small module writes them, as text or JSON, to stderr or to files that it turns itself, by size
  and by month.
- The same again is counted, by a key that never has a text from outside in it, and no event writes more than 60 lines a minute.
- `tracing` (MIT) becomes a dependency by name. It was in the program already. moot listens to it for what libraries warn of, and
  logs where, never what. `release_max_level_warn` takes all below out of a release. What libraries say through `log` is left out
  on purpose: `tracing-log`, the bridge, takes their words along.
- `rustix` (Apache-2.0 or MIT; `fs`, `process`) says how much disk is free and raises the limit of open files at the start, up to
  65,536 or what the system allows.
- Metrics are a page of moot's own in the text form of Prometheus, on a port of its own, off by default.

Not chosen:

- **`tracing-subscriber`.** It is good and usual. But it takes any text in any field, so nothing but care would keep messages out. Its
  filter goes by the paths of modules, which a host does not know. It has no counting of the same again. It is also 5 crates more.
- **OpenTelemetry.** 1.3 MB and 11 crates, and threads that Cloudflare does not have. A collector reads our JSON and our metrics.
- **`prometheus-client`.** 7 crates for a page of about 100 lines.
- **Leaving it to the system.** Homebrew keeps one file that grows for ever, and so does `.moot`.

## What follows

- A new line in the log is a new row, and a test asks for its text in docs/design/log.md.
- moot has to look after about 520 lines that a library would in part have. When somebody needs what it does not do, the ear and
  the table can pass their lines on to `tracing-subscriber`: nothing but `log.rs` changes.
- The names of events, fields and metrics are part of what moot promises. A change stands in the CHANGELOG.
- Homebrew's limit of 256 open files is gone (work/issues/open-files.md).
```

It also changes contract 1 (`moot logs`, `moot status --data`, the steps), contract 2 (`server.state`), contract 4 (the errors, the operations), contract 6 (wrong keys count), ui 5.13 and 5.14, release 8, hosting 4 (its line `kubectl logs moot-0` for the setup link, and the values), testing 2.7, 9 and 9.5, README (the setup link), and architecture.md, which lists the crates.

## 8. What moot does not build

| Not | Because |
|---|---|
| Sending to OpenTelemetry (OTLP) | A collector reads the JSON and the metrics with what it has. It was tried, with 230 lines of our own, for the day somebody has a collector and cannot read stderr |
| Traces | One program. Three times in one line say it |
| Several outputs, filters for each, syslog, sending over the network | The journal, Docker and collectors do that better |
| Own formats, templates, time zones | Two forms are enough. Times are UTC, as everywhere in moot |
| The log in the database, or read over the web | One more thing that writes when the disk is full. The last problems are there, from memory |
| Sentry, crash reports or numbers for us | People host moot themselves so that nobody else hears of it |
| A switch that shows texts, secrets, or who asked | It would stay on one day |
| Leaving lines out by chance (sampling) | The same again is counted instead |
| Profiling over HTTP | `http.slow` says where the time went |
| Mail or a push when something is wrong | moot has no mail. The mark at "Server" and `/healthz/full` for an uptime check are there |
| A filter for fail2ban | [10](#10-objections-not-followed) |
| Numbers for a person | That is watching people. A workspace has two, for who runs the server: its room on the disk and its slowest operation |
| Exporting who did what, or rules for keeping it | [Vision](../docs/vision.md) says no to that |
| A test push | A good idea, and one for people, not for the log: [an issue](issues/test-push.md) |

## 9. In which version, and in which order

**A milestone of its own, M5.3, version 0.8.0. Hosting (M5.5) becomes 0.9.0.** M2.5 came in between in the same way.

- **Not in 0.7.0.** It is large, and M5.3-01 touches every file that logs while other stories of 0.7.0 changed them.
- **Before hosting,** because the chart needs JSON, metrics and a startup probe, and because M5.5-02 takes moot apart for a home without stderr, files and threads. With this there is one place where lines go out. Doing it after would mean doing it twice.
- **Soon,** because from 0.7.0 on there are pushes, webhooks and agents, and today nobody hears when they fail.

**The order.** [The settings](config.md) first: M5.3-10, then 11. Then 01, then 02. Each of these four alone and nothing beside it: they touch every file. Then 03, 04, 05 and 08 side by side. 06 after 03 and 04, 07 after 04. 09 is the release. If it has to be smaller, 07 and then 05 can wait: the rest stands without them.

**What hosting then takes over.** M5.5-02 uses `log.rs` as its seam. M5.5-06 gets the startup probe, `json`, and besides `config` and `secretName` of [the settings](config.md#11-what-changes-in-the-other-plans) two values more: `metrics.enabled` (`0.0.0.0:9464`, a port in the Service, never in the route) and `metrics.from`, the namespace of Prometheus. Without that last one `networkPolicy.from` of hosting 4 shuts Prometheus out. Its CI job reads `/metrics` from a pod that may and fails to from one that may not. `NOTES.txt` has the command for the setup link and a sentence on the scrape.

**The stories** are in [the epic](epics/M5.3-observability.md). M5.3-01 makes `docs/design/log.md` out of this page, without 7, 9, 10 and 12. The sections keep their numbers there. From then on that page is what counts, and this one says why.

---

## What was not tried

The journal of systemd (only its variable), Kubernetes, Cloudflare and Docker: read, not run. The formula with two files. The number of lines of a real day. A push, a webhook or a login provider that fails in moot with this log in it. A request of moot with all of it in it. `held_by`, `server.hour`, `server.state` as part of moot: only that such a file can be overwritten on a full disk of a Mac, not on Linux. `promtool`.
The numbers that were chosen here, and that a week of use may change: 50 MB, 60 days, 1 s, 15 minutes, 60 lines a minute, 1,000 keys, 20 wrong keys, 200 in ten minutes for a loop, a year.

## 10. Objections not followed

Two readers had 36 objections. Each was looked up in the code, and tried where one can try it. All are followed but for these, most of them in one part only.

| What was asked | What the design does | Why |
|---|---|---|
| A filter for fail2ban on `auth.guessing`, tested | No filter. The claim that fail2ban reads the log is gone | The other reader is right that it does not work: an IPv6 address is cut to its /64, and behind a proxy the address is what somebody says. And a secret has 32 random bytes: a ban protects nothing. What helps is that wrong keys now count in moot's own limit |
| A limit for an address before the token is looked up | After the look-up, and only for a wrong key | Before it, one script with an old token would shut out everybody in the same office. The look-up is one read by an index |
| `auth.provider_failed` as `error` | `warn`, and the step `answer` and `invalid_grant` never turn `provider_fails` on | A browser brings both, so a stranger could write `error` lines and light the mark at will |
| `redirect_uri_mismatch` as a reason | "Begun" and "come back" in `server.check` | RFC 6749, 4.1.2.1: the provider must not send the browser back then. moot never hears of it |
| `works_again` after three good pushes | After the first | "Down" already asks for ten minutes without one good push, so it cannot go on and off. In a small team three pushes can take a day |
| Over 300 in ten minutes for a loop | 200 | A webhook may post one a second. A loop with a slow tool would stay under 300. Slower ones are seen in `last_hour` |
| `moot server check --data` without an account | `moot status --data` | `server check` is a row of the table, made from it, and rows have no flags about files. `moot status` is a command about the program already |
| `moot logs` reads a pipe by itself | It has to be said: `--file -` | In cron and in CI stdin is never a terminal, and `moot logs` would wait there or show nothing. In a container `grep` does it without moot |
| When the disk will be full, at the speed of the last day | Not worked out | One large upload makes that number nonsense. The free disk stands in each `server.hour`, so one sees the speed there |
| A label for the workspace on `moot_db_wait_seconds` | None; the design says that Prometheus cannot answer it, and which command does | The reader gave this as the other way. Numbers over time for each workspace would say who is active when |
| An alert for each word of `wrong` | One alert on `moot_wrong` | It covers every word, also those that come later |
| 20 lines a minute for each event; 100 for those without `per` | 60 for all | One number to remember. The flood is 18 KB with it |
| `action.done` of a workspace at `debug`, or without who | Not in the log at all | It is in the workspace's own list, for those whom it concerns |
| Metrics out of the milestone, or without histograms | They stay, with the guards that were missing. They are the first to go if M5.3 has to be smaller | Proper observability has numbers over time. The chart needs them one milestone later in any case, and 01 to 06 count the same numbers already. Without the two histograms "slow" cannot be seen at all |
| `guessing` in `wrong` | Not there. It is `warn`, and it has a number and an alert | Else a stranger lights the mark at "Server" whenever they like |

## 11. The first table

All 60 events, as the trial has them. The words before the braces are the level and, after `per`, the key by which the same again is held back. `per event` is one key for all. `each true` means that it is not held back, up to those 60 lines a minute.
In the braces are the fields. `op`, `workspace`, `via`, `user` and `request` come from the request by themselves.

```rust
events! {
    server {
        /// moot is ready.
        ready: Info { version: &'static str, address: Own, workspaces: i64, ms: f64 }
        /// moot could not start.
        not_started: Error { reason: &'static str }
        /// moot stops.
        stopping: Info { reason: &'static str }
        /// moot has stopped.
        stopped: Info { ms: f64, up_seconds: i64 }
        /// Stopping took too long, and something was cut off.
        cut_off: Warn { requests: i64, streams: i64 }
        /// The last run did not end well: a crash, a kill, or the power.
        unclean_stop: Warn { started: Own }
        /// A setting may be wrong.
        setting: Warn { what: &'static str }
        /// Nobody has set up this moot yet. moot setup-link makes the link.
        waits_for_setup: Info {}
        /// A database was brought to this version.
        upgraded: Info { workspace: Option<i64>, from: i64, to: i64, ms: f64 }
        /// The start put something right.
        repaired: Info { what: &'static str, workspace: Option<i64>, account: Option<i64> }
        /// The hourly clean-up is done.
        cleaned: Debug { sessions: i64, events: i64, files: i64, bytes: i64, ms: f64 }
        /// The hourly clean-up could not do all of it. It tries again in an hour.
        not_cleaned: Warn per what { what: &'static str, workspace: Option<i64>, cause: Cause }
        /// Something that runs all the time ended, and was started again.
        restarted: Error per what { what: &'static str, workspace: Option<i64> }
        /// The disk is nearly full.
        disk_low: Warn per what { what: &'static str, free: i64 }
        /// The disk is full. Nothing new can be written.
        disk_full: Error per what { what: &'static str, free: i64 }
        /// The last hour, in numbers.
        hour: Info { requests: i64, failed: i64, slowest_ms: f64, slowest_op: &'static str, longest_wait_ms: f64, pushes: i64, pushes_failed: i64, webhooks: i64, webhooks_failed: i64, webhooks_waiting: i64, refused: i64, open: i64, free: i64, memory: Option<i64> }
        /// moot may open few files at once, so few people fit in.
        few_files: Warn { most: i64 }
        /// The level of the log was changed for a while.
        log_changed: Info { account: i64, minutes: i64 }
        /// A library of moot says that something is wrong.
        library: Warn per library line { library: &'static str, line: Option<i64> }
        /// The log could not be written for a while. What was kept of it follows.
        log_away: Warn { since: Own }
        /// A part of moot broke. This is a bug.
        panic: Error per at { at: Own, said: Option<&'static str> }
        /// These lines did not fit, and are not in the log.
        lines_lost: Warn { lines: i64 }
    }
    http {
        /// Answered.
        request: Debug { code: &'static str, ms: f64, db_ms: f64, waited_ms: f64 }
        /// Refused.
        refused: Debug { code: &'static str, field: Option<&'static str> }
        /// Answered, but slowly.
        slow: Warn per workspace op { ms: f64, db_ms: f64, waited_ms: f64, held_by: Option<&'static str> }
        /// One token writes very many messages. Perhaps two programs answer each other.
        busy: Warn per workspace token { workspace: i64, token: i64, messages: i64, minutes: i64 }
        /// Failed. This is a bug.
        failed: Error each true per workspace op cause { ms: f64, cause: Cause }
        /// Could not be done now.
        unavailable: Warn per workspace op cause { ms: f64, waited_ms: f64, cause: Cause }
        /// Too many tries.
        limited: Warn per limit workspace who { limit: &'static str, who: Who, behind_proxy: Option<&'static str> }
        /// Nobody new gets in.
        not_accepted: Error per cause { cause: Cause, open: i64, most: i64 }
    }
    auth {
        /// Signed in.
        signed_in: Info { account: i64, with: &'static str }
        /// Did not get in.
        not_signed_in: Info per with reason { with: &'static str, reason: &'static str }
        /// A key that does not work.
        bad_key: Info per kind { kind: &'static str }
        /// Many wrong keys come from one address. Often a script with an old one.
        guessing: Warn per ip { ip: IpAddr, tries: i64 }
        /// The login provider did not let moot finish a sign-in.
        provider_failed: Warn per step reason { step: &'static str, reason: &'static str, status: Option<i64>, cause: Option<Cause> }
        /// The login provider works again.
        provider_works_again: Info { failed: i64 }
        /// Refused as from another site. Often a proxy that changes Host.
        wrong_site: Warn per event { host: Host, origin: Option<Host> }
        /// Opened at an address where passkeys do not work.
        wrong_address: Warn per event { host: Host }
    }
    db {
        /// Slow, outside of a request.
        slow: Warn per workspace what { what: &'static str, workspace: Option<i64>, ms: f64, waited_ms: f64, held_by: Option<&'static str> }
        /// A workspace and the server do not agree. The next start puts it right.
        not_copied: Warn { what: &'static str, workspace: i64, account: i64, cause: Cause }
    }
    files {
        /// A file could not be read.
        not_read: Error per workspace cause { workspace: i64, file: i64, cause: Cause }
        /// A file has a name that moot never gives.
        strange_name: Error { workspace: i64, file: i64 }
    }
    stream {
        /// Closed.
        closed: Debug { reason: &'static str, seconds: i64, sent: i64 }
        /// Closed by moot, and not by who reads it.
        cut: Warn per reason user { reason: &'static str, workspace: i64, user: i64, cause: Option<Cause> }
    }
    push {
        /// Sent.
        sent: Debug { service: &'static str, ms: f64 }
        /// Not sent.
        skipped: Debug { reason: &'static str }
        /// A push did not go out.
        failed: Warn per workspace service reason { workspace: i64, service: &'static str, reason: &'static str, status: Option<i64>, cause: Option<Cause> }
        /// No push gets through to this service.
        service_down: Warn per service { service: &'static str, reason: &'static str, browsers: i64 }
        /// Pushes go out again.
        works_again: Info { service: &'static str, failed: i64 }
        /// Pushes were dropped, because too many wait.
        dropped: Warn per workspace { workspace: i64, pushes: i64 }
        /// A browser gets no more pushes.
        ended: Info { workspace: i64, user: i64, reason: &'static str }
    }
    hook {
        /// Sent.
        sent: Debug { workspace: i64, webhook: i64, seq: i64, ms: f64 }
        /// A webhook did not arrive. moot goes on trying.
        failed: Warn per workspace webhook { workspace: i64, webhook: i64, seq: i64, reason: &'static str, status: Option<i64>, tries: i64, again_seconds: i64 }
        /// A webhook works again.
        works_again: Info { workspace: i64, webhook: i64, tries: i64, waiting: i64 }
        /// Very much goes through a webhook. Perhaps it hears itself.
        busy: Warn per workspace webhook { workspace: i64, webhook: i64, way: &'static str, count: i64, minutes: i64 }
        /// Events are lost for a webhook. They were left out after 3 days, or are not stored any more.
        lost: Error { workspace: i64, webhook: i64, events: i64 }
        /// A webhook sends nothing.
        stopped: Warn { workspace: i64, webhook: i64, reason: &'static str }
        /// What another tool posted was refused.
        refused: Info per workspace webhook { workspace: i64, webhook: i64, code: &'static str }
    }
    app {
        /// The web app broke in a browser.
        failed: Warn per kind at { kind: &'static str, page: &'static str, error: &'static str, at: Option<Own>, version: &'static str }
    }
    action {
        /// Done.
        done: Info { op: &'static str, by: Option<i64>, token: Option<i64>, on: &'static str, id: i64 }
    }
}
```

## 12. What nobody hears of in 0.7.0

Found by reading the code, and in part tried. M5.3-01 and M5.3-02 build the first table, and M5.3-04 the second.

| A request | Today | Event |
|---|---|---|
| fails, over HTTP, MCP or `/hooks/…` | `Error: database is locked`: no time, operation, workspace or number. Over MCP it is an HTTP 200, so a log of requests alone would not see it | `http.failed`, `http.unavailable` |
| is refused: a wrong token, an old link, too many tries | nothing | `auth.bad_key`, `auth.not_signed_in`, `auth.guessing`, `http.limited`, `http.refused` |
| comes "from another site", because a proxy changes `Host` or leaves out `X-Forwarded-Proto` | nothing, and everybody is locked out | `auth.wrong_site`, `auth.wrong_address` |
| is slow, or waits for the writer, for one of the four readers, or for another program that holds the database | nothing. 5.3 seconds left no word [tried] | `http.slow`, `db.slow` |
| breaks off in the middle of a download, because the file cannot be read | nothing | `files.not_read` |
| hits a panic | three lines without a time, and once more with the words of the panic, which can have a piece of a message in them | `server.panic` |
| was asked by a token | rows with `manage`, `passkey` or `sure` have a line | `action.done`, and [who did what](#5-who-did-what) |

| In the background | Today | Event |
|---|---|---|
| The server takes no new connection: too many open files | nothing. axum says it through `tracing`, and nobody listens [tried] | `http.not_accepted`, `server.few_files` |
| The last run was killed, or crashed | nothing: the next start writes the same line as always [tried] | `server.unclean_stop` |
| The start upgrades, or repairs handles and memberships | the copy has a line, most of the repair none. A start of a minute looks like a hang | `server.upgraded`, `server.repaired` |
| The hourly clean-up fails, or a panic ends it until the next start | a line for the first, nothing for the second | `server.not_cleaned`, `server.restarted` |
| The task of a webhook, or another one that runs for ever, dies | nothing. The webhook looks alive | `server.restarted` |
| The disk is nearly full, or full | nothing before. Then a line for each try, and `/healthz` says "ok" [tried] | `server.disk_low`, `server.disk_full` |
| The two databases do not agree, until the next start | a line with a handle | `db.not_copied` |
| A stream is closed by moot: too slow, too many, a read that failed | nothing. One reason stands for six different things | `stream.cut`, `stream.closed` |
| A push is not sent: the person is looking, the address rests, nobody has a subscription, the session ended, the browser is one too many | nothing | `push.skipped`, `push.ended` |
| A push fails | a line for each, and never that it works again | `push.failed`, `push.service_down`, `push.works_again` |
| Pushes are dropped, because 1,000 newer ones wait | a line | `push.dropped` |
| A webhook does not arrive | a line for each try, and never that it works again | `hook.failed`, `hook.works_again` |
| A webhook leaves events out, after 3 days or because they are not stored any more | a line for the first, nothing for the second | `hook.lost` |
| A webhook sends nothing, because its maker is no admin any more | nothing. Only its page says so | `hook.stopped` |
| What another tool posts to an incoming webhook is refused | nothing | `hook.refused` |
| Signing in with the login provider: too late, cancelled, unknown, taken | nothing. Other failures have a line, without a step or a word to look for | `auth.not_signed_in`, `auth.provider_failed` |
| The web app breaks in a browser | nothing | `app.failed` |
