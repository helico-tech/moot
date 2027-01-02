import type { Locator, Page } from "@playwright/test";
import { box, message, send, texts } from "./chat";
import { expect, test } from "./fixtures";
import { SANNE, Person } from "./person";

// Changing and deleting what was written, and what one can do with a message (ui.md, 5.4 and 5.5).

const editor = (page: Page) => page.getByRole("textbox", { name: "Edit message" });
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const more = (row: Locator) => row.getByRole("button", { name: /^More about / });
/** The actions of the menu. The emoji above them on a phone are in reactions.spec.ts. */
const items = (page: Page) => page.locator("[role=menuitem]:not([role=group] *)");
const sure = (page: Page) => page.getByRole("alertdialog", { name: "Delete this message?" });
/** Opens the menu of a message with the mouse. */
async function menu(page: Page, text: string) {
  await message(page, text).hover();
  await more(message(page, text)).click();
  await expect(page.getByRole("menu")).toBeVisible();
}
/** They have written these, and their page shows them. */
async function written(who: Person, page: Page, ...all: string[]) {
  for (const text of all) await who.api("message.send", { channel: 1, text });
  await expect(texts(page)).toHaveText(all);
}
/** A finger that stays on it, by the clock of the page, and then goes. `slip`: how far it moves first. */
async function hold(page: Page, on: Locator, ms: number, slip = 0) {
  const { x, y } = (await on.boundingBox())!, touch = await page.context().newCDPSession(page), at = (down: number) => [{ x: x + 8, y: y + 8 + down }];
  await touch.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: at(0) });
  if (slip) await touch.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: at(slip) });
  await page.clock.runFor(ms);
  await touch.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}

test("E1-10 edit and delete @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/"), his = await ben.open("/");
  for (const text of ["one", "two", "thre"]) await send(page, text);
  await expect(texts(his)).toHaveText(["one", "two", "thre"]); // the server has them all, so his comes after
  await send(his, "four");
  await expect(texts(page)).toHaveText(["one", "two", "thre", "four"]);

  // Up in the empty box, over the message of somebody else, to her own last one.
  await expect(box(page)).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(editor(page)).toBeFocused();
  await expect(editor(page)).toHaveValue("thre");
  await page.keyboard.type("e");
  await page.keyboard.press("Enter");
  await expect(editor(page)).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  for (const both of [page, his]) await expect(texts(both)).toHaveText(["one", "two", "three (edited)", "four"]);
  await expect(his.getByText("(edited)")).toHaveAttribute("title", /^Edited \w+day, .+ [AP]M$/);

  await menu(page, "one");
  await expect(items(page)).toHaveText(["Copy text", "Copy link", "Edit", "Delete"]);
  await items(page).filter({ hasText: "Delete" }).click();
  await expect(sure(page)).toContainText("It goes away for everyone.");
  await expect(sure(page)).toContainText("one");
  await sure(page).getByRole("button", { name: "Delete" }).click();
  await expect(sure(page)).toHaveCount(0);
  for (const both of [page, his]) await expect(texts(both)).toHaveText(["two", "three (edited)", "four"]);
  await expect(box(page)).toBeFocused();

  // Ben has neither on her messages, by no way, and she only Delete on his, because she is the owner.
  await menu(his, "two");
  await expect(items(his)).toHaveText(["Copy text", "Copy link"]);
  await his.keyboard.press("Escape");
  await message(his, "two").focus();
  for (const key of ["e", "Delete"]) await his.keyboard.press(key);
  await expect(editor(his).or(sure(his))).toHaveCount(0);
  await menu(page, "four");
  await expect(items(page)).toHaveText(["Copy text", "Copy link", "Delete"]);
  await page.keyboard.press("Escape");

  await page.reload();
  await expect(texts(page)).toHaveText(["two", "three (edited)", "four"]);
});

test("the toolbar of a message goes with the mouse, also after an edit from its menu", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  await written(sanne, page, "one", "two", "three");
  const bars = page.locator("[data-slot=message-actions]");
  for (const key of ["Escape", "Enter"]) {
    await menu(page, "two");
    await items(page).filter({ hasText: "Edit" }).click();
    await expect(editor(page)).toBeFocused();
    await page.keyboard.press(key);
    await expect(editor(page)).toHaveCount(0);
    await message(page, "three").hover();
    await expect(bars).toHaveCount(1);
    await box(page).hover();
    await expect(bars).toHaveCount(0);
  }
});

test("an edit is saved, given up, or asks to delete", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  await written(sanne, page, "one", "two");
  const edit = async () => { await menu(page, "one"); await items(page).filter({ hasText: "Edit" }).click(); await expect(editor(page)).toBeFocused(); };

  await edit();
  await page.keyboard.type(" and a half");
  await page.keyboard.press("Escape");
  await expect(texts(page)).toHaveText(["one", "two"]);
  await expect(box(page)).toBeFocused();
  await edit();
  await page.keyboard.type(" and a half");
  await button(page, "Cancel").click();
  await expect(texts(page)).toHaveText(["one", "two"]);

  // The same text is no change.
  await edit();
  await button(page, "Save").click();
  await expect(texts(page)).toHaveText(["one", "two"]);

  // More lines, and the marks of the composer.
  await edit();
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.type("half");
  await button(page, "Save").click();
  await expect(texts(page).first()).toHaveText("one\nhalf (edited)");

  // Without a text it is one to delete.
  await page.keyboard.press("ArrowUp");
  await editor(page).fill(" ");
  await page.keyboard.press("Enter");
  await expect(sure(page)).toContainText("two");
  await sure(page).getByRole("button", { name: "Cancel" }).click();
  await expect(editor(page)).toBeFocused();
  await page.keyboard.press("Enter");
  await sure(page).getByRole("button", { name: "Delete" }).click();
  await expect(texts(page)).toHaveText(["one\nhalf (edited)"]);
  await expect(editor(page)).toHaveCount(0);
  await expect(box(page)).toBeFocused();

  // The server's no leaves the text where it is.
  sanne.expectErrors(/500/);
  await page.route("**/api/v1/message.edit", (route) => route.fulfill({ status: 500 }));
  await page.keyboard.press("ArrowUp");
  await editor(page).fill("three");
  await page.keyboard.press("Enter");
  await expect(page.getByText("That didn’t work. Try again.")).toBeVisible();
  await expect(editor(page)).toHaveValue("three");
  await page.unroute("**/api/v1/message.edit");
  await page.keyboard.press("Enter");
  await expect(texts(page)).toHaveText(["three (edited)"]);
});

test("the keys on a message @webkit", async ({ server, browserName }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  await written(sanne, page, "one", "two", "three", "four");
  await message(page, "four").focus();
  await page.keyboard.press("ArrowUp");
  await expect(message(page, "three")).toBeFocused();

  // The focus shows what one can do with it, and Tab goes there.
  await expect(more(message(page, "three"))).toBeVisible();
  await expect(more(message(page, "four"))).toHaveCount(0);
  for (const name of [/^React to /, /^Reply in thread to /, /^More about /]) {
    await page.keyboard.press(browserName === "webkit" ? "Alt+Tab" : "Tab");
    await expect(message(page, "three").getByRole("button", { name })).toBeFocused();
  }
  await page.keyboard.press("Enter");
  await expect(items(page).first()).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(more(message(page, "three"))).toBeFocused();
  await message(page, "three").focus();

  await page.keyboard.press("e");
  await expect(editor(page)).toHaveValue("three");
  await expect(editor(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(message(page, "three")).toBeFocused();
  await page.keyboard.press("e");
  await page.keyboard.type("!");
  await page.keyboard.press("Enter");
  await expect(texts(page)).toHaveText(["one", "two", "three! (edited)", "four"]);
  await expect(page.getByRole("article").nth(2)).toBeFocused();

  // The same from its menu, chosen with a key.
  for (const [what, open] of [["Edit", editor(page)], ["Delete", sure(page)]] as const) {
    await more(page.getByRole("article").nth(2)).focus();
    await page.keyboard.press("Enter");
    await expect(items(page).first()).toBeFocused();
    await page.keyboard.type(what);
    await expect(items(page).filter({ hasText: what })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(open).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(open).toHaveCount(0);
    await expect(page.getByRole("article").nth(2)).toBeFocused();
  }

  // Deleted, its neighbour has the focus.
  await page.keyboard.press("Delete");
  await sure(page).getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("article").nth(2)).toBeFocused();
  for (const [left, next] of [[["one", "two", "four"], "four"], [["one", "two"], "two"]] as const) {
    await page.keyboard.press("Delete");
    await expect(sure(page).getByRole("button", { name: "Cancel" })).toBeFocused();
    await sure(page).getByRole("button", { name: "Delete" }).press("Enter");
    await expect(texts(page)).toHaveText([...left]);
    await expect(message(page, next)).toBeFocused();
  }
});

test("Esc closes an edit before the pane, wherever the focus is", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1");
  await written(sanne, page, "one");
  const pane = page.getByRole("complementary"), people = async () => { await button(page, "1 person").click(); await expect(pane).toBeFocused(); };
  const edit = async () => { await box(page).focus(); await page.keyboard.press("ArrowUp"); await expect(editor(page)).toBeFocused(); };
  for (const all of [[people, edit], [edit, people]]) {
    for (const one of all) await one();
    await button(page, "Close").hover(); // its tooltip does not keep the Esc for itself
    await expect(page.locator("[data-slot=tooltip]")).toHaveText("Close");
    await box(page).focus();
    await page.keyboard.press("Escape");
    await expect(editor(page)).toHaveCount(0);
    await expect(pane).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(pane).toHaveCount(0);
    await expect(button(page, "1 person")).toBeFocused();
  }
});

test("an edit stays open while one reads elsewhere, and goes with its message", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/login"), log = page.getByRole("log");
  for (let n = 1; n <= 45; n++) await sanne.api("message.send", { channel: 1, text: `number ${n}` });
  await page.goto("/c/1");
  await expect(message(page, "number 45")).toBeInViewport();
  await box(page).press("ArrowUp");
  await editor(page).fill("half a thou");
  await box(page).click();
  await log.evaluate((el) => { el.scrollTop = 0; });
  await expect(message(page, "number 1")).toBeInViewport();
  await log.evaluate((el) => { el.scrollTop = el.scrollHeight; });
  await expect(editor(page)).toHaveValue("half a thou");
  await expect(box(page)).toBeFocused();

  // From another device. What was typed is in the box below. Up then finds the one before it.
  await editor(page).focus();
  await sanne.api("message.delete", { message_id: 45 });
  await expect(page.getByText("That message is gone.")).toBeVisible();
  await expect(editor(page)).toHaveCount(0);
  await expect(message(page, "number 44")).toBeInViewport();
  await expect(box(page)).toBeFocused();
  await expect(box(page)).toHaveValue("half a thou");
  await page.keyboard.type("sand");
  await expect(box(page)).toHaveValue("half a thousand");
  await box(page).fill("");
  await page.keyboard.press("ArrowUp");
  await expect(editor(page)).toHaveValue("number 44");

  // A draft that is there keeps its place, and an edit without a change leaves nothing behind.
  await editor(page).fill("one more");
  await box(page).fill("a draft");
  await sanne.api("message.delete", { message_id: 44 });
  await expect(box(page)).toHaveValue("a draft\n\none more");
  await expect(editor(page)).toHaveCount(0);
  await box(page).fill("");
  await page.keyboard.press("ArrowUp");
  await expect(editor(page)).toHaveValue("number 43");
  await sanne.api("message.delete", { message_id: 43 });
  await expect(editor(page)).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  await expect(box(page)).toHaveValue("");
});

test("an edit that was left open is there again, until it is given up @webkit", async ({ server }) => {
  const sanne = await server.setup();
  for (let n = 1; n <= 45; n++) await sanne.api("message.send", { channel: 1, text: `number ${n}` });
  await sanne.api("channel.create", { name: "plans" });
  const page = await sanne.open("/c/1"), go = (name: string) => page.getByRole("navigation").getByRole("link", { name }).click();
  await message(page, "number 45").focus();
  await box(page).press("ArrowUp");
  await editor(page).fill("half a thou");
  await go("plans");
  await expect(page.getByText("This is the start of #plans.")).toBeVisible();
  await go("general");
  await expect(editor(page)).toHaveValue("half a thou");
  await expect(editor(page)).toBeFocused();
  await page.reload();
  await expect(editor(page)).toHaveValue("half a thou");
  await expect(editor(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(editor(page)).toHaveCount(0);
  await page.reload();
  await expect(message(page, "number 45")).toBeInViewport();
  await expect(editor(page)).toHaveCount(0);

  // One far from the end, and the list opens at it. Once saved it is only a message.
  await page.getByRole("log").evaluate((el) => { el.scrollTop = 0; });
  await menu(page, "number 12");
  await items(page).filter({ hasText: "Edit" }).click();
  await page.keyboard.type(" and a half");
  await go("plans");
  await expect(page.getByText("This is the start of #plans.")).toBeVisible();
  await go("general");
  await expect(editor(page)).toHaveValue("number 12 and a half");
  await expect(editor(page)).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("Enter");
  await expect(editor(page)).toHaveCount(0);
  await expect(page.getByText("number 12 and a half (edited)")).toBeVisible();
  await page.reload();
  await expect(message(page, "number 45")).toBeInViewport();
  expect(await page.evaluate(() => Object.keys(localStorage).filter((key) => key.includes("edit")))).toEqual([]);
});

test.describe("with the demo team", () => {
  test.use({ serve: { kind: "team" } });

  // Its messages have many heights, which the list only knows once it has drawn them.
  for (const lines of [1, 10]) test(`the list opens at an edit that was left open, with its buttons, lines: ${lines}`, async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), page = await sanne.open("/c/general"), log = page.getByRole("log"), go = (name: string) => page.getByRole("navigation").getByRole("link", { name }).click();
    const atEnd = () => log.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
    const text = Array.from({ length: lines }, (_, n) => `my line ${n}`).join("\n");
    await box(page).fill(text);
    await box(page).press("Enter");
    await expect(log.getByText("my line 0")).toBeVisible();
    await expect(async () => {
      await box(page).press("ArrowUp");
      await expect(editor(page)).toHaveValue(text, { timeout: 200 }); // once the server has it
    }).toPass();
    await editor(page).press("End");
    await page.keyboard.type("!");
    const again = [async () => { await go("random"); await expect(page.getByRole("main", { name: "#random" })).toBeVisible(); await go("general"); }, async () => { await page.reload(); }];
    for (const comes of again) {
      await comes();
      await expect(editor(page)).toBeFocused();
      for (const name of ["Save", "Cancel"]) await expect(log.getByRole("button", { name, exact: true })).toBeInViewport({ ratio: 1 });
      await expect.poll(atEnd).toBe(0);
    }
    await page.keyboard.press("Escape");
    await expect(editor(page)).toHaveCount(0);
    await expect.poll(atEnd).toBe(0);
    await sanne.close();
  });
});

test("among old messages Up opens none of them", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/login");
  for (let n = 1; n <= 120; n++) await sanne.api("message.send", { channel: 1, text: `number ${n}` });
  await page.goto("/c/1?m=30");
  await expect(message(page, "number 30")).toBeInViewport();
  await box(page).press("ArrowUp");
  await expect(editor(page)).toHaveCount(0);
  await button(page, "Jump to latest").click();
  await expect(message(page, "number 120")).toBeInViewport();
  await box(page).press("ArrowUp");
  await expect(editor(page)).toHaveValue("number 120");
});

test("a message is copied, and so is its address", async ({ server, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium lets a test read the clipboard");
  const sanne = await server.setup(), page = await sanne.open("/"), clipboard = () => page.evaluate(() => navigator.clipboard.readText());
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await sanne.api("message.send", { channel: 1, text: "see **this**\n```\na  b\n```" });
  const row = page.getByRole("article");
  await row.hover();
  await more(row).click();
  await items(page).filter({ hasText: "Copy text" }).click();
  await expect(page.getByText("Copied.")).toBeVisible();
  expect(await clipboard()).toBe("see **this**\n```\na  b\n```");
  await expect(box(page)).toBeFocused();
  await row.hover();
  await more(row).click();
  await items(page).filter({ hasText: "Copy link" }).click();
  await expect(page.getByText("Link copied.")).toBeVisible();
  expect(await clipboard()).toBe(server.at("/c/1?m=1"));
  await row.getByRole("group", { name: "Code" }).hover();
  await row.getByRole("button", { name: "Copy code" }).click();
  await expect.poll(clipboard).toBe("a  b");
});

test("nobody changes what stands in an archived channel, but it can go", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await ben.api("channel.create", { name: "plans" });
  for (const text of ["one", "two"]) await ben.api("message.send", { channel: "plans", text });
  const page = await sanne.open("/c/plans"); // she is not in it, so no event tells her
  await menu(page, "one");
  await expect(items(page)).toHaveText(["Copy text", "Copy link", "Delete"]);
  await items(page).filter({ hasText: "Delete" }).click();
  await sure(page).getByRole("button", { name: "Delete" }).click();
  await expect(texts(page)).toHaveText(["two"]);
  const his = await ben.open("/c/plans");
  await expect(texts(his)).toHaveText(["two"]);
  await ben.api("channel.archive", { channel: "plans" });
  await expect(his.getByText("This channel is archived.")).toBeVisible();
  await menu(his, "two");
  await expect(items(his)).toHaveText(["Copy text", "Copy link", "Delete"]);
});

test("the focus is not lost with the box when somebody archives the channel", async ({ server }) => {
  const sanne = await server.setup(), { id } = await sanne.api("channel.create", { name: "plans" }), page = await sanne.open(`/c/${id}`), main = page.getByRole("main", { name: "#plans" });
  await expect(box(page, "plans")).toBeFocused();
  const typing = page.waitForResponse(/\/typing\.start$/);
  await page.keyboard.type("half a thou");
  await typing; // one that is under way is refused once the channel is archived
  await sanne.api("channel.archive", { channel: id });
  await expect(main.getByText("This channel is archived. Nobody can write here.")).toBeVisible();
  await expect(main).toBeFocused();
  await sanne.api("channel.unarchive", { channel: id });
  await expect(box(page, "plans")).toHaveValue("half a thou");
});

test("a message that has replies leaves its place", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/login"), LIST = "**/api/v1/message.list";
  await sanne.api("message.send", { channel: 1, text: "one" });
  await sanne.api("message.send", { channel: 1, text: "two" });
  // Until there are replies (M2) the server says that there are some.
  await page.route(LIST, async (route) => {
    const response = await route.fetch(), json = await response.json();
    Object.assign(json.items[0], { text: "", deleted_at: json.items[0].created_at, reply_count: 2 });
    await route.fulfill({ response, json });
  });
  await page.goto("/c/1");
  const [gone, two] = [page.getByRole("article").first(), message(page, "two")];
  await expect(gone).toHaveAccessibleName(/^Deleted message, /);
  await expect(gone).toContainText("This message was deleted.");
  await expect(gone).not.toContainText("Sanne");
  await gone.hover();
  await expect(more(page.locator("main"))).toHaveCount(0);
  await gone.focus();
  for (const key of ["e", "Delete"]) await page.keyboard.press(key);
  await expect(editor(page).or(sure(page))).toHaveCount(0);
  await expect(two.locator("[data-slot=message-author]")).toHaveText("Sanne de Vries"); // it joins nothing
});

test("on a phone a message that is held has a sheet", async ({ server, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium has a finger that can stay");
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("message.send", { channel: 1, text: "see https://example.com" });
  await ben.api("message.send", { channel: 1, text: "two" });
  const page = await sanne.open("/c/1", { size: "phone" }), first = texts(page).first(), sheet = page.getByRole("menu");
  await expect(first).toBeVisible();
  await page.clock.install();
  // A short press does nothing, also not later.
  await hold(page, texts(page).nth(1), 0);
  await page.clock.runFor(1000);
  await expect(sheet).toHaveCount(0);
  // Nor does one that moves, as when somebody scrolls.
  await hold(page, texts(page).nth(1), 400, 20); // Chromium keeps the first 15 px of a finger to itself
  await expect(sheet).toHaveCount(0);

  await hold(page, first.getByRole("link"), 400); // the browser itself sees a short one, so a click would follow
  await expect(sheet).toBeVisible();
  await expect(items(page)).toHaveText(["Reply in thread", "Copy text", "Copy link", "Edit", "Delete"]);
  await expect(sheet).toContainText(/^Sanne de Vries\w+day, .+ [AP]Msee https:\/\/example.com👍❤️😂🎉👀✅Reply in thread/);
  expect(await sheet.evaluate((el) => Math.round(el.getBoundingClientRect().bottom))).toBe(844);
  expect(page.context().pages()).toHaveLength(1);
  expect(await page.evaluate(() => getSelection()?.toString())).toBe("");

  await items(page).filter({ hasText: "Edit" }).tap();
  await expect(sheet).toHaveCount(0);
  await expect(editor(page)).toBeFocused();
  await editor(page).fill("see");
  await page.keyboard.press("Enter"); // a new line
  await page.keyboard.type("this");
  await button(page, "Save").tap();
  await expect(first).toHaveText("see\nthis (edited)");
  await expect(box(page)).not.toBeFocused(); // or the keyboard would stay open

  await hold(page, texts(page).nth(1), 400);
  await expect(items(page)).toHaveText(["Reply in thread", "Copy text", "Copy link", "Delete"]);
  await expect(sheet).toContainText(/^Ben Okafor/);
  await items(page).filter({ hasText: "Delete" }).tap();
  await expect(sure(page)).toBeFocused(); // and no button has a ring
  await sure(page).getByRole("button", { name: "Delete" }).tap();
  await expect(texts(page)).toHaveText(["see\nthis (edited)"]);
  await expect(sure(page)).toHaveCount(0); // it lies over the message while it goes
  await expect(page.getByRole("main")).toBeFocused(); // as a whole, and not the arrow at its top
  await hold(page, first, 400);
  await expect(sheet).toContainText(/^Sanne de Vries\w+day, .+ [AP]MEdited \d+:\d\d [AP]Msee\nthis👍❤️😂🎉👀✅Reply in thread/);
});

test("on a phone the Back that closes a sheet leaves no ring and no tooltip, and a ring that a key brings is whole", async ({ server, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium has a finger that can stay");
  const sanne = await server.setup();
  await sanne.api("message.send", { channel: 1, text: "one" });
  const page = await sanne.open("/", { size: "phone" }), sheet = page.getByRole("menu"), menu = button(page, "More");
  const ring = page.locator(":focus-visible"), tip = page.locator("[data-slot=tooltip]");
  await page.getByRole("link", { name: "general" }).tap(); // Back is ours only between pages of moot
  await expect(texts(page).first()).toBeVisible();
  await page.clock.install();
  const back = async (to: Locator) => {
    await expect(sheet).toBeVisible();
    await page.goBack();
    await expect(sheet).toHaveCount(0);
    await expect(to).toBeFocused();
    await page.clock.runFor(1000); // longer than a tooltip takes
    await expect(ring).toHaveCount(0);
    await expect(tip).toHaveCount(0);
  };
  await menu.tap();
  await back(menu);
  await hold(page, texts(page).first(), 400);
  await back(page.getByRole("main"));
  await menu.tap();
  await items(page).filter({ hasText: "Edit channel" }).tap();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.goBack();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.clock.runFor(1000);
  await expect(ring).toHaveCount(0);
  await expect(tip).toHaveCount(0);

  // Who works with keys sees where they are, all of it.
  await menu.focus();
  await page.keyboard.press("Enter");
  await expect(sheet).toBeVisible();
  await page.goBack();
  await expect(sheet).toHaveCount(0);
  await expect(menu).toBeFocused();
  await expect(ring).toHaveCount(1);
  await expect(tip).toHaveCount(0);
  const whole = () => menu.evaluate((el) => { const { outlineOffset, outlineWidth } = getComputedStyle(el), out = parseFloat(outlineOffset) + parseFloat(outlineWidth); return el.getBoundingClientRect().right + out <= innerWidth; });
  expect(await whole()).toBe(true);
});

test("on a phone code has its button without a hover, and all of a long line can be read", async ({ server, browserName }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1", { size: "phone" });
  await sanne.api("message.send", { channel: 1, text: `\`\`\`\n${"a".repeat(80)}\n\`\`\`` });
  const copy = button(page, "Copy code"), line = page.getByRole("group", { name: "Code" }).locator("pre");
  await expect(copy).toHaveCSS("opacity", "1");
  const right = await line.evaluate((pre) => {
    pre.scrollLeft = pre.scrollWidth;
    const range = document.createRange();
    range.selectNodeContents(pre);
    return range.getBoundingClientRect().right;
  });
  expect(right).toBeLessThanOrEqual((await copy.boundingBox())!.x + 8); // where one sees it begin
  if (browserName !== "chromium") return; // only Chromium lets a test read the clipboard
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await copy.tap();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("a".repeat(80));
});
