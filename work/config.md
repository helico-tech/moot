# One file for the settings of moot

**Historical 0.8.0 plan, recovered from `lane/M5.3-all` at `f0aaf4cd`.** Implementation is integrated on that branch, not main. The original build-status statements and later-milestone assumptions below record when this plan was written. Use [the reconciliation record](reconciliation.md) for branch status and [the storage epic](epics/M5.5-storage.md) for current 0.9.0 scope.

27 December 2026. This is the plan for the settings of 0.8.0, milestone M5.3. They are built before [the log](logging.md), which adds six of them. It was written on the code of 0.7.0, and none of it is built yet. The stories are in [the epic](epics/M5.3-observability.md).

**[tried]** means: seen in a small program that was made for this plan. That program is not in the repository.

**In short**

- **One table in the code has each setting once.** The option, the variable, the key in the file, the help and the page for hosts come from it.
- **One name.** `log_slow` in the file is `--log-slow` and `MOOT_LOG_SLOW`. No sections.
- **One order.** Option, variable, file, default. **One file**, never two laid over each other.
- **Which file** is asked first: the one you typed, that of the project you stand in, that of `MOOT_CONFIG`, that of the machine. In a project no variable counts, and one that names another server stops moot, which asks which you mean.
- **`moot config`** shows each setting and where it came from. A wrong word is an error with its line and the nearest name.
- **Nobody has to move.** The variables, `/etc/moot.env`, the file of Homebrew and `.moot/settings` go on working.
- **It costs** 0.15 MB, 5 small crates and about 400 lines. Tried: the table, which file, the order, the errors, `moot config`. The rest is a design.

## 1. The file

```toml
# ~/.config/moot/config.toml
url = "https://chat.example.com"
max_upload = "100MB"
log = "info,push=debug"

oidc_issuer = "https://id.example.com"
oidc_client_id = "moot"
oidc_client_secret_file = "~/.config/moot/oidc-secret"
oidc_name = "Harbour ID"
```

- **The rule for names:** the key; with `-` for `_` and `--` in front it is the option; in capitals with `MOOT_` in front it is the variable. No sections, because then a name would need a second rule, and `log` could not stand beside `[log]`.
- **A value is text in quotes**, and goes through the same check in all three forms. A whole number may stand without quotes.
- **A path in the file is whole**, from `/` or `~/` on. A service has another working folder than you.
- There is nothing to put together in it: no `${NAME}`, no file that names another one.

## 2. The table

In `moot-server/src/settings.rs`, in the way of `operations!`. It has the checks and no I/O, so the home on Cloudflare can use it. Reading the file and choosing are in `crates/moot`.

```rust
settings! {
    /// Where moot listens
    addr: Addr, "host:port", "127.0.0.1:8484", Loopback;
    /// The most that one file can have
    max_upload: Size, "size", "50MB", Yes;
    /// The file with the secret that the login provider gave
    oidc_client_secret: Option<Text>, "file", "", No, secret;
}
```

| Key | Default | In a project | |
|---|---|---|---|
| `addr` | `127.0.0.1:8484` | must be there, on this machine | where moot listens |
| `data` | that of the system | no: `.moot/data` | the folder with everything |
| `url` | none | no | the address people open |
| `max_upload` | `50MB` | yes | a number of bytes still works |
| `oidc_issuer`, `oidc_client_id`, `oidc_name` | none | no | the login provider: all four or none |
| `oidc_client_secret_file` | none | no | [section 5](#5-secrets) |
| `log` | `info` | yes | from here on: [the settings of the log](logging.md#2-the-settings) |
| `log_format` | `text` | yes | |
| `log_file` | none | no: `.moot/moot.log` | |
| `log_size` | `50MB` | yes | |
| `log_slow` | `1s` | yes | |
| `metrics` | none | on this machine | |

These are all 14. The last six come with the log.

- **Beside the table:** `--config` and `MOOT_CONFIG` say which file. `--demo` has no variable and no key, reads no file, and takes options and variables as today; with `--config` it is a usage error. `MOOT_TEST_*` stay in debug builds only.
- `serve` has every option. `config`, `setup-link`, `sign-in-link`, and later `status` (M5.3-06) and `backup` (M6), have `--config` and `--data`; the two links also `--addr` and `--url`.
- **An empty variable counts as not set**, as `${NAME:-}` in a compose file gives. **But not `MOOT_DATA` and `MOOT_CONFIG`: those stop moot** [tried]. Else `MOOT_DATA="$DIR" moot serve` with a forgotten `DIR` opens the real data. An option that is typed and empty is an error too, and so is a variable that is not UTF-8.
- **Sizes** may have small letters and a space: `100mb`, `1 GB` [tried].
- **No setting is ever called `port`, `host` or `version`, or ends in `_port`.** Kubernetes puts `MOOT_PORT=tcp://10.0.0.11:8484` into each pod beside a Service called `moot` ([manual](https://kubernetes.io/docs/concepts/services-networking/service/#environment-variables)). A test holds the names against that list.

## 3. The order

**First: which file?** The first row that fits. There is never a second file.

| | When | The file |
|---|---|---|
| 1 | `--config` is typed | that one |
| 2 | `--data` is typed, without `--config` | none |
| 3 | there is a `.moot`, here or above | its `config.toml`. **No variable counts**, and the data is in `.moot/data` |
| 4 | `MOOT_CONFIG` is set | that one |
| 5 | else | the machine's: `~/.config/moot/config.toml`, else `/etc/moot/config.toml`, else none |

**Then each setting, `data` too:** option, variable, file, default.

- **Row 2:** `moot serve --data /tmp/try` must not take the `url`, the login provider and the log file of the real one. Only what is typed does this. `MOOT_DATA` is a variable like the others: it beats `data` in the file, and the file still counts. Today's unit for systemd and the image both set it, so else a new `/etc/moot/config.toml` would do nothing there, and nobody would hear why.
- **`--config` says which file, and no more.** The image sets `MOOT_DATA=/data`; `serve --config /config/moot.toml` with only `url` in it stays on `/data` [tried]. Without `data` anywhere it is the usual folder: another file is no other moot. The first line of the log and `moot config` name the folder.
- `--config` with the file of a `.moot` is an error: "Go to that folder, and leave --config out." It would take the port of the project and the data of the machine.

**`MOOT_DATA` in a project.** In 0.5.0 it comes before `.moot`, but only for `serve`, `setup-link` and `sign-in-link`. So in one shell `moot status` said "Nobody has set it up yet. moot setup-link makes the link", and `moot setup-link` then made one for **the other server** [tried with the code of 0.7.0]. If `.moot` came first, a script with `MOOT_DATA=/srv/team moot serve` would start the wrong server, and `moot backup` would copy it and say that all is well. **So moot does not guess.** `serve`, `setup-link`, `sign-in-link`, `backup` and `config` stop with exit 2 when `MOOT_CONFIG` is set, or `MOOT_DATA` names another folder than that of the project [tried]:

```
This folder has a moot of its own, and MOOT_DATA names "/srv/team". Say which one you mean:
--data "/srv/team", or for this folder: env -u MOOT_DATA moot …
```

`init`, `start`, `stop`, `status` and `logs` are about the `.moot` and nothing else, so they go on and say nothing.

**The other variables in a project** are passed over. Only `serve` and `config` say so: "In a project variables do not count, so moot passes over MOOT_URL. Type it: --url". It names only options that there are, and `config` has none of these. `start` takes all variables of the table away, as it does today with seven, so nothing of this comes into `moot.log`, and the secret is not in the environment of a program in the background.

**What changes for who has 0.5.0 to 0.7.0**, all of it in the CHANGELOG:

| In a project | Before | Now |
|---|---|---|
| `MOOT_DATA` with `serve` and the two links | counts | they stop and ask |
| `MOOT_MAX_UPLOAD` | counts, with `start` too | does not. `max_upload = "200MB"` in `.moot/config.toml` |
| the four `MOOT_OIDC_…` | count with `serve` | do not. For a try with `serve` there are the options |

Everywhere: an empty `MOOT_URL` or `MOOT_MAX_UPLOAD` was an error and is now "not set". A path for the data that is not UTF-8 worked, and is now an error.

**Not solved:** `MOOT_URL` in the shell still beats the file of the machine, as it does today. That is the usual order, and the warning about passkeys of another name catches it. And whoever types `--data` in the container of Docker loses the mounted file by that: `docker exec moot moot setup-link` needs no option. For cron, release 8 writes `--data`: a `.moot` in the home folder makes every folder below it a project.

### Where the file is

| Installed with | File | What we set |
|---|---|---|
| Homebrew; by hand on Mac and Linux | `~/.config/moot/config.toml` | the formula: `MOOT_LOG_FILE` |
| systemd | `/etc/moot/config.toml` | the unit: `MOOT_DATA`, as today |
| Docker | `/etc/moot/config.toml`, mounted | the image: `MOOT_ADDR` and `MOOT_DATA`, as today |
| Kubernetes | the same, from a ConfigMap | the chart mounts it |
| a project | `.moot/config.toml` | |
| Cloudflare | none: variables and its own secrets | |

- **The same two places on every system**, so moot does not have to know how it was installed. moot finds them by itself, so `MOOT_CONFIG` stands in no file of ours.
- **moot does not read `XDG_CONFIG_HOME` here**, though it does for `logins.json`: one that is set in a shell does not reach the service of Homebrew, and the service and your terminal must see one file. When there is a `$XDG_CONFIG_HOME/moot/config.toml` and it is another file than the one that counts, `serve` and `config` say that it is not read, and where moot looks.
- **`/etc/moot/config.toml` counts for every user of the machine.** Who is not root there and wants to try moot types `moot serve --data <folder>`. The error when that file cannot be read says it, and so does the one when its data folder cannot be written, as today.
- **The gain for Homebrew:** its service has no options, and today `MOOT_URL` stands in a file that only the service reads, so `moot setup-link` in a terminal needs `--url` or makes a link for `localhost`. With the file both know it. With systemd `moot setup-link` as root needs nothing any more, when the file has `data`.
- **What our image, unit and formula set beats the file**, like any variable. Whenever a variable beats a line that says something else, the start has one warning: "MOOT_LOG_FILE counts, and not log_file in line 4 of …".
- `/etc/moot.env` and `~/.homebrew/services/moot.env` go on working, and the unit of 0.5.0 finds `/etc/moot/config.toml` as it is.
- **A file that is there and cannot be read stops moot.** So does one that `--config` or `MOOT_CONFIG` names and that is not there, a folder in its place (Docker makes one when the file is missing on the host), and one over 64 KB.

## 4. `moot config`

It has `--config` and `--data`, it starts nothing and writes nothing. What it prints is a file that says the same [tried: read again, all is equal]:

```
# /etc/moot/config.toml
# For a moot that is started from this terminal. One that runs can have others: moot server check
# addr = "127.0.0.1:8484"                        # default
data = "/var/lib/moot"                           # line 2
url = "https://chat.example.com"                 # line 3
# oidc_client_secret_file                        # MOOT_OIDC_CLIENT_SECRET, not shown
log = "warn"                                     # MOOT_LOG
# log_file                                       # not set
```

(Shortened. It has all 14.)

- **The second line is there because a terminal does not have the variables of a service:** not those of `moot.env`, of the unit or of the formula. When a server holds `moot.lock` in that data folder, stderr says so once more: "A moot runs there. It can have other settings."
- **The data folder is always shown**, also when it is the default. In a project `data` and `log_file` are comments, because its file may not have them [tried].
- **It is a way to begin a file:** `moot config > new.toml`, look at it, then move it to its place. Not straight into the file that moot reads: the shell empties that first. Defaults are comments, so who copies them does not freeze them.
- Control characters, and signs that turn the direction, are written as TOML writes them, `\u001B` [tried]. So a variable cannot do anything to the terminal.

**It checks a file before one uses it:** exit 0, or 2 with all that is wrong, also when one of the lines is no TOML [tried]:

```
new.toml, line 1: "adress" is no setting. Did you mean addr?
new.toml, line 2: max_upload: write the value in quotes
new.toml, line 3: this is no TOML: invalid float, expected nothing. A line looks like this: addr = "127.0.0.1:8484"
new.toml, line 4: "lgo" is no setting. Did you mean log?
```

**So the pages write every restart after a change like this.** A wrong file then never stops a server that runs:

| | |
|---|---|
| Homebrew | `moot config --config ~/.config/moot/config.toml > /dev/null && brew services restart moot` |
| systemd | `moot config --config /etc/moot/config.toml > /dev/null && systemctl restart moot` |
| Docker | `docker compose run --rm --no-deps moot config > /dev/null && docker compose restart moot` |

`--config` is there because in a project folder `moot config` is about the project. With Docker it is a container of its own: it has the same variables and sees the file as it is now. With Homebrew and systemd the check does not see a wrong value in `moot.env`: one reason more to use the file.

- **After a restart with a wrong file** `serve` prints the same lines and ends with exit 2, and `start` too. The unit for systemd gets `RestartPreventExitStatus=2`, so it does not try for ever. With Homebrew launchd tries again every 10 seconds ([`man launchd.plist`](https://www.manpagez.com/man/5/launchd.plist/)) and there is no chat. The reason is in the file where launchd puts stderr, one more time with each try: some 8,600 lines a day for one mistake. Release 5 names that file in its row for reading the log: "When moot does not start, look here". `keep_alive successful_exit: false` does not help, because 2 is no success, and 0 for a wrong file would tell every script that all is well.
- **The nearest name:** one typing mistake or two, then a name that is a part of the other (`log_level`, `upload`), then one that begins alike (`adress`) [tried with 28]. When none is near, it lists all. What it repeats out of a file has no control characters.
- A `MOOT_…` variable that is no setting is listed at the end. `serve` warns when it has a typing mistake (`MOOT_ADRR`), and only then, because of Kubernetes: `MOOT_PORT_8484_TCP_ADDR` contains `addr` [tried]. It is never an error.
- It is about files on this machine, before there is a server. So it is a command and no operation, one more in the closed list of contract 1.
- **What the server that runs has:** [`server.check`](logging.md#five-operations) of the log gets `settings`: the file, and for each setting that is not the default its name and where it came from. No values: they have addresses, and people paste that text into a bug report. So the web app, the command line and MCP show it alike.

**While moot runs nothing changes.** The file is read once, at the start. A new value needs a restart; the chart does it by itself. Only the log can be louder for a while, with `moot server set-log`.

## 5. Secrets

There is one, that of the login provider.

- **Never an option:** everybody on the machine can read those. **Never in `config.toml`:** so that file has no secret, and one can show it, paste it and put it in git. `oidc_client_secret = "…"` there is an error that says what to do [tried].
- `oidc_client_secret_file` names a file that has it: as key, as option, and as `MOOT_OIDC_CLIENT_SECRET_FILE`. That is how [Docker](https://docs.docker.com/compose/how-tos/use-secrets/) and Kubernetes hand them out. White space at its end does not count.
- **With Docker compose the file must belong to the user 10001.** For a secret with `file:` compose mounts the file as it is, and `uid`, `gid` and `mode` are [silently ignored](https://docs.docker.com/reference/compose-file/container-spec/#secrets). So one of 0600 that is yours cannot be read in the container. The example has the line: `sudo chown 10001 oidc-secret && sudo chmod 400 oidc-secret`.
- **When moot cannot read the file it stops** and says as which user it runs, in the words that it has for the data folder: "moot cannot read /run/secrets/oidc. It runs as the user moot (10001). Give the file to that user."
- `MOOT_OIDC_CLIENT_SECRET` of 0.7.0 stays, and Cloudflare needs it. Both variables at once are an error.
- **When others can read that file, moot warns and starts.** Kubernetes gives such a file 0644 [if nobody says otherwise](https://kubernetes.io/docs/tasks/inject-data-application/distribute-credentials-secure/), so to refuse would break the usual way. Below `/run/secrets` it says nothing: in a container there are no others. The same warning when others can write `config.toml`.
- With systemd: `LoadCredential=oidc:/etc/moot/oidc-secret` in the unit, and `/run/credentials/moot.service/oidc` as the path. The file itself stays 0600 of root.
- Only `serve` reads it. When `moot config` cannot, because you are not who runs moot, it says so and that is no error.

## 6. A project

`.moot/config.toml` in place of `.moot/settings`. `moot init` writes it, with `addr`.

**What came with somebody else's files** can choose the port, the size of uploads and how much is logged. It cannot make moot listen to the network, write elsewhere or send anything:

- `addr` and `metrics` must be loopback addresses with a port. `addr` must be there.
- No `url`, `data`, `log_file` or `oidc_*`. The last would be the worst: a file that you own as `oidc_client_secret_file`, and an issuer that gets what is in it.
- All other rules of "What moot trusts" stay. A typed option counts: you typed it.

**`settings` of 0.5.0 goes on working.** Without a `config.toml` moot reads it as today: one name, `MOOT_ADDR`, by the same rules. That is 20 lines that exist and have their tests. moot changes and removes nothing there.

- `moot init` writes `config.toml` only where neither of the two is.
- When both are there, `config.toml` counts, and `settings` is not read.
- Who wants more than the port makes a `config.toml` with the same `addr`. Without `addr` it is an error, and when `settings` is there the error has its line: "addr is missing. settings has it: addr = "127.0.0.1:20417"". So nobody gets another port by accident, which would break the links in messages.
- **Going back** to 0.7.0 as in release 8 then finds what it knows. Not in a project that 0.8.0 made: 0.7.0 needs a `settings` there with that port, `MOOT_ADDR=127.0.0.1:20417`. Release 8 says so.

## 7. File or database

**What somebody with the stolen session of an admin must not be able to change is in the file. Everything else is in the database and is an operation**, the same in the web app, the command line and MCP.

So the file has where moot listens, writes and sends, who it lets in, and how much of the disk it takes. Names, roles, workspaces, invites and webhooks are operations. **Nothing is in both.** `server.set_log` is no exception: it can only add, and ends by itself. So no new operation comes out of this design.

## 8. How others do it

| | Takes | People stumble over | So moot |
|---|---|---|---|
| Caddy | one file, found in the working folder or named | [`--resume`](https://caddyserver.com/docs/command-line#caddy-run): what the API saved comes before the file, and there are two services for the two ways | has nothing in both |
| Grafana | one name rule; [a secret from a file](https://grafana.com/docs/grafana/latest/setup-grafana/configure-grafana/#file-provider) | a file with `;` before each line, where one forgets to take it away | prints what counts |
| Gitea | variables are written **into** `app.ini` | a value [stays after one took the variable away](https://gitea.com/gitea/helm-chart/issues/356); [a secret both direct and as a file](https://github.com/go-gitea/gitea/issues/36001) stopped the next start | never writes the file |
| Vector | [`validate`](https://vector.dev/docs/administration/validating/), and unknown keys are errors | variables inside the file: now off, behind [`--dangerously-allow-env-var-interpolation`](https://vector.dev/docs/reference/environment_variables/) | has no variables in the file |
| uv | [option, variable, file](https://docs.astral.sh/uv/concepts/configuration-files/); a named file is in place of the found ones | project and user files laid over each other | has one file |
| cargo | [one rule for names](https://doc.rust-lang.org/cargo/reference/config.html#environment-variables) | [every folder above](https://github.com/rust-lang/cargo/issues/7887) adds its file, also one that a stranger put in `/tmp` | takes one `.moot`, and only one's own |
| systemd | [credentials](https://systemd.io/CREDENTIALS/) | variables of a unit can be read by [everybody on the machine](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#Environment=) | wants a file for the secret |

## 9. What it costs

Tried on 27 December 2026, on a Mac.

| | |
|---|---|
| The program | from 15,611,488 to 15,760,512 bytes: **0.15 MB**, with the table, the options, the file and `moot config`. The budget is 20 MB. Measured before the last 100 lines, which bring no crate |
| Code | 370 lines in the trial, with which file. With the warnings and the places about 400. `max_upload` and the four `OIDC` of today go; reading `settings` stays |
| New in the program | `toml`, and with it `toml_datetime`, `toml_parser`, `serde_spanned`, `winnow` |

The trial found: `max_upload = 0x10` was read as 10 (now an error), and the most usual mistake, no quotes, gave "invalid float", so each such error now shows a good line. `oidc_secret` was nearest to `oidc_issuer`, so the four letters that all of them share do not count.

### The ADR

```md
# ADR 0010: config.toml, and toml

Status: proposed, 27 December 2026. (0009 is that of the log, which is built after this one.)

## Context

moot has 8 settings and gets 6 more with the log. Some are options and variables, some variables only, and one stands in a file of
our own form. The service of Homebrew can have no options, and what stands in its file the commands in a terminal do not see.

## Decision

- One table in `moot-server` has each setting once. Option, variable, key, help and page come from it. No code reads a `MOOT_`
  variable but the one that reads the table. Beside it are `MOOT_CONFIG`, `MOOT_TEST_*`, and two that only the home on
  Cloudflare has, because it has no terminal: `MOOT_SETUP_KEY` and `MOOT_RESCUE_KEY`.
- Option, variable, file, default. One file: typed, that of the project, `MOOT_CONFIG`, that of the machine. A typed `--data` alone
  means no file.
- In a project no variable counts. One that names another server stops the commands that open a data folder: moot does not guess
  which one somebody means. The file of a project cannot open moot to the network, make it write elsewhere or send anything.
- `config.toml` has no secret in it, only the path of one.
- What somebody with the stolen session of an admin must not change is in the file. All else is an operation.
- `toml` 1.2.3 (MIT or Apache-2.0), only its features `parse` and `std`, without serde: it gives the line of each key. 5 crates in the program.
- `strsim` 0.11.1 (MIT) by name, for "Did you mean". It was in the program already, through clap.

Not chosen:

- **`figment`, `config`.** They lay several sources over each other, which is what we do not want, and bring serde for 14 texts.
- **30 lines of our own for `name = "value"`.** No crate, but a file called `.toml` that is not read as TOML is a trap: quotes,
  escapes, `#` in a value.
- **Lines `NAME=value`, as in 0.5.0.** systemd, Docker and Homebrew each read quotes in them in another way.
- **YAML, JSON.** YAML makes `no` a boolean, JSON has no comments.

## What follows

- `.moot/settings` is read where there is no `config.toml`. moot never changes it. New projects get `config.toml`.
- In a project `MOOT_DATA` is an error where it counted before, and `MOOT_MAX_UPLOAD` and `MOOT_OIDC_…` no longer count.
- The names of the settings are part of what moot promises. A change stands in the CHANGELOG.
```

## 10. What moot does not build

| Not | Because |
|---|---|
| Two files, a folder `conf.d`, a file that names others | "Which one counts?" is what people ask everywhere |
| Variables inside the file | Vector switched it off. There is a variable for each setting |
| Reading the file again while moot runs | A restart takes seconds, and the tabs come back by themselves |
| Changing the file with moot, or in the web app | Then the file and its comments are no longer yours, and a stolen session could open the machine |
| Sections, profiles, `--set name=value` | 14 names |
| Settings of the command line in it, such as the usual workspace | `moot login` keeps that |
| Writing `.moot/settings` over into the new file | For one line, and somebody who goes back to 0.7.0 needs it |
| All options of `serve` at `moot config` | Nobody types fourteen options to see them printed |
| Encrypted secrets, Vault | A file is what all of them can give |
| A password for the file in git | There is no secret in it |

## 11. What changes in the other plans

**[The log](logging.md)** was written first. What this page changes stands in it already:

| There | What it is now |
|---|---|
| [2, the settings](logging.md#2-the-settings) | six rows of the table here, read and checked by it. In a project they stand in `.moot/config.toml`, and not in `.moot/settings` |
| 2, `server.setting` | says also: a variable beats a line in the file; others can read the secret; a variable that is nearly a setting |
| 2, Homebrew | the formula's `MOOT_LOG_FILE` beats `log_file` in the file, and the start says so. The file of launchd stands in release 5, in the row "When moot does not start". Until M5.3-03 that is `moot.log` |
| [2, `moot logs`](logging.md#moot-logs) | without a project it reads `log_file`, when `config.toml` names one. With Homebrew it still needs `--file`: the path is in the formula, and a terminal does not see that |
| [3, `server.check`](logging.md#five-operations) | gets `settings`: the file, and names with where they came from. M5.3-06 builds it, and `moot status --data` shows it without an account |
| 3, `moot status --data` | finds the folder by itself where a file names it |
| [9, the order](logging.md#9-in-which-version-and-in-which-order) | M5.3-10 and 11 come first |

**[The API](full-api.md#by-hand).** The help of `serve` comes from the table, with the words of that plan. The sentence that some variables have no option goes.

**[M5.5](epics/M5.5-hosting.md)**, the version after this one:

- Hosting 3 and 4 name `/etc/moot/config.toml`.
- **The chart** has `config`, the keys of `config.toml` as texts, and `secretName`, a Secret mounted at `/run/secrets/moot` with 0440. A changed ConfigMap restarts moot. The chart writes `url` into it, made of `host`, and sets no `MOOT_URL`: else each pod would warn. `url`, `addr` and `data` under `config` are refused, each with the value to use.
- **Cloudflare:** M5.5-02 takes the table and reads it from Cloudflare's variables. `MOOT_SETUP_KEY` and `MOOT_RESCUE_KEY` stay beside the table: only that home has them, they are secrets, and one is thrown away after use.

## 12. The stories

M5.3-10 and M5.3-11 in [the epic](epics/M5.3-observability.md). The numbers are 10 and 11 so that those of the log stay. They are built first, 10 alone, then 11.

M5.3-10 makes `docs/design/settings.md` out of this page, without 8, 9, 11 and 12 and what follows them. The sections keep their numbers there. From then on that page is what counts, and this one says why.

---

## What was not tried

Which file (section 3) is tried in the small program, not in moot itself. Reading `settings` beside the new file, the file of `XDG_CONFIG_HOME`, the warnings at the start, `moot.lock` in `moot config`: designed, not built. systemd, Docker, Kubernetes, Cloudflare, launchd with a wrong file: read, not run. That a service of systemd with `DynamicUser` has `/` as its home, and so looks in `/etc`, is what the CI of M5.3-11 has to show. That a variable of a shell does not reach launchd is known, not tried here. A request is not touched by any of this, so `just speed` was not run.

## What a reader said, and where this page does not follow

Fifteen objections. All were right in what they saw, and the page is changed for each. In these points it takes another way than the reader proposed:

| Proposed | Here | Because |
|---|---|---|
| `MOOT_DATA= moot …` as the way out in a project | `env -u MOOT_DATA moot …` | the same reader asks, rightly, that an empty `MOOT_DATA` stops moot |
| Accept two letters of difference in a name of four | likeness from the front, after typing mistakes and parts | `adress` is four changes away from `addr`, so that rule would not find it, and it would find `addr` in many other words |
| Warn for a variable by the same wider rule | only for typing mistakes | `MOOT_PORT_8484_TCP_ADDR` of Kubernetes contains `addr` |
| Perhaps `keep_alive successful_exit: false`, with exit 0 or a pause for a wrong file | `keep_alive true` stays, and the check comes before the restart | exit 0 would be a lie to every script, and a pause keeps a program that does nothing |
| Perhaps let the running server leave the path of its log in the data folder | `--file` with Homebrew | [`moot logs`](logging.md#moot-logs) already prints that line in place of an error |
| `--config` without `data` must not open the real data on a Mac | it does, when `MOOT_DATA` is not set either | `--config` says which file and nothing else, as the reader asks in the same point. `--data` is the way to another folder |
| The secret through `secrets: environment:` as a second way | only the file with `chown` | one way is enough, and the variable would stand in a `.env` file that is just as open |
| In a project, `moot config --data` prints a line its file may not have | cannot happen any more | a typed `--data` means that it is not the project |
