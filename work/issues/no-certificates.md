# Without the system's certificates moot says only "builder error"

**Found in** M3-06. **Pick up with** M5.3-04 for what the server says in its log. The commands can come later.

A small Linux may have no `ca-certificates`: the images `debian:12-slim` and `ubuntu:22.04` have none. There `moot server info` ends with
`builder error` and nothing else, also when the server is at `http://`. `moot serve` works.

**Do:** say what is missing and what to do: `This machine has no certificates to check others with. Install the package
ca-certificates.` The server says it in its log when it cannot send a webhook or a push. A command to an `http://` address should not
need them.

**Test:** `cli.rs`, on Linux only, with `SSL_CERT_FILE` and `SSL_CERT_DIR` at a folder that is empty.
