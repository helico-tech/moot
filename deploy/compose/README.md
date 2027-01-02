# Docker Compose with Caddy

Copy [docker-compose.yml](docker-compose.yml) into a private folder outside Git. Point your DNS name at the host and open TCP 80 and 443 (also UDP 443 for HTTP/3). Set `MOOT_HOST=chat.example.com` in `.env` beside the file, using your own name **before making passkeys**. Pin `MOOT_VERSION` to a [release](https://github.com/helico-tech/moot/releases); otherwise the image tag is `latest`.

Compose substitutes these two names from the shell or `.env`. It does **not** pass `.env` to moot. The service sets `MOOT_URL` to `https://` plus `MOOT_HOST`. The image sets `MOOT_ADDR=0.0.0.0:8484` for Caddy and the health check and `MOOT_DATA=/data` for the volume. These override the file. An existing `env_file: [uploads.env]` **does** set process variables, which also override the file. Keep it private; `docker compose config` can print their contents.

If the container can reach your host or network at its public addresses, follow the [outgoing firewall rule for webhooks](../../docs/design/release.md#keep-outgoing-webhooks-out-of-your-network).

## Choose storage before starting

SQLite and local uploads need no file. For [other settings](../../docs/configuration.md), create `config.toml` beside the Compose file and uncomment its read-only mount at `/etc/moot/config.toml`. **Storage keys in TOML need moot 0.10 or later.** Here are the local defaults written out:

```toml
database = "sqlite"
uploads = "local"
```

For a new server, replace the local example with the Postgres block, one upload block, or both. Changing settings does not move data.

**Secret files.** Put each secret on one line in a separate file beside the Compose file. On Linux, give it to UID 10001 with mode 0400. Compose mounts the file with its host permissions. Make `config.toml` readable by that user too. Uncomment `secrets:` at the bottom and only the file entries you need. Uncomment the service's `secrets` list and replace its contents with those names, for example `secrets: [postgres-url, aws-id, aws-key]`. For a login provider use `oidc-secret` and set `oidc_client_secret_file` to `/run/secrets/oidc-secret`.

**Postgres 17.** Use a dedicated empty UTF-8 database and a role that can create and own schemas. Put the full connection URL in `postgres-url`. Use a direct connection with a trusted certificate matching the host, for example `postgresql://moot@db.example.com/moot`.

```toml
database = "postgres"
postgres_url_file = "/run/secrets/postgres-url"
```

**Remote uploads (experimental).** Reserve an empty prefix in a private bucket or container. Hosted AWS, Azure, workload identity and credential renewal are unverified. For S3, put the access key ID in `aws-id` and secret access key in `aws-key`:

```toml
uploads = "s3"
upload_prefix = "team-chat"
s3_bucket = "example-private-uploads"
s3_region = "eu-west-1"
s3_access_key_id_file = "/run/secrets/aws-id"
s3_secret_access_key_file = "/run/secrets/aws-key"
```

Or for Azure Blob Storage, put the account key in `azure-key`:

```toml
uploads = "azure"
upload_prefix = "team-chat"
azure_container = "team-uploads"
azure_storage_account_name = "exampleteam"
azure_storage_account_key_file = "/run/secrets/azure-key"
```

To use a [container SAS](../../docs/design/settings.md#azure-container-sas) instead of the account key, mount only `azure-sas-token` for Azure. Put the query string in that file, not a URL. Use this block instead of the one above:

```toml
uploads = "azure"
upload_prefix = "team-chat"
azure_container = "team-uploads"
azure_storage_account_name = "exampleteam"
azure_sas_token_file = "/run/secrets/azure-sas-token"
```

## Check, start and make links

Under `environment`, uncomment `MOOT_POSTGRES_INIT: "1"` for a **new** Postgres database and `MOOT_UPLOAD_INIT: "1"` for a **new** remote upload prefix. If you need both, enable both on the same first start. Never use them to repair an existing installation.

Run from the same folder after each change. The first command checks the service's settings and secret mounts offline, not connectivity or the running process. Check the reported file, database, uploads and sources. Recreate to apply changes, including replaced files:

```sh
docker compose run --rm --no-deps moot config &&
  docker compose up --wait --wait-timeout 60 --force-recreate
```

After the first healthy start, **remove any initialization lines and repeat both commands** before setup. Keep one server and the same volumes. Back up [records and uploads together](../../docs/design/settings.md#choosing-storage-for-a-new-server).

Run links inside the service so they use the same database, secret files and URL. Do not add `--data`: it skips file discovery. Keep links private.

```sh
docker compose exec moot moot setup-link          # open once to make the first account
docker compose exec moot moot sign-in-link sanne    # later, to recover an existing account
```

If startup fails, check `docker compose ps` and `docker compose logs --tail 100 moot caddy`.
