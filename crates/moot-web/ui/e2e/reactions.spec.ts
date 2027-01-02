import type { Locator, Page } from "@playwright/test";
import { box, message, send, texts } from "./chat";
import { expect, test } from "./fixtures";
import type { Person } from "./person";

// Reactions, and the picker that they and the composer share (ui.md, 5.4 to 5.6, and 6, "Reactions").

const chips = (on: Page | Locator) => on.getByRole("group", { name: "Reactions" }).getByRole("button", { name: /^(?!Add)/ });
const chip = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const picker = (page: Page) => page.getByRole("dialog", { name: "Emoji" });
const search = (page: Page) => picker(page).getByRole("combobox", { name: "Search emoji" });
const cells = (page: Page) => picker(page).getByRole("option");
const here = (page: Page) => picker(page).getByRole("option", { selected: true });
const flags = (page: Page) => picker(page).getByRole("group", { name: "Flags" });
const row = (page: Page, text: string) => message(page, text);
const asked = (page: Page) => page.evaluate(() => performance.getEntriesByType("resource").some(({ name }) => /\/emoji-[^/]*\.js/.test(name)));
/** They write this in `#general`, and the page shows it. */
async function said(who: Person, page: Page, text: string) {
  const { id } = await who.api("message.send", { channel: 1, text });
  await expect(row(page, text)).toBeVisible();
  return id;
}
/** Opens the picker from the toolbar of a message, with the mouse. */
async function reactTo(page: Page, text: string) {
  await row(page, text).hover();
  await row(page, text).getByRole("button", { name: /^React to / }).click();
  await expect(search(page)).toBeFocused();
}
/** A finger that stays on it for so long, by the clock of the page. */
async function hold(page: Page, on: Locator) {
  await expect(page.locator("html[data-slide]")).toHaveCount(0); // while a page slides no finger gets to it. `tap` waits for that by itself
  await on.tap({ trial: true }); // Wait until the target is stable, as a tap does.
  const { x, y, width, height } = (await on.boundingBox())!, touch = await page.context().newCDPSession(page);
  await touch.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: x + width / 2, y: y + height / 2 }] });
  await page.clock.runFor(400);
  await touch.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}

test("E2-02 reactions @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cara = await server.join("cara", "Cara Lind");
  const hers = await sanne.open("/c/1"), his = await ben.open("/c/1"), other = await cara.open("/c/1"), pages = [hers, his, other];
  await said(ben, hers, "The rack is in");
  const all = async (...names: string[]) => { for (const [i, page] of pages.entries()) await expect(chips(page)).toHaveAccessibleName(names[i]!); };

  await reactTo(hers, "The rack is in");
  await search(hers).pressSequentially("tada");
  await hers.keyboard.press("Enter");
  await expect(picker(hers)).toHaveCount(0);
  await all("🎉 1, you reacted", "🎉 1", "🎉 1");
  await expect(chips(hers)).toHaveAttribute("aria-pressed", "true");
  await expect(chips(his)).toHaveAttribute("aria-pressed", "false");

  await chips(his).click();
  await all("🎉 2, you reacted", "🎉 2, you reacted", "🎉 2");
  await chips(other).click();
  await all("🎉 3, you reacted", "🎉 3, you reacted", "🎉 3, you reacted");
  await his.mouse.move(0, 0);
  await chips(his).hover();
  await expect(his.locator("[data-slot=tooltip]")).toHaveText("Sanne de Vries, Cara Lind and you reacted with 🎉");
  await chips(his).click();
  await all("🎉 2, you reacted", "🎉 2", "🎉 2, you reacted");
  // It is no message: nothing is new.
  await expect(hers).toHaveTitle("#general · Test");
  await his.reload();
  await all("🎉 2, you reacted", "🎉 2", "🎉 2, you reacted");
});

test("E2-10 a reaction and an answer with the keyboard alone, and the message has the focus again @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1"), keys = page.keyboard;
  await said(sanne, page, "one");
  await said(sanne, page, "two");
  await expect(box(page)).toBeFocused();
  await row(page, "two").focus();
  await keys.press("ArrowUp");
  await expect(row(page, "one")).toBeFocused();
  await keys.press("r");
  await expect(search(page)).toBeFocused();
  await expect(search(page)).toHaveValue("");
  await expect(here(page)).toHaveAccessibleName("thumbs up");
  await keys.press("ArrowRight");
  await keys.press("Enter");
  await expect(picker(page)).toHaveCount(0);
  await expect(chips(row(page, "one"))).toHaveAccessibleName("❤️ 1, you reacted");
  await expect(row(page, "one")).toBeFocused();
  // On to its thread, and back.
  await keys.press("t");
  const thread = page.getByRole("complementary", { name: "Thread in #general" });
  await expect(thread.getByRole("textbox", { name: "Reply in thread" })).toBeFocused();
  await keys.type("an answer");
  await keys.press("Enter");
  await expect(texts(page).last()).toHaveText("an answer");
  await keys.press("Escape");
  await expect(thread).toHaveCount(0);
  await expect(row(page, "one")).toBeFocused();

  // Esc closes the picker, and nothing else.
  await keys.press("r");
  await expect(search(page)).toBeFocused();
  await keys.press("Escape");
  await expect(picker(page)).toHaveCount(0);
  await expect(row(page, "one")).toBeFocused();
  // The same from the button of the toolbar, which waits for it.
  const button = row(page, "one").getByRole("button", { name: "React to your message" });
  await button.focus();
  await keys.press("Enter");
  await expect(search(page)).toBeFocused();
  await keys.press("Escape");
  await expect(picker(page)).toHaveCount(0);
  await expect(button).toBeFocused();
  // From its button the focus is back at the button, and a chip is pressed as any other.
  await chip(page, "Add a reaction to your message").focus();
  await keys.press("Enter");
  await expect(search(page)).toBeFocused();
  await keys.type("eyes");
  await expect(cells(page).first()).toHaveAccessibleName("eyes");
  await keys.press("Enter");
  await expect(chips(page)).toHaveCount(2);
  await expect(chip(page, "Add a reaction to your message")).toBeFocused();
  // One that goes with the press gives the focus to the next one, and the last one to its message.
  await chip(page, "❤️ 1, you reacted").press("Space");
  await expect(chips(page)).toHaveCount(1);
  await expect(chip(page, "👀 1, you reacted")).toBeFocused();
  await keys.press("Enter");
  await expect(chips(page)).toHaveCount(0);
  await expect(row(page, "one")).toBeFocused();
  await expect(row(page, "one")).toHaveCSS("outline-style", "solid");
  await keys.press("ArrowDown");
  await expect(row(page, "two")).toBeFocused();
});

test("a press on a reaction leaves the cursor in the message box @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1"), id = await said(sanne, page, "one");
  await sanne.api("message.react", { message_id: id, emoji: "🎉" });
  await expect(box(page)).toBeFocused();
  await page.keyboard.type("half ");
  await chips(page).click();
  await expect(chips(page)).toHaveCount(0);
  await page.keyboard.type("done");
  await expect(box(page)).toHaveValue("half done");
});

test("the picker finds, shows and remembers, and is loaded when it is first needed @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1"), keys = page.keyboard;
  await said(sanne, page, "one");
  await page.waitForLoadState("networkidle");
  expect(await asked(page)).toBe(false);
  await reactTo(page, "one");
  await expect(flags(page)).toBeAttached();
  expect(await asked(page)).toBe(true);
  await expect(picker(page).getByRole("group").first()).toHaveAccessibleName("Recent");
  await expect(picker(page).getByRole("group").first().getByRole("option")).toHaveText(["👍", "❤️", "😂", "🎉", "👀", "✅"]);
  // Eight in a row, all of them in the window.
  const { width, height } = (await picker(page).boundingBox())!;
  expect([Math.round(width), Math.round(height)]).toEqual([320, 360]);
  const smileys = picker(page).getByRole("group", { name: "Smileys and people" }).getByRole("option"), left = async (n: number) => (await smileys.nth(n).boundingBox())!.x;
  expect(await left(8)).toBe(await left(0));

  // Down from the first group into the next, and on to what is not in view yet.
  await keys.press("ArrowDown");
  await expect(here(page)).toHaveAccessibleName("grinning face");
  for (let i = 0; i < 12; i++) await keys.press("ArrowDown");
  await expect(here(page)).toBeInViewport({ ratio: 1 });
  await expect(picker(page).getByText("Smileys and people")).toBeInViewport();
  for (let i = 0; i < 14; i++) await keys.press("ArrowUp");
  await expect(here(page)).toHaveAccessibleName("thumbs up");

  await keys.type("heart");
  await expect(cells(page).first()).toHaveText("❤️");
  await expect(picker(page)).toContainText(":heart:");
  await search(page).fill("zzzz");
  await expect(picker(page).getByRole("heading", { name: "No emoji for “zzzz”" })).toBeVisible();
  await keys.press("Enter");
  await expect(picker(page)).toBeVisible();
  await search(page).fill("duck");
  await cells(page).first().click();
  await expect(chips(page)).toHaveAccessibleName("🦆 1, you reacted");
  await expect(box(page)).toBeFocused(); // to write on
  // With the mouse gone the toolbar goes too.
  await page.mouse.move(0, 0);
  await expect(page.getByRole("button", { name: /^React to / })).toHaveCount(0);

  await expect.poll(async () => (await sanne.api("message.list", { channel: 1 })).items[0]!.reactions.length).toBe(1); // it shows before the server has it, and a page that is left stops its requests
  await page.reload();
  await chip(page, "Add a reaction to your message").click();
  await expect(cells(page).first()).toHaveText("🦆");
  await expect(cells(page).nth(1)).toHaveText("👍");
  // Who picks what they have picked already keeps it.
  await cells(page).first().click();
  await expect(chips(page)).toHaveAccessibleName("🦆 1, you reacted");
});

test("emoji that do not come say so, and are asked for again", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1");
  sanne.expectErrors(/ERR_FAILED|emoji-|500/);
  await said(sanne, page, "one");
  await page.evaluate(() => sessionStorage.setItem("moot.renewed", "x"));
  let broken = true;
  await page.route(/\/emoji-[^/]*\.js/, (route) => (broken ? route.abort() : route.continue()));
  await page.route((url) => url.pathname === "/", (route) => (route.request().method() === "HEAD" ? route.fulfill({ status: 500 }) : route.continue()));
  await reactTo(page, "one");
  // The recent ones are there all the same.
  await expect(cells(page)).toHaveCount(6);
  await expect(picker(page).getByRole("heading", { name: "Can’t load the emoji" })).toBeVisible();
  broken = false;
  await picker(page).getByRole("button", { name: "Try again" }).click();
  await expect(flags(page)).toBeAttached();
});

test("a reaction shows at once, and is undone when the server refuses", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/c/1");
  ben.expectErrors(/409/);
  const id = await said(sanne, page, "one");
  await sanne.api("message.react", { message_id: id, emoji: "🎉" });
  await expect(chips(page)).toHaveAccessibleName("🎉 1");
  let answer = () => {};
  const held = new Promise<void>((then) => { answer = then; });
  await page.route("**/api/v1/message.react", async (route) => {
    await held;
    await route.fulfill({ status: 409, json: { error: { code: "conflict", message: "#general is archived." } } });
  });
  await chips(page).click();
  await expect(chips(page)).toHaveAccessibleName("🎉 2, you reacted");
  answer();
  await expect(page.getByText("#general is archived.")).toBeVisible();
  await expect(chips(page)).toHaveAccessibleName("🎉 1");
});

test("who cannot write in a channel sees the reactions and has no button to add one", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("channel.create", { name: "plans" });
  const { id } = await sanne.api("message.send", { channel: "plans", text: "one" });
  await sanne.api("message.react", { message_id: id, emoji: "🎉" });
  const page = await ben.open("/c/plans"), add = page.getByRole("button", { name: /^(Add a reaction|React) to / });
  await expect(chips(page)).toHaveAccessibleName("🎉 1");
  await row(page, "one").hover();
  await expect(page.getByRole("button", { name: /^More about / })).toBeVisible();
  await expect(add).toHaveCount(0);
  await page.getByRole("button", { name: "Join channel" }).click();
  await expect(add).not.toHaveCount(0);
});

test("who only looks at a channel sees the reactions of others when they are back, and once they join", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("channel.create", { name: "plans" });
  const { id } = await sanne.api("message.send", { channel: "plans", text: "one" }), page = await ben.open("/c/plans");
  await sanne.api("message.react", { message_id: id, emoji: "🎉" });
  await expect(row(page, "one")).toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(chips(page)).toHaveAccessibleName("🎉 1");
  await sanne.api("message.react", { message_id: id, emoji: "👀" });
  await page.getByRole("button", { name: "Join channel" }).click();
  await expect(chips(page)).toHaveCount(2);
  await expect(chip(page, "👀 1")).toBeVisible();
});

test("a reaction on the last message keeps the end in view", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/c/1");
  await expect(box(page)).toBeVisible(); // or some would be unread when the page opens, and it opens at the first of them
  let last = 0;
  for (let i = 0; i < 40; i++) ({ id: last } = await ben.api("message.send", { channel: 1, text: `Message ${i}` }));
  await expect(row(page, "Message 39")).toBeInViewport({ ratio: 1 });
  await ben.api("message.react", { message_id: last, emoji: "🎉" });
  await expect(chips(page)).toBeInViewport({ ratio: 1 });
  await expect(page.getByRole("button", { name: "Jump to latest" })).toHaveCount(0);
});

test("the composer takes emoji by name and from the picker @webkit", async ({ server, browserName }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1"), offers = page.getByRole("listbox", { name: "Emoji" }).getByRole("option");
  const field = box(page);
  await field.pressSequentially("nice :t");
  await expect(offers).toHaveCount(0);
  await field.pressSequentially("a");
  await expect(offers).toHaveCount(8);
  await field.pressSequentially("d");
  await expect(offers.first()).toHaveText(/🎉\s*tada/);
  await field.press("Enter");
  await expect(field).toHaveValue("nice 🎉");
  await expect(offers).toHaveCount(0);

  // In full it becomes the character, and one step back gives what was typed. For WebKit all that one types is one step, also in a plain field; on a slow machine it can begin anew at the first emoji.
  await field.pressSequentially(" :+1:");
  await expect(field).toHaveValue("nice 🎉 👍");
  await field.press("ControlOrMeta+z");
  await expect(field).toHaveValue(browserName === "webkit" ? /^(nice :tad)?$/ : /^nice 🎉 :\+1:?$/);
  await field.fill("");
  await field.pressSequentially("at 10:30: `:tada:` :nothing:");
  await expect(field).toHaveValue("at 10:30: `:tada:` :nothing:");

  // From the button it comes where the caret is.
  await field.fill("ab");
  await field.press("ArrowLeft");
  await page.getByRole("button", { name: "Add an emoji" }).click();
  await expect(search(page)).toBeFocused();
  await cells(page).first().click();
  await expect(picker(page)).toHaveCount(0);
  await expect(field).toHaveValue("a👍b");
  await expect(field).toBeFocused();
  await field.press("Enter");
  await expect(texts(page).last()).toHaveText("a👍b");
});

test("on a phone the sheet of a message starts with six emoji, and a chip that is held says who", async ({ server, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium has a finger that can stay");
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/c/1", { size: "phone" }), sheet = page.getByRole("menu");
  const id = await said(ben, page, "one");
  await page.clock.install();
  const face = (name: string) => sheet.getByRole("group", { name: "React" }).getByRole("menuitem", { name, exact: true });
  await hold(page, texts(page).first());
  await expect(sheet.getByRole("group", { name: "React" }).getByRole("menuitem")).toHaveCount(7);
  await face("🎉").tap();
  await expect(sheet).toHaveCount(0);
  await expect(chips(page)).toHaveAccessibleName("🎉 1, you reacted");

  // The same one again takes it off, and the last one leads to all of them.
  await hold(page, texts(page).first());
  await face("🎉, you reacted").tap();
  await expect(chips(page)).toHaveCount(0);
  await expect(sheet).toHaveCount(0);
  await hold(page, texts(page).first());
  await face("Another emoji").tap();
  await expect(sheet).toHaveCount(0);
  await expect(flags(page)).toBeAttached();
  await expect(search(page)).not.toBeFocused(); // the keyboard would cover them
  expect(await picker(page).evaluate((el) => Math.round(el.getBoundingClientRect().bottom))).toBe(844);
  await cells(page).nth(4).tap();
  await expect(picker(page)).toHaveCount(0);
  await expect(chips(page)).toHaveAccessibleName("👀 1, you reacted");

  await ben.api("message.react", { message_id: id, emoji: "👀" });
  await expect(chips(page)).toHaveAccessibleName("👀 2, you reacted");
  await hold(page, chips(page));
  const who = page.getByRole("dialog", { name: "Reactions" });
  await expect(who.getByRole("listitem")).toHaveText([/Sanne de Vries/, /Ben Okafor/]);
  await page.touchscreen.tap(195, 100);
  await expect(who).toHaveCount(0);
  await expect(chips(page)).toHaveAccessibleName("👀 2, you reacted"); // it was no press
  await chips(page).tap();
  await expect(chips(page)).toHaveAccessibleName("👀 1");

  // Somebody in the list opens as who that is, and the arrow leads back.
  await hold(page, chips(page));
  await who.getByRole("button", { name: "Ben Okafor" }).tap();
  const profile = page.getByRole("complementary", { name: "Profile" });
  await expect(profile).toContainText("Ben Okafor@ben");
  await expect(who).toHaveCount(0);
  await expect(profile).toBeFocused();
  await profile.getByRole("button", { name: "Back to #general" }).tap();
  await expect(profile).toHaveCount(0);

  // When nobody has it any more the list goes, and it does not come back by itself.
  await ben.api("message.react", { message_id: id, emoji: "🎉" });
  await expect(chips(page)).toHaveCount(2);
  await hold(page, chip(page, "👀 1"));
  await expect(who).toBeVisible();
  await ben.api("message.unreact", { message_id: id, emoji: "👀" });
  await expect(who).toHaveCount(0);
  await ben.api("message.react", { message_id: id, emoji: "👀" });
  await expect(chip(page, "👀 1")).toBeVisible();
  await page.clock.runFor(1000);
  await expect(who).toHaveCount(0);
});

test("the message box on a phone has the picker too", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1", { size: "phone" });
  await page.getByRole("button", { name: "Add an emoji" }).tap();
  await cells(page).nth(3).tap();
  await expect(box(page)).toHaveValue("🎉");
  await send(page, " yes");
  await expect(texts(page)).toHaveText(["🎉 yes"]);
});

test("the list of who reacted makes way for the thread that a toast above it opens", async ({ server, browserName }) => {
  test.skip(browserName !== "chromium", "only Chromium has a finger that can stay");
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await ben.api("message.send", { channel: 1, text: "one" });
  await ben.api("message.react", { message_id: id, emoji: "👀" });
  const page = await sanne.open(`/c/1/t/${id}`, { size: "phone" }), thread = page.getByRole("complementary"), who = page.getByRole("dialog", { name: "Reactions" });
  sanne.expectErrors(/403/);
  const asked = Promise.withResolvers<void>(), refused = Promise.withResolvers<void>();
  await page.route("**/api/v1/message.send", async (route) => { asked.resolve(); await refused.promise; await route.fulfill({ status: 403 }); });
  await thread.getByRole("textbox", { name: "Reply in thread" }).fill("lost");
  await thread.getByRole("button", { name: "Send to thread" }).tap();
  await asked.promise;
  await thread.getByRole("button", { name: "Back to #general" }).tap();
  await expect(thread).toHaveCount(0);
  await page.clock.install();
  await hold(page, chips(page));
  await expect(who).toBeVisible();
  refused.resolve();
  await page.locator("[data-slot=toast]").getByRole("button", { name: "Open" }).tap();
  await expect(page).toHaveURL(server.at(`/c/1/t/${id}`));
  await expect(who).toHaveCount(0);
  await expect(thread).toBeFocused();
});
