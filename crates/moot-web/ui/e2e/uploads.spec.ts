import { createHash } from "node:crypto";
import type { Locator, Page } from "@playwright/test";
import { box, message, send } from "./chat";
import { expect, test } from "./fixtures";
import { bytes, give, type Given, picture } from "./given";

// Files on a message that is being written (ui.md, 5.4). What becomes of them in the conversation is in files.spec.ts.

const UPLOAD = "**/api/v1/files?*";
const button = (page: Page, name: string | RegExp) => page.getByRole("button", { name, exact: true });
const composer = (page: Page, name = "Message #general") => page.getByRole("group", { name, exact: true });
const tiles = (page: Page, name?: string) => composer(page, name).getByRole("listitem");
const tile = (page: Page, name: string) => tiles(page).filter({ hasText: name });
/** How much of a file is on its way: 0 to 100. Nothing once the server has it. */
const progress = (page: Page) => composer(page).getByRole("progressbar");

/** With the button, as a person picks them. */
async function pick(page: Page, files: Given[], label = "Add files") {
  const chooser = page.waitForEvent("filechooser");
  await button(page, label).click();
  await (await chooser).setFiles(files);
}
/** The files of the messages: cards, and pictures in their place. */
const sent = (on: Page | Locator) => on.getByRole("log").getByRole("group", { name: "Files", exact: true }).locator("a, [data-slot=picture]");
const names = (on: Page | Locator) => expect.poll(() => sent(on).evaluateAll((all) => all.map((one) => (one.querySelector("[title]") ?? one).getAttribute("title"))));
const sha256 = (data: Buffer) => createHash("sha256").update(data).digest("hex");

test("E3-01 a file that is picked, one that is pasted and one that is dropped go with the text @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await sanne.open("/c/1"), his = await ben.open("/c/1");
  await expect(box(his)).toBeVisible();
  const [plan, photo, wide] = [bytes("frame plan.pdf", 400_000, "application/pdf"), picture("photo.png", 60, 90), picture("wide.png", 200, 40)];

  // The first one is held back until it was seen on its way.
  const go = Promise.withResolvers<void>();
  await page.route(UPLOAD, async (route) => { await go.promise; await route.continue(); });
  await box(page).fill("The plan, and how it looks.");
  await pick(page, [plan]);
  await expect(progress(page)).toHaveAccessibleName("Uploading frame plan.pdf");
  await expect(tile(page, "frame plan")).toContainText("400 KB");
  await expect(box(page)).toBeFocused();
  await give(box(page), ["paste"], [photo]);
  const main = page.getByRole("main");
  await give(main, ["dragenter", "dragover"], [wide]);
  await expect(main.getByText("Drop files to add them to #general")).toBeVisible();
  await give(main, ["drop"], [wide]);
  await expect(main.getByText("Drop files to add them")).toHaveCount(0);
  await expect(tiles(page)).toHaveCount(3);
  await expect(tile(page, "photo").locator("img")).toHaveJSProperty("naturalWidth", 60);
  go.resolve();
  await expect(progress(page)).toHaveCount(0);
  await page.keyboard.press("Enter");

  await expect(tiles(page)).toHaveCount(0);
  await expect(box(page)).toHaveValue("");
  await expect(message(page, "The plan, and how it looks.")).toBeVisible();
  await names(his).toEqual(["frame plan.pdf", "photo.png", "wide.png"]); // in the order in which they were added
  for (const [i, { buffer }] of [plan, photo, wide].entries()) {
    const got = await his.context().request.get(await sent(his).nth(i).evaluate((one) => (one as HTMLAnchorElement).href ?? one.querySelector("img")!.src));
    expect(sha256(await got.body())).toBe(sha256(buffer));
  }
  // The browser has measured the pictures, so that there is room for them before they load.
  const { files } = (await ben.api("message.list", { channel: 1 })).items[0]!;
  expect(files.map(({ width, height }) => [width, height])).toEqual([[null, null], [60, 90], [200, 40]]);

  // A message can be files alone. In a thread and in a direct message it is the same.
  await message(page, "The plan, and how it looks.").hover();
  await button(page, "Reply in thread to your message").click();
  const pane = page.getByRole("complementary");
  await give(pane, ["dragenter"], [wide]);
  await expect(pane.getByText("Drop files to add them to your reply")).toBeVisible();
  await expect(main.getByText("Drop files to add them")).toHaveCount(0);
  await give(pane, ["drop"], [wide]);
  await expect(tiles(page, "Reply in thread")).toHaveCount(1);
  await expect(tiles(page)).toHaveCount(0);
  await button(page, "Send to thread").click();
  await names(pane).toEqual(["frame plan.pdf", "photo.png", "wide.png", "wide.png"]); // the first three are of the root
  const { id } = await sanne.api("dm.open", { users: ["ben"] });
  await page.goto(`/c/${id}`);
  await pick(page, [photo]);
  await expect(tiles(page, "Message Ben Okafor")).toHaveCount(1);
  await button(page, "Send").click();
  await names(page).toEqual(["photo.png"]);
});

test.describe("with a limit of 1 MB", () => {
  test.use({ serve: { env: { MOOT_MAX_UPLOAD: "1000000" } } });
  test("E3-02 a file that is too large is not uploaded, and all else stays", async ({ server }) => {
    const sanne = await server.setup(), page = await sanne.open("/c/1"), asked: string[] = [];
    page.on("request", (request) => { if (request.url().includes("/api/v1/files")) asked.push(new URL(request.url()).searchParams.get("name")!); });
    await box(page).fill("Both of them.");
    await pick(page, [bytes("film.mp4", 2_000_000), bytes("small.zip", 1000), bytes("nothing.txt", 0)]);
    for (const why of ["film.mp4 is too big. The limit is 1 MB.", "nothing.txt is empty."]) await expect(page.getByRole("alert").filter({ hasText: why })).toBeVisible();
    await expect(tiles(page)).toHaveCount(1);
    await expect(box(page)).toHaveValue("Both of them.");
    await page.keyboard.press("Enter");
    await expect(message(page, "Both of them.")).toBeVisible();
    await names(page).toEqual(["small.zip"]);
    expect(asked).toEqual(["small.zip"]);

    // Ten at a time.
    await pick(page, Array.from({ length: 12 }, (_, i) => bytes(`${i + 1}.zip`, 10)));
    await expect(page.getByRole("alert").filter({ hasText: "You can add 10 files at a time. 2 were left out." })).toBeVisible();
    await expect(tiles(page)).toHaveCount(10);
    await button(page, "Send").click();
    await expect(sent(page)).toHaveText(["small.zip1 KB", ...Array.from({ length: 10 }, (_, i) => `${i + 1}.zip10 bytes`)]);
  });
});

test("E3-03 the connection breaks half way: the file says so, and goes the second time", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1");
  sanne.expectErrors(/ERR_CONNECTION_/, /ERR_EMPTY_RESPONSE/, /ERR_INCOMPLETE_CHUNKED/, /WebSocket/);
  const line = await page.context().newCDPSession(page);
  await line.send("Network.enable");
  const speed = (uploadThroughput: number) => line.send("Network.emulateNetworkConditions", { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput });
  await speed(500_000);
  await pick(page, [bytes("film.mp4", 3_000_000, "video/mp4")]);
  await expect(async () => expect(Number(await progress(page).getAttribute("aria-valuenow"))).toBeGreaterThan(10)).toPass();
  await box(page).fill("Look at this.");
  await page.keyboard.press("Enter"); // it waits for the file
  await expect(box(page)).not.toBeEditable();
  await server.crash();
  await expect(tile(page, "film")).toContainText("Upload failed.");
  await expect(progress(page)).toHaveCount(0);
  await expect(box(page)).toBeEditable();
  await expect(box(page)).toHaveValue("Look at this.");
  await expect(page.getByRole("article")).toHaveCount(0);

  await speed(-1);
  await server.start();
  await button(page, "Try again: film.mp4").click();
  await expect(tile(page, "film")).not.toContainText("Upload failed.");
  await expect(progress(page)).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(message(page, "Look at this.")).toBeVisible();
  await expect(sent(page)).toHaveText(["film.mp43 MB"]);
  // The page shows it before the server has it.
  await expect(async () => expect((await sanne.api("message.list", { channel: 1 })).items.map(({ files }) => files.map(({ name, size }) => [name, size]))).toEqual([[["film.mp4", 3_000_000]]])).toPass();
});

test("what is sent during an upload waits for it, also in another conversation, until Esc takes it back", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1");
  const other = await sanne.api("channel.create", { name: "other" });
  const held: (() => void)[] = [];
  await page.route(UPLOAD, async (route) => { await new Promise<void>((go) => held.push(go)); await route.continue(); });

  await pick(page, [bytes("a.zip", 100)]);
  await box(page).fill("With the file.");
  await page.keyboard.press("Enter");
  const spins = button(page, "Send");
  await expect(spins).toHaveAttribute("aria-busy", "true");
  await expect(box(page)).not.toBeEditable();
  await expect(box(page)).toHaveValue("With the file.");
  await page.keyboard.press("Escape");
  await expect(spins).not.toHaveAttribute("aria-busy");
  await expect(box(page)).toBeEditable();
  await expect(box(page)).toBeFocused();

  // It goes while somebody looks at something else, and what they write there stays.
  await page.keyboard.press("Enter");
  await expect(spins).toHaveAttribute("aria-busy", "true");
  await page.getByRole("navigation").getByRole("link", { name: "other" }).click();
  await box(page, "other").fill("Something else");
  await expect(composer(page, "Message #other").getByRole("listitem")).toHaveCount(0);
  held[0]!();
  await expect(async () => expect((await sanne.api("message.list", { channel: 1 })).items.map(({ text, files }) => [text, files.length])).toEqual([["With the file.", 1]])).toPass();
  await expect(box(page, "other")).toHaveValue("Something else");
  await page.getByRole("navigation").getByRole("link", { name: "general" }).click();
  await expect(message(page, "With the file.")).toHaveCount(1);
  await expect(box(page)).toHaveValue("");
  await expect(tiles(page)).toHaveCount(0);
  expect((await sanne.api("message.list", { channel: other.id })).items).toEqual([]);

  // Without the file it is another message, which does not go by itself.
  await pick(page, [bytes("b.zip", 100)]);
  await box(page).fill("Without it.");
  await page.keyboard.press("Enter");
  await expect(spins).toHaveAttribute("aria-busy", "true");
  await expect.poll(() => held.length).toBe(2);
  await button(page, "Remove b.zip").click();
  await expect(tiles(page)).toHaveCount(0);
  await expect(spins).not.toHaveAttribute("aria-busy");
  await expect(box(page)).toHaveValue("Without it.");
  await page.keyboard.press("Enter");
  await expect(message(page, "Without it.")).toBeVisible();

  // In a thread Esc closes the pane too, but the first one only takes the reply back.
  await message(page, "Without it.").hover();
  await button(page, "Reply in thread to your message").click();
  const pane = page.getByRole("complementary"), reply = page.getByRole("textbox", { name: "Reply in thread" });
  await give(reply, ["paste"], [bytes("c.zip", 100)]);
  await reply.fill("And a reply.");
  await reply.press("Enter");
  await expect(reply).not.toBeEditable();
  await page.keyboard.press("Escape");
  await expect(reply).toBeEditable();
  await expect(reply).toHaveValue("And a reply.");
  await expect(tiles(page, "Reply in thread")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(pane).toHaveCount(0);
});

test("a message that did not go because of its file says so to who has left the conversation, and one with files is there after a reload", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1");
  sanne.expectErrors(/ERR_FAILED/, /503/, /ERR_CONNECTION/);
  await sanne.api("channel.create", { name: "other" });
  const go = Promise.withResolvers<void>();
  await page.route(UPLOAD, async (route) => { await go.promise; await route.abort(); });
  await pick(page, [bytes("a.zip", 100)]);
  await box(page).fill("With the file.");
  await page.keyboard.press("Enter");
  await page.getByRole("navigation").getByRole("link", { name: "other" }).click();
  await expect(box(page, "other")).toBeVisible();
  go.resolve();
  await expect(page.getByRole("alert")).toContainText("Message not sent in #general.");
  await page.getByRole("alert").getByRole("button", { name: "Open" }).click();
  await expect(tile(page, "a.zip")).toContainText("Upload failed.");
  await expect(box(page)).toHaveValue("With the file.");

  // Send tries the file once more. The server then takes the file, and not the message.
  await page.unroute(UPLOAD);
  await page.route("**/api/v1/message.send", (route) => route.fulfill({ status: 503, json: { error: { code: "unavailable", message: "Not now." } } }));
  await button(page, "Send").click();
  await expect(page.getByText("Not sent.")).toBeVisible();
  await names(page).toEqual(["a.zip"]);
  await page.unroute("**/api/v1/message.send");
  await page.reload();
  await names(page).toEqual(["a.zip"]);
  await button(page, "Try again").click();
  await expect(page.getByText("Not sent.")).toHaveCount(0);
  await expect(async () => expect((await sanne.api("message.list", { channel: 1 })).items.map(({ text, files }) => [text, files.map(({ name }) => name)])).toEqual([["With the file.", ["a.zip"]]])).toPass();
});

test("three files on a phone are all there to see, and of more the one that failed comes into view", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1", { size: "phone" });
  sanne.expectErrors(/ERR_FAILED/);
  await page.route("**/api/v1/files?name=5.zip*", (route) => route.abort());
  const list = composer(page).getByRole("list", { name: "Files" });
  /** How far the list shows this one, with the 8 px in which it fades left out. */
  const whole = (name: string) => tile(page, name).evaluate((el) => {
    const its = el.getBoundingClientRect(), all = el.parentElement!.getBoundingClientRect();
    return its.top >= all.top + 7.5 && its.bottom <= all.bottom - 7.5;
  });
  const files = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => bytes(`${from + i}.zip`, 10));
  await pick(page, files(1, 3));
  await expect(tiles(page)).toHaveCount(3);
  for (const name of ["1.zip", "2.zip", "3.zip"]) expect(await whole(name)).toBe(true);

  await pick(page, files(4, 9));
  await expect(tile(page, "5.zip")).toContainText("Upload failed.");
  await expect(progress(page)).toHaveCount(0);
  await expect.poll(() => whole("5.zip")).toBe(true);
  expect(await list.evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true);
});

test("a thread that goes leaves its files to the channel, and a text that is pasted is a text", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), root = await ben.api("message.send", { channel: 1, text: "The rack" });
  const page = await sanne.open(`/c/1/t/${root.id}`), reply = page.getByRole("textbox", { name: "Reply in thread" });
  await reply.fill("Here it is.");
  await give(reply, ["paste"], [picture("image.png", 20, 20)], "Rack\t15 kg"); // Office: a picture of what is copied beside it
  await expect(tiles(page, "Reply in thread")).toHaveCount(0);
  await give(reply, ["paste"], [bytes("plan.zip", 100)], "plan.zip"); // the Finder: the name beside it
  await expect(tiles(page, "Reply in thread")).toHaveCount(1);
  await ben.api("message.delete", { message_id: root.id });
  await expect(tiles(page)).toHaveCount(1);
  await expect(box(page)).toHaveValue("Here it is.");
  await box(page).press("Enter");
  await names(page).toEqual(["plan.zip"]);
});

test("on a phone files are picked, sent and taken off with a finger", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1", { size: "phone" });
  const chooser = page.waitForEvent("filechooser");
  await button(page, "Add files").tap();
  await (await chooser).setFiles([picture("one.png", 30, 30), bytes("two.zip", 100)]);
  await expect(tiles(page)).toHaveCount(2);
  await expect(progress(page)).toHaveCount(0);
  const gone = page.waitForResponse("**/api/v1/file.delete"); // the server had it already
  await button(page, "Remove two.zip").tap();
  const { file_id } = (await gone).request().postDataJSON() as { file_id: number };
  await expect(sanne.api("file.show", { file_id })).rejects.toThrow("not_found");
  await expect(tiles(page)).toHaveCount(1);
  await send(page, "One");
  await names(page).toEqual(["one.png"]);
});
