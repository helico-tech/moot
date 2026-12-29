# ADR 0014: one way to choose startup settings

Accepted for 0.10.0. Revises only the input rules of [0010](0010-settings.md) and [0011](0011-configurable-storage.md). See the [0.9.0 reference](https://github.com/helico-tech/moot/blob/v0.9.0/docs/configuration.md) for the old interface.

## Why

In 0.9 the file, help and `config` know about the listener but not all storage inputs. The server can open its log or take a lock before it discovers a bad storage setting. A link command in another shell can select another database. Keep one executable settings table and one resolution step per invocation. No new parser or configuration framework.

## Inputs

Each ordinary key is a top-level TOML key, a `MOOT_` variable in upper case and a `serve` flag with hyphens. For example `s3_region`, `MOOT_S3_REGION`, `--s3-region`. `config` accepts the same ordinary flags for offline inspection. The table owns the forms, default, type, scope, help and examples. Shared validators own limits. A change applies at the next invocation, not to an already running server. The temporary log operation stays separate.

Keep the 0.9 definitions, defaults and validators for `addr`, `data`, `url`, `max_upload`, `oidc_issuer`, `oidc_client_id`, `oidc_client_secret_file`, `oidc_name`, `log`, `log_format`, `log_file`, `log_size`, `log_slow` and `metrics`. The four login settings still go together. Add the following. A dash means no default or no provider alias. A file containing a secret is marked **secret**. Its alias supplies the contents, not a path.

| Key | Default or condition | Provider variable retained from 0.9 |
|---|---|---|
| `database` | `sqlite` or `postgres`, default `sqlite` | — |
| `postgres_url_file` | **secret**, required only for Postgres | — |
| `uploads` | `local`, `s3` or `azure`, default `local` | — |
| `upload_prefix` | One label, required only for remote uploads | — |
| `s3_bucket` | Required for S3 | — |
| `s3_region` | Required for S3 | `AWS_REGION` |
| `s3_access_key_id_file` | **secret**, S3 static pair | `AWS_ACCESS_KEY_ID` |
| `s3_secret_access_key_file` | **secret**, S3 static pair | `AWS_SECRET_ACCESS_KEY` |
| `s3_session_token_file` | **secret**, optional with that pair | `AWS_SESSION_TOKEN` |
| `s3_role_arn` | S3 workload identity pair | `AWS_ROLE_ARN` |
| `s3_web_identity_token_file` | S3 workload identity pair, renewable token path | `AWS_WEB_IDENTITY_TOKEN_FILE` |
| `azure_container` | Required for Azure | — |
| `azure_storage_account_name` | Required for Azure | `AZURE_STORAGE_ACCOUNT_NAME` |
| `azure_storage_account_key_file` | **secret**, Azure static key | `AZURE_STORAGE_ACCOUNT_KEY` |
| `azure_sas_token_file` | **secret**, Azure container SAS (from 0.10.1) | `AZURE_STORAGE_SAS_TOKEN` |
| `azure_tenant_id` | Azure workload identity triple | `AZURE_TENANT_ID` |
| `azure_client_id` | Azure workload identity triple | `AZURE_CLIENT_ID` |
| `azure_federated_token_file` | Azure workload identity triple, renewable token path | `AZURE_FEDERATED_TOKEN_FILE` |

Keep all existing `MOOT_` names. Keep the 0.9 destination, region, account, tenant and Postgres URL checks, including verified TLS for TCP. Require exactly one complete credential mode for the selected provider. Token paths are ordinary paths read by the provider when needed, never inline tokens. Do not copy token contents into settings. Ignore *provider* variables for unselected services, but refuse explicit moot inputs for another backend. For the selected service keep rejecting custom endpoints, even empty: `AWS_ENDPOINT_URL`, `AWS_ENDPOINT_URL_S3`, `AWS_ENDPOINT_URL_STS`, `AWS_ENDPOINT`, `AZURE_STORAGE_ENDPOINT`, `AZURE_ENDPOINT`. No other provider, profile or `PG*` fallback.

## Resolution and safety

1. Choose one file: `--config`, else none with explicit `--data`, else `MOOT_CONFIG`, the user file, or the machine file. `MOOT_DATA` does not skip discovery. Do not search the working directory. Reject unknown keys, duplicate keys and invalid individual TOML values even under an override. Check combinations on the effective values.
2. A flag wins over environment, then file, then default. Do not read a losing secret file. At the winning environment level accept equal canonical and provider values once (report the canonical name), reject different ones. Reject both direct and file variables for the same secret, even when equal. Reject empty flags, empty TOML, invalid UTF-8 and blank storage, data or file-selection variables. Keep the other 0.9 blank variables as unset.
3. For every secret, including OIDC, accept a file path in all three forms, or the contents in the environment only (drop `_FILE`, e.g. `MOOT_POSTGRES_URL`). Reject a raw secret flag or TOML key without echoing the value. For files read at most 64 KiB plus one byte to detect excess and trim trailing whitespace. Direct environment contents are never trimmed. Require one nonempty UTF-8 line in either case. A trailing newline in a direct Postgres URL remains invalid. Keep the world-readable warning and `/run/secrets` exception. Fail if the selected secret cannot be read, including for `config`: check with the service's credentials. Never print secret contents. Local inspection can report the path, actual source and direct variables still needed; it is not an export of a working file. Remote diagnostics report source labels, not paths or values.
4. Check settings, combinations and client construction before opening the log, creating data, locking or contacting storage. `config` neither connects nor initializes. A successful check is not proof of reachability, authentication or ownership. Preserve the instance lock, namespace markers and refusal to switch stores silently. Changing a selector does not move data.

## Exceptions

- `setup-link` and `sign-in-link` accept file selection plus `addr`, `url`, `data`, `database` and `postgres_url_file`. They check the file but do not load unrelated secrets or require upload credentials. `--data` never cancels inherited Postgres settings. Give the service and its administration commands the same inputs.
- `--postgres-init` and `--upload-init` are `serve` switches, not keys. Keep `MOOT_POSTGRES_INIT=1` and `MOOT_UPLOAD_INIT=1`. No other value, no implicit initialization, no effect on a link command. `config` checks environment opt-ins but does not execute them. Remove them after the first start. A missing or mismatched ownership marker is not repaired by these switches.
- `serve --demo` has no file, persistent storage, login provider or file log. Reject `--config`, explicit storage and OIDC flags and the two initialization switches in demo mode. Ignore inherited storage and login settings, including both initialization variables, before reading any secret files. Keep the demo listener controls.
- Client addresses, login tokens on stdin, saved logins, platform paths, proxies, certificate stores, terminal and journal variables and test inputs are not server keys. Keep their [separate inventory](../configuration.md). Compose substitution and Helm values belong to their deployment definitions.

## Checks

Preserve `which_file`, `the_two_places`, `what_the_start_says_of_the_settings`, `only_the_table_reads_a_variable`, storage name/endpoint and mixed-mode tests, and all six Docker cases. Update `the_secret_of_the_login_provider` for unreadable files, `database_settings_are_private_and_checked_even_with_a_config_file` and `upload_settings_keep_credentials_private_and_refuse_fallback` for ordinary values and redacted secrets. Replace environment-only assertions with table-driven parity, alias, discovery and precedence checks, including invalid overrides and failure before any persistent effects. Run generated examples offline. Keep hosted identity and renewal experimental until verified.
