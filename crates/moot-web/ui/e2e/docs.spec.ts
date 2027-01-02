import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { once } from "node:events";
import { readFile, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { delimiter, dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { expect, test as base } from "@playwright/test";
import { hosted } from "./host";
import { callerOf, SANNE } from "./person";
import { BINARY, Server } from "./server";

// Run the text the site prints. Only its example address is replaced; secrets and ids come from this test's server.
const site = new URL("../../../../site/src/", import.meta.url);
type Examples = {
  commands: Record<"first" | "events" | "sendFile" | "saveFile" | "runBot" | "loginBot" | "watchBot" | "replyAsBot" | "postHook", string>;
  webhookExcerpt: Record<string, unknown>;
};

const test = base.extend<{ docs: Awaited<ReturnType<typeof start>> }>({
  docs: async ({}, use) => {
    const docs = await start();
    try { await use(docs); } finally { await docs.close(); }
  },
});

async function start(demo = true) {
  const examples = JSON.parse(await readFile(new URL("guide-examples.json", site), "utf8")) as Examples;
  const bot = (await readFile(new URL("bot.mjs", site), "utf8")).trim();
  const fresh = demo ? undefined : await hosted({ binary: BINARY });
  const server = fresh ?? await Server.start({ kind: "team", binary: BINARY });
  let api = callerOf(server, SANNE);
  if (fresh) {
    try {
      const owner = await fresh.setup();
      await owner.api("workspace.create", { name: "Stroopwafel Software", address: "stroopwafel" });
      api = owner.in("/stroopwafel");
    } catch (error) { await server.remove(); throw error; }
  }
  const cwd = dirname(server.dir);
  const children: ChildProcessWithoutNullStreams[] = [];
  const shell = (command: string, input = "", more: NodeJS.ProcessEnv = {}) => {
    const child = spawn("bash", ["-ec", command.replaceAll("https://chat.example.com", server.url)], {
      cwd, detached: true,
      env: { HOME: cwd, XDG_CONFIG_HOME: cwd, PATH: `${dirname(BINARY)}${delimiter}${process.env.PATH}`, ...more },
    });
    children.push(child);
    child.stdin.end(input && `${input}\n`);
    return child;
  };
  const run = async (command: string, input = "", env: NodeJS.ProcessEnv = {}) => {
    const child = shell(command, input, env);
    let out = "", err = "";
    child.stdout.on("data", part => { out += part; });
    child.stderr.on("data", part => { err += part; });
    const [exit] = await once(child, "close");
    expect(exit, err).toBe(0);
    return out.trim();
  };
  const close = async () => {
    for (const child of children) if (child.exitCode === null && child.signalCode === null) process.kill(-child.pid!, "SIGTERM");
    await server.remove();
  };
  return { ...examples, bot, api, cwd, run, shell, close };
}

// Boot gives a cursor before the bot opens its socket. Watch's own startup line comes after boot too.
function lineOf(child: ChildProcessWithoutNullStreams, pipe: "stdout" | "stderr", matches: (line: string) => boolean) {
  const lines = createInterface({ input: child[pipe] });
  return new Promise<string>((resolve, reject) => {
    const timer = setTimeout(() => { reject(new Error(`No matching line on ${pipe}`)); lines.close(); }, 10_000);
    lines.once("close", () => { clearTimeout(timer); reject(new Error(`${pipe} ended before the expected line`)); });
    lines.on("line", line => { if (matches(line)) { resolve(line); lines.close(); } });
  });
}

test("the API guides send a message, read events and round-trip a file", async ({ docs }) => {
  const { api, run, cwd, commands } = docs;
  const { secret } = await api("token.create", { name: "Docs", may: "write" });
  const { seq } = await api("event.list", {});
  const sent = JSON.parse(await run(commands.first, secret));
  expect(sent).toMatchObject({ text: "Hello from a script.", thread_id: null });
  expect(sent.id).toBeGreaterThan(0);
  await run(commands.loginBot, secret);
  const events = JSON.parse(await run(commands.events, "", { MOOT_SINCE: String(seq) }));
  expect(events).toMatchObject({ reset: false, truncated: false });
  expect(events.items).toContainEqual(expect.objectContaining({ type: "message.created", data: expect.objectContaining({ message: sent }) }));
  expect(events.seq).toBeGreaterThan(seq);
  await writeFile(join(cwd, "plan.txt"), "Put the export on the invoice page.\n");
  const withFile = JSON.parse(await run(commands.sendFile));
  expect(withFile).toMatchObject({ text: "Here is the plan.", files: [{ name: "plan.txt" }] });
  await run(commands.saveFile, "", { MOOT_FILE_ID: String(withFile.files[0].id) });
  expect(await readFile(join(cwd, "saved-plan.txt"), "utf8")).toBe("Put the export on the invoice page.\n");
});

test("the bot program and the shell commands can answer a mention", async ({ docs }) => {
  const { api, cwd, shell, run, commands, bot } = docs;
  const user = await api("user.create_bot", { handle: "docs-bot", name: "Docs bot" });
  await api("channel.add_member", { channel: "general", user: user.id });
  const { secret } = await api("token.create", { user: user.id, name: "Docs bot", may: "write" });
  await writeFile(join(cwd, "bot.mjs"), bot);
  const child = shell(commands.runBot, secret);
  await lineOf(child, "stdout", line => line === "Listening for events.");
  const first = await api("message.send", { channel: "general", text: "@docs-bot Who is on call?" });
  const answer = { text: "Priya until 08:00, then Daan.", user_id: user.id };
  await expect.poll(async () => (await api("message.list", { channel: "general", thread_id: first.id })).items).toContainEqual(expect.objectContaining(answer));
  process.kill(-child.pid!, "SIGTERM");
  await once(child, "close");

  await run(commands.loginBot, secret);
  const watch = shell(commands.watchBot);
  await lineOf(watch, "stderr", line => line.includes("Watching Stroopwafel Software as @docs-bot"));
  const frame = lineOf(watch, "stdout", line => line.includes("Who is on call now?"));
  const next = await api("message.send", { channel: "general", text: "@docs-bot Who is on call now?" });
  expect(JSON.parse(await frame)).toMatchObject({ type: "message.created", data: { message: { id: next.id } } });
  await run(commands.replyAsBot, "", { MOOT_MESSAGE_ID: String(next.id) });
  expect((await api("message.list", { channel: "general", thread_id: next.id })).items).toContainEqual(expect.objectContaining(answer));
});

test("the webhook command posts and the outgoing payload matches the page", async () => {
  const docs = await start(false); // The demo does not send outgoing webhooks.
  const { api, run, commands, webhookExcerpt } = docs;
  const received = Promise.withResolvers<unknown>();
  const receiver = createServer(async (request, response) => {
    let body = "";
    for await (const chunk of request) body += chunk;
    const payload = JSON.parse(body);
    if (payload.data?.message?.text === "Build 212 passed") received.resolve(payload);
    response.writeHead(204).end();
  });
  receiver.listen(0, "127.0.0.1");
  try {
    await once(receiver, "listening");
    await api("webhook.create", { kind: "outgoing", url: `http://localhost:${(receiver.address() as AddressInfo).port}/moot` });
    const { post_url } = await api("webhook.create", { kind: "incoming", name: "Builds", channel: "general" });
    expect(await run(commands.postHook, post_url!)).toBe("ok");
    expect(await received.promise).toMatchObject(webhookExcerpt);
  } finally {
    receiver.closeAllConnections();
    receiver.close();
    await docs.close();
  }
});