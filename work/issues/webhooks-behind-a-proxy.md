# A server that reaches the internet only through a proxy cannot send webhooks

**Found in** M5-21. **Pick up when** somebody runs moot in such a network.

An outgoing webhook goes through no proxy, whatever `HTTPS_PROXY` says ([contract](../../docs/design/contract.md#where-it-may-send)). moot looks
at the address that a name leads to, and connects to that one and no other. A proxy looks the name up by itself, so moot could not keep a
webhook out of the network of the server.

**Do:** let the host say that its proxy keeps webhooks out of its own network, and use the proxy only then. A setting that one can switch on
without knowing that would open the network for every admin.

**Test:** `hooks.rs`, a small proxy in the test: without the setting nothing comes there, and with it each event does.
