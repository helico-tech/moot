import type { Page } from "@playwright/test";
import { box, message, send, texts } from "./chat";
import { expect, test } from "./fixtures";
import type { Person } from "./person";

// What is new, and where a conversation opens (ui.md, 5.2 and section 6, "Unread line", "Opening" and "Read mark").

const MARK = "**/api/v1/channel.mark_read";
const row = (page: Page, name: string, unread = false) => page.getByRole("navigation").getByRole("link", { name: unread ? `${name}, unread` : name, exact: true });
const line = (page: Page) => page.getByRole("separator", { name: /New$/ });
const log = (page: Page) => page.getByRole("log");
const below = (page: Page) => log(page).evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
/** How far down the list it stands: 0 is the top and 1 the end. */
const height = (page: Page) => line(page).evaluate((el) => {
  const list = el.closest("[role=log]")!.getBoundingClientRect();
  return (el.parentElement!.getBoundingClientRect().top - list.top) / list.height;
});
/** The text below the line. */
const firstNew = (page: Page) => page.locator("[data-index]").filter({ has: line(page) }).locator("[data-slot=message-text]");
/** Another window gets the focus, or this one again. A browser that is tested has it in all of its windows. */
const focus = (page: Page, here: boolean) => page.evaluate((here) => {
  document.hasFocus = () => here;
  window.dispatchEvent(new Event(here ? "focus" : "blur"));
}, here);
const say = async (who: Person, count: number, channel: number | string = 1, what = "number") => {
  const ids = [];
  for (let n = 1; n <= count; n++) ids.push((await who.api("message.send", { channel, text: `${what} ${n}` })).id);
  return ids;
};
const unreadOf = async (who: Person) => (await who.api("channel.show", { channel: 1 })).me!.unread_count;

test("E1-05 unread @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("channel.create", { name: "random" });
  await ben.api("channel.join", { channel: "random" });
  await say(sanne, 1, 1, "before");
  await ben.api("channel.mark_read", { channel: 1 });
  const his = await ben.open("/c/random"), hers = await sanne.open("/c/1");
  await expect(row(his, "general")).toHaveCSS("font-weight", "400");
  for (const text of ["first news", "second news"]) await send(hers, text);
  await expect(row(his, "general", true)).toHaveCSS("font-weight", "600");
  // Her own is not new to her.
  await expect(row(hers, "general")).toBeVisible();
  await expect(line(hers)).toHaveCount(0);

  await row(his, "general", true).click();
  await expect(firstNew(his)).toHaveText("first news");
  await expect(row(his, "general")).toHaveCSS("font-weight", "400");
  await expect(line(his)).toBeVisible(); // it stays until he leaves
  await expect.poll(() => unreadOf(ben)).toBe(0);
  await row(his, "random").click();
  await row(his, "general").click();
  await expect(message(his, "second news")).toBeVisible();
  await expect(line(his)).toHaveCount(0);
});

test("E1-06 two tabs for one person", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  ben.expectErrors(/401/);
  await sanne.api("channel.create", { name: "random" });
  await ben.api("channel.join", { channel: "random" });
  const one = await ben.open("/c/random"), other = await ben.open("/c/random");
  await say(sanne, 2);
  for (const tab of [one, other]) await expect(row(tab, "general", true)).toBeVisible();
  await row(one, "general", true).click();
  for (const tab of [one, other]) await expect(row(tab, "general")).toBeVisible();

  await row(other, "general").click();
  await send(one, "from one tab");
  for (const tab of [one, other]) await expect(texts(tab)).toHaveText(["number 1", "number 2", "from one tab"]);

  await one.getByRole("navigation").getByRole("button", { name: "Ben Okafor", exact: true }).click();
  await one.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(other).toHaveURL("/login");
});

test("more than fits on the screen opens at the line, and is read once one has been at the end @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await say(sanne, 60, 1, "old");
  await ben.api("channel.mark_read", { channel: 1 });
  const ids = await say(sanne, 90);
  const his = await ben.open("/c/1");
  await expect(firstNew(his)).toHaveText("number 1");
  await expect.poll(() => height(his)).toBeCloseTo(0.25, 2);
  // The day is that of the messages above it, so the line has only its own word.
  await expect(line(his)).toHaveAccessibleName("New");
  await expect(his.getByRole("button", { name: "90 new messages" })).toBeVisible();
  await expect(row(his, "general", true)).toBeVisible();
  await say(sanne, 1, 1, "live");
  await expect(his.getByRole("button", { name: "91 new messages" })).toBeVisible();
  expect(await height(his)).toBeCloseTo(0.25, 2);
  expect(await unreadOf(ben)).toBe(91);

  // Page after page down to the newest.
  await expect(async () => {
    await log(his).evaluate((el) => { el.scrollTop = el.scrollHeight; });
    await expect(message(his, "live 1")).toBeInViewport({ timeout: 100 });
  }).toPass({ intervals: [0] });
  await expect(row(his, "general")).toBeVisible();
  await expect.poll(() => unreadOf(ben)).toBe(0);

  // An address of one message is where it opens, whatever is unread.
  await his.goto("/kit/lists"); // at the end of the list he would read the first of them as they come
  await say(sanne, 40, 1, "more");
  await his.goto(`/c/1?m=${ids[4]}`);
  await expect(message(his, "number 5")).toBeInViewport();
  await expect(row(his, "general", true)).toBeVisible();
  await his.getByRole("button", { name: "40 new messages" }).click();
  await expect(message(his, "more 40")).toBeInViewport();
  await expect(row(his, "general")).toBeVisible();
});

test("what fits on the screen opens at the end, and what does not at the line", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), his = await ben.open("/kit/lists"), seen = new Set<boolean>();
  await say(sanne, 40, 1, "old");
  for (const count of [2, 20, 26, 30, 34, 45]) {
    await ben.api("channel.mark_read", { channel: 1 });
    await say(sanne, count, 1, `round ${count}, number`);
    await his.goto("/c/1");
    await expect(firstNew(his)).toHaveText(`round ${count}, number 1`);
    await expect(async () => {
      const room = await log(his).evaluate((el) => el.clientHeight), at = await height(his), gap = await below(his), fits = room * (1 - at) + gap <= room;
      if (fits) expect(gap, `${count} new`).toBeLessThanOrEqual(1);
      else expect(at, `${count} new`).toBeCloseTo(0.25, 2);
      seen.add(fits);
    }).toPass({ timeout: 3000 });
    await his.goto("/kit/lists");
  }
  expect([...seen]).toEqual([true, false]);
});

test("a channel that was open before opens at the line too, and is not read by that", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("channel.create", { name: "random" });
  await ben.api("channel.join", { channel: "random" });
  await say(sanne, 1, 1, "old");
  await ben.api("channel.mark_read", { channel: 1 });
  const his = await ben.open("/c/1");
  await expect(message(his, "old 1")).toBeVisible();
  await row(his, "random").click();
  await expect(box(his, "random")).toBeVisible();
  await say(sanne, 40);
  await row(his, "general", true).click();
  await expect(his.getByRole("button", { name: "40 new messages" })).toBeVisible();
  await expect(firstNew(his)).toBeInViewport();
  await expect(row(his, "general", true)).toBeVisible();
  expect(await unreadOf(ben)).toBe(40);
});

test("a change that was left open comes before the line, and the button says how many are new", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("channel.create", { name: "random" });
  await ben.api("channel.join", { channel: "random" });
  await say(ben, 1, 1, "mine");
  const his = await ben.open("/c/1"), editor = his.locator("article").getByRole("textbox");
  await expect(message(his, "mine 1")).toBeVisible();
  await box(his).press("ArrowUp");
  await editor.fill("half a thou");
  await row(his, "random").click();
  await expect(box(his, "random")).toBeVisible();
  await say(sanne, 40);
  await row(his, "general", true).click();
  await expect(editor).toHaveValue("half a thou");
  await expect(editor).toBeInViewport({ ratio: 1 });
  await expect(his.getByRole("button", { name: "40 new messages" })).toBeVisible();
  await expect(firstNew(his)).toHaveText("number 1");
  await his.keyboard.press("Escape"); // gives up the change, and reads nothing
  await expect(editor).toHaveCount(0);
  expect(await unreadOf(ben)).toBe(40);
  await his.keyboard.press("Escape");
  await expect(message(his, "number 40")).toBeInViewport();
  await expect(row(his, "general")).toBeVisible();
});

test("what comes in while one is away has the line above it, and is read when one is back", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), his = await ben.open("/c/1");
  await expect(box(his)).toBeVisible(); // or it would be unread when the page opens
  await say(sanne, 1, 1, "seen");
  await expect(message(his, "seen 1")).toBeVisible();
  await expect.poll(() => unreadOf(ben)).toBe(0);
  await expect(line(his)).toHaveCount(0);

  await focus(his, false);
  await say(sanne, 2, 1, "away");
  await expect(firstNew(his)).toHaveText("away 1");
  await expect(message(his, "away 2")).toBeInViewport({ ratio: 1 });
  await expect(row(his, "general", true)).toBeVisible();
  await focus(his, true);
  await expect(row(his, "general")).toBeVisible();
  await expect.poll(() => unreadOf(ben)).toBe(0);
  // It does not move under his eyes, and what comes now has none of its own.
  await say(sanne, 1, 1, "back");
  await expect(message(his, "back 1")).toBeVisible();
  await send(his, "mine");
  await expect(firstNew(his)).toHaveText("away 1");
  await expect.poll(() => unreadOf(ben)).toBe(0);
  await focus(his, false);
  await say(sanne, 1, 1, "again");
  await expect(firstNew(his)).toHaveText("again 1");
});

test("one line stands for the day and for what is new", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await say(sanne, 2);
  const his = await ben.open("/c/1");
  await expect(his.getByRole("separator")).toHaveText(["Today · New"]);
});

test("what is behind a pane or higher up is not read, and Esc reads all of it", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await say(sanne, 60, 1, "old");
  await ben.api("channel.mark_read", { channel: 1 });
  const his = await ben.open("/c/1");
  await expect(message(his, "old 60")).toBeInViewport();
  await his.setViewportSize({ width: 900, height: 900 });
  await his.getByRole("button", { name: "2 people" }).click();
  await expect(his.getByRole("complementary")).toBeVisible();
  await say(sanne, 1, 1, "behind");
  await expect(row(his, "general", true)).toBeVisible();
  await his.keyboard.press("Escape"); // it closes the pane, and no more
  await expect(his.getByRole("complementary")).toHaveCount(0);
  await expect(row(his, "general")).toBeVisible();

  await log(his).evaluate((el) => { el.scrollTop -= 600; });
  await expect(his.getByRole("button", { name: "Jump to latest" })).toBeVisible();
  await say(sanne, 90, 1, "below");
  await expect(row(his, "general", true)).toBeVisible();
  await expect(box(his)).toBeVisible();
  await his.keyboard.press("Escape");
  await expect(message(his, "below 90")).toBeInViewport({ ratio: 1 });
  await expect(row(his, "general")).toBeVisible();
  await expect.poll(() => unreadOf(ben)).toBe(0);

  // Also when the newest are not loaded.
  await his.goto("/kit/lists");
  await say(sanne, 80, 1, "more");
  await his.goto("/c/1");
  await expect(firstNew(his)).toHaveText("more 1");
  await his.keyboard.press("Escape");
  await expect(message(his, "more 80")).toBeInViewport({ ratio: 1 });
  await expect(row(his, "general")).toBeVisible();
});

test("a mark goes out at most once a second, and again when it did not get through", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), his = await ben.open("/c/1"), at: number[] = [];
  ben.expectErrors(/503/);
  await expect(box(his)).toBeVisible();
  let fails = true;
  await his.route(MARK, async (route) => {
    at.push(Date.now());
    if (fails) await route.fulfill({ status: 503, json: {} });
    else await route.continue();
  });
  await say(sanne, 1, 1, "lost");
  await expect(row(his, "general", true)).toBeVisible();
  await expect.poll(() => at.length).toBe(1);
  fails = false;
  await expect(row(his, "general")).toBeVisible();
  expect(at).toHaveLength(2);
  await say(sanne, 25, 1, "fast");
  await expect(message(his, "fast 25")).toBeVisible();
  await expect.poll(() => unreadOf(ben)).toBe(0);
  for (const [n, time] of at.entries()) if (n > 0) expect(time - at[n - 1]!).toBeGreaterThan(950);
});

test("what comes in once one has left is not read", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("channel.create", { name: "random" });
  await ben.api("channel.join", { channel: "random" });
  const his = await ben.open("/c/1");
  await expect(box(his)).toBeVisible();
  // The other page is there before the browser can hand over a next event.
  expect(await row(his, "random").evaluate(async (link: HTMLElement) => {
    link.click();
    await Promise.resolve();
    return document.querySelector("main")!.ariaLabel;
  })).toBe("#random");
  await say(sanne, 1);
  await expect(row(his, "general", true)).toBeVisible();
  expect(await unreadOf(ben)).toBe(1);
});

test("a new message that is deleted counts no more, and takes its line along", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("channel.create", { name: "random" });
  await ben.api("channel.join", { channel: "random" });
  const his = await ben.open("/c/random"), [first, second] = await say(sanne, 2);
  await expect(row(his, "general", true)).toBeVisible();
  await sanne.api("message.delete", { message_id: first! });
  await expect.poll(() => unreadOf(ben)).toBe(1);
  await expect(row(his, "general", true)).toBeVisible();
  await sanne.api("message.delete", { message_id: second! });
  await expect(row(his, "general")).toBeVisible();

  const [one, two] = await say(sanne, 2, 1, "again");
  await row(his, "general", true).click();
  await expect(firstNew(his)).toHaveText("again 1");
  await sanne.api("message.delete", { message_id: one! });
  await expect(firstNew(his)).toHaveText("again 2");
  await sanne.api("message.delete", { message_id: two! });
  await expect(line(his)).toHaveCount(0);
  await say(sanne, 1, 1, "last");
  await expect(message(his, "last 1")).toBeVisible();
  await expect(line(his)).toHaveCount(0);
});

test("Alt+Shift+Up and Down go to the next channel with something new @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  for (const name of ["alps", "bikes", "harbour", "zoo"]) {
    await sanne.api("channel.create", { name });
    await ben.api("channel.join", { channel: name });
  }
  const his = await ben.open("/c/1"), at = (name: string) => expect(his.getByRole("main").getByRole("heading", { level: 1 })).toHaveText(name);
  await at("general");
  await expect(box(his)).toBeFocused();
  await his.keyboard.press("Alt+Shift+ArrowDown"); // there is none
  for (const name of ["alps", "harbour", "zoo"]) await say(sanne, 1, name);
  await expect(row(his, "alps", true)).toBeVisible();
  await expect(row(his, "zoo", true)).toBeVisible();
  await at("general");
  await his.getByRole("button", { name: "New channel" }).click();
  await expect(his.getByRole("dialog")).toBeVisible();
  await his.keyboard.press("Alt+Shift+ArrowDown");
  await his.keyboard.press("Escape");
  await expect(his.getByRole("dialog")).toHaveCount(0);
  await at("general");
  await his.keyboard.press("Alt+Shift+ArrowUp");
  await at("alps");
  await expect(row(his, "alps")).toBeVisible();
  await expect(box(his, "alps")).toBeFocused();
  await his.keyboard.press("Alt+Shift+ArrowDown");
  await at("harbour");
  await expect(row(his, "harbour")).toBeVisible();
  await say(sanne, 1, "alps", "more");
  await his.keyboard.press("Alt+Shift+ArrowDown");
  await at("zoo");
  await expect(row(his, "zoo")).toBeVisible();
  await his.keyboard.press("Alt+Shift+ArrowDown"); // after the last one comes the first
  await at("alps");
});

test("the logo is there on a phone that has not shown it before the server went away", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1", { size: "phone" });
  sanne.expectErrors(/ERR_CONNECTION_REFUSED/, /ERR_CONNECTION_RESET/, /ERR_EMPTY_RESPONSE/);
  await expect(box(page)).toBeVisible();
  await page.waitForLoadState("networkidle");
  await server.stop();
  await page.getByRole("button", { name: "Back to your conversations" }).tap();
  const logo = page.getByRole("button", { name: "Test" }).locator("img");
  await expect.poll(() => logo.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
});
