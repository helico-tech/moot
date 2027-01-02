# Settings

Start with the [operator guide](../guide.md). See the [settings reference](../configuration.md) for accepted values,
defaults and command scope, and [all commands](../commands.md) for the CLI.
[ADR 0014](../adr/0014-startup-settings.md) revises [ADR 0010](../adr/0010-settings.md) for 0.10.0.
For older installations use the [0.9.0 reference](https://github.com/helico-tech/moot/blob/v0.9.0/docs/configuration.md).

## 1. The file

Use top-level TOML keys with quoted strings or integers. Paths in the file start with `/` or `~/`.
There are no sections, includes or variable substitutions. For [secrets](#5-secrets), only paths belong here.

## 2. The table

`crates/moot-server/src/settings.rs` defines the settings. `just gen` writes the [example file](../config.example.toml)
and the block below. Choose only the entries you need: the storage and credential alternatives are not meant to be combined.

<!-- just gen: the settings -->
```toml
# moot 0.11.1 — example config.toml
# Check with: moot config --config config.example.toml
# Flags and environment variables override this file.

# Server

# Where moot listens. Default: 127.0.0.1:8484.
addr = "127.0.0.1:9000"

# Local data and uploads in progress. --data skips file discovery but does not override an inherited database. By default, moot uses the system's data folder.
#data = "/srv/moot"

# The address that people open, when HTTPS is in front.
#url = "https://chat.example.com"

# The most that one file can have. Default: 50MB.
max_upload = "100MB"

# Sign-in

# The login provider, to the letter as it writes its own address.
# Set all four login provider settings or none.
#oidc_issuer = "https://id.example.com"

# What the login provider calls this moot.
#oidc_client_id = "moot"

# The file with the secret that the login provider gave.
# Instead of a file, supply the contents in MOOT_OIDC_CLIENT_SECRET.
#oidc_client_secret_file = "~/.config/moot/oidc-secret"

# What stands on the button, after "Sign in with".
#oidc_name = "Stroopwafel ID"

# Logging and metrics

# How much the log says: error, warn, info or debug, for all of it or for a part. Default: info.
#log = "info,push=debug"

# How a line of the log looks: text for people, json for a program that reads it. Default: text.
#log_format = "json"

# Where moot writes the log instead of stderr, or beside it at a terminal.
#log_file = "/var/log/moot/moot.log"

# How much room all five files of the log may take together, from 5MB to 100GB. Default: 50MB.
#log_size = "100MB"

# From how long an answer takes the log says that it was slow: a time, or off. Default: 1s.
#log_slow = "200ms"

# Where Prometheus can read /metrics, on a separate port. Off unless set.
#metrics = "127.0.0.1:9464"

# Database

# Where moot keeps records. Default: sqlite.
#database = "postgres"

# The file with the connection URL for Postgres.
# Instead of a file, supply the contents in MOOT_POSTGRES_URL.
#postgres_url_file = "/run/secrets/postgres-url"

# Uploads and providers

# Where moot keeps uploads. Default: local.
# For experimental remote uploads, choose one provider and one credential method.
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

# Azure container SAS token file.
# Instead of a file, supply the contents in MOOT_AZURE_SAS_TOKEN or AZURE_STORAGE_SAS_TOKEN.
#azure_sas_token_file = "/run/secrets/azure-sas-token"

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

`serve` and `config` accept the ordinary settings as flags. Link commands accept only `--config`, `--data`,
`--addr`, `--url`, `--database` and `--postgres-url-file` for settings. They check the file but need no
upload or login provider secrets. They never initialize storage.

First-start switches belong to `serve`, not TOML. `config` checks the corresponding variables without acting on them.
Only `1` is valid, even when the switch is also present. Remove both forms after the first start.

`serve --demo` uses memory and reads no settings file. It rejects `--config`, storage, first-start and login
provider flags and ignores their environment variables without reading secret files. Its log goes to stderr.

See [logging](log.md#2-the-settings) and [Prometheus](release.md#prometheus) for diagnostics.

## 3. The order

`crates/moot/src/config.rs` selects at most one file, in this order:

| First match | File |
|---|---|
| `--config` | The named file |
| `--data` | None, even with `MOOT_CONFIG` |
| `MOOT_CONFIG` | The named file |
| Otherwise | `~/.config/moot/config.toml`, else `/etc/moot/config.toml`, else none |

For each ordinary setting the first value wins: flag, environment, file, default. `MOOT_DATA` does not skip
file discovery. Neither it nor `--data` cancels inherited storage settings. `--config` does not select a data folder.

An explicitly selected file must exist. An unreadable, blank or oversized file (over 64 KiB) stops startup.
moot checks individual file values even when overridden, then checks combinations on the winning values.
See the [guide](../guide.md) for blank inputs and secret conflicts.

### Where the file is

Discovery does not search the working folder or use `XDG_CONFIG_HOME`. If a service cannot even see a
folder during discovery, moot warns and continues. An explicit file avoids ambiguity.

- [Homebrew](release.md#5-homebrew) and manual starts normally use the user file. The formula sets `MOOT_LOG_FILE`.
- The [systemd unit](../../deploy/systemd/moot.service) selects `/etc/moot/config.toml` with `MOOT_CONFIG` unless
  `/etc/moot.env` overrides it. Use `moot-admin` as root to check settings and make links.
- With [Docker](../../README.md#run-it-for-your-team) or [Compose](../../deploy/compose/README.md), mount
  `/etc/moot/config.toml` in the container. [Helm](../../deploy/helm/moot/README.md) mounts it from a ConfigMap.
  The image sets `MOOT_ADDR` and `MOOT_DATA`. Compose also sets `MOOT_URL`. These variables override the file.

## 4. `moot config`

This offline check uses the inputs of **this invocation**. It reports the selected file, data folder, ordinary
values and sources. It neither contacts nor initializes storage. Only startup can check reachability,
authentication and ownership. Check with the service's inputs, then restart it to apply changes.

The output is not a complete export. It can show secret-file paths but never secret contents.
`# Required environment:` lists variables still needed for secrets supplied directly. Never redirect output
into the file being checked: the shell empties it first.

Invalid settings give exit code 2. Unknown TOML keys are errors. Unknown `MOOT_` variables appear in the report;
`serve` warns about likely typos rather than rejecting variables injected by Kubernetes.
For the running service, [`moot server check`](log.md#five-operations) reports sources without paths or setting values.

## 5. Secrets

The [guide](../guide.md) covers paths and direct environment alternatives. Only the winning secret file is read.
An unreadable one fails both `config` and `serve`. A world-readable file triggers a warning except under
`/run/secrets`. moot also warns if `config.toml` is world-writable.

Use the service's credentials and mounts. [Compose](../../deploy/compose/README.md) mounts files with their host
permissions. With [systemd](../../deploy/systemd/moot.service), enable both lines of the credential pair and keep
the source root-only. Each unit gets a private copy; never put another unit's `/run/credentials` path in TOML.

### Choosing storage for a new server

The same binary includes both databases and all three upload stores. Run one `moot serve` process. Choose where to keep records and where to keep uploaded bytes separately. Leave both settings unset for SQLite and local files.

| Records (`database`) | Uploads (`uploads`) | What must survive a restart |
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

For a **new server**, create a private bucket or container and reserve an empty prefix inside it.
Choose one provider and one credential method from the [settings reference](../configuration.md).

Use the provider's own HTTPS endpoints. A token file must be readable by the service user. Prefer an identity limited to listing, reading, writing and deleting objects under the chosen prefix. Allow multipart uploads and aborts. For S3, set a lifecycle rule to abort unfinished multipart uploads. Do not expire live objects or the `owner` marker. Provider snapshots, version history and soft deletes can keep old data after moot deletes a file.

1. Run `moot config` with the service’s settings, environment and secret files.
2. Before creating any workspaces, run `moot serve --upload-init` or set `MOOT_UPLOAD_INIT=1` for the first start. For a new Postgres database, add `--postgres-init` on the same start. moot checks that the prefix is empty and writes an ownership marker. If interrupted, retry with the same database and destination.
3. Remove all first-start flags and variables and restart. Keep the database: it identifies the owner. A missing or mismatched marker stops startup. Neither flags nor variables repair it. Never copy another server's marker.

The database and uploaded bytes are separate. With SQLite, keep the data volume even if the bytes are remote. Allow space for uploads in progress: moot stages each locally before sending it. The bucket is never a download URL.

**Provider checks.** Only with permission, use the [test-only destination variables](testing.md#storage-through-the-binary) and a fresh private `moot-test-` prefix. For this test set `TEST_MOOT_STORAGE_CASE=attachment_s3` or `TEST_MOOT_STORAGE_CASE=attachment_azure`. For static keys or workload identity run `cargo test -p moot-server --test it -- --ignored --exact files::private_attachment_on_a_remote_service`. The hosted test does not accept a SAS token. Test SAS with the disposable Azurite case in `bash scripts/storage/docker.sh` instead. This writes real objects and leaves a marker. Remove only objects confirmed to belong to that run. Never delete a prefix rejected as occupied or mismatched. Also check multipart transfers and identity renewal before shipping.

### Azure container SAS

From 0.10.1, a shared access signature (SAS) can replace an Azure account key. Use a dedicated private container: a container SAS grants access to the **whole container**, not just `upload_prefix`. Grant read, create, write, delete and list (`rcwdl`), require HTTPS and set an expiry. Use the same storage account and container when replacing credentials.

Use a container service SAS (including a stored access policy) or a container user delegation SAS. Account SAS and single-blob SAS are not supported.

Save the URL-encoded query on one line, with or without the initial `?`. Do not include the address or decode the signature. Keep it out of command lines and logs. See the [Compose examples](../../deploy/compose/README.md) for a full configuration.

- Set `azure_sas_token_file`, `MOOT_AZURE_SAS_TOKEN_FILE` or `--azure-sas-token-file` to the file path.
- Alternatively, supply the token itself through `MOOT_AZURE_SAS_TOKEN` or `AZURE_STORAGE_SAS_TOKEN`.
- Remove any account key and workload identity settings. Replace the token and restart moot **before it expires**. There is no automatic renewal. `moot config` checks the format offline, not the signature, permissions or expiry.

## 7. File or database

**The host controls startup settings.** Someone with a stolen admin session cannot change them. Names, roles, workspaces, invites and webhooks belong in the database and change through operations, the same in the web app, the command line and MCP. `server.set_log` can temporarily increase logging, not change the startup settings.

## 10. What moot does not build

No profiles, file editing, hot reload or built-in secret manager. Client settings and saved logins are separate
from server settings. See [ADR 0014](../adr/0014-startup-settings.md) for the boundaries.
