import { createHash } from "node:crypto";
import { cp, mkdir, mkdtemp, readFile, rename, rm } from "node:fs/promises";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import type { Event } from "../src/api/events";
import { box, message, send, texts } from "./chat";
import { expect, test } from "./fixtures";
import { bytes } from "./given";
import { hosted } from "./host";
import { documentLoads } from "./navigation";
import { callerOf, cookieOf } from "./person";
import { withReleasedMoot } from "./released";
import { BINARY, Server, TEMP } from "./server";

const nav = (page: Page) => page.getByRole("navigation", { name: "Channels and direct messages" });
const main = (page: Page) => page.getByRole("main");

async function jump(page: Page, name: string) {
  await page.keyboard.press("ControlOrMeta+k");
  await expect(page.getByRole("combobox", { name: "Jump to or search" })).toBeFocused();
  await page.keyboard.type(name);
  await expect(page.getByRole("option").and(page.locator("[data-highlighted]"))).toContainText(name);
  await page.keyboard.press("Enter");
  await expect(box(page, name)).toBeFocused();
}

test("E6-01 a day on three devices", async ({ server }) => {
  const step = test.step;
  const sanne = await step("01 Set up the workshop", () => server.setup());
  const ben = await step("02 Invite Ben", () => server.join("ben", "Ben Okafor"));
  const cara = await step("03 Invite Cara", () => server.join("cara", "Cara Chen"));
  const hers = await step("04 Open chat at the desk", () => sanne.open("/c/1", { live: true }));
  const his = await step("05 Open chat on the phone", () => ben.open("/c/1", { size: "phone", live: true }));
  const keys = await step("06 Open chat to use with keys only", () => cara.open("/c/1", { live: true }));

  const morning = "Bring the blue van";
  await step("07 Start the day from the desk", () => send(hers, morning));
  await step("08 Answer from the phone", () => send(his, "I have the keys"));
  await step("09 Answer with only keys", async () => {
    await expect(box(keys)).toBeFocused();
    await keys.keyboard.type("I can drive");
    await keys.keyboard.press("Enter");
  });
  const root = await step("10 See the three messages live", async () => {
    await Promise.all([hers, his, keys].map((page) => expect(texts(page)).toHaveText([morning, "I have the keys", "I can drive"])));
    return (await sanne.api("message.list", { channel: 1 })).items[0]!.id;
  });
  const edited = "Bring the green van";
  const van = (page: Page) => page.getByRole("article").filter({ hasText: edited });
  await step("11 Correct which van", () => sanne.api("message.edit", { message_id: root, text: edited }));
  await step("12 React to the correction", () => ben.api("message.react", { message_id: root, emoji: "👍" }));
  await step("13 Discuss it in a thread", () => cara.api("message.send", { channel: 1, thread_id: root, text: "It is out front" }));
  await step("14 See the thread and reaction counts", async () => {
    await expect(van(hers).getByRole("button", { name: /^1 reply/ })).toBeVisible();
    await expect(van(hers).getByRole("group", { name: "Reactions" })).toContainText("1");
  });
  const note = await step("15 Send a note that is no longer needed", () => sanne.api("message.send", { channel: 1, text: "Wait inside" }));
  await step("16 Remove the note live", async () => {
    await expect(message(his, "Wait inside")).toBeVisible();
    await sanne.api("message.delete", { message_id: note.id });
    await expect(message(his, "Wait inside")).toHaveCount(0);
  });

  const locker = await step("17 Make a room for the key code", () => sanne.api("channel.create", { name: "locker", kind: "private" }));
  await step("18 Add Ben to the private room", () => sanne.api("channel.add_member", { channel: locker.id, user: "ben" }));
  await step("19 Leave the code in the room", () => sanne.api("message.send", { channel: locker.id, text: "The code is 42" }));
  await step("20 Keep the room out of Cara's sidebar and boot", async () => {
    expect((await cara.api("client.boot", {})).channels.map(({ id }) => id)).not.toContain(locker.id);
    await expect(nav(keys).getByRole("link", { name: /locker/ })).toHaveCount(0);
  });
  const dm = await step("21 Open a direct message", () => ben.api("dm.open", { users: ["sanne"] }));
  await step("22 Ask Sanne to meet outside", async () => {
    await ben.api("message.send", { channel: dm.id, text: "Meet me outside" });
    await expect(nav(hers).getByRole("link", { name: /Ben Okafor,.*new for you/ })).toBeVisible();
  });
  const file = await step("23 Upload the route", async () => {
    const pdf = bytes("route.txt", 32, "text/plain");
    return sanne.api("file.upload", { name: pdf.name, type: pdf.mimeType, content: pdf.buffer.toString("base64") });
  });
  await step("24 Share the route on all three devices", async () => {
    await sanne.api("message.send", { channel: 1, text: "Here is the route", file_ids: [file.file!.id] });
    await Promise.all([hers, his, keys].map((page) => expect(page.getByText("route.txt", { exact: true })).toBeVisible()));
  });
  await step("25 Search for the van with keys only", async () => {
    await keys.keyboard.press("ControlOrMeta+f");
    await expect(keys.getByRole("textbox", { name: "Search messages" })).toBeFocused();
    await keys.keyboard.type("green van");
    await expect(keys.getByText("Bring the green van", { exact: true })).toBeVisible();
  });
  const plans = await step("26 Open a public room for plans", () => sanne.api("channel.create", { name: "plans" }));
  await step("27 Join it from the phone account", () => ben.api("channel.join", { channel: plans.id }));
  await step("28 Join it from the keyboard account", () => cara.api("channel.join", { channel: plans.id }));
  await step("29 Jump to plans with keys only", () => jump(keys, "plans"));
  await step("30 Make a plan with keys only", async () => {
    await keys.keyboard.type("Return by six");
    await keys.keyboard.press("Enter");
    await expect(message(keys, "Return by six")).toBeVisible();
  });
  await step("31 Go back to general with keys only", () => jump(keys, "general"));
  await step("32 Set a status and notifications before leaving", () => ben.api("user.update", { status: "On the road", notify: "all" }));
  const token = await step("33 Give the dispatch program a token", () => sanne.api("token.create", { name: "Dispatch" }));
  await step("34 Hear from the program", async () => {
    const address = server.at("/api/v1/message.send");
    const init = { method: "POST", headers: { authorization: `Bearer ${token.secret}`, "content-type": "application/json" }, body: JSON.stringify({ channel: 1, text: "Dispatch confirmed" }) };
    const answer = await (server.worker ? server.worker.post(address, init) : fetch(address, init));
    expect(answer.status).toBe(200);
    await expect(message(hers, "Dispatch confirmed")).toBeVisible();
  });
  await step("35 Revoke the program's token", () => sanne.api("token.revoke", { token_id: token.token.id }));
  await step("36 Make a separate workspace for tomorrow", () => sanne.api("workspace.create", { name: "Tomorrow", address: "tomorrow" }));
  await step("37 Visit the other workspace and come back", async () => {
    await nav(hers).getByRole("button", { name: "Test", exact: true }).click();
    await hers.getByRole("menuitem", { name: "Tomorrow" }).click();
    await nav(hers).getByRole("button", { name: /^Tomorrow\b/ }).click();
    await hers.getByRole("menuitem", { name: /^Test/ }).click();
    await expect(message(hers, "Dispatch confirmed")).toBeVisible();
  });
  await step("38 Mention Ben and Cara in plans, leaving it unread", () => sanne.api("message.send", { channel: plans.id, text: "@ben @cara the van is back" }));
  await step("39 See the same general history as the server", async () => {
    for (const [one, page] of [[sanne, hers], [ben, his], [cara, keys]] as const) {
      const history = (await one.api("message.list", { channel: 1 })).items.filter(({ deleted_at }) => deleted_at === null);
      await expect(main(page).locator("[data-slot=message-text]")).toHaveText(history.map(({ text, edited_at }) => text + (edited_at ? " (edited)" : "")));
      await expect(van(page).getByRole("button", { name: /^1 reply/ })).toBeVisible();
      await expect(main(page).getByRole("button", { name: "3 people" })).toBeVisible();
    }
  });
  await step("40 Live unread marks and mention counts match a fresh boot", async () => {
    await his.getByRole("button", { name: "Back to your conversations" }).tap();
    const check = async () => {
      for (const [one, page] of [[sanne, hers], [ben, his], [cara, keys]] as const) {
        const boot = await one.api("client.boot", {});
        for (const { name, me } of boot.channels.filter((channel) => channel.me && channel.name)) {
          const label = name + (me!.mention_count ? `, ${me!.mention_count} new for you` : me!.unread_count ? ", unread" : "");
          await expect(nav(page).getByRole("link", { name: label, exact: true })).toBeVisible();
        }
        await expect(nav(page).getByRole("link", { name: one === sanne ? "plans, unread" : "plans, 1 new for you", exact: true })).toBeVisible();
      }
    };
    await check();
    await Promise.all([hers, his, keys].map((page) => page.reload()));
    await check();
  });
});

/** Release §8: take out its folder, and the directory rows if they survived. */
async function takeOut(server: Server, id: number) {
  const saved = path.join(server.dir, `../moot-workspace-${id}`);
  await rename(path.join(server.dir, "workspaces", String(id)), saved);
  using db = new DatabaseSync(path.join(server.dir, "server.db"));
  db.prepare("DELETE FROM memberships WHERE workspace_id = ?").run(id);
  db.prepare("DELETE FROM workspaces WHERE id = ?").run(id);
  return saved;
}

async function asOlga(server: Server) {
  const token = new URL(await server.link("olga")).hash.slice(1);
  const answer = await fetch(`${server.url}/api/v1/auth.use_link`, {
    method: "POST", headers: { origin: server.url, "content-type": "application/json" }, body: JSON.stringify({ token }),
  });
  expect(answer.ok).toBe(true);
  return callerOf(server, { handle: "olga" }, cookieOf(answer));
}

async function restoreCopies(last: string) {
  const older = fileURLToPath(new URL("../../../moot-server/tests/data/v0.4.0/", import.meta.url));
  const data = await mkdtemp(path.join(TEMP, "moot-before-upgrade-"));
  try {
    await mkdir(path.join(data, "workspaces/1"), { recursive: true });
    await Promise.all([
      cp(path.join(older, "server.db"), path.join(data, "server.db")),
      cp(path.join(older, "workspace.db"), path.join(data, "workspaces/1/moot.db")),
    ]);
    // Both schemas from 0.4.0 need migrations. There is no new migration since 0.11.0 yet.
    const server = await Server.start({ binary: BINARY }, data);
    try {
      const olga = await asOlga(server);
      await olga("account.update", { handle: "olga-new" });
      const contents = "Upload after the migration";
      const { file } = await olga("file.upload", { name: "note.txt", content: Buffer.from(contents).toString("base64") });
      await olga("message.send", { channel: 1, text: "After the migration", file_ids: [file!.id] });
      await server.stop();
      for (const name of ["server.db", "workspaces/1/moot.db"]) {
        const db = path.join(server.dir, name);
        await rename(`${db}.v1`, db);
        await Promise.all(["-wal", "-shm"].map((suffix) => rm(`${db}${suffix}`, { force: true })));
      }
      await server.start({}, last);
      const restored = await asOlga(server); // the handle change was undone by restoring server.db
      expect((await restored("message.list", { channel: 1 })).items.map(({ text }) => text)).toEqual(["Hello"]);
      // Moving the database copies back does not rewind the bytes of local uploads.
      const digest = createHash("sha256").update(contents).digest("hex");
      expect(await readFile(path.join(server.dir, "workspaces/1/files", digest.slice(0, 2), digest), "utf8")).toBe(contents);
    } finally { await server.remove(); }
  } finally { await rm(data, { force: true, recursive: true }); }
}

test("E6-03 chat through an upgrade, then go back", async ({ browser }) => {
  await withReleasedMoot(async (last) => {
    const server = await hosted({ binary: last }, browser);
    try {
      const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
      sanne.expectErrors(/ERR_CONNECTION_REFUSED/, /404\b.*\/assets\//);
      const page = await sanne.open("/c/1", { live: true }), opened = await documentLoads(page);
      await send(page, "Before the upgrade");
      await expect.poll(async () => (await ben.api("message.list", { channel: 1 })).items.map(({ text }) => text)).toEqual(["Before the upgrade"]);
      await server.stop();
      await server.start({}, BINARY);
      expect((await ben.api("message.list", { channel: 1 })).items.map(({ text }) => text)).toEqual(["Before the upgrade"]);
      await ben.api("message.send", { channel: 1, text: "Across the upgrade" });
      await expect(texts(page)).toHaveText(["Before the upgrade", "Across the upgrade"]);
      expect(await opened()).toBe(0);
      await send(page, "From the old tab");
      await expect.poll(async () => (await ben.api("message.list", { channel: 1 })).items.at(-1)?.text).toBe("From the old tab");
      // Settings has an address, so it stays open even if a missing chunk makes the app reload once.
      await page.getByRole("button", { name: "Settings", exact: true }).click();
      await expect(page.getByRole("heading", { name: "Profile", exact: true })).toBeVisible();
      await page.getByRole("link", { name: "Back to chat" }).click();
      await page.getByRole("button", { name: "Add an emoji" }).click();
      await expect(page.getByRole("dialog", { name: "Emoji" }).getByRole("option").first()).toBeVisible();
      expect(sanne.watch.take()).toEqual([]);

      const { id } = await sanne.api("workspace.create", { name: "Later", address: "later" });
      await sanne.in("/later")("message.send", { channel: 1, text: "Keep this folder" });
      await sanne.close();
      await server.stop();
      const saved = await takeOut(server, id);
      using db = new DatabaseSync(path.join(saved, "moot.db"), { readOnly: true });
      expect(db.prepare("SELECT text FROM messages").get()?.text).toBe("Keep this folder");
      await server.start({}, last);
      expect((await sanne.api("workspace.list", {})).items.map(({ address }) => address)).toEqual(["test"]);
      expect((await sanne.api("message.list", { channel: 1 })).items[0]?.text).toBe("Before the upgrade");
    } finally {
      for (const person of server.people) await person.close();
      await server.remove();
    }
    await test.step("Restore the copies of databases that needed migrations", () => restoreCopies(last));
  });
});

// Node's WebSocket accepts request headers; the browser's type only describes protocols.
const ProgramSocket = WebSocket as unknown as new (url: string, options: { headers: Record<string, string> }) => WebSocket;
const finished = "All laps in";

function listen(socket: WebSocket) {
  const seen: string[] = [];
  let end = false, fault = "";
  const ready = new Promise<void>((resolve, reject) => {
    const fail = (why: string) => { fault = why; reject(new Error(why)); };
    socket.addEventListener("close", ({ code }) => fail(`Stream closed (${code})`));
    socket.addEventListener("error", () => fail("Stream error"));
    socket.addEventListener("message", ({ data }) => {
      const event = JSON.parse(String(data)) as Event;
      if (event.type === "ping") resolve();
      if (event.type === "reset") fail("Stream reset");
      if (event.type === "message.created") seen.push(event.data.message.text);
      if (event.type === "channel.updated" && event.data.channel.topic === finished) end = true;
    });
  });
  return { ready, seen, end: () => end, fault: () => fault };
}

test("E6-04 twenty people see every message once", async ({ server }) => {
  const sanne = await server.setup();
  const people = [sanne, ...await Promise.all(Array.from({ length: 19 }, (_, i) => server.join(`rider-${i + 1}`, `Rider ${i + 1}`)))];
  const sockets: WebSocket[] = [];
  try {
    const [pages, programs] = await Promise.all([
      Promise.all(people.slice(0, 4).map(async (one, i) => {
        const page = await one.open("/c/1", { size: i === 1 ? "phone" : "desktop", live: true });
        // Fit all 100 messages in the virtual list, while keeping the phone's narrow layout.
        await page.setViewportSize({ width: i === 1 ? 390 : 900, height: 6400 });
        return page;
      })),
      Promise.all(people.slice(4).map(async (one) => {
        const { secret } = await one.api("token.create", { name: "Lap counter", may: "write" });
        const headers = { authorization: `Bearer ${secret}`, "content-type": "application/json" };
        const socket = new ProgramSocket(server.at("/api/v1/events?since=0").replace(/^http/, "ws"), { headers });
        sockets.push(socket);
        const stream = listen(socket);
        await stream.ready;
        const say = (text: string) => fetch(server.at("/api/v1/message.send"), { method: "POST", headers, body: JSON.stringify({ channel: 1, text }) });
        return { stream, say };
      })),
    ]);
    const wanted: string[] = [];
    for (let lap = 1; lap <= 5; lap++) {
      const lines = people.map((_, who) => `Rider ${who + 1}: lap ${lap}`);
      wanted.push(...lines);
      await Promise.all(pages.map((page, i) => box(page).fill(lines[i]!)));
      // All twenty send at once. Enter shows a pending message; wait for its answer, not for the keystroke.
      await Promise.all(lines.map(async (text, who) => {
        const page = pages[who];
        if (page) {
          const [answer] = await Promise.all([
            page.waitForResponse((response) => response.url().endsWith("/message.send") && response.request().postDataJSON().text === text),
            who === 1 ? page.getByRole("button", { name: "Send", exact: true }).tap() : box(page).press("Enter"),
          ]);
          expect(answer.status(), text).toBe(200);
        } else {
          const answer = await programs[who - pages.length]!.say(text);
          expect(answer.status, text).toBe(200);
          await answer.json();
        }
      }));
    }
    const order = (await sanne.api("message.list", { channel: 1, limit: 200 })).items.map(({ text }) => text);
    expect(order.toSorted()).toEqual(wanted.sort());
    // This final event tells every program it has seen the whole burst, including any extra message.
    await sanne.api("channel.update", { channel: 1, topic: finished });
    await Promise.all([
      ...pages.map((page) => expect(texts(page)).toHaveText(order)),
      ...programs.map(async ({ stream }) => {
        await expect.poll(() => stream.fault() || stream.end()).toBe(true);
        expect(stream.seen).toEqual(order);
      }),
    ]);
  } finally { for (const socket of sockets) socket.close(); }
});
