# Where else could moot run?

Checked on 29 December 2026 against `main` at `38aefc4b` and the [Cloudflare proof](../../work/epics/M5.9-cloudflare.md#m59-01-prove-current-rust-handlers-on-cloudflare) at `93b30763`.
The [two-host design](../adr/0015-native-cloudflare.md) is not a finished port. Only Node and Bun were tried here, locally, with a slice of the app. No new host is supported.

| If the goal is… | Try first | What that buys us |
|---|---|---|
| Another easy install | Render with a disk, or one Fly Machine | Run the released image. No runtime changes. |
| Test the Worker logic without a Worker | Node or Bun | Both ran the same Wasm file against local SQLite. Useful for testing or embedding in an existing JS service. |
| Run the Worker outside Cloudflare | Standalone `workerd` | Keep the object model and most bindings. The operator owns storage, upgrades and recovery. |
| Move the design to an independent actor platform | Rivet Actors | Keep one database per workspace, sleep and scheduled work, with a native Rust option. |
| Use managed functions | Investigate Azure before AWS | The HTTP body limit leaves room for the default upload. Prove the unchanged event stream first. |
| Embed moot in an isolated component host | WASI Preview 2 | Standard HTTP and system interfaces, not a complete chat host. |

## What has to travel together

- **Operations and trust.** Keep the [operation table](../../crates/moot-api/src/), Rust handlers, permission checks,
  protocol and clients. Resolve the account and workspace at the server; check membership inside the workspace.
  The host supplies trusted routing, secrets, time, secure randomness and HTTP, not new branches in `ops/`.
  Keep [setup, recovery and a stable HTTPS origin](../design/hosting.md#5-cloudflare) even without a shell.
- **State between requests.** Native [passkey attempts](../../crates/moot-server/src/passkeys.rs) live in memory for five minutes.
  The [chosen library features](passkeys.md#the-library) do not serialize ceremony state. Prove a safe one-use handoff
  between instances. Also account for [in-memory rate limits](../../crates/moot-server/src/limits.rs),
  [CLI and MCP approvals](../../crates/moot-server/src/questions.rs) that can contain secrets, and
  [ten-minute file links](../../crates/moot-server/src/addresses.rs) that end with the caller's authority.
- **One ordered write.** [Message send](../../crates/moot-server/src/ops/message.rs) checks the nonce and stages an event.
  [Store](../../crates/moot-server/src/store/mod.rs) runs a synchronous closure, commits both rows, then broadcasts before
  releasing the writer. Keep that transaction boundary, not the blocking thread. Adapt statements, migrations and
  [search](../../crates/moot-server/src/store/messages.rs) inside `store`. Keep [repair between stores](../design/contract.md#when-a-write-needs-both-databases).
- **Live delivery is replaceable; replay is not.** [Stored events](../../crates/moot-server/src/store/events.rs) are filtered by
  membership; edits and deletions even change older payloads. Treat a broker notice as a wake-up, not a second history.
  [Native sockets](../../crates/moot-server/src/events.rs) subscribe before replay and skip duplicates. A new host must
  recover a lost wake-up after commit, preserve `since` and `reset`, and recheck access on revocation, including during sleep.
  Never advance a reader's cursor past an undelivered visible event. Presence and typing need no durable replay.
- **Bytes and background work.** Keep the [50 MB default](../../crates/moot-server/src/settings.rs),
  [private, bounded transfers](../../crates/moot-server/src/files.rs), range reads,
  hashing and [durable bytes before metadata, fresh object names and safe cleanup](../adr/0012-remote-uploads.md).
  Replace [push tasks](../../crates/moot-server/src/push.rs) and [webhook timers](../../crates/moot-server/src/hooks.rs)
  with host wake-ups where needed. Resume from [stored cursors](../../crates/moot-server/src/store/webhooks.rs), tolerate
  duplicate and missed alarms, preserve [signatures and retry IDs](standard-webhooks.md) and enforce destination and redirect checks.

**Where to draw the line.** Share the Rust rules. Let each host run a local transaction, open a workspace by ID,
read and write private bytes, notify listeners after commit and arrange the next wake-up. Keep time, entropy,
outbound HTTP and diagnostics small and separate. A workspace ID can select a local store, an object or an actor;
it is not proof of membership. Do not require a native timer to imitate an alarm, or a socket to own the event log.
An async-only database cannot just be passed to a synchronous closure: the [native Postgres adapter](../../crates/moot-server/src/store/transaction.rs)
can block a separate thread, whereas JS on the request thread must return to the event loop.

## Native binary: another host, no new runtime

Keep one always-on process. During upgrades stop the old copy before starting its replacement. Use local persistent disk, not a network share, for SQLite.
[Postgres with S3 or Azure Blob](../adr/0011-configurable-storage.md) removes the persistent disk requirement, not the
[instance lock](../../crates/moot-server/src/store/postgres.rs), in-memory streams or sign-in state. A Linux VM with
[systemd or Compose](../design/hosting.md#2-the-places) is the baseline.

Render documents [prebuilt images](https://render.com/docs/deploying-an-image), [one instance per persistent disk](https://render.com/docs/disks)
and [inbound WebSockets](https://render.com/docs/websocket). That makes it a trial candidate, not a verified SQLite host.
Check filesystem locking, `/data` permissions, the trusted client IP, setup and recovery commands, a 50 MB transfer and
reconnect after redeploy with data intact. See the [outstanding host checks](../../work/issues/railway-and-render.md).

- **Render:** choose a [paid service](https://render.com/docs/free). Attaching the disk makes deploys stop the old copy first. Expect downtime.
- **Fly.io:** use [one Machine](https://fly.io/docs/launch/deploy/) with a [local volume](https://fly.io/docs/volumes/overview/) and [autostop disabled](https://fly.io/docs/apps/autostart-stop/). A second volume is independent, not a replica. Test restore after losing the host.
- **AWS ECS on Fargate:** test a single task with [stop-first rolling updates](https://docs.aws.amazon.com/AmazonECS/latest/developerguide/service_definition_parameters.html) (desired 1, minimum healthy 0%, maximum 100%) behind a [WebSocket-capable ALB](https://docs.aws.amazon.com/elasticloadbalancing/latest/application/load-balancer-listeners.html). Use direct Postgres and S3, not [task-local storage](https://docs.aws.amazon.com/AmazonECS/latest/developerguide/fargate-task-storage.html). [Remote uploads are experimental](../design/settings.md#choosing-storage-for-a-new-server). Test lock loss and task replacement before reconsidering the [current exclusions](../design/hosting.md#1-what-moot-needs-from-a-host).
- **Azure Container Apps:** even [single revision mode](https://learn.microsoft.com/en-us/azure/container-apps/revisions) can keep the old process until the new one is ready. The new one cannot take the lock. Prove a stop-first upgrade with remote storage.
- **Cloud Run:** the [32 MiB HTTP/1 request limit](https://cloud.google.com/run/quotas) conflicts with the default upload. The HTTP/2 exemption is not an easy fix: [WebSocket guidance](https://docs.cloud.google.com/run/docs/triggering/websockets) says to disable end-to-end HTTP/2. Even a [maximum of one instance](https://docs.cloud.google.com/run/docs/configuring/max-instances) can be exceeded.

## The same Wasm file on Node and Bun

All eight Chromium checks passed separately on **Node 26.15.1** (SQLite 3.54.1) and **Bun 1.5.0** (SQLite 3.54.0).
The proof's Rust and Wasm, object methods, SQL bridge, migrations and browser assertions stayed unchanged. A local fixture
replaced Miniflare and the object bindings. It opened two SQLite files, ran each transaction synchronously and closed
and reopened both databases twice. This exercised passkeys, cookies, origin and membership checks, rollback after a
message or event insert, private-channel removal, nonce retries, replay and deactivation.

This was **not** a production build. It used the proof's extracted handlers and temporary WebAuthn clock change.
Playwright intercepted requests. Reopening files and rebuilding objects is not a process crash. No real network,
parallel writers, live sockets, uploads or alarms were tested. [Synchronous SQLite](https://nodejs.org/download/release/v26.15.1/docs/api/sqlite.html#class-database)
can block unrelated work on the same thread. [Bun's Node compatibility](https://github.com/oven-sh/bun/blob/main/docs/runtime/nodejs-compat.mdx#nodesqlite)
is not a promise that every SQLite build has the same extensions. Prefer the native binary for a standalone install.
For portability, the useful result is that binding parameters, returning rows and running a transaction were enough
at the database boundary. The guest did not need to know about Miniflare or either JS runtime.

<details>
<summary>Repeat the local check with the M5.9-01 proof</summary>

At `93b30763`, follow `proof/cloudflare/README.md` and run `sh proof/cloudflare/run.sh` locally first.
In `target/cloudflare-proof/`, save this as `probe.mjs` and run `node probe.mjs` and `bun probe.mjs` there.
The [Node hooks](https://nodejs.org/download/release/v26.15.1/docs/api/module.html#moduleregisterhooksoptions) or
[Bun plugin](https://bun.sh/docs/runtime/plugins) replace just three imports. This is a local test fixture for one workspace, not a deployment entry point.

```js
import { Database } from 'node:sqlite';
import * as Module from 'node:module';
import { join } from 'node:path';
import { readFileSync } from 'node:fs';

const modules = {
  'miniflare': 'export const Miniflare = globalThis.Fixture',
  'cloudflare:workers': 'export class DurableObject { constructor(ctx, env) { this.ctx = ctx; this.env = env } }',
  './moot_proof_bg.wasm': 'export default globalThis.proofWasm',
};
if (globalThis.Bun) {
  Bun.plugin({ name: 'local', setup(build) {
    const filter = /^(miniflare|cloudflare:workers|\.\/moot_proof_bg\.wasm)$/;
    build.onResolve({ filter }, ({ path }) => ({ path, namespace: 'proof' }));
    build.onLoad({ filter: /.*/, namespace: 'proof' }, ({ path }) => ({ contents: modules[path], loader: 'js' }));
  }});
} else {
  Module.registerHooks({ resolve(name, ctx, next) {
    if (!Object.hasOwn(modules, name)) return next(name, ctx);
    return { url: 'data:text/javascript,' + encodeURIComponent(modules[name]), shortCircuit: true };
  }});
}
globalThis.proofWasm = new WebAssembly.Module(readFileSync('moot_proof_bg.wasm'));
const { Server, Workspace } = await import('./local.mjs');

function storage(db, migrations) {
  return {
    transactionSync(f) {
      db.exec('BEGIN IMMEDIATE');
      try {
        const result = f();
        if (result instanceof Promise) throw Error('Async in transaction');
        db.exec('COMMIT');
        return result;
      } catch (e) { db.exec('ROLLBACK'); throw e; }
    },
    sql: { exec(sql, ...args) {
      if (sql === migrations) return db.exec(sql);
      const stmt = db.prepare(sql);
      stmt.setReturnArrays(true);
      const rows = stmt.all(...args.map(v => v instanceof ArrayBuffer ? new Uint8Array(v) : v));
      const blob = v => v instanceof Uint8Array ? v.buffer.slice(v.byteOffset, v.byteOffset + v.byteLength) : v;
      return { raw: () => rows.map(row => row.map(blob)), one() {
        if (rows.length !== 1) throw Error('Wrong row count');
        return Object.fromEntries(stmt.columns().map((c, i) => [c.name, rows[0][i]]));
      }};
    }},
  };
}
function namespace(id, object) {
  return { getByName(name) { if (name !== id) throw Error('Wrong object'); return object; } };
}
globalThis.Fixture = class {
  constructor({ resourcePersistencePath: dir, workers: [{ config }] }) {
    const { ORIGIN, SERVER_SCHEMA, WORKSPACE_SCHEMA } = config.env;
    this.dbs = ['server', 'workspace'].map(name => new Database(join(dir, name + '.db')));
    const env = { ORIGIN: ORIGIN.value, SERVER_SCHEMA: SERVER_SCHEMA.value, WORKSPACE_SCHEMA: WORKSPACE_SCHEMA.value };
    const room = new Workspace({ storage: storage(this.dbs[1], env.WORKSPACE_SCHEMA) }, env);
    const WORKSPACES = namespace('1', room);
    const accounts = new Server({ storage: storage(this.dbs[0], env.SERVER_SCHEMA) }, { ...env, WORKSPACES });
    this.bindings = { WORKSPACES, SERVER: namespace('server', accounts) };
  }
  getDurableObjectNamespace(name) { return this.bindings[name]; }
  dispose() { for (const db of this.dbs) db.close(); }
};
await import('./check.mjs');
```

</details>

## Managed functions: two services have to look like one

Both proposals would need an entry point for the app and API, Postgres for records, private object storage and a
connection registry. Reuse Postgres queries where possible, not the [dedicated session and fail-stop process](../adr/0013-postgres-driver.md).
Prove exclusive migrations, ordered writes and a recoverable dispatcher per workspace across concurrent invocations.

The first test is `/<workspace>/api/v1/events?since=…` on the same host. The [browser](../../crates/moot-web/ui/src/api/events.ts)
uses a cookie and [`moot watch`](../../crates/moot/src/watch.rs) sends a bearer token. Both treat 35 seconds of silence as a lost connection and retry.
The [stream contract](../design/contract.md#the-stream) needs a JSON ping with a cursor every 15 seconds and specific close
codes, including `4401` on sign-out across workspaces. A failed handshake makes clients retry instead of stopping.
A transport keepalive does not advance the cursor.

### AWS Lambda Event Functions + API Gateway WebSockets + Postgres

- [Rust runs natively](https://docs.aws.amazon.com/lambda/latest/dg/lambda-rust.html) in an Event Function, distinct from
  [Lambda Web Functions](https://docs.aws.amazon.com/lambda/latest/dg/welcome.html). API Gateway [cannot map the same custom domain](https://docs.aws.amazon.com/apigateway/latest/developerguide/websocket-api-custom-domain-names.html)
  to its WebSocket and HTTP APIs. Prove a front proxy that preserves moot's path, origin and authentication.
- Gateway authorizes [only at `$connect`; `$disconnect` is best effort](https://docs.aws.amazon.com/apigateway/latest/developerguide/apigateway-websocket-api-route-keys-connect-disconnect.html).
  Start replay after establishment via [connection callbacks](https://docs.aws.amazon.com/apigateway/latest/developerguide/apigateway-how-to-call-websocket-api-connections.html).
  Expire stale IDs and recheck rights before sending. [DeleteConnection](https://docs.aws.amazon.com/cli/latest/reference/apigatewaymanagementapi/delete-connection.html)
  exposes no close-code argument. Test the largest UTF-8 event with attachments: [32 KB frames, 128 KB messages, two-hour connections](https://docs.aws.amazon.com/apigateway/latest/developerguide/apigateway-execution-service-websocket-limits-table.html).
- [HTTP API's 10 MB payload](https://docs.aws.amazon.com/apigateway/latest/developerguide/http-api-quotas.html) and
  [Lambda's 6 MB synchronous request](https://docs.aws.amazon.com/lambda/latest/dg/gettingstarted-limits.html) rule out this path for a 50 MB upload.
  A separate streaming handler behind the same URL would have to store bytes in S3 before publishing the file record.
  [EventBridge Scheduler](https://docs.aws.amazon.com/scheduler/latest/UserGuide/schedule-types.html) has 60-second precision: useful for cleanup, not pings.

### Azure Functions + Web PubSub + Postgres

- [Rust custom handlers](https://learn.microsoft.com/en-us/azure/azure-functions/functions-custom-handlers) can proxy HTTP and stream responses,
  but Microsoft warns that routes and headers can be restricted. The [request ceiling](https://learn.microsoft.com/en-us/azure/azure-functions/functions-app-settings#functions_request_body_size_limit)
  is 220,200,960 bytes. Test buffering, timeouts and interrupted transfers through to private Blob storage.
- [Simple WebSockets](https://learn.microsoft.com/en-us/azure/azure-web-pubsub/concept-client-protocols) avoid a client-side pub/sub protocol,
  but the documented service URL and JWT are not moot's URL and credentials. Prove a trusted bridge, not a moot token in a URL.
  Use [connect events and per-connection send/close](https://learn.microsoft.com/en-us/azure/azure-web-pubsub/concept-service-internals)
  to test replay and a private-channel removal racing a send. Group membership alone is not authorization.
  The [Python SDK](https://learn.microsoft.com/en-us/python/api/azure-messaging-webpubsubservice/azure.messaging.webpubsubservice.webpubsubserviceclient?view=azure-python) documents a close reason but no close code. Verify `4401` on the wire before committing to this route.
  A [timer trigger](https://learn.microsoft.com/en-us/azure/azure-functions/functions-bindings-timer) does not itself retry a failed run; check overdue work next time.

### Supabase and Vercel

- Supabase Edge Functions support [Wasm](https://supabase.com/docs/guides/functions/wasm) and [WebSockets](https://supabase.com/docs/guides/functions/websockets), but [workers expire after 150 or 400 seconds](https://supabase.com/docs/guides/functions/limits). [Realtime caches access](https://supabase.com/docs/guides/realtime/authorization) until a new JWT or expiry: removing access does not immediately stop delivery. Use it at most for internal wake-ups, not private messages to clients. [Direct Postgres](https://supabase.com/docs/guides/database/connecting-to-postgres) behind a native server is a smaller experiment.
- Vercel has [Rust HTTP functions in beta](https://vercel.com/docs/functions/runtimes/rust) and [WebSockets](https://vercel.com/docs/functions/websockets), not evidence of Rust socket support. Connections end at the function deadline and can span deployments. Even the [20 MiB request beta for selected runtimes](https://vercel.com/docs/functions/limitations) is too small for 50 MB.

## Actors: reuse the runtime or port the design?

**Standalone `workerd`** is the closest match for the Worker code. Upstream lists [SQLite Durable Objects as supported, R2 and clustering as experimental](https://github.com/cloudflare/workerd/blob/432f5e92f0a057d2868a68558ea3238f8a93c84b/README.md#L134-L192).
Start with [one process and disk-backed objects](https://github.com/cloudflare/workerd/blob/432f5e92f0a057d2868a68558ea3238f8a93c84b/src/workerd/server/workerd.capnp#L1275-L1366).
Test [socket hibernation](https://github.com/cloudflare/workerd/blob/432f5e92f0a057d2868a68558ea3238f8a93c84b/src/workerd/api/tests/websocket-hibernation.js#L22-L88),
[overdue alarms](https://github.com/cloudflare/workerd/blob/432f5e92f0a057d2868a68558ea3238f8a93c84b/src/workerd/api/tests/actor-alarms-test.js#L26-L59),
private multipart uploads, ranges and restore on a pinned release. A bucket used for cluster recovery does not prove R2 parity for application uploads.

**Rivet Actors** are the closest independent match. [Self-hosted nodes and control plane](https://github.com/rivet-dev/rivet#deployment-options) are an option for a team already operating that infrastructure.

Try one actor for the server and one per workspace. Rivet documents a [native Rust SDK](https://rivet.dev/changelog/2026-11-06-rust-sdk-for-rivet-actors-is-now-generally-available/),
[durable SQLite per actor](https://rivet.dev/docs/actors/sqlite/), [raw HTTP and WebSockets](https://rivet.dev/docs/actors/request-handler/)
and [schedules that survive sleep](https://rivet.dev/docs/actors/schedule/). Use private object storage for files.
[Low-level HTTP bodies stream](https://rivet.dev/docs/actors/limits/); action limits are not the raw upload limit.

Actions can overlap. The [RivetKit 3.1.7 Rust transaction callback](https://docs.rs/rivetkit/3.1.7/rivetkit/sqlite/trait.SqliteDbExt.html)
returns a future, unlike moot's closure. Prove the adapter, FTS5, rollback and publication order before counting SQL reuse.
The socket guide calls hibernation beta and off by default. Check the [Rust hooks](https://docs.rs/rivetkit/3.1.7/rivetkit/actor/trait.Actor.html)
with a sleeping, revoked client. A 15-second application ping may erase the benefit of sleeping.

## WebAssembly components and edge services

- **WASI Preview 2 / Wasmtime.** [Rust `wasm32-wasip2`](https://doc.rust-lang.org/rustc/platform-support/wasm32-wasip2.html)
  produces a component. The [HTTP proxy world, 0.2.8](https://raw.githubusercontent.com/WebAssembly/wasi-http/v0.2.8/wit/proxy.wit)
  supplies HTTP, clocks and randomness, not a database, socket registry or alarms. Use [Wasmtime `serve`](https://docs.wasmtime.dev/cli-options.html)
  for an HTTP portability test, not a production host by itself. A real host would still own those missing services.
- **wasmCloud and Spin.** [wasmCloud v2](https://wasmcloud.com/docs/faq.md) offers [HTTP, messaging, blob and Postgres interfaces](https://wasmcloud.com/docs/kubernetes-operator/host-interface-configuration.md).
  Verify transaction scope across statements. [Spin v4](https://spinframework.dev/v4/http-trigger) does not reuse P2 HTTP instances;
  P3 reuse is not workspace ownership. Its [SQLite databases](https://spinframework.dev/v4/sqlite-api-guide) are granted by manifest.
  Neither fact establishes per-workspace routing, ordered socket delivery or revocation. Prefer the native chart unless isolation is the goal.
- **Fastly Compute.** Its [Rust guide](https://www.fastly.com/documentation/guides/compute/developer-guides/rust/) targets `wasm32-wasip1`, not P2.
  [Passthrough](https://www.fastly.com/documentation/guides/real-time-communication/websockets/working-with-websockets-passthrough/) needs an origin;
  [Fanout](https://www.fastly.com/documentation/guides/concepts/real-time-messaging/fanout/) brokers channels.
  Neither supplies transactional replay. Do not rely on [eventually consistent edge stores](https://www.fastly.com/documentation/guides/concepts/edge-state/data-stores/)
  for access revocation. Consider it in front of a server, not instead of one.
- **Deno Deploy.** [Classic closed on 20 July 2026](https://github.com/denoland/docs/pull/3508). The newer
  [runtime](https://docs.deno.com/deploy/reference/runtime/) allows subprocesses and WebSockets, but instances can overlap and be evicted.
  Its docs announce an **April 2027 shutdown** of the hosted service ([announcement](https://deno.com/blog/cloudflare)). Do not target it.

## What would change the shortlist?

Adapt the [planned local checks](../design/testing.md#cloudflare-checks) to each candidate. Run real handlers: evict between sign-in steps,
reject a wrong origin, interrupt a write before and after commit, retry with the same nonce, replay once, revoke while idle,
and verify no subsequent private frame. Then exercise uploads and ranges, repeated alarms, signed webhooks, Web Push,
CLI login and `watch`, and [Streamable HTTP MCP at both scopes](../../crates/moot-server/src/mcp.rs). Stop if parity needs
weaker checks or a forked client. Generalize only the calls that a second implementation actually shares, not a universal host trait.
