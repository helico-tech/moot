# Settings

What a host can set, where it stands, and which one counts. Why it is so: [ADR 0010](../adr/0010-settings.md), and [the plan](../../work/config.md)
with what was tried and how others do it. The sections have the numbers that they have there, so 8 and 9 are missing.

The table, the order, `moot config` and the deployments are built. What comes with a later story says so.

## 1. The file

```toml
# ~/.config/moot/config.toml
url = "https://chat.example.com"
max_upload = "100MB"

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

In `moot-server/src/settings.rs`, in the way of `operations!`. It has the checks and no I/O, so the home on Cloudflare can use it. Which file, and reading it, are in `crates/moot/src/config.rs`.

```rust
settings! {
    /// Where moot listens
    addr: Addr, "host:port", "127.0.0.1:8484", "127.0.0.1:9000", Loopback;
    /// The most that one file can have
    max_upload: Size, "size", "50MB", "100MB", Yes;
    /// The file with the secret that the login provider gave
    oidc_client_secret: Option<Secret>, "file", "", "~/.config/moot/oidc-secret", No, secret;
}
```

A row has the check, what to write, the default, an example, and whether a project can have it. The block below comes from the rows. It is a file that
one can copy: take the `#` away before a line and change it. Never by hand: `just gen` writes it.

<!-- just gen: the settings -->
```toml
# Where moot listens. Without it 127.0.0.1:8484. A project must have it, with an address of this machine.
#addr = "127.0.0.1:9000"

# The folder where moot keeps everything. Without it that of the system.
#data = "/srv/moot"

# The address that people open, when HTTPS is in front.
#url = "https://chat.example.com"

# The most that one file can have. Without it 50MB. A project can have it.
#max_upload = "100MB"

# The login provider, to the letter as it writes its own address.
#oidc_issuer = "https://id.example.com"

# What the login provider calls this moot.
#oidc_client_id = "moot"

# The file with the secret that the login provider gave.
#oidc_client_secret_file = "~/.config/moot/oidc-secret"

# What stands on the button, after "Sign in with".
#oidc_name = "Harbour ID"

# How much the log says: error, warn, info or debug, for all of it or for a part. Without it info. A project can have it.
#log = "info,push=debug"

# How a line of the log looks: text for people, json for a program that reads it. Without it text. A project can have it.
#log_format = "json"

# Where moot writes the log instead of stderr, or beside it at a terminal.
#log_file = "/var/log/moot/moot.log"

# How much room all five files of the log may take together, from 5MB to 100GB. Without it 50MB. A project can have it.
#log_size = "100MB"

# From how long an answer takes the log says that it was slow: a time, or off. Without it 1s. A project can have it.
#log_slow = "200ms"

# Where Prometheus can read /metrics, on a separate port. Off unless set. A project can have it, with an address of this machine.
#metrics = "127.0.0.1:9464"
```
<!-- end -->

The login provider needs all four or none. With some of them moot stops and names what is missing.

`log`, `log_format`, `log_file`, `log_size` and `log_slow`: what each value does is in [log.md](log.md#2-the-settings). Without `log_file` the log goes to stderr, or to `.moot/moot.log` in a project. With `--demo` it goes only to stderr.

`metrics` opens a separate port for [Prometheus](release.md#prometheus). It is off by default. In a project it needs an address of this machine.

- **Beside the table:** `--config` and `MOOT_CONFIG` say which file. `--demo` has no variable and no key, reads no file, and takes options and variables as today; with `--config` it is a usage error. `MOOT_TEST_*` stay in debug builds only.
- `serve` has every option. `config`, `setup-link`, `sign-in-link`, and later `status` (M5.3-06) and `backup` (M6), have `--config` and `--data`; the two links also `--addr` and `--url`.
- **An empty variable counts as not set**, as `${NAME:-}` in a compose file gives. **But not `MOOT_DATA` and `MOOT_CONFIG`: those stop moot**. Else `MOOT_DATA="$DIR" moot serve` with a forgotten `DIR` opens the real data. An option that is typed and empty is an error too, and so is a variable that is not UTF-8.
- **`addr`** may have an IPv6 address without brackets, as in 0.7.0: `:::8484` is `[::]:8484`. `fe80::1%en0:8484` works too.
- **Sizes** may have small letters and a space: `100mb`, `1 GB`.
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

- **Row 2:** `moot serve --data /tmp/try` must not take the `url`, the login provider and the log file of the real one. Only what is typed does this. `MOOT_DATA` is a variable like the others: it beats `data` in the file, and the file still counts. The unit for systemd and the image both set it, so else a new `/etc/moot/config.toml` would do nothing there, and nobody would hear why.
- **`--config` says which file, and no more.** The image sets `MOOT_DATA=/data`; `serve --config /config/moot.toml` with only `url` in it stays on `/data`. Without `data` anywhere it is the usual folder: another file is no other moot. The log at the start and `moot config` name the folder.
- `--config` with the file of a `.moot` is an error: "Go to that folder, and leave --config out." Also when the path gets there by a link or by `..`. It would take the port of the project and the data of the machine.

**`MOOT_DATA` in a project.** In 0.5.0 it comes before `.moot`, but only for `serve`, `setup-link` and `sign-in-link`. So in one shell `moot status` said "Nobody has set it up yet. moot setup-link makes the link", and `moot setup-link` then made one for **the other server**. If `.moot` came first, a script with `MOOT_DATA=/srv/team moot serve` would start the wrong server, and `moot backup` would copy it and say that all is well. **So moot does not guess.** `serve`, `setup-link`, `sign-in-link`, `backup` and `config` stop with exit 2 when `MOOT_CONFIG` is set, or `MOOT_DATA` names another folder than that of the project:

```
This folder has a moot of its own, and MOOT_DATA names "/srv/team". Say which one you mean:
--data "/srv/team", or for this folder: env -u MOOT_DATA moot …
```

`init`, `start`, `stop`, `status` and `logs` are about the `.moot` and nothing else, so they go on and say nothing.

**The other variables in a project** are passed over. Only `serve` and `config` say so: "In a project variables do not count, so moot passes over MOOT_URL. Type it: --url". It names only options that there are, and `config` has none of these. `start` takes all variables of the table away, so nothing of this comes into `moot.log`, and the secret is not in the environment of a program in the background.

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
| Kubernetes (M5.5) | the same, from a ConfigMap | the chart mounts it |
| a project | `.moot/config.toml` | |
| Cloudflare (M5.5) | none: variables and its own secrets | |

- **The same two places on every system**, so moot does not have to know how it was installed. moot finds them by itself, so `MOOT_CONFIG` stands in no file of ours.
- **moot does not read `XDG_CONFIG_HOME` here**, though it does for `logins.json`: one that is set in a shell does not reach the service of Homebrew, and the service and your terminal must see one file. When there is a `$XDG_CONFIG_HOME/moot/config.toml` and it is another file than the one that counts, `serve` and `config` say that it is not read, and where moot looks. Only in row 5: in the others somebody has said which file, or stands in a project.
- **`/etc/moot/config.toml` counts for every user of the machine.** Who is not root there and wants to try moot types `moot serve --data <folder>`. The error when that file cannot be read says it, and so does the one when its data folder cannot be written, as today.
- **The gain for Homebrew:** its service has no options, and today `MOOT_URL` stands in a file that only the service reads, so `moot setup-link` in a terminal needs `--url` or makes a link for `localhost`. With the file both know it. With systemd `moot setup-link` as root needs nothing any more, when the file has `data`.
- **What our image, unit and formula set beats the file**, like any variable. Whenever a variable beats a line that says something else, the start has one line: "MOOT_LOG_FILE counts, and not log_file in line 4 of …". The same value in other words is no reason, such as `50MB` and `50000000`. What is typed beats both, and then moot says nothing.
- `/etc/moot.env` and `~/.homebrew/services/moot.env` go on working, and the unit of 0.5.0 finds `/etc/moot/config.toml` as it is.
- **`serve` names the file it read,** in its first line: `server.starting … place="settings in /etc/moot/config.toml, data in /var/lib/moot"`. Without a file it says only the data. After that line stands what looks wrong, one line of `server.setting` for each: [the names](#4-moot-config), what [others can read or write](#5-secrets), and what this page says above. A usual start has none.
- **When moot may not even see the folder for it** it says so in one line and goes on: with `ProtectHome=yes` in a unit of one's own nobody can look into the home folder, and who has only variables has no file there.
- **A file that is there and cannot be read stops moot.** So does one that `--config` or `MOOT_CONFIG` names and that is not there, a folder in its place (Docker makes one when the file is missing on the host), and one over 64 KB.

## 4. `moot config`

It has `--config` and `--data`, it starts nothing and writes nothing. What it prints is a file that says the same:

```
# /etc/moot/config.toml
# For a moot that is started from this terminal. One that runs can have others.
# addr = "127.0.0.1:8484"                        # default
data = "/var/lib/moot"                           # line 2
url = "https://chat.example.com"                 # line 3
max_upload = "100MB"                             # MOOT_MAX_UPLOAD
# oidc_client_secret_file                        # MOOT_OIDC_CLIENT_SECRET, not shown
# oidc_name                                      # not set
```

(Shortened. It has all of them.) From M5.3-06 the second line also says `moot server check`, which shows those of the one that runs.

- **The second line is there because a terminal does not have the variables of a service:** not those of `moot.env`, of the unit or of the formula. When a server holds `moot.lock` in that data folder, stderr says so once more: "A moot runs there. It can have other settings."
- **The data folder is always shown**, also when it is the default. In a project `data` and `log_file` are comments, because its file may not have them.
- **It is a way to begin a file:** `moot config > new.toml`, look at it, then move it to its place. Not straight into the file that moot reads: the shell empties that first. Defaults are comments, so who copies them does not freeze them.
- Control characters, and signs that turn the direction, are written as TOML writes them, `\u001B`. So a variable cannot do anything to the terminal.

**It checks a file before one uses it:** exit 0, or 2 with all that is wrong, also when one of the lines is no TOML:

```
new.toml, line 1: "adress" is no setting. Did you mean addr?
new.toml, line 2: max_upload: write the value in quotes
new.toml, line 3: this is no TOML: invalid float, expected nothing. A line looks like this: addr = "127.0.0.1:8484"
new.toml, line 4: "datta" is no setting. Did you mean data?
```

**So the pages write every restart after a change like this.** A wrong file then never stops a server that runs:

| | |
|---|---|
| Homebrew | `moot config --config ~/.config/moot/config.toml > /dev/null && brew services restart moot` |
| systemd | `moot config --config /etc/moot/config.toml > /dev/null && systemctl restart moot` |
| Docker | `docker compose run --rm --no-deps moot config > /dev/null && docker compose restart moot` |
| Docker without compose | `docker run --rm -v "$PWD/config.toml:/etc/moot/config.toml:ro" ghcr.io/helico-tech/moot config > /dev/null && docker restart moot` |

`--config` is there because in a project folder `moot config` is about the project. With Docker it is a container of its own: it has the same variables and sees the file as it is now. With Homebrew and systemd the check does not see a wrong value in `moot.env`: one reason more to use the file.

- **After a restart with a wrong file** `serve` prints the same lines and ends with exit 2, and `start` too. The unit for systemd has `RestartPreventExitStatus=2`, so it does not try for ever. With Homebrew launchd tries again every 10 seconds ([`man launchd.plist`](https://www.manpagez.com/man/5/launchd.plist/)) and there is no chat. The reason is in the file where launchd puts stderr, one more time with each try: some 8,600 lines a day for one mistake. Release 5 names that file in its row for reading the log: "When moot does not start, look here". `keep_alive successful_exit: false` does not help, because 2 is no success, and 0 for a wrong file would tell every script that all is well.
- **The nearest name:** one typing mistake or two, then a name that is a part of the other (`log_level`, `upload`), then one that begins alike (`adress`). When none is near, it lists all. What it repeats out of a file has no control characters.
- A `MOOT_…` variable that is no setting is listed at the end. `serve` warns when it has a typing mistake (`MOOT_ADRR`, and `MOOT_CONFG` too), and only then, because of Kubernetes: `MOOT_PORT_8484_TCP_ADDR` contains `addr`. It is never an error.
- It is about files on this machine, before there is a server. So it is a command and no operation, one more in the closed list of contract 1.
- **What the server that runs has:** [`server.check`](log.md#five-operations) (M5.3-06) gets `settings`: the file, and for each setting that is not the default its name and where it came from. No values: they have addresses, and people paste that text into a bug report. So the web app, the command line and MCP show it alike.

**While moot runs nothing changes.** The file is read once, at the start. A new value needs a restart; the chart does it by itself. Only the log can be louder for a while, with `moot server set-log` (M5.3-06).

## 5. Secrets

There is one, that of the login provider.

- **Never an option:** everybody on the machine can read those. **Never in `config.toml`:** so that file has no secret, and one can show it, paste it and put it in git. `oidc_client_secret = "…"` there is an error that says what to do.
- `oidc_client_secret_file` names a file that has it: as key, as option, and as `MOOT_OIDC_CLIENT_SECRET_FILE`. That is how [Docker](https://docs.docker.com/compose/how-tos/use-secrets/) and Kubernetes hand them out. White space at its end does not count.
- **With Docker compose the file must belong to the user 10001.** For a secret with `file:` compose mounts the file as it is, and `uid`, `gid` and `mode` are [silently ignored](https://docs.docker.com/reference/compose-file/container-spec/#secrets). So one of 0600 that is yours cannot be read in the container. The example has the line: `sudo chown 10001 oidc-secret && sudo chmod 400 oidc-secret`.
- **When moot cannot read the file it stops** and says as which user it runs, in the words that it has for the data folder: "moot cannot read /run/secrets/oidc. It runs as the user moot (10001). Give the file to that user."
- **When there is no such file**, moot says so and does not repeat what stands there, wherever it stands: it can be the secret itself. The names of the two variables differ only in `_FILE`, and in `config.toml` a secret can begin with `/` like a path.
- `MOOT_OIDC_CLIENT_SECRET` of 0.7.0 stays, and Cloudflare needs it. Both variables at once are an error.
- **When others can read that file, moot warns and starts.** Kubernetes gives such a file 0644 [if nobody says otherwise](https://kubernetes.io/docs/tasks/inject-data-application/distribute-credentials-secure/), so to refuse would break the usual way. Below `/run/secrets` it says nothing: in a container there are no others. The same warning when others can write `config.toml`, but not in a project, where nobody else can look into `.moot`.
- With systemd: `LoadCredential=oidc:/etc/moot/oidc-secret` in the unit, where it stands with a `#` in front because systemd starts nothing when that file is missing, and `/run/credentials/moot.service/oidc` as the path. The file itself stays 0600 of root.
- Only `serve` needs it. `moot config` looks whether it can be read. When it cannot, because you are not who runs moot, it says so and that is no error. The same below `/run/credentials`, which is there only while the service runs.

## 6. A project

`.moot/config.toml` in place of `.moot/settings`. `moot init` writes it, with `addr`.

**What came with somebody else's files** can choose the port, the size of uploads and how much is logged. It cannot make moot listen to the network, write elsewhere or send anything:

- `addr` and `metrics` must be loopback addresses with a port. `addr` must be there.
- No `url`, `data`, `log_file` or `oidc_*`. The last would be the worst: a file that you own as `oidc_client_secret_file`, and an issuer that gets what is in it.
- All other rules of "What moot trusts" stay. A typed option counts: you typed it.

**`settings` of 0.5.0 goes on working.** Without a `config.toml` moot reads it as before: one name, `MOOT_ADDR`, by the same rules. moot changes and removes nothing there.

- `moot init` writes `config.toml` only where neither of the two is.
- When both are there, `config.toml` counts, and `settings` is not read.
- Who wants more than the port makes a `config.toml` with the same `addr`. Without `addr` it is an error, and when `settings` is there the error has its line: "addr is missing. settings has it: addr = "127.0.0.1:20417"". So nobody gets another port by accident, which would break the links in messages.
- **Going back** to 0.7.0 as in release 8 then finds what it knows. Not in a project that 0.8.0 made: 0.7.0 needs a `settings` there with that port, `MOOT_ADDR=127.0.0.1:20417`. [Release 8](release.md#upgrades) says so.

## 7. File or database

**What somebody with the stolen session of an admin must not be able to change is in the file. Everything else is in the database and is an operation**, the same in the web app, the command line and MCP.

So the file has where moot listens, writes and sends, who it lets in, and how much of the disk it takes. Names, roles, workspaces, invites and webhooks are operations. **Nothing is in both.** `server.set_log` is no exception: it can only add, and ends by itself. So no new operation comes out of this design.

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
