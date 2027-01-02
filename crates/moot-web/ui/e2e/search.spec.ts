import type { Page } from "@playwright/test";
import { box, message, texts } from "./chat";
import { expect, test } from "./fixtures";
import { SANNE, Person } from "./person";

// Finding a message by a word of it, and going to where it stands (ui.md, 5.11).

const field = (page: Page) => page.getByRole("textbox", { name: "Search messages" });
const results = (page: Page) => page.getByRole("list", { name: "Results" }).getByRole("link");
const marks = (page: Page) => results(page).locator("mark");
const nothing = (page: Page, typed: string) => page.getByRole("heading", { name: `Nothing found for “${typed}”` });
/** Picks one in the list of a filter. */
const pick = async (page: Page, filter: string, typed: string, name: string) => {
  await page.getByRole("button", { name: filter }).click();
  await page.keyboard.type(typed);
  await page.getByRole("option", { name }).click();
  await expect(page.getByRole("option")).toHaveCount(0);
};

test.describe("in the demo team", () => {
  test.use({ serve: { kind: "team", env: { MOOT_TEST_NOW: "1773325800000" } } });

  test("E3-06 a word finds the message, and the message its place @webkit", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), page = await sanne.open("/c/general"), keys = page.keyboard;
    await page.clock.setFixedTime(1_773_325_800_000);
    await expect(box(page)).toBeFocused();
    await keys.press("ControlOrMeta+f");
    await expect(field(page)).toBeFocused();
    await expect(page).toHaveTitle(/Search · Stroopwafel Software$/);
    await expect(page.getByRole("heading", { name: "Search messages" })).toBeVisible();
    await keys.type("export");
    await expect(page).toHaveURL(/\/search\?q=export$/);
    const all = await results(page).count().then(async (count) => count || (await results(page).first().waitFor(), results(page).count()));
    expect(all).toBeGreaterThanOrEqual(5);
    for (const result of await results(page).all()) await expect(result.locator("mark").first()).toHaveText(/^export/i);

    // Fewer with each filter, and the address has all of them.
    await pick(page, "From: anyone", "daan", "Daan Visser");
    await expect(page.getByRole("button", { name: "From: Daan Visser" })).toBeFocused();
    await expect.poll(() => results(page).count()).toBeLessThan(all);
    for (const result of await results(page).all()) await expect(result).toContainText("Daan Visser");
    await page.getByRole("button", { name: "When: any time" }).click();
    await page.getByRole("menuitemradio", { name: "Last 30 days" }).click();
    await expect(results(page)).toHaveCount(2);
    await pick(page, "In: any channel", "plat", "platform");
    await expect(page).toHaveURL(/\/search\?q=export&from=\d+&since=30&in=\d+$/);
    await expect(results(page)).toHaveCount(1);
    await expect(results(page)).toContainText("platform");

    // It opens where it stands, lit for a moment, and Back leads to the same results.
    const address = page.url();
    await results(page).click();
    await expect(page).toHaveURL(/\/c\/\d+(\/t\/\d+)?\?m=\d+$/);
    const id = new URL(page.url()).searchParams.get("m")!, said = (await sanne.api("message.show", { message_id: Number(id) })).text;
    await expect(texts(page).filter({ hasText: said.slice(0, 20) }).first()).toBeInViewport();
    await expect(page.getByRole("article").and(page.locator(".bg-selected"))).toContainText(said.slice(0, 20));
    await page.goBack();
    await expect(page).toHaveURL(address);
    await expect(results(page)).toBeFocused();

    // Without what narrows it there are more again.
    await field(page).fill("zzz");
    await expect(nothing(page, "zzz")).toBeVisible();
    await page.getByRole("button", { name: "Search everywhere" }).click();
    await expect(page).toHaveURL(/\/search\?q=zzz$/);
    await expect(page.getByRole("button", { name: "Search everywhere" })).toHaveCount(0);
    await field(page).fill("export");
    await expect(results(page)).toHaveCount(all);
    await sanne.close();
    expect(sanne.watch.take()).toEqual([]);
  });
});

test("E3-07 a search says nothing of what one may not read", async ({ server }) => {
  const sanne = await server.setup(), cara = await server.join("cara", "Cara Lind");
  const money = await sanne.api("channel.create", { name: "money", kind: "private" });
  await sanne.api("message.send", { channel: money.id, text: "The invoice is paid" });
  const hers = await sanne.open("/search?q=invoice"), page = await cara.open("/search");
  await expect(marks(hers)).toHaveText(["invoice"]);
  await field(page).fill("invoice");
  await expect(nothing(page, "invoice")).toBeVisible();
  await expect(page.getByRole("main")).not.toContainText(/money|private/i);
  await page.getByRole("button", { name: "In: any channel" }).click();
  await expect(page.getByRole("option")).toHaveText(["Any channel", "general"]);
  await page.keyboard.press("Escape");
  // The channel in an address says no more than one that never was.
  for (const id of [money.id, 999]) {
    await page.goto(`/search?q=invoice&in=${id}`);
    await expect(nothing(page, "invoice")).toBeVisible();
    await expect(page.getByRole("button", { name: "In: any channel" })).toBeVisible();
  }
  // Signs are text: too little to look for, or a word.
  for (const typed of ['"', "*", "NEAR(", "invoice*", '"invoice'] as const) {
    await field(page).fill(typed);
    await expect(typed.length === 1 ? page.getByRole("heading", { name: "Search messages" }) : nothing(page, typed)).toBeVisible();
  }

  // She comes in, finds it, and is taken out: what she had found goes.
  await sanne.api("channel.add_member", { channel: money.id, user: "cara" });
  await field(page).fill("invoice paid");
  await expect(marks(page)).toHaveText(["invoice", "paid"]);
  await sanne.api("channel.remove_member", { channel: money.id, user: "cara" });
  await expect(nothing(page, "invoice paid")).toBeVisible();
});

test("E3-09 a search with the keys alone, and on a phone @webkit", async ({ server }) => {
  const sanne = await server.setup(), ids: number[] = [];
  for (let i = 1; i <= 45; i++) ids.push((await sanne.api("message.send", { channel: "general", text: `crate ${i}` })).id);
  await sanne.api("message.send", { channel: "general", text: "The **crate** in a thread", thread_id: ids[0]! });
  const page = await sanne.open("/c/1"), keys = page.keyboard;
  await expect(box(page)).toBeFocused();
  await keys.press("ControlOrMeta+k");
  await keys.type("crate");
  await expect(page.getByRole("option")).toHaveText(["Search messages for “crate”"]);
  await keys.press("Enter");
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("crate");
  await expect(results(page).first()).toContainText("The crate in a thread");
  await expect(results(page).first()).toContainText("· in a thread");

  // Down goes from one to the next, and what is below comes on the way.
  for (let i = 0; i < 30; i++) {
    await expect(results(page).nth(i)).toBeAttached(); // the next page can take a moment, and at the last one Down does nothing
    await keys.press("ArrowDown");
  }
  const there = results(page).filter({ hasText: /crate 17$/ });
  await expect(there).toBeFocused();
  await expect(there).toBeInViewport();
  const place = (await there.boundingBox())!.y;
  await keys.press("Enter");
  await expect(message(page, "crate 17")).toBeInViewport();
  await page.goBack();
  await expect(there).toBeFocused();
  expect(Math.abs((await there.boundingBox())!.y - place)).toBeLessThanOrEqual(1);
  // The same key once more goes to the field, and Enter there opens the first one: a reply, in its thread.
  await keys.press("ControlOrMeta+f");
  await expect(field(page)).toBeFocused();
  await keys.type("thread");
  await expect(results(page)).toHaveCount(1);
  await keys.press("ArrowDown");
  await expect(results(page)).toBeFocused();
  await keys.press("ArrowUp");
  await expect(field(page)).toBeFocused();
  await keys.press("Enter");
  await expect(page).toHaveURL(new RegExp(`/c/1/t/${ids[0]}\\?m=\\d+$`));
  await expect(page.getByRole("complementary").getByRole("article").filter({ hasText: "The crate in a thread" })).toBeInViewport();

  const phone = await sanne.open("/", { size: "phone" });
  await phone.getByRole("button", { name: "Jump to or search" }).tap();
  await phone.getByRole("combobox", { name: "Jump to or search" }).fill("crate 3");
  await phone.getByRole("option", { name: "Search messages" }).tap();
  await expect(marks(phone).first()).toHaveText("crate");
  await expect(field(phone)).not.toBeFocused(); // the keyboard would lie over them
  const one = results(phone).filter({ hasText: /crate 3$/ });
  await one.tap();
  await expect(message(phone, "crate 3")).toBeInViewport();
  await phone.getByRole("button", { name: "Back to the search" }).tap();
  await expect(one).toBeInViewport();
  await expect(field(phone)).toHaveValue("crate 3");
  // A reply opens in its thread. Its arrow leads to the conversation, and the one there to the search.
  await field(phone).fill("thread");
  await expect(results(phone)).toHaveCount(1);
  await results(phone).tap();
  await phone.getByRole("button", { name: "Back to #general" }).tap();
  await phone.getByRole("button", { name: "Back to the search" }).tap();
  await expect(field(phone)).toHaveValue("thread");
  // So does the name of the conversation, in the header of the thread.
  await results(phone).tap();
  await phone.getByRole("complementary").getByRole("link", { name: "general" }).tap();
  await expect(phone).toHaveURL(new RegExp(`/c/1\\?m=${ids[0]}$`));
  await phone.getByRole("button", { name: "Back to the search" }).tap();
  await expect(field(phone)).toHaveValue("thread");
  await phone.getByRole("button", { name: "Back to chat" }).tap();
  await expect(phone.getByRole("button", { name: "Jump to or search" })).toBeVisible();
});

test("a letter that is typed in the moment that the address changes stays", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/search");
  await page.evaluate(() => {
    const change = history.replaceState.bind(history);
    history.replaceState = (...of) => {
      change(...of);
      const field = document.querySelector("input")!;
      if (field.value === "fra") { field.focus(); document.execCommand("insertText", false, "m"); }
    };
  });
  await field(page).pressSequentially("fra");
  await expect(page).toHaveURL(/q=fram$/);
  await expect(field(page)).toHaveValue("fram");
});

test("results that do not come, and what changes while they are open", async ({ server }) => {
  const sanne = await server.setup();
  sanne.expectErrors(/500/);
  const { id } = await sanne.api("message.send", { channel: "general", text: "The crate is here" });
  const page = await sanne.open("/search?q=crate");
  await expect(marks(page)).toHaveText(["crate"]);
  await sanne.api("message.edit", { message_id: id, text: "The crate is gone" });
  await expect(results(page)).toContainText("The crate is gone");
  await sanne.api("message.delete", { message_id: id });
  await expect(nothing(page, "crate")).toBeVisible();

  await page.route("**/api/v1/message.search", (route) => route.fulfill({ status: 500 }), { times: 2 });
  await field(page).fill("other");
  await expect(page.getByRole("heading", { name: "Can’t load the results" })).toBeVisible();
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(nothing(page, "other")).toBeVisible();
  await expect(field(page)).toBeFocused();
});
