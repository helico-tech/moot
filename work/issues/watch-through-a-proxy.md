# `moot watch` does not go through a proxy

**Found in** M5-05. Minor.

Every command but `moot watch` obeys `HTTPS_PROXY` and `HTTP_PROXY`. `moot watch` opens its connection by itself, and that goes to the server directly. In a
network that lets nobody out but through a proxy it says that it cannot reach the server, while `moot read` works.

**Do:** ask the proxy with `CONNECT` first, or say in the message that `moot watch` does not use one.
