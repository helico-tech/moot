import type { Page } from "@playwright/test";
import { box, message, send, texts, toStart } from "./chat";
import { expect, test } from "./fixtures";
import type { Person } from "./person";

// The messages of a channel: their order and place, scrolling, jumping and what comes in meanwhile (ui.md, 5.3 and section 6).

const LIST = "**/api/v1/message.list";
const button = (page: Page, name: string | RegExp) => page.getByRole("button", { name, exact: true });
const log = (page: Page) => page.getByRole("log", { name: "Messages in #general" });
/** How far the end is below what one sees. */
const below = (page: Page) => log(page).evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
const scrollTo = (page: Page, top: number) => log(page).evaluate((el, to) => { el.scrollTop = to; }, top);
/** Two frames later: what React and the list had to do is done. */
const drawn = (page: Page) => page.evaluate(async () => { for (let n = 0; n < 2; n++) await new Promise(requestAnimationFrame); });

/** The first message that one sees, and where it is. */
const firstSeen = (page: Page) => log(page).evaluate((el) => {
  const top = el.getBoundingClientRect().top;
  for (const text of el.querySelectorAll("[data-slot=message-text]")) {
    const box = text.getBoundingClientRect();
    if (box.bottom > top) return { text: text.textContent!, at: box.top - top };
  }
  throw new Error("no message shows");
});
const placeOf = async (page: Page, text: string) => {
  const [box, list] = [await message(page, text).locator("[data-slot=message-text]").boundingBox(), await log(page).boundingBox()];
  return box!.y - list!.y;
};

/** `number 1` to `number n`, some long and some short, by two people. Both have read all of it, so that it opens at the end (unread.spec.ts has the rest). */
async function fill(people: Person[], n: number, channel = 1) {
  const ids: number[] = [];
  for (let i = 1; i <= n; i++) {
    const more = i % 7 === 0 ? `\n${"and there is more to say about it ".repeat(i % 5 * 4 + 3)}` : "";
    ids.push((await people[Math.floor(i / 3) % people.length]!.api("message.send", { channel, text: `number ${i}${more}` })).id);
  }
  for (const who of people) await who.api("channel.mark_read", { channel });
  return ids;
}
const number = (text: string) => Number(/^number (\d+)/.exec(text)?.[1]);

test("E1-12 three hundred messages: it opens at the newest, and nothing moves while older ones load @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await fill([sanne, ben], 300);
  const page = await sanne.open("/c/1");
  await expect(message(page, "number 300")).toBeInViewport({ ratio: 1 });
  expect(await below(page)).toBeLessThanOrEqual(1);
  await expect(page.getByRole("article").nth(80)).toHaveCount(0); // only what is on the screen is in the page

  // Each page of older ones is held back, until it is known where the first message is that one sees.
  let answer = Promise.withResolvers<void>();
  await page.route(LIST, async (route) => { await answer.promise; await route.continue(); });
  for (const [round, top] of [300, 0, 120, 0, 390].entries()) {
    const asked = page.waitForRequest(LIST), arrived = page.waitForResponse(LIST);
    await scrollTo(page, top);
    await asked;
    await drawn(page);
    const before = await firstSeen(page), high = await log(page).evaluate((el) => el.scrollHeight);
    answer.resolve();
    await arrived;
    answer = Promise.withResolvers();
    await expect.poll(() => log(page).evaluate((el) => el.scrollHeight)).toBeGreaterThan(high + 1000);
    await drawn(page);
    expect(Math.abs((await placeOf(page, before.text)) - before.at), `round ${round + 1}: ${before.text.slice(0, 20)} moves`).toBeLessThan(2);
  }
  answer.resolve();
  await toStart(page);
  await expect(page.getByRole("heading", { name: "#general", level: 2 })).toBeInViewport();
  await expect(message(page, "number 1")).toBeInViewport();
  await expect(button(page, "Jump to latest")).toBeVisible();

  // Somebody writes while one reads the old ones.
  await scrollTo(page, 900);
  await drawn(page);
  const before = await firstSeen(page);
  await ben.api("message.send", { channel: 1, text: "Are you there?" });
  await expect(button(page, "1 new message")).toBeVisible();
  await ben.api("message.send", { channel: 1, text: "Hello?" });
  await expect(button(page, "2 new messages")).toBeVisible();
  expect(await firstSeen(page)).toEqual(before);
  await button(page, "2 new messages").click();
  await expect(message(page, "Hello?")).toBeInViewport({ ratio: 1 });
  await expect(button(page, /new message|Jump to latest/)).toHaveCount(0);
  expect(await below(page)).toBeLessThanOrEqual(1);
});

test("older messages come while the wheel turns, all of them and in order @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await fill([sanne, ben], 170);
  const page = await sanne.open("/c/1");
  await expect(message(page, "number 170")).toBeInViewport();
  const seen = new Set([170]);
  await log(page).hover();
  await expect(async () => {
    await page.mouse.wheel(0, -500);
    await drawn(page);
    const now = (await texts(page).allTextContents()).map(number);
    expect(now).toEqual(now.toSorted((a, b) => a - b));
    for (const n of now) seen.add(n);
    expect(Array.from({ length: 170 }, (_, i) => i + 1).filter((n) => !seen.has(n))).toEqual([]);
  }).toPass({ intervals: [0], timeout: 20_000 });
});

test("who scrolls up while it still opens gets the older messages too", async ({ server }) => {
  const sanne = await server.setup();
  await fill([sanne], 80);
  // At any frame of the opening: one of them is that in which the list has come to rest.
  for (let frame = 0; frame < 8; frame++) {
    const page = await sanne.open("/login");
    await page.addInitScript((wait) => {
      let left = wait;
      const next = () => {
        const list = document.querySelector("[role=log]");
        if (!list?.scrollTop || left-- > 0) return requestAnimationFrame(next);
        list.scrollTop = 0;
        document.documentElement.dataset.scrolled = "";
      };
      requestAnimationFrame(next);
    }, frame);
    await page.goto("/c/1");
    await page.locator("html[data-scrolled]").waitFor();
    // Before it stands where it opens the list goes on to the end. Whoever is at the top has the page before that one.
    await expect.poll(async () => (await message(page, "number 30").count()) > 0 || (await below(page)) < 1, { message: `scrolled up in frame ${frame}` }).toBe(true);
    await page.close();
  }
});

test("at the end new messages keep one there, also when the window gets smaller", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await fill([sanne, ben], 40);
  const page = await sanne.open("/c/1");
  await expect(message(page, "number 40")).toBeInViewport();
  await scrollTo(page, 1e6);
  await log(page).evaluate((el) => { el.scrollTop -= 30; }); // that still counts
  for (const text of ["one", "two", `three\n${"and a lot more ".repeat(200)}`, "four"]) {
    await ben.api("message.send", { channel: 1, text });
    await expect(texts(page).last()).toHaveText(text);
    await expect.poll(() => below(page), text.slice(0, 5)).toBeLessThanOrEqual(1);
  }
  await page.setViewportSize({ width: 1440, height: 500 });
  await expect.poll(() => below(page)).toBeLessThanOrEqual(1);
  await page.setViewportSize({ width: 720, height: 700 });
  await expect.poll(() => below(page)).toBeLessThanOrEqual(1);
  await expect(button(page, /new message|Jump to latest/)).toHaveCount(0);
});

test("a link to an old message shows it in the middle, and one reads on from there @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), ids = await fill([sanne, ben], 260), old = ids[79]!;
  const page = await sanne.open(`/c/1?m=${old}`), eighty = message(page, "number 80");
  await expect(eighty).toHaveClass(/bg-selected/); // before all else: it is lit for a moment
  await expect(eighty).toBeInViewport({ ratio: 1 });
  const off = async () => {
    const [box, list] = [(await eighty.boundingBox())!, (await log(page).boundingBox())!];
    return Math.abs(box.y + box.height / 2 - list.y - list.height / 2);
  };
  await expect.poll(off).toBeLessThan(8);
  await expect(eighty).not.toHaveClass(/bg-selected/);

  // New ones do not come below what one reads: there are others in between.
  const before = await firstSeen(page);
  await ben.api("message.send", { channel: 1, text: "news" });
  await expect(button(page, "1 new message")).toBeVisible();
  await expect(message(page, "news")).toHaveCount(0);
  expect(await firstSeen(page)).toEqual(before);

  // Down through all that follows. Nothing is left out, nothing moves by itself.
  await log(page).hover();
  const seen = new Set<number>();
  await expect(async () => {
    await page.mouse.wheel(0, 500);
    await drawn(page);
    const now = (await texts(page).allTextContents()).map(number).filter((n) => !Number.isNaN(n));
    expect(now).toEqual(now.toSorted((a, b) => a - b));
    for (const n of now) seen.add(n);
    await expect(message(page, "news")).toBeInViewport({ timeout: 1 });
  }).toPass({ intervals: [0], timeout: 20_000 });
  for (let n = 80; n <= 260; n++) expect(seen.has(n), `number ${n}`).toBe(true);
  await expect(button(page, /new message|Jump to latest/)).toHaveCount(0);
  await ben.api("message.send", { channel: 1, text: "and more" }); // now it follows again
  await expect(message(page, "and more")).toBeInViewport({ ratio: 1 });
});

test("from an old message one jumps to the newest, and back again", async ({ server }) => {
  const sanne = await server.setup(), ids = await fill([sanne], 200), page = await sanne.open(`/c/1?m=${ids[19]}`);
  await expect(message(page, "number 20")).toBeInViewport();
  await button(page, "Jump to latest").click();
  await expect(box(page)).toBeFocused();
  await expect(message(page, "number 200")).toBeInViewport({ ratio: 1 });
  await expect(message(page, "number 20")).toHaveCount(0);
  await expect(button(page, "Jump to latest")).toHaveCount(0);

  // A pane has an address of its own. On the way back from it nobody is sent to the message again.
  await button(page, "1 person").click();
  await expect(page).toHaveURL(server.at("/c/1/people"));
  await expect(page.getByRole("complementary", { name: "People in #general" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(server.at(`/c/1?m=${ids[19]}`));
  await drawn(page);
  await expect(message(page, "number 200")).toBeInViewport({ ratio: 1 });

  // Away in the middle of the old ones: it opens at the newest again. An address can have the name of the channel too.
  await page.goto(`/c/general?m=${ids[19]}`);
  await expect(message(page, "number 20")).toBeInViewport();
  await page.getByRole("link", { name: "Browse channels" }).click();
  await page.getByRole("navigation").getByRole("link", { name: "general" }).click();
  await expect(message(page, "number 200")).toBeInViewport({ ratio: 1 });

  // One that nobody ever wrote.
  await page.goto("/c/1?m=999999");
  await expect(page.getByText("That message is gone.")).toBeVisible();
  await expect(message(page, "number 200")).toBeInViewport({ ratio: 1 });
  await expect(page).toHaveURL(server.at("/c/1")); // a reload does not say it again
});

test("the arrows go from message to message, and the one with the focus stays @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await fill([sanne, ben], 120);
  const page = await sanne.open("/c/1"), focus = () => page.evaluate(() => document.activeElement?.querySelector("[data-slot=message-text]")?.textContent ?? "").then(number);
  await expect(message(page, "number 120")).toBeInViewport();
  await expect(page.getByRole("log").locator("[tabindex='0']")).toHaveCount(1); // one stop
  await button(page, "More").focus();
  await page.keyboard.press("Tab");
  expect(await focus()).toBe(120);
  await page.keyboard.press("ArrowDown");
  expect(await focus()).toBe(120);
  // Past the first page, which starts at 71. There it waits until the messages before that are here.
  const been = [120];
  while (been.at(-1)! > 60) {
    await page.keyboard.press("ArrowUp");
    await drawn(page);
    const now = await focus();
    if (now !== been.at(-1)) been.push(now);
  }
  expect(been).toEqual(Array.from({ length: 61 }, (_, i) => 120 - i));
  await expect(page.locator("article:focus")).toBeInViewport({ ratio: 0.9 });
  await expect(page.locator("article:focus")).toHaveAccessibleName(/^(Sanne de Vries|Ben Okafor), \d+:\d\d (AM|PM)$/);

  // Scrolled out of sight it still has the focus, and the arrows go on from there.
  await scrollTo(page, 1e6);
  await expect(message(page, "number 120")).toBeInViewport();
  expect(await focus()).toBe(60);
  await page.keyboard.press("ArrowDown");
  await expect.poll(focus).toBe(61);
  await expect(page.locator("article:focus")).toBeInViewport({ ratio: 0.9 });
});

test("a channel that one only looks at is read again on the way back to it, and is live once one joins", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "plans" });
  await sanne.api("message.send", { channel: id, text: "first" });
  const page = await ben.open(`/c/${id}`), main = page.getByRole("main", { name: "#plans" });
  await expect(texts(page)).toHaveText(["first"]);
  await expect(main).toContainText("You’re looking at #plans.");

  // Another tab, and back.
  const says = (text: string) => sanne.api("message.send", { channel: id, text });
  await says("second");
  await drawn(page);
  await expect(texts(page)).toHaveText(["first"]);
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(texts(page)).toHaveText(["first", "second"]);

  // Another page, and back.
  await page.getByRole("link", { name: "Browse channels" }).click();
  await says("third");
  await page.getByRole("main").getByRole("link", { name: "plans" }).click();
  await expect(texts(page)).toHaveText(["first", "second", "third"]);

  // What was written before he joined is there, and what comes after it too.
  await says("fourth");
  await button(page, "Join channel").click();
  await expect(box(page, "plans")).toBeFocused(); // what was pressed is gone, and one can write at once
  await expect(main).not.toContainText("You’re looking at");
  await expect(texts(page)).toHaveText(["first", "second", "third", "fourth"]);
  await says("fifth");
  await expect(texts(page)).toHaveText(["first", "second", "third", "fourth", "fifth"]);
});

test("a channel that one only looks at takes nobody past what has come in, also when reading on fails first", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "plans" });
  await fill([sanne], 40, id);
  const page = await ben.open(`/c/${id}`), list = page.getByRole("log");
  ben.expectErrors(/message\.list/, /Failed to load resource/);
  let from = 40;
  for (const fails of [false, true]) {
    await expect(message(page, `number ${from}`)).toBeInViewport({ ratio: 1 });
    for (let n = from + 1; n <= from + 120; n++) await sanne.api("message.send", { channel: id, text: `number ${n}` });
    if (fails) await page.route(LIST, (route) => route.abort(), { times: 1 });
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(button(page, "50 new messages")).toBeVisible();
    await drawn(page);
    await expect(message(page, `number ${from}`)).toBeInViewport({ ratio: 1 });
    await expect(message(page, `number ${from + 120}`)).toHaveCount(0);
    from += 120;
    await button(page, "50 new messages").click();
  }
  await expect(message(page, `number ${from}`)).toBeInViewport({ ratio: 1 });
  expect(await list.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight)).toBeLessThanOrEqual(1);
});

test("who joins a channel and writes before the messages that came in are there sees the newest", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "plans" });
  await fill([sanne], 40, id);
  const page = await ben.open(`/c/${id}`);
  await expect(message(page, "number 40")).toBeInViewport({ ratio: 1 });
  for (let n = 41; n <= 160; n++) await sanne.api("message.send", { channel: id, text: `number ${n}` });
  const asked = Promise.withResolvers<void>(), late = Promise.withResolvers<void>();
  await page.route(LIST, async (route) => { asked.resolve(); await late.promise; await route.continue(); });
  await button(page, "Join channel").click();
  await asked.promise;
  await send(page, "hello");
  await expect(message(page, "hello")).toBeInViewport({ ratio: 1 });
  for (let n = 0; n < 5; n++) await drawn(page); // the list has come to rest at its end, and nothing takes it there any more
  late.resolve();
  await expect.poll(() => texts(page).allTextContents().then((all) => all.slice(-2))).toEqual(["number 160", "hello"]);
  await expect(message(page, "hello")).toBeInViewport({ ratio: 1 });
  await expect(button(page, /new message|Jump to latest/)).toHaveCount(0);
});

test("what others write while my message is on its way comes above it, and the end stays in view", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await fill([sanne, ben], 40);
  const page = await ben.open("/c/1"), late = Promise.withResolvers<void>();
  await expect(message(page, "number 40")).toBeInViewport({ ratio: 1 });
  await page.route("**/api/v1/message.send", async (route) => { await late.promise; await route.continue(); });
  await send(page, "hello");
  await expect(message(page, "hello")).toBeInViewport({ ratio: 1 });
  for (let n = 0; n < 5; n++) await drawn(page); // as above
  for (let n = 41; n <= 45; n++) await sanne.api("message.send", { channel: 1, text: `number ${n}` });
  await expect(message(page, "number 45")).toBeInViewport({ ratio: 1 });
  await expect(message(page, "hello")).toBeInViewport({ ratio: 1 });
  await expect(button(page, /new message|Jump to latest/)).toHaveCount(0);
  late.resolve();
  await expect(message(page, "hello")).toBeInViewport({ ratio: 1 });
});

/** Holds back the next answer with the newest messages. `read` is when the server has made it; `answer` lets it go. */
async function holdNewest(page: Page) {
  const read = Promise.withResolvers<void>(), late = Promise.withResolvers<void>();
  let held = false;
  await page.route(LIST, async (route) => {
    if (held || /"(before|after|around)"/.test(route.request().postData()!)) return route.continue();
    held = true;
    const response = await route.fetch();
    read.resolve();
    await late.promise;
    await route.fulfill({ response }).catch(() => {}); // when nobody waits for it any more
  });
  return { read: read.promise, answer: late.resolve };
}

test("my own message is in the page before anything is drawn after Enter", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1");
  await box(page).fill("On my way");
  // The window hears of the key last, when the app has done what it does with it.
  const there = page.evaluate((text) => new Promise((then) => {
    addEventListener("keydown", () => then([...document.querySelectorAll("[data-slot=message-text]")].map((one) => one.textContent).includes(text)), { once: true });
  }), "On my way");
  await box(page).press("Enter");
  expect(await there).toBe(true);
  await expect(message(page, "On my way")).toHaveCount(1);
});

test("joining a channel while its messages are still on their way misses none of them", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "plans" });
  const says = (text: string) => sanne.api("message.send", { channel: id, text });
  await says("first");
  const page = await ben.open("/channels"), { read, answer } = await holdNewest(page);
  await page.getByRole("main").getByRole("link", { name: "plans" }).click();
  await read;
  await says("second");
  const again = page.waitForRequest(LIST);
  await button(page, "Join channel").click();
  await again;
  answer();
  await expect(texts(page)).toHaveText(["first", "second"]);
  await says("third");
  await expect(texts(page)).toHaveText(["first", "second", "third"]);
});

test("joining a channel while one jumps to its newest messages misses none of them", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "plans" });
  const says = (text: string) => sanne.api("message.send", { channel: id, text }), ids = await fill([sanne], 120, id);
  const page = await ben.open("/kit/lists"), { read, answer } = await holdNewest(page), opens = page.waitForEvent("websocket"); // the kit has none
  await page.goto(`/c/${id}?m=${ids[19]}`);
  const events = await opens;
  await button(page, "Jump to latest").click();
  await read;
  await says("second");
  const told = events.waitForEvent("framereceived", ({ payload }) => String(payload).includes("member.joined"));
  await button(page, "Join channel").click();
  await told;
  answer();
  const last = () => texts(page).allTextContents().then((all) => all.slice(-2));
  await expect.poll(last).toEqual(["number 120", "second"]);
  await says("third");
  await expect.poll(last).toEqual(["second", "third"]);
});

test("messages of one person close together are one group, and a text has its lines and its direction", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const all: [Person, string][] = [
    [sanne, "one"], [sanne, "two\n lines"], [ben, "<img src=x onerror=alert(1)> **bold**"], [sanne, "مرحبا بالجميع"], [sanne, `https://example.com/${"a".repeat(300)}`],
  ];
  for (const [who, text] of all) await who.api("message.send", { channel: 1, text });
  await sanne.api("channel.mark_read", { channel: 1 });
  const page = await sanne.open("/c/1");
  await expect(texts(page)).toHaveCount(all.length);
  expect(await texts(page).evaluateAll((all) => all.map((el) => (el as HTMLElement).innerText))).toEqual(all.map(([, text]) => text.replaceAll("**", "").replace("\n ", "\n")));
  await expect(page.locator("[data-slot=message-author]")).toHaveText(["Sanne de Vries", "Ben Okafor", "Sanne de Vries"]);
  await expect(page.getByRole("separator")).toHaveText(["Today"]);
  await expect(texts(page).nth(3)).toHaveCSS("direction", "rtl");
  // The start is above them, and all of it stands at the bottom.
  await expect(page.getByRole("heading", { name: "#general", level: 2 })).toBeVisible();
  const [last, list] = [(await page.getByRole("article").last().boundingBox())!, (await log(page).boundingBox())!];
  expect(list.y + list.height - last.y - last.height).toBeCloseTo(16, 0);
  expect(await log(page).evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  // The time of a joined one shows when it is asked for.
  const time = page.getByRole("article").nth(1).locator("time");
  await expect(time).toHaveCSS("opacity", "0");
  await page.getByRole("article").nth(1).hover();
  await expect(time).toHaveCSS("opacity", "1");
  await expect(time).toHaveText(/^\d+:\d\d$/);
  await expect(time).toHaveAttribute("title", /^\w+day, \d+\s\w+\s\d{4}, \d+:\d\d\s[AP]M$/);
});

test.describe("late at night", () => {
  const late = Date.UTC(2026, 2, 12, 23, 59, 30);
  test.use({ serve: { env: { MOOT_TEST_NOW: String(late) } } });
  test("Today is Yesterday after midnight", async ({ server }) => {
    const sanne = await server.setup();
    await sanne.api("message.send", { channel: 1, text: "good night" });
    const page = await sanne.open("/login");
    await page.clock.install({ time: late });
    await page.goto("/c/1");
    await expect(page.getByRole("separator")).toHaveText("Today");
    await page.clock.runFor(60_000);
    await expect(page.getByRole("separator")).toHaveText("Yesterday");
  });
});

test("messages that do not come say so, and older ones are asked for again", async ({ server }) => {
  const sanne = await server.setup();
  await fill([sanne], 80);
  sanne.expectErrors(/500/);
  const page = await sanne.open("/login");
  await page.route(LIST, (route) => route.fulfill({ status: 500 }));
  await page.goto("/c/1");
  await expect(page.getByRole("heading", { name: "Can’t load these messages", level: 2 })).toBeVisible();
  await expect(page.getByRole("heading", { name: "general", level: 1 })).toBeVisible(); // its header stays
  await page.unroute(LIST);
  await button(page, "Try again").click();
  await expect(page.getByRole("main", { name: "#general" })).toBeFocused();
  await expect(message(page, "number 80")).toBeInViewport();

  await page.route(LIST, (route) => route.fulfill({ status: 500 }), { times: 1 });
  const failed = page.waitForResponse(LIST);
  await scrollTo(page, 0);
  await failed;
  await toStart(page);
  await expect(message(page, "number 1")).toBeInViewport();
});
