# Configure moot

For a new server behind an [HTTPS proxy](design/release.md#https-in-front), save this as `config.toml`.
Replace the address with the one people will open **before** they make passkeys.
This uses SQLite and local uploads. Keep the data folder on a persistent local disk.

```toml
url = "https://chat.example.com"
max_upload = "50MB"
```

[Settings by group](configuration.md) · [Example file](config.example.toml) · [All commands](commands.md)

Storage keys in TOML and storage flags need moot 0.10 or later. Use the reference for your `moot --version`.

## Which file and value count?

moot reads **at most one file**. `--config` selects it. Otherwise `--data` skips all files, even `MOOT_CONFIG`.
With neither flag, moot uses `MOOT_CONFIG` if set, else the first file it finds:

1. `~/.config/moot/config.toml` for the user running moot
2. `/etc/moot/config.toml` on the machine or inside the container

It never searches the working folder. `MOOT_DATA` does **not** skip discovery. Neither form of `data`
cancels a database or upload store selected in the environment.

For each ordinary setting, **flag → environment → file → default**, first wins.
For example, `--max-upload` beats `MOOT_MAX_UPLOAD`, which beats `max_upload`.
Use top-level keys and paths starting with `/` or `~/`. Even overridden lines must be valid.
A missing named file, blank file, blank TOML value or empty flag value is an error.
Blank variables count as unset except for `MOOT_CONFIG`, `MOOT_DATA`, storage and first-start variables,
which fail when read.

## Keep secrets separate

Put only a **path** in TOML or a flag. For example, `postgres_url_file`, `MOOT_POSTGRES_URL_FILE`
and `--postgres-url-file` name a private file readable by the service. Use one nonblank UTF-8 line
without control characters, at most 64 KiB. moot trims trailing whitespace from the file.

Alternatively, supply the contents in the environment only: drop `_FILE`, as in `MOOT_POSTGRES_URL`.
These values are not trimmed. When the environment wins, don't set both forms for one secret.
A provider variable and its `MOOT_` equivalent must agree. Workload identity tokens use paths only.

For Azure Blob uploads, choose an account key, [a container SAS token](design/settings.md#azure-container-sas) or workload identity. A SAS token lets you grant access to one container without sharing the account key.

## Check and restart

For a manual start, run `moot config --config config.toml`. Check the file, data folder, storage choices
and their sources **before** running `moot serve --config config.toml`.

`moot config` checks **this invocation**, not a running server. It reads selected secret files but never
prints their contents. Supply any listed secret variables again at startup. This offline check cannot
prove connectivity, authentication or ownership.

**Changing storage does not move data.** For a [new installation](design/settings.md#choosing-storage-for-a-new-server)
only, use a `serve` flag or an environment variable, never a TOML key:

- Empty Postgres database: `--postgres-init` or `MOOT_POSTGRES_INIT=1`.
- Empty remote upload prefix (experimental): `--upload-init` or `MOOT_UPLOAD_INIT=1`.

If you need both, use them on the same first start. Remove the flags or variables before restarting.
Never use them for repair.

For a service, check with the same user, file, environment, ordinary flags and secret mounts, then restart
to apply changes. Run `setup-link` and `sign-in-link` with the service's database, credentials and URL.
With the supplied [systemd unit](../deploy/systemd/moot.service), use `moot-admin` as root for checks and links.
See also [Homebrew](design/release.md#5-homebrew), [Docker](../README.md#run-it-for-your-team),
[Compose](../deploy/compose/README.md) and [Helm](../deploy/helm/moot/README.md) (SQLite and local uploads only).
