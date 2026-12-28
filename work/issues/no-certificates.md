# Without the system's certificates the CLI says only "builder error"

**Found in** M3-06. **Still open:** the commands.

Small Linux images such as `debian:12-slim` may have no `ca-certificates`. There `moot server info` can fail with just
`builder error`, even for an `http://` address.

**M5.3-04.** The server can start without certificates. If it cannot set up TLS, `push.failed`, `hook.failed` and
`auth.provider_failed` say `reason=tls`. [The log reference](../../docs/design/log.md#why-something-did-not-go-out) says what to install.

**Still to do:** let commands reach `http://` without certificates. For HTTPS, say what is missing and how to fix it:
"This machine has no certificates to check others with. Install the package ca-certificates."

**Test to add:** on Linux, run the CLI with `SSL_CERT_FILE` set to an empty file and `SSL_CERT_DIR` to an empty folder.
Check the HTTPS error and a successful HTTP call.
