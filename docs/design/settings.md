# Settings

What a host can set, where it stands, and which one counts. Why it is so: [ADR 0010](../adr/0010-settings.md), and [the plan](../../work/config.md)
with what was tried and how others do it. The sections have the numbers that they have there, so 6, 8 and 9 are missing.

[ADR 0014](../adr/0014-startup-settings.md) defines the 0.10.0 changes to storage, command scope and secret handling. For older installations use the [0.9.0 reference](https://github.com/helico-tech/moot/blob/v0.9.0/docs/configuration.md).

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
    addr: Addr, "host:port", "127.0.0.1:8484", "127.0.0.1:9000";
    /// The most that one file can have
    max_upload: Size, "size", "50MB", "100MB";
    /// The file with the secret that the login provider gave
    oidc_client_secret: Option<Secret>, "file", "", "~/.config/moot/oidc-secret", secret;
}
```

A file setting has a check, what to write, a default and an example. A secret has a mark of its own. Copy the file below, take the `#` away before a line and change it. The rows under `@environment` have no file key or option. `just gen` writes both the file and the table of those variables.

<!-- just gen: the settings -->
```toml
# Where moot listens. Without it 127.0.0.1:8484.
#addr = "127.0.0.1:9000"

# The folder for local data and uploads in progress. Without it that of the system.
#data = "/srv/moot"

# The address that people open, when HTTPS is in front.
#url = "https://chat.example.com"

# The most that one file can have. Without it 50MB.
#max_upload = "100MB"

# The login provider, to the letter as it writes its own address.
#oidc_issuer = "https://id.example.com"

# What the login provider calls this moot.
#oidc_client_id = "moot"

# The file with the secret that the login provider gave.
# Instead of a file, supply the contents in MOOT_OIDC_CLIENT_SECRET.
#oidc_client_secret_file = "~/.config/moot/oidc-secret"

# What stands on the button, after "Sign in with".
#oidc_name = "Harbour ID"

# How much the log says: error, warn, info or debug, for all of it or for a part. Without it info.
#log = "info,push=debug"

# How a line of the log looks: text for people, json for a program that reads it. Without it text.
#log_format = "json"

# Where moot writes the log instead of stderr, or beside it at a terminal.
#log_file = "/var/log/moot/moot.log"

# How much room all five files of the log may take together, from 5MB to 100GB. Without it 50MB.
#log_size = "100MB"

# From how long an answer takes the log says that it was slow: a time, or off. Without it 1s.
#log_slow = "200ms"

# Where Prometheus can read /metrics, on a separate port. Off unless set.
#metrics = "127.0.0.1:9464"

# Where moot keeps records. Without it sqlite.
#database = "postgres"

# The file with the connection URL for Postgres.
# Instead of a file, supply the contents in MOOT_POSTGRES_URL.
#postgres_url_file = "/run/secrets/postgres-url"

# Where moot keeps uploads. Without it local.
# For remote uploads, choose one provider and one credential method.
#uploads = "s3"

# A prefix for this server's remote uploads.
#upload_prefix = "team-chat"

# The private AWS S3 bucket.
#s3_bucket = "example-team-uploads"

# The AWS region of the S3 bucket.
# The provider's AWS_REGION also sets this.
#s3_region = "eu-west-1"

# The file with the AWS access key ID.
# Instead of a file, supply the contents in MOOT_S3_ACCESS_KEY_ID or AWS_ACCESS_KEY_ID.
#s3_access_key_id_file = "/run/secrets/aws-id"

# AWS secret access key file.
# Instead of a file, supply the contents in MOOT_S3_SECRET_ACCESS_KEY or AWS_SECRET_ACCESS_KEY.
#s3_secret_access_key_file = "/run/secrets/aws-key"

# The file with the AWS session token.
# Instead of a file, supply the contents in MOOT_S3_SESSION_TOKEN or AWS_SESSION_TOKEN.
#s3_session_token_file = "/run/secrets/aws-session"

# The AWS role for workload identity.
# The provider's AWS_ROLE_ARN also sets this.
#s3_role_arn = "arn:aws:iam::000000000000:role/not-a-real-role"

# The renewable AWS web identity token file.
# The provider's AWS_WEB_IDENTITY_TOKEN_FILE also sets this.
#s3_web_identity_token_file = "/run/secrets/aws-token"

# The private Azure Blob Storage container.
#azure_container = "team-uploads"

# The Azure account that owns the container.
# The provider's AZURE_STORAGE_ACCOUNT_NAME also sets this.
#azure_storage_account_name = "exampleteam"

# Azure account key file.
# Instead of a file, supply the contents in MOOT_AZURE_STORAGE_ACCOUNT_KEY or AZURE_STORAGE_ACCOUNT_KEY.
#azure_storage_account_key_file = "/run/secrets/azure-key"

# The tenant for Azure workload identity.
# The provider's AZURE_TENANT_ID also sets this.
#azure_tenant_id = "example.onmicrosoft.com"

# The client for Azure workload identity.
# The provider's AZURE_CLIENT_ID also sets this.
#azure_client_id = "not-a-real-client"

# The renewable Azure federated token file.
# The provider's AZURE_FEDERATED_TOKEN_FILE also sets this.
#azure_federated_token_file = "/run/secrets/azure-token"
```

| First-start variable | What to set |
|---|---|
| `MOOT_POSTGRES_INIT` | Set to `1` on the first start only, to create moot's schemas in Postgres. |
| `MOOT_UPLOAD_INIT` | Set to `1` on the first start only, to claim an empty prefix for remote uploads. |
<!-- end -->

Choose the database and uploads separately. Use `database` and `uploads` in `config.toml`, `MOOT_DATABASE` and `MOOT_UPLOADS` in the environment or `--database` and `--uploads` on the command line. A wrong setting stops moot. It does not fall back to local storage. Changing the settings does not move records or uploads ([ADR 0011](../adr/0011-configurable-storage.md)).

- **SQLite** needs no settings. For SQLite, leave all Postgres settings unset.
- **Postgres** needs `database = "postgres"`. Set `postgres_url_file` or supply `MOOT_POSTGRES_URL` as a secret. The URL must name one host, a database and a user. Network connections use verified TLS. For a new server, provide an empty database and set `MOOT_POSTGRES_INIT=1` for the first `moot serve` only. Remove it before restarting. Give `setup-link` and `sign-in-link` the same database choice and URL as the server.
- **Remote uploads** need the provider's credentials as secrets or its workload identity. See [Remote uploads](#6-remote-uploads).

The login provider needs all four or none. With some of them moot stops and names what is missing.

`log`, `log_format`, `log_file`, `log_size` and `log_slow`: what each value does is in [log.md](log.md#2-the-settings). Without `log_file` the log goes to stderr. With `--demo` it goes only to stderr.

`metrics` opens a separate port for [Prometheus](release.md#prometheus). It is off by default.

- **Beside the table:** `--config` and `MOOT_CONFIG` say which file. `--demo` reads no settings file. It rejects `--config`, storage and login provider flags and ignores inherited storage and login provider settings. `MOOT_TEST_*` stay in debug builds only.
- `serve` and `config` accept all ordinary options. `setup-link` and `sign-in-link` accept `--config`, `--data`, `--addr`, `--url`, `--database` and `--postgres-url-file`. The links ignore initialization variables. `--data` does not cancel an inherited database selection.
- **An empty variable counts as not set**, as `${NAME:-}` in a compose file gives. **But not `MOOT_DATA`, `MOOT_CONFIG` or the selected storage settings: those stop moot**. Else `MOOT_DATA="$DIR" moot serve` with a forgotten `DIR` opens the real data. An option that is typed and empty is an error too, and so is a variable that is not UTF-8.
- **`addr`** may have an IPv6 address without brackets, as in 0.7.0: `:::8484` is `[::]:8484`. `fe80::1%en0:8484` works too. With `127.0.0.1:0` the system picks a free port. For a link, pass `--addr` with the actual port or set `url`.
- **Sizes** may have small letters and a space: `100mb`, `1 GB`.
- **No setting is ever called `port`, `host` or `version`, or ends in `_port`.** Kubernetes puts `MOOT_PORT=tcp://10.0.0.11:8484` into each pod beside a Service called `moot` ([manual](https://kubernetes.io/docs/concepts/services-networking/service/#environment-variables)). A test holds the names against that list.

## 3. The order

**First: which file?** The first row that fits. There is never a second file. moot does not look in the working folder or its parents.

| | When | The file |
|---|---|---|
| 1 | `--config` is typed | that one |
| 2 | `--data` is typed, without `--config` | none |
| 3 | `MOOT_CONFIG` is set | that one |
| 4 | else | the machine's: `~/.config/moot/config.toml`, else `/etc/moot/config.toml`, else none |

**Then each file setting, `data` too:** option, variable, file, default. The environment-only settings count even when no file is read. The demo ignores the storage variables and keeps records and uploads in memory.

- **Row 2:** `moot serve --data /tmp/try` must not take the `url`, the login provider and the log file of the real one. Only what is typed does this. `MOOT_DATA` is a variable like the others: it beats `data` in the file, and the file still counts. The unit for systemd and the image both set it, so else a new `/etc/moot/config.toml` would do nothing there, and nobody would hear why.
- **`--config` says which file, and no more.** The image sets `MOOT_DATA=/data`; `serve --config /config/moot.toml` with only `url` in it stays on `/data`. Without `data` anywhere it is the usual folder: another file is no other moot. The log at the start and `moot config` name the folder.
- In Docker, `docker exec moot moot setup-link` needs no option. Adding `--data` would skip the mounted settings file, including its `url`.

### Where the file is

| Installed with | File | What we set |
|---|---|---|
| Homebrew; by hand on Mac and Linux | `~/.config/moot/config.toml` | the formula: `MOOT_LOG_FILE` |
| systemd | `/etc/moot/config.toml` | the unit: `MOOT_DATA`, as today |
| Docker | `/etc/moot/config.toml`, mounted | the image: `MOOT_ADDR` and `MOOT_DATA`, as today |
| Kubernetes (M5.5) | the same, from a ConfigMap | the chart mounts it |
| Cloudflare (M5.5) | none: variables and its own secrets | |

- **The same two places on every system**, so moot does not have to know how it was installed. moot finds them by itself, so `MOOT_CONFIG` stands in no file of ours.
- **moot does not read `XDG_CONFIG_HOME` here**, though it does for `logins.json`: one that is set in a shell does not reach the service of Homebrew, and the service and your terminal must see one file. When there is a `$XDG_CONFIG_HOME/moot/config.toml` and it is another file than the one that counts, `serve` and `config` say that it is not read, and where moot looks. Only in row 4: in the others somebody has said which file to read, or to read none.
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

(Shortened.) Even with `--config`, `moot config` checks the database settings without connecting. It names the variables that are set, never their values. For uploads it shows only the choice of storage, never the prefix, bucket, container or credentials. `moot server check` shows which settings the running server uses, without their values.

- **The second line is there because a terminal does not have the variables of a service:** not those of `moot.env`, of the unit or of the formula. When a server holds `moot.lock` in that data folder, stderr says so once more: "A moot runs there. It can have other settings."
- **The data folder is always shown**, also when it is the default.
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

With `--config` the check fails if that file is missing. With Docker it is a container of its own: it has the same variables and sees the file as it is now. With Homebrew and systemd the check does not see a wrong value in `moot.env`: one reason more to use the file.

- **After a restart with a wrong file** `serve` prints the same lines and ends with exit 2. The unit for systemd has `RestartPreventExitStatus=2`, so it does not try for ever. With Homebrew launchd tries again every 10 seconds ([`man launchd.plist`](https://www.manpagez.com/man/5/launchd.plist/)) and there is no chat. The reason is in the file where launchd puts stderr, one more time with each try: some 8,600 lines a day for one mistake. Release 5 names that file in its row for reading the log: "When moot does not start, look here". `keep_alive successful_exit: false` does not help, because 2 is no success, and 0 for a wrong file would tell every script that all is well.
- **The nearest name:** one typing mistake or two, then a name that is a part of the other (`log_level`, `upload`), then one that begins alike (`adress`). When none is near, it lists all. What it repeats out of a file has no control characters.
- A `MOOT_…` variable that is no setting is listed at the end. `serve` warns when it has a typing mistake (`MOOT_ADRR`, and `MOOT_CONFG` too), and only then, because of Kubernetes: `MOOT_PORT_8484_TCP_ADDR` contains `addr`. It is never an error.
- It is about files on this machine, before there is a server. So it is a command and no operation, one more in the closed list of contract 1.
- **What the server that runs has:** [`server.check`](log.md#five-operations) shows `settings`: the file, and for each setting that is not the default its name and where it came from. No values: they have addresses, and people paste that text into a bug report. So the web app, the command line and MCP show it alike.

**While moot runs nothing changes.** The file is read once, at the start. A new value needs a restart; the chart does it by itself. Only the log can be louder for a while, with `moot server set-log`.

## 5. Secrets

Use a file for the login provider secret, Postgres URL or upload keys. Only the path goes in TOML or a flag. For direct environment values, drop `_FILE`. The [reference](../configuration.md) also lists provider aliases. If the environment wins, aliases must agree and a direct value conflicts with a file variable. A file flag wins over both.

- **Never an option:** everybody on the machine can read those. **Never in `config.toml`:** so that file has no secret, and one can show it, paste it and put it in git. `oidc_client_secret = "…"` there is an error that says what to do.
- `oidc_client_secret_file` names a file that has it: as key, as option, and as `MOOT_OIDC_CLIENT_SECRET_FILE`. That is how [Docker](https://docs.docker.com/compose/how-tos/use-secrets/) and Kubernetes hand them out. White space at its end does not count.
- **With Docker compose the file must belong to the user 10001.** For a secret with `file:` compose mounts the file as it is, and `uid`, `gid` and `mode` are [silently ignored](https://docs.docker.com/reference/compose-file/container-spec/#secrets). So one of 0600 that is yours cannot be read in the container. The example has the line: `sudo chown 10001 oidc-secret && sudo chmod 400 oidc-secret`.
- **When moot cannot read the file it stops** and says as which user it runs, in the words that it has for the data folder: "moot cannot read /run/secrets/oidc. It runs as the user moot (10001). Give the file to that user."
- **When there is no such file**, moot says so and does not repeat what stands there, wherever it stands: it can be the secret itself. The names of the two variables differ only in `_FILE`, and in `config.toml` a secret can begin with `/` like a path.
- `MOOT_OIDC_CLIENT_SECRET` of 0.7.0 stays, and Cloudflare needs it. Both variables at once are an error.
- **When others can read that file, moot warns and starts.** Kubernetes gives such a file 0644 [if nobody says otherwise](https://kubernetes.io/docs/tasks/inject-data-application/distribute-credentials-secure/), so to refuse would break the usual way. Below `/run/secrets` it says nothing: in a container there are no others. moot also warns when everybody can write `config.toml`.
- With systemd: `LoadCredential=oidc:/etc/moot/oidc-secret` in the unit, where it stands with a `#` in front because systemd starts nothing when that file is missing, and `/run/credentials/moot.service/oidc` as the path. The file itself stays 0600 of root.
- `moot config` must be able to read each selected secret file, just like `serve`. Run it with the same credentials and mounts. The service’s `/run/credentials` directory may not exist in your shell. Link commands only need the database secret.

### Choosing storage for a new server

The same binary includes both databases and all three upload stores. Run one `moot serve` process. Choose where to keep records and where to keep uploaded bytes separately. Leave both settings unset for SQLite and local files.

| Records (`MOOT_DATABASE`) | Uploads (`MOOT_UPLOADS`) | What must survive a restart |
|---|---|---|
| `sqlite` | `local` | The data folder, including its workspace folders |
| `sqlite` | `s3` or `azure` | The data folder and the private upload prefix |
| `postgres` | `local` | The Postgres database and the original data folder |
| `postgres` | `s3` or `azure` | The Postgres database and the private upload prefix |

A temporary data folder still needs space for uploads in progress. Keep configuration, credentials and any logs you need separately. Changing the settings does not move data between stores.

**Backup and restore are up to you.** Use the tools for SQLite or Postgres and for local files, S3 or Azure Blob Storage. Keep records and uploads from the same point in time, including the whole private prefix for remote uploads. A database dump alone does not include the files. Test that you can recover both.

If startup fails, check the selected database, the data folder and the upload destination before making changes. For an existing installation, restore the original settings and access to those resources. Do not set an initialization flag to get past a missing database or an ownership error. If another server holds the lock, stop it before starting a replacement.

### Using Postgres

Use a dedicated **Postgres 17** database with UTF-8 encoding. The role needs permission to create schemas and must keep
ownership of them. Use a direct connection: transaction pooling can move the session that holds the server lock.
A network URL such as `postgresql://moot@db.example.com/moot` uses TLS with a trusted certificate for that host.
Supply the full URL as a secret. For a private local socket, use a directory only the service user can access, for
example `postgresql:///moot?user=moot&host=/run/moot-db&sslmode=disable`.

Only `serve` creates schemas. It refuses to open a missing server schema without `MOOT_POSTGRES_INIT=1`. Keep that
setting out of normal restarts. Stop the old process before upgrading. Losing the lock or an uncertain commit means
moot stops rather than risk showing an incomplete stream. Restart it with the same settings.

With local uploads, keep the original data directory, including `postgres.instance`. With remote uploads the directory
can be temporary. Changing the database selection does not migrate a team. Back up the database and uploads together.

## 6. Remote uploads

The default is local files. The remote adapters are experimental. We tested the S3 API with RustFS and the Azure Blob API with Azurite in Docker, using both SQLite and Postgres. We have not verified hosted AWS or Azure services, workload identity or credential renewal. Do not switch an existing server to remote uploads or change its target. There is no migration tool.

For a **new server**, create a private bucket or container. Reserve an empty prefix such as `team-chat` inside it. Set `MOOT_UPLOAD_PREFIX=team-chat` and choose one row. Give the service one form of credentials, not both. Inject secrets through the process manager, never as command arguments or in the repository.

| Uploads | Destination | Injected credentials | Workload identity |
|---|---|---|---|
| `MOOT_UPLOADS=s3` | `MOOT_S3_BUCKET`, `AWS_REGION` | `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, optionally `AWS_SESSION_TOKEN` | `AWS_ROLE_ARN`, `AWS_WEB_IDENTITY_TOKEN_FILE` |
| `MOOT_UPLOADS=azure` | `MOOT_AZURE_CONTAINER`, `AZURE_STORAGE_ACCOUNT_NAME` | `AZURE_STORAGE_ACCOUNT_KEY` | `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_FEDERATED_TOKEN_FILE` |

Use the provider's own HTTPS endpoints. A token file must be readable by the service user. Prefer an identity limited to listing, reading, writing and deleting objects under the chosen prefix. Allow multipart uploads and aborts. For S3, set a lifecycle rule to abort unfinished multipart uploads. Do not expire live objects or the `owner` marker. Provider snapshots, version history and soft deletes can keep old data after moot deletes a file.

1. Run `moot config` in the same environment. It checks the settings, not the network or permissions.
2. For the first `moot serve` only, also set `MOOT_UPLOAD_INIT=1`. Moot checks that the prefix is empty and writes an ownership marker. If interrupted, retry with the same database and destination.
3. Remove `MOOT_UPLOAD_INIT` and restart. Keep the database: it identifies the owner. A missing or mismatched marker stops startup. Never repair that by copying another server's marker.

The database and uploaded bytes are separate. With SQLite, keep the data volume even if the bytes are remote. Allow space for uploads in progress: moot stages each locally before sending it. The bucket is never a download URL.

**Provider checks.** Only with permission, use the [test-only destination variables](testing.md#storage-through-the-binary) and a fresh private `moot-test-` prefix. For this test set `TEST_MOOT_STORAGE_CASE=attachment_s3` or `TEST_MOOT_STORAGE_CASE=attachment_azure`. For each credential mode run `cargo test -p moot-server --test it -- --ignored --exact files::private_attachment_on_a_remote_service`. This writes real objects and leaves a marker. Remove only objects confirmed to belong to that run. Never delete a prefix rejected as occupied or mismatched. Also check multipart transfers and identity renewal before shipping.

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
| All options of `serve` at `moot config` | Nobody types fourteen options to see them printed |
| Encrypted secrets, Vault | A file is what all of them can give |
| A password for the file in git | There is no secret in it |
