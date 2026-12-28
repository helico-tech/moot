# What a storage backend must preserve

Run these checks from the repository root:

```sh
cargo test -p moot-server --test it -- events::a_restart_replays_only_the_committed_message workspaces::between_two_databases::making_a_workspace access::a_private_channel_leaves_no_trace
sh proof/storage/worker/run.sh
```

The Rust tests start the binary's server in process with temporary SQLite databases, real HTTP, WebSockets and local files. The [Worker check](worker/README.md) needs the pinned npm tools in the local cache. It uses workerd, two kinds of SQLite Durable Object and a local R2 binding. It tests storage, not a second implementation of moot's API.

| What must hold | Rust server | Worker fixture |
|---|---|---|
| Write the message and event together. Resume after the last committed sequence, not a live notification. | An SQLite trigger fails after event insertion. After restart the message list and WebSocket replay agree. | A throw inside `transactionSync` rolls back the message, attachment and event. A fresh runtime reads the durable events after the cursor. |
| Reserve, initialize, then publish. A missing reply does not tell us whether initialization finished. | A commit in the temporary `.new` folder is not enough. Recovery uses the renamed workspace folder. | A committed identity, owner and general channel in the workspace object prove completion even when the reply is lost. |
| Check channel access before returning any bytes, including a range. | A member can read the file. Removal makes its address indistinguishable from a missing file. | A nonmember gets no bytes until admitted. The file and its range survive a runtime restart. |

Both checks repeat recovery and verify a single membership and creation action. Keep that decision with the server, not the byte store. Store bytes before publishing the file record; the byte store needs a scoped key and a range, not accounts or permissions. No shared socket or timer interface is needed. These checks do not establish hosted service durability or concurrent repair safety.
