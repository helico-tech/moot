import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { Miniflare } from "miniflare";

const here = process.argv[2];
function schema(kind) {
  const dir = `${here}/../../../crates/moot-server/migrations/${kind}`;
  const files = readdirSync(dir).filter(name => name.endsWith(".sql")).sort();
  // workerd expects a statement, not a trailing SQL comment, at the end of a batch.
  const value = files.map(name => readFileSync(`${dir}/${name}`, "utf8")).join("\n") + "\nSELECT 1;";
  return { type: "text", value };
}

const config = {
  name: "proof",
  compatibilityDate: "2026-12-17",
  manifest: {
    mainModule: "store.mjs",
    modules: { "store.mjs": { type: "esm", contents: readFileSync(`${here}/store.mjs`, "utf8") } },
  },
  exports: {
    Server: { type: "durable-object", storage: "sqlite" },
    Workspace: { type: "durable-object", storage: "sqlite" },
  },
  env: {
    SERVER: { type: "durable-object", worker: "proof", exportName: "Server" },
    WORKSPACES: { type: "durable-object", worker: "proof", exportName: "Workspace" },
    FILES: { type: "r2" },
    SERVER_SCHEMA: schema("server"),
    WORKSPACE_SCHEMA: schema("workspace"),
  },
};

// Each phase gets a fresh workerd process. Only disk state and client cursors/addresses survive.
async function run(phase) {
  const mf = new Miniflare({
    host: "127.0.0.1", port: 0, cf: false, enableDevRegistry: false,
    resourcePersistencePath: "./state", workers: [{ config }],
  });
  try {
    const servers = await mf.getDurableObjectNamespace("SERVER");
    const spaces = await mf.getDurableObjectNamespace("WORKSPACES");
    const server = () => servers.getByName("server");
    const workspace = id => spaces.getByName(String(id));
    const state = async () => ({ ...await server().state() }); // Materialize the Miniflare RPC proxy.
    async function request(path, status, user = "owner", options = {}) {
      const response = await mf.dispatchFetch(`http://127.0.0.1${path}`, {
        ...options, headers: { "X-Proof-User": user, ...options.headers },
      });
      assert.equal(response.status, status, `${user} ${path}: expected ${status}, got ${response.status}`);
      return response;
    }
    await phase({ server, workspace, state, request });
  } finally {
    await mf.dispose();
  }
}

const pending = {
  rows: [
    { id: 1, address: "early", ready: 0, making_by: 1 },
    { id: 2, address: "late", ready: 0, making_by: 1 },
  ],
  memberships: [], actions: [],
};
await run(async ({ server, state, request }) => {
  await server().setup();
  await assert.rejects(server().create("early", "before"), /interrupted before initialization/);
  await assert.rejects(server().create("late", "lost"), /reply lost after initialization/);
  assert.deepEqual(await state(), pending);
  await request("/early/", 404);
  await request("/late/", 404);
});

const bytes = Uint8Array.of(0, 255, 12, 27, 128, 45, 99, 0);
let cursor, file;
const sent = { id: 1, text: "first" };
const attached = { id: 2, text: "attached" };
const created = { seq: 1, type: "channel.created", message_id: null, text: null };
const event = (seq, { id, text }) => ({ seq, type: "message.created", message_id: id, text });
await run(async ({ server, workspace, state, request }) => {
  assert.deepEqual(await state(), pending);
  await request("/early/", 404);
  await request("/late/", 404);
  await assert.rejects(server().repair(true), /probe unavailable/);
  assert.deepEqual(await state(), pending);
  await request("/late/", 404);
  for (let pass = 1; pass <= 2; pass++) {
    await server().repair();
    assert.deepEqual(await state(), {
      rows: [{ id: 2, address: "late", ready: 1, making_by: null }],
      memberships: [{ account_id: 1, workspace_id: 2 }],
      actions: [{ by_id: 1, op: "workspace.create", target_id: 2 }],
    });
    await request("/early/", 404);
    assert.deepEqual(await (await request("/late/", 200)).json(), { messages: [], events: [] });
  }
  assert.equal(await server().create("early"), 3); // Reuse the released address, never its old object.
  console.log("PASS: both interruptions survived restart; two repairs published only the completed workspace once");

  const peer = await server().resolve("late", "peer");
  await workspace(2).addPrivateChannelAndPeer(peer.uid);
  cursor = await workspace(2).send(sent.text);
  assert.equal(cursor, 2);
  file = await (await request("/late/api/v1/files", 200, "owner", { method: "POST", body: bytes })).json();
  assert.equal(file.url, "/late/files/1/note.bin");
  await assert.rejects(workspace(2).send("rolled back", file.id, true), /rollback after event/);
  assert.deepEqual(await (await request("/late/", 200)).json(), { messages: [sent], events: [created, event(2, sent)] });
  assert.equal(await workspace(2).send(attached.text, file.id), 3);
});

await run(async ({ workspace, request }) => {
  const resumed = await (await request(`/late/?since=${cursor}`, 200)).json();
  assert.deepEqual(resumed, { messages: [sent, attached], events: [event(3, attached)] });
  assert.deepEqual(await (await request("/late/", 200)).json(), {
    messages: [sent, attached], events: [created, event(2, sent), event(3, attached)],
  });
  assert.deepEqual(await (await request("/early/", 200)).json(), { messages: [], events: [] });
  console.log("PASS: late rollback left no message or event; replay resumed after the saved cursor across restart");

  const full = await request(file.url, 200);
  assert.deepEqual(new Uint8Array(await full.arrayBuffer()), bytes);
  const range = { headers: { Range: "bytes=1-4" } };
  const part = await request(file.url, 206, "owner", range);
  assert.equal(part.headers.get("Content-Range"), "bytes 1-4/8");
  assert.deepEqual(new Uint8Array(await part.arrayBuffer()), bytes.slice(1, 5));
  assert.deepEqual(await (await request("/late/", 200, "peer")).json(), { messages: [], events: [] });
  for (const options of [{}, range]) {
    const denied = await request(file.url, 404, "peer", options);
    assert.equal((await denied.arrayBuffer()).byteLength, 0);
    assert.equal(denied.headers.get("Content-Range"), null);
  }
  await workspace(2).admitPeerToPlans();
  const allowed = await request(file.url, 206, "peer", range);
  assert.deepEqual(new Uint8Array(await allowed.arrayBuffer()), bytes.slice(1, 5));
  console.log("PASS: private R2 bytes and range survived restart; peer denied until admitted to the channel");
});
