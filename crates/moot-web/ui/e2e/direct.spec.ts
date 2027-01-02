import type { Page } from "@playwright/test";
import { box, message, send } from "./chat";
import { expect, test } from "./fixtures";
import { SANNE, Person } from "./person";

// Direct messages, and who somebody is (docs/design/ui.md, sections 5.2, 5.3, 5.8, 5.9 and 5.12).

const group = (page: Page) => page.getByRole("navigation").getByRole("group", { name: "Direct messages" });
const rows = (page: Page) => group(page).getByRole("link");
const field = (page: Page, name: string) => page.getByRole("textbox", { name: `Message ${name}`, exact: true });
const profile = (page: Page) => page.getByRole("complementary", { name: "Profile" });
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const main = (page: Page, name: string) => page.getByRole("main", { name, exact: true });

test("E2-04 direct message @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cara = await server.join("cara", "Cara Lind");
  const hers = await sanne.open("/c/1/people"), his = await ben.open("/c/1"), other = await cara.open("/c/1");
  const withBen = async () => {
    await hers.getByRole("complementary", { name: "People in #general" }).getByRole("link", { name: /^Ben Okafor/ }).click();
    await profile(hers).getByRole("button", { name: "Message" }).click();
    await expect(field(hers, "Ben Okafor")).toBeFocused();
  };
  await withBen();
  await expect(hers.getByRole("heading", { level: 2, name: "Ben Okafor" })).toBeVisible();
  await expect(hers.getByText("This is the start of your messages with Ben Okafor. Only you two can read them.")).toBeVisible();
  await expect(hers).toHaveTitle("Ben Okafor · Test");
  await expect(rows(hers)).toHaveText(/Ben Okafor/);
  await expect(rows(his)).toHaveCount(0); // it is open, and nothing is in it yet
  await send(hers, "Coffee?");
  const first = hers.url();
  await expect(rows(his)).toHaveAccessibleName("Sanne de Vries, 1 new for you, active");
  await expect(his).toHaveTitle("(1) #general · Test");

  await hers.goto("/c/1/people");
  await withBen();
  await expect(message(hers, "Coffee?")).toBeVisible();
  expect(hers.url()).toBe(first);

  // With two of them, from the "+".
  await button(hers, "New message").click();
  const dialog = hers.getByRole("dialog", { name: "New message" }), to = dialog.getByRole("combobox", { name: "To" });
  await dialog.getByRole("button", { name: "Open" }).click();
  await expect(dialog.getByText("Pick at least one person.")).toBeVisible();
  for (const typed of ["be", "@ca"]) { await to.fill(typed); await to.press("Enter"); }
  await to.press("Enter");
  await expect(field(hers, "Ben Okafor, Cara Lind")).toBeFocused();
  await send(hers, "Soup for three");
  await expect(rows(hers)).toHaveText([/Ben Okafor, Cara Lind/, /Ben Okafor/]);
  await expect(rows(his)).toHaveText([/Sanne de Vries, Cara Lind/, /Sanne de Vries/]);
  await expect(rows(other)).toHaveCount(1);
  await expect(rows(other)).toHaveAccessibleName("Sanne de Vries, Ben Okafor, 1 new for you");

  // It is there for those who are in it, and for nobody else.
  await rows(his).nth(1).click();
  await expect(message(his, "Coffee?")).toBeVisible();
  await expect(rows(his).nth(1)).toHaveAccessibleName("Sanne de Vries, active");
  await other.goto(first);
  await expect(other.getByRole("heading", { name: "There’s nothing here for you" })).toBeVisible();
  await expect(rows(other)).toHaveCount(1);
});

test("the keys open a new message, and the palette finds people", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await server.join("cara", "Cara Lind");
  const page = await sanne.open("/c/1"), keys = page.keyboard, find = page.getByRole("combobox", { name: "Jump to or search" });
  // Shell ignores shortcuts until even the closing dialog has left the DOM.
  const closed = () => expect(page.getByRole("dialog", { includeHidden: true })).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  await keys.press("ControlOrMeta+Shift+K");
  await expect(page.getByRole("combobox", { name: "To" })).toBeFocused();
  await keys.press("Escape");
  await closed();
  await expect(box(page)).toBeFocused();
  await keys.press("ControlOrMeta+Shift+K");
  await expect(page.getByRole("combobox", { name: "To" })).toBeFocused();
  await keys.type("ben");
  await expect(page.getByRole("option")).toBeVisible(); // Enter picks nobody who is not in sight
  await keys.press("Enter");
  await keys.press("Enter");
  await expect(field(page, "Ben Okafor")).toBeFocused();
  await closed();
  // Again the same one: the focus is in the box, and nothing else has happened.
  await keys.press("ControlOrMeta+Shift+K");
  await expect(page.getByRole("combobox", { name: "To" })).toBeFocused();
  await keys.type("ben");
  await expect(page.getByRole("option")).toBeVisible();
  await keys.press("Enter");
  await keys.press("Enter");
  await closed();
  await expect(field(page, "Ben Okafor")).toBeFocused();

  await keys.press("ControlOrMeta+K");
  await find.fill("@ca");
  await expect(page.getByRole("option")).toHaveText([/Cara Lind.*@cara/, "Search messages for “@ca”"]);
  await keys.press("Enter");
  await expect(field(page, "Cara Lind")).toBeFocused();
  await closed();
  await expect(rows(page)).toHaveText([/Cara Lind/, /Ben Okafor/]);

  // What is unread stands first in the empty palette.
  const { channels } = await ben.api("client.boot", {}), id = channels.find(({ kind }) => kind === "dm")!.id;
  await ben.api("message.send", { channel: id, text: "Hello" });
  await expect(rows(page).first()).toHaveAccessibleName("Ben Okafor, 1 new for you, away");
  await keys.press("ControlOrMeta+K");
  await expect(page.getByRole("group", { name: "Unread" }).getByRole("option")).toHaveText(/Ben Okafor/);
  await find.fill("#");
  await expect(page.getByRole("option")).toHaveText(["general", "Search messages for “#”"]);
  await keys.press("Escape");
  await closed();
  // Up and down goes through all of the sidebar.
  await keys.press("Alt+Shift+ArrowDown");
  await expect(field(page, "Ben Okafor")).toBeFocused();
  await keys.press("Alt+ArrowUp");
  await expect(box(page)).toBeFocused();
});

test("until a new conversation is there nothing that is typed goes to the one behind", async ({ server }) => {
  const sanne = await server.setup();
  await server.join("ben", "Ben Okafor");
  await server.join("cara", "Cara Lind");
  await server.join("dan", "Dan Reed");
  await server.join("dana", "Dana Cole");
  sanne.expectErrors(/500/);
  const page = await sanne.open("/c/1"), keys = page.keyboard, palette = page.getByRole("dialog", { name: "Jump to or search" }), find = palette.getByRole("combobox"), row = palette.getByRole("option").filter({ hasNotText: "Search messages" });
  /** Holds the next answer to `dm.open` until the test lets it go. */
  const slow = async (status?: number) => {
    const goes = Promise.withResolvers<void>(), answered = Promise.withResolvers<void>();
    await page.route("**/api/v1/dm.open", async (route) => { await goes.promise; await (status ? route.fulfill({ status }) : route.fulfill({ response: await route.fetch() })); answered.resolve(); }, { times: 1 });
    return async () => { goes.resolve(); await answered.promise; };
  };
  const pick = async (typed: string) => {
    await keys.press("ControlOrMeta+K");
    await keys.type(typed);
    await expect(row).toHaveCount(1);
    await keys.press("Enter");
  };
  // Whether the box of the channel has had the focus since.
  await expect(box(page)).toBeFocused();
  const watch = () => page.evaluate(() => {
    const seen = window as { behind?: number };
    if (seen.behind === undefined) document.addEventListener("focusin", ({ target }) => { if ((target as Element).getAttribute("aria-label") === "Message #general") seen.behind!++; });
    seen.behind = 0;
  });
  const behind = () => page.evaluate(() => (window as { behind?: number }).behind);

  // It fails: the palette says so and is still there, with what was typed.
  await watch();
  let answer = await slow(500);
  await pick("ben");
  await expect(row).toHaveAttribute("aria-busy", "true");
  await answer();
  await expect(page.getByRole("alert")).toHaveText("That didn’t work. Try again.");
  await expect(row).not.toHaveAttribute("aria-busy");
  await expect(find).toBeFocused();
  await expect(find).toHaveValue("ben");

  // It takes a while, and somebody writes on.
  answer = await slow();
  await keys.press("Enter");
  await expect(row).toHaveAttribute("aria-busy", "true");
  await keys.type("Can we talk about Lee?");
  await keys.press("Enter");
  await expect(find).toBeFocused();
  await expect(find).toHaveValue("ben");
  await answer();
  await expect(field(page, "Ben Okafor")).toBeFocused();
  expect(await behind(), "times that the box behind had the focus").toBe(0);
  await expect(palette).toHaveCount(0);
  await keys.type("Lee?");
  await expect(field(page, "Ben Okafor")).toHaveValue("Lee?");
  await page.goto("/c/1");
  await expect(box(page)).toHaveValue("");
  await expect(page.getByRole("article")).toHaveCount(0);

  // Who closes the palette before the answer stays where they are.
  await expect(box(page)).toBeFocused();
  answer = await slow();
  await pick("cara");
  await expect(row).toHaveAttribute("aria-busy", "true");
  await keys.press("Escape");
  await expect(palette).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  await keys.type("still");
  await answer();
  await expect(rows(page).filter({ hasText: "Cara Lind" })).toBeVisible();
  await keys.type(" here");
  await expect(box(page)).toHaveValue("still here");
  await expect(page).toHaveURL(/\/c\/1$/);

  // It takes one at a time, also with the mouse.
  let asked = 0;
  page.on("request", (request) => { if (request.url().endsWith("/dm.open")) asked++; });
  answer = await slow();
  await keys.press("ControlOrMeta+K");
  await keys.type("dan");
  await expect(row).toHaveCount(2);
  await row.filter({ hasText: "Dan Reed" }).click();
  await expect(row.filter({ hasText: "Dan Reed" })).toHaveAttribute("aria-busy", "true");
  await row.filter({ hasText: "Dana Cole" }).click();
  await expect(row.filter({ hasText: "Dan Reed" })).toHaveAttribute("aria-busy", "true");
  await answer();
  await expect(field(page, "Dan Reed")).toBeFocused();
  expect(asked).toBe(1);
});

test("who does not wait for a new conversation is not taken to it later", async ({ server }) => {
  const sanne = await server.setup();
  for (const [handle, name] of [["ben", "Ben Okafor"], ["cara", "Cara Lind"]] as const) await server.join(handle, name);
  const page = await sanne.open("/c/1/people"), keys = page.keyboard, dialog = page.getByRole("dialog", { name: "New message" });
  const held: (() => void)[] = [];
  await page.route("**/api/v1/dm.open", async (route) => { await new Promise<void>((go) => held.push(go)); await route.continue(); });
  /** Writes on in the channel, and gets the answer in between. */
  const stays = async (who: string, text: string) => {
    await expect(box(page)).toBeFocused();
    await keys.type(text);
    await expect.poll(() => held.length).toBe(1);
    held.pop()!();
    await expect(rows(page).filter({ hasText: who })).toBeVisible();
    await keys.type("!");
    await expect(box(page)).toHaveValue(`${text}!`);
    await expect(page).toHaveURL(/\/c\/1(\/|$)/);
    await box(page).fill("");
  };
  // From a profile, which is still there.
  await page.getByRole("complementary").getByRole("link", { name: /^Ben Okafor/ }).click();
  await profile(page).getByRole("button", { name: "Message" }).click();
  await box(page).click();
  await stays("Ben Okafor", "from a profile");
  await profile(page).getByRole("button", { name: "Message" }).click(); // now it is known, and needs no answer
  await expect(field(page, "Ben Okafor")).toBeFocused();

  await page.goto("/c/1");
  await expect(box(page)).toBeFocused();
  await keys.press("ControlOrMeta+Shift+K");
  await expect(dialog.getByRole("combobox", { name: "To" })).toBeFocused(); // it may still be on its way, as the page has just opened
  await keys.type("cara");
  await expect(page.getByRole("option")).toBeVisible();
  await keys.press("Enter");
  await keys.press("Enter");
  await expect(dialog.getByRole("button", { name: "Open" })).toHaveAttribute("aria-busy", "true");
  // It is asked for those who were in it, so nobody comes to them any more.
  await keys.type("ben");
  await page.getByRole("option", { name: "Ben Okafor" }).click();
  await expect(dialog.getByRole("button", { name: "Remove Cara Lind" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Remove Ben Okafor" })).toHaveCount(0);
  await keys.press("Escape");
  await expect(dialog).toHaveCount(0);
  await stays("Cara Lind", "from the dialog");
});

test("a name, a face and a mention show who it is, and closing goes back to the message", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await ben.api("message.send", { channel: 1, text: "Hello @sanne" });
  await sanne.api("message.send", { channel: 1, text: "Hi @ben" });
  const page = await sanne.open("/c/1"), hello = message(page, "Hello @sanne"), hi = message(page, "Hi @ben");
  await hello.getByRole("button", { name: "Ben Okafor" }).click();
  await expect(profile(page)).toBeFocused();
  await expect(profile(page)).toContainText("Ben Okafor@ben");
  await expect(page).toHaveURL(/\/c\/1\/u\/2$/);
  // One in place of the other. Yours leads to notes to yourself.
  await hello.locator("[data-slot=mention]").click();
  await expect(profile(page)).toContainText("Sanne de Vries@sanne");
  for (const name of ["Edit profile", "Message"]) await expect(profile(page).getByRole("button", { name })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(profile(page)).toHaveCount(0);
  await expect(page).toHaveURL(/\/c\/1$/);
  await expect(hello).toBeFocused();

  await hi.locator("[data-slot=avatar]").click();
  await expect(profile(page)).toContainText("Sanne de Vries");
  await hi.getByRole("link", { name: "@ben" }).press("Enter");
  await expect(profile(page)).toContainText("Ben Okafor");
  await page.goBack(); // to before the first of them
  await expect(profile(page)).toHaveCount(0);
  await expect(page).toHaveURL(/\/c\/1$/);

  // From the list of people one goes back to that.
  await button(page, "2 people").click();
  await page.getByRole("complementary").getByRole("link", { name: /^Ben Okafor/ }).click();
  await button(page, "Back to People").click();
  await expect(page.getByRole("complementary", { name: "People in #general" })).toBeFocused();
  await page.goto("/c/1/u/99");
  await expect(profile(page).getByRole("heading", { name: "That person doesn’t exist" })).toBeVisible();
});

test("the sidebar has the newest fifteen and all that is unread", async ({ server }) => {
  const sanne = await server.setup(), people: Person[] = [];
  for (const name of ["Ann", "Bo", "Cy", "Di", "Ed"]) people.push(await server.join(name.toLowerCase(), name));
  const [ann] = people, sets = Array.from({ length: 18 }, (_, i) => ["ann", "bo", "cy", "di", "ed"].filter((_, bit) => ((i + 1) >> bit) & 1));
  for (const [i, users] of sets.entries()) {
    const { id } = await sanne.api("dm.open", { users });
    if (i === 0) await ann!.api("message.send", { channel: id, text: "The oldest" });
    else await sanne.api("message.send", { channel: id, text: "Hello" });
  }
  const page = await sanne.open("/c/1");
  await expect(rows(page)).toHaveCount(16);
  await expect(rows(page).last()).toHaveAccessibleName("Ann, 1 new for you, away");
  await group(page).getByRole("button", { name: "Show 2 more" }).click();
  await expect(rows(page)).toHaveCount(18);
  await expect(rows(page).nth(15)).toBeFocused();
  await expect(group(page).getByRole("button", { name: /^Show/ })).toHaveCount(0);
});

test("on a phone", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await ben.api("message.send", { channel: 1, text: "Hello" });
  const page = await sanne.open("/c/1", { size: "phone" });
  await message(page, "Hello").getByRole("button", { name: "Ben Okafor" }).tap();
  await expect(profile(page)).toBeFocused();
  await profile(page).getByRole("button", { name: "Message" }).tap();
  await expect(main(page, "Ben Okafor")).toBeVisible();
  await send(page, "On my way");
  // The name leads to who it is, and the arrow back to the conversation.
  await button(page, "Ben Okafor").first().tap();
  await button(page, "Back to Ben Okafor").tap();
  await expect(message(page, "On my way")).toBeVisible();

  // The arrow says what is new elsewhere, and not what is new here.
  const { channels } = await ben.api("client.boot", {}), id = channels.find(({ kind }) => kind === "dm")!.id;
  for (const text of ["@sanne soup", "@sanne and bread"]) await ben.api("message.send", { channel: 1, text });
  await ben.api("message.send", { channel: id, text: "See you" });
  await expect(message(page, "See you")).toBeVisible();
  await button(page, "Back to your conversations, 2 new for you").tap();
  await rows(page).tap();
  await expect(button(page, "Back to your conversations, 2 new for you")).toBeVisible();
});

test.describe("the demo", () => {
  test.use({ serve: { kind: "team" } });

  test("nobody writes to somebody who has gone", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), page = await sanne.open("/");
    await rows(page).filter({ hasText: "Noor" }).click();
    await expect(page.getByText("Noor el Amrani can’t read messages any more.")).toBeVisible();
    await expect(page.getByRole("textbox")).toHaveCount(0);
    await button(page, "Noor el Amrani").first().click();
    await expect(profile(page)).toContainText("Deactivated");
    await expect(profile(page).getByRole("button", { name: "Message" })).toHaveCount(0);
    await sanne.close();
  });
});
