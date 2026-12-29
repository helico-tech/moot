# Settings

What a host can set, where it stands, and which one counts. Why it is so: [ADR 0010](../adr/0010-settings.md), and [the plan](../../work/config.md)
with what was tried and how others do it. The sections keep the plan’s numbering, with section 6 now for remote uploads.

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

- **For ordinary settings**, replace `_` in the key with `-` and add `--` for the option. Use capitals and add `MOOT_` for the variable. For example: `s3_region`, `--s3-region`, `MOOT_S3_REGION`. Keep all keys at the top level.
- **A value is text in quotes**, and goes through the same check in all three forms. A whole number may stand without quotes.
- **A path in the file is whole**, from `/` or `~/` on. A service has another working folder than you.
- There is nothing to put together in it: no `${NAME}`, no file that names another one.

## 2. The table

`just gen` writes the example and first-start controls below from `crates/moot-server/src/settings.rs`. `crates/moot/src/config.rs` chooses and reads the file. Copy the TOML and remove the `#` before the settings you want to change. For [secrets](#5-secrets), only file paths belong here.

<!-- just gen: the settings -->
```toml
# Where moot listens. Without it 127.0.0.1:8484.
#addr = "127.0.0.1:9000"

# Local data and uploads in progress. --data skips file discovery but does not override an inherited database. Without it that of the system.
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

| First-start switch on `serve` | Or set | What it does |
|---|---|---|
| `--postgres-init` | `MOOT_POSTGRES_INIT=1` | Create moot's schemas in a new Postgres database on the first start only. |
| `--upload-init` | `MOOT_UPLOAD_INIT=1` | Claim an empty prefix for remote uploads on the first start only. |
<!-- end -->

Choose the database and uploads separately. Use `database` and `uploads` in `config.toml`, `MOOT_DATABASE` and `MOOT_UPLOADS` in the environment or `--database` and `--uploads` on the command line. A wrong setting stops moot. It does not fall back to local storage. Changing the settings does not move records or uploads ([ADR 0011](../adr/0011-configurable-storage.md)).

- **SQLite** needs no settings. For SQLite, leave all Postgres settings unset.
- **[Postgres](#using-postgres)** needs `database = "postgres"`. Set `postgres_url_file` or supply `MOOT_POSTGRES_URL` as a secret. The URL must name one host, a database and a user.
- **Remote uploads** need the provider's credentials as secrets or its workload identity. See [Remote uploads](#6-remote-uploads).

The login provider needs all four or none. With some of them moot stops and names what is missing.

`log`, `log_format`, `log_file`, `log_size` and `log_slow`: what each value does is in [log.md](log.md#2-the-settings). Without `log_file` the log goes to stderr. With `--demo` it goes only to stderr.

`metrics` opens a separate port for [Prometheus](release.md#prometheus). It is off by default.

- `serve` and `config` accept `--config` and all ordinary options. `setup-link` and `sign-in-link` accept only `--config`, `--data`, `--addr`, `--url`, `--database` and `--postgres-url-file` for settings. Give them the same database, credentials and public URL as the server. They check the file but need no upload or login provider secrets.
- **First start only:** `--postgres-init` and `--upload-init` are switches for `moot serve`, never TOML keys. You can also use `MOOT_POSTGRES_INIT=1` and `MOOT_UPLOAD_INIT=1`. Each flag works alongside its variable set to `1`. Any other value, including an empty one, stops startup even with the flag. `moot config` checks the variables without initializing anything. Link commands ignore them. Remove both forms before restarting.
- **`serve --demo`** reads no settings file and keeps records and uploads in memory. It rejects `--config`, storage, first-start and login provider flags. It ignores their environment variables without reading secret files. `MOOT_TEST_*` stay in debug builds only.
- **An empty variable counts as unset**, except for `MOOT_DATA`, `MOOT_CONFIG`, storage settings and first-start controls. Those fail when read with an empty value. An empty option or a variable that is not UTF-8 is an error too.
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

**Then each file setting, `data` too:** option, variable, file, default. moot checks each line in the file even when an option or variable overrides it. It checks combinations on the values that count.

- **Row 2:** `--data` without `--config` skips the file, not the environment. It does not cancel an inherited Postgres or remote upload selection. Check the environment before trying a new data folder. `MOOT_DATA` overrides `data` without skipping file discovery.
- **`--config` says which file, and no more.** The image sets `MOOT_DATA=/data`; `serve --config /config/moot.toml` with only `url` in it stays on `/data`. Without `data` anywhere it is the usual folder: another file is no other moot. The log at the start and `moot config` name the folder.
- In Docker, `docker exec moot moot setup-link` needs no option. Adding `--data` would skip the mounted settings file, including its `url`.

### Where the file is

| Installed with | File | What we set |
|---|---|---|
| Homebrew; by hand on Mac and Linux | `~/.config/moot/config.toml` | the formula: `MOOT_LOG_FILE` |
| systemd | `/etc/moot/config.toml` | see [the unit and its admin helper](../../deploy/systemd/moot.service) |
| Docker | `/etc/moot/config.toml`, mounted | the image pins `MOOT_ADDR` and `MOOT_DATA` for its port and volume. [Compose](../../deploy/compose/README.md) also sets `MOOT_URL` for Caddy |
| Kubernetes | the same, from a ConfigMap | the [chart](../../deploy/helm/moot/README.md) uses the image settings and supports SQLite and local uploads only |

- **The same two places on every system**, so moot does not have to know how it was installed. moot finds them by itself, so `MOOT_CONFIG` stands in no file of ours.
- **moot does not read `XDG_CONFIG_HOME` here**, though it does for `logins.json`: one that is set in a shell does not reach the service of Homebrew, and the service and your terminal must see one file. When there is a `$XDG_CONFIG_HOME/moot/config.toml` and it is another file than the one that counts, `serve` and `config` say that it is not read, and where moot looks. Only in row 4: in the others somebody has said which file to read, or to read none.
- **`/etc/moot/config.toml` counts for every user of the machine.** Who is not root there and wants to try moot types `moot serve --data <folder>`. The error when that file cannot be read says it, and so does the one when its data folder cannot be written, as today.
- **A service and your terminal can have different variables.** A link command run in a shell does not inherit the service’s environment. Put shared settings in the same file and make the database secret available to both.
- **What our image, unit and formula set beats the file**, like any variable. Whenever a variable beats a line that says something else, the start has one line: "MOOT_LOG_FILE counts, and not log_file in line 4 of …". The same value in other words is no reason, such as `50MB` and `50000000`. What is typed beats both, and then moot says nothing.
- `/etc/moot.env` and `~/.homebrew/services/moot.env` go on working, and the unit of 0.5.0 finds `/etc/moot/config.toml` as it is.
- **`serve` names the file it read,** in its first line: `server.starting … place="settings in /etc/moot/config.toml, data in /var/lib/moot"`. Without a file it says only the data. After that line stands what looks wrong, one line of `server.setting` for each: [the names](#4-moot-config), what [others can read or write](#5-secrets), and what this page says above. A usual start has none.
- **When moot may not even see the folder for it** it says so in one line and goes on: with `ProtectHome=yes` in a unit of one's own nobody can look into the home folder, and who has only variables has no file there.
- **An unreadable, empty or whitespace-only settings file stops moot.** So does a missing file selected by `--config` or `MOOT_CONFIG`, a folder in its place (Docker makes one when the file is missing on the host), or a file over 64 KiB.

## 4. `moot config`

`moot config` checks **this invocation**, not the running service. It reads the settings and selected secret files offline. It never connects to storage or initializes it. Success does not prove that storage is reachable, that the credentials work or that moot owns the destination.

The output shows ordinary values and their sources, including the database, upload destination and secret-file paths. It never shows secret contents. For example (shortened):

```
# Offline check, not a complete export. No storage was contacted or initialized.
# addr = "127.0.0.1:8484"                        # default
data = "/var/lib/moot"                           # line 2
url = "https://chat.example.com"                 # line 3
database = "postgres"                            # --database
# postgres_url_file                              # MOOT_POSTGRES_URL, not shown
uploads = "s3"                                   # MOOT_UPLOADS
upload_prefix = "team-chat"                      # line 8
# Required environment: MOOT_OIDC_CLIENT_SECRET, MOOT_POSTGRES_URL
```

**This is not a complete export.** `# Required environment: NAME, NAME` lists variables that supplied secrets directly. You still need to supply those secrets when starting the server. Defaults are comments. Never redirect output into the file being checked: the shell empties it first.

- When a server holds `moot.lock` in that data folder, stderr says: "A moot runs there. It can have other settings."
- **The data folder is always shown**, also when it is the default.
- Control characters, and signs that turn the direction, are written as TOML writes them, `\u001B`. So a variable cannot do anything to the terminal.

**It checks a file before one uses it:** exit 0, or 2 with all that is wrong, also when one of the lines is no TOML:

```
new.toml, line 1: "adress" is no setting. Did you mean addr?
new.toml, line 2: max_upload: write the value in quotes
new.toml, line 3: this is no TOML: invalid float, expected nothing. A line looks like this: addr = "127.0.0.1:8484"
new.toml, line 4: "datta" is no setting. Did you mean data?
```

**Check before restarting.** Use the same settings, credentials and mounts as the server. For Homebrew, keep settings in the file, not in service-only variables. For the shipped systemd unit run the helper as root.

| | |
|---|---|
| Homebrew | [Check the service settings and run it again](release.md#5-homebrew) |
| systemd | `moot-admin config > /dev/null && systemctl restart moot` |
| Compose | `docker compose run --rm --no-deps moot config > /dev/null && docker compose up --detach --wait --force-recreate moot` |
| Docker | `docker exec moot moot config > /dev/null && docker restart moot` for changes visible inside the container. Recreate it for new mounts or environment changes. |

With `--config` the check fails if that file is missing. If the service uses extra inputs, give the check the same ones. A separate container or a shell outside the service does not automatically have them.

- **After a restart with a wrong file** `serve` prints the same lines and ends with exit 2. The unit for systemd has `RestartPreventExitStatus=2`, so it does not try for ever. With Homebrew launchd tries again every 10 seconds ([`man launchd.plist`](https://www.manpagez.com/man/5/launchd.plist/)) and there is no chat. The reason is in the file where launchd puts stderr, one more time with each try: some 8,600 lines a day for one mistake. Release 5 names that file in its row for reading the log: "When moot does not start, look here". `keep_alive successful_exit: false` does not help, because 2 is no success, and 0 for a wrong file would tell every script that all is well.
- **The nearest name:** one typing mistake or two, then a name that is a part of the other (`log_level`, `upload`), then one that begins alike (`adress`). When none is near, it lists all. What it repeats out of a file has no control characters.
- A `MOOT_…` variable that is no setting is listed at the end. `serve` warns when it has a typing mistake (`MOOT_ADRR`, and `MOOT_CONFG` too), and only then, because of Kubernetes: `MOOT_PORT_8484_TCP_ADDR` contains `addr`. It is never an error.
- It is about files on this machine, before there is a server. So it is a command and no operation, one more in the closed list of contract 1.
- **For the running service**, use [`moot server check`](log.md#five-operations). It reports how the file was chosen and the names and sources of non-default settings, without host paths or setting values.

**While moot runs nothing changes.** The file is read once, at the start. A new value needs a restart; the chart does it by itself. Only the log can be louder for a while, with `moot server set-log`.

## 5. Secrets

Use a file for the login provider secret, Postgres URL or upload keys. Only the path goes in TOML or a flag. For direct environment values, drop `_FILE`. The [reference](../configuration.md) also lists provider aliases. If the environment wins, aliases must agree and a direct value conflicts with a file variable. A file flag wins over both.

- For example, use `oidc_client_secret_file`, `--oidc-client-secret-file` or `MOOT_OIDC_CLIENT_SECRET_FILE` for a path, or `MOOT_OIDC_CLIENT_SECRET` for the contents. A raw secret key or flag is an error.
- A secret must be one nonblank UTF-8 line. moot reads files of up to 64 KiB and trims trailing whitespace. It does not trim direct environment values.
- **With Docker compose the file must belong to the user 10001.** For a secret with `file:` compose mounts the file as it is, and `uid`, `gid` and `mode` are [silently ignored](https://docs.docker.com/reference/compose-file/container-spec/#secrets). So one of 0600 that is yours cannot be read in the container. The example has the line: `sudo chown 10001 oidc-secret && sudo chmod 400 oidc-secret`.
- **When moot cannot read the file it stops** and says as which user it runs, in the words that it has for the data folder: "moot cannot read /run/secrets/oidc. It runs as the user moot (10001). Give the file to that user."
- **When there is no such file**, moot says so and does not repeat what stands there, wherever it stands: it can be the secret itself. The names of the two variables differ only in `_FILE`, and in `config.toml` a secret can begin with `/` like a path.
- **When others can read that file, moot warns and starts.** Kubernetes gives such a file 0644 [if nobody says otherwise](https://kubernetes.io/docs/tasks/inject-data-application/distribute-credentials-secure/), so to refuse would break the usual way. Below `/run/secrets` it says nothing: in a container there are no others. moot also warns when everybody can write `config.toml`.
- With systemd, enable both lines of the credential pair in [the unit](../../deploy/systemd/moot.service). Keep the source file root-only. `%d` selects each unit’s private copy. Do not put `/run/credentials/moot.service` paths in the shared file.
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

For a new empty database, use `moot serve --postgres-init` or set `MOOT_POSTGRES_INIT=1` for the first start only.
Remove the flag or variable before restarting. Stop the old process before upgrading. Losing the lock or an uncertain commit means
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

1. Run `moot config` with the service’s settings, environment and secret files.
2. Before creating any workspaces, run `moot serve --upload-init` or set `MOOT_UPLOAD_INIT=1` for the first start. For a new Postgres database, add `--postgres-init` on the same start. moot checks that the prefix is empty and writes an ownership marker. If interrupted, retry with the same database and destination.
3. Remove all first-start flags and variables and restart. Keep the database: it identifies the owner. A missing or mismatched marker stops startup. Neither flags nor variables repair it. Never copy another server's marker.

The database and uploaded bytes are separate. With SQLite, keep the data volume even if the bytes are remote. Allow space for uploads in progress: moot stages each locally before sending it. The bucket is never a download URL.

**Provider checks.** Only with permission, use the [test-only destination variables](testing.md#storage-through-the-binary) and a fresh private `moot-test-` prefix. For this test set `TEST_MOOT_STORAGE_CASE=attachment_s3` or `TEST_MOOT_STORAGE_CASE=attachment_azure`. For each credential mode run `cargo test -p moot-server --test it -- --ignored --exact files::private_attachment_on_a_remote_service`. This writes real objects and leaves a marker. Remove only objects confirmed to belong to that run. Never delete a prefix rejected as occupied or mismatched. Also check multipart transfers and identity renewal before shipping.

## 7. File or database

**The host controls startup settings.** Someone with a stolen admin session cannot change them. Names, roles, workspaces, invites and webhooks belong in the database and change through operations, the same in the web app, the command line and MCP. `server.set_log` can temporarily increase logging, not change the startup settings.

## 10. What moot does not build

| Not | Because |
|---|---|
| Two files, a folder `conf.d`, a file that names others | "Which one counts?" is what people ask everywhere |
| Variables inside the file | Vector switched it off. There is a variable for each setting |
| Reading the file again while moot runs | A restart takes seconds, and the tabs come back by themselves |
| Changing the file with moot, or in the web app | Then the file and its comments are no longer yours, and a stolen session could open the machine |
| Sections, profiles, `--set name=value` | One top-level key per ordinary setting |
| Settings of the command line in it, such as the usual workspace | `moot login` keeps that |
| `--demo` or first-start switches at `moot config` | Inspection checks ordinary startup settings without starting a server |
| Encrypted secrets, Vault | A file is what all of them can give |
| A password for the file in git | There is no secret in it |
