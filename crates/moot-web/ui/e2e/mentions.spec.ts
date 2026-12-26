import type { Page } from "@playwright/test";
import { box, message, send, texts } from "./chat";
import { expect, test } from "./fixtures";

// Who a message is for, and the names that one is helped with (docs/design/ui.md, sections 5.2, 5.4 and 6, "Mentions").

const row = (page: Page, name: string) => page.getByRole("navigation").getByRole("link", { name, exact: true });
const offers = (page: Page) => page.getByRole("listbox").getByRole("option");
const chips = (page: Page) => page.locator("[data-slot=mention]");
const icon = (page: Page) => page.locator("link[rel=icon]");

test("E2-03 mention", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cara = await server.join("cara", "Cara Lind");
  await mia.api("channel.create", { name: "random" });
  for (const one of [ben, cara]) await one.api("channel.join", { channel: "random" });
  const hers = await mia.open("/c/1"), his = await ben.open("/c/random"), other = await cara.open("/c/random");

  await box(hers).pressSequentially("look @be");
  await expect(offers(hers)).toHaveText(/Ben Okafor/);
  await box(hers).press("Enter");
  await expect(box(hers)).toHaveValue("look @ben ");
  await expect(offers(hers)).toHaveCount(0);
  await box(hers).press("Enter");
  await expect(chips(hers)).toHaveText("@ben");

  await expect(row(his, "general, 1 new for you")).toBeVisible();
  await expect(his).toHaveTitle("(1) #random · Test");
  await expect(icon(his)).toHaveAttribute("href", "/favicon-dot.svg");
  expect((await his.request.get("/favicon-dot.svg")).headers()["content-type"]).toContain("svg");
  await expect(row(other, "general, unread")).toBeVisible();
  await expect(other).toHaveTitle("#random · Test");

  // In code it is nobody, and an edit can take a name away.
  await mia.api("message.send", { channel: 1, text: "```\n@ben\n```" });
  const last = await mia.api("message.send", { channel: 1, text: "@channel soup" });
  await expect(row(his, "general, 2 new for you")).toBeVisible();
  await expect(row(other, "general, 1 new for you")).toBeVisible();
  await mia.api("message.edit", { message_id: last.id, text: "soup" });
  await expect(row(his, "general, 1 new for you")).toBeVisible();
  await expect(row(other, "general, unread")).toBeVisible();

  await row(his, "general, 1 new for you").click();
  await expect(message(his, "look @ben")).toHaveAttribute("data-for-you");
  await expect(message(his, "soup (edited)")).not.toHaveAttribute("data-for-you");
  await expect(chips(his)).toHaveText("@ben");
  await expect(chips(his)).toHaveAttribute("title", "Ben Okafor");
  await expect(row(his, "general")).toBeVisible();
  await expect(his).toHaveTitle("#general · Test");
  await expect(icon(his)).toHaveAttribute("href", "/favicon.svg");
});

test("people of the channel are offered first, and nobody else gets a chip @webkit", async ({ server }) => {
  const mia = await server.setup();
  for (const [handle, name] of [["ben", "Ben Okafor"], ["cara", "Cara Lind"], ["zoe", "Zoë Bennet"]] as const) await server.join(handle, name);
  await mia.api("channel.create", { name: "plans" });
  const page = await mia.open("/c/plans"), field = box(page, "plans");
  await field.pressSequentially("@");
  // Not Mia herself.
  await expect(offers(page)).toHaveText([/Ben Okafor.*not in this channel/, /Cara Lind.*not in this channel/, /Zoë Bennet.*not in this channel/, /@channel.*Everyone in #plans/]);

  await field.press("ArrowUp");
  await expect(offers(page).nth(3)).toHaveAttribute("aria-selected", "true");
  await field.press("ArrowDown");
  await expect(field).toHaveAttribute("aria-activedescendant", (await offers(page).nth(0).getAttribute("id"))!);
  // Esc closes the list and nothing else, and it stays closed for this name.
  await field.press("Escape");
  await expect(offers(page)).toHaveCount(0);
  await field.pressSequentially("be");
  await expect(offers(page)).toHaveCount(0);
  await field.fill("");

  // Accents do not count, and who starts with it comes first.
  await field.pressSequentially("@ben");
  await expect(offers(page)).toHaveText([/Ben Okafor/, /Zoë Bennet/]);
  await offers(page).nth(1).click();
  await expect(field).toHaveValue("@zoe ");
  await expect(field).toBeFocused();
  await field.pressSequentially("and @zzz");
  await expect(offers(page)).toHaveCount(0);
  await field.press("Enter");
  await expect(texts(page)).toHaveText("@zoe and @zzz");
  await expect(chips(page)).toHaveCount(0); // she is not in it
});

test("the button writes the sign, and Tab picks", async ({ server }) => {
  const mia = await server.setup();
  await server.join("ben", "Ben Okafor");
  const page = await mia.open("/c/1"), field = box(page);
  await field.pressSequentially("so,");
  await page.getByRole("button", { name: "Mention someone" }).click();
  await expect(field).toHaveValue("so, @");
  await expect(field).toBeFocused();
  await expect(offers(page)).toHaveCount(2);
  await field.press("Tab");
  await expect(field).toHaveValue("so, @ben ");
  await expect(field).toBeFocused();

  // While a message is changed too. That Esc is not for the edit.
  await field.press("Enter");
  await expect(chips(page)).toHaveText("@ben");
  await expect.poll(async () => (await mia.api("message.list", { channel: 1 })).items.length).toBe(1);
  await page.waitForLoadState("networkidle"); // one that is still on its way cannot be changed
  await field.press("ArrowUp");
  const edit = page.getByRole("textbox", { name: "Edit message" });
  await edit.pressSequentially(" @ch");
  await expect(offers(page)).toHaveText(/Everyone in #general/);
  await edit.press("Escape");
  await expect(offers(page)).toHaveCount(0);
  await edit.press("Backspace");
  await edit.press("Backspace");
  await edit.press("Backspace");
  await edit.pressSequentially("@ch");
  await expect(offers(page)).toHaveCount(1);
  await edit.press("Enter");
  await edit.press("Enter");
  await expect(chips(page)).toHaveText(["@ben", "@channel"]);
});

test("the keys that work everywhere work while names are offered", async ({ server }) => {
  const mia = await server.setup();
  await mia.api("channel.create", { name: "plans" });
  const page = await mia.open("/c/1"), palette = page.getByRole("dialog", { name: "Find a channel, person or action" });
  await box(page).pressSequentially("ask @");
  await expect(offers(page)).toHaveText(/Everyone in #general/);
  await page.keyboard.press("ControlOrMeta+k");
  await expect(palette).toBeVisible();
  await expect(page.getByRole("listbox", { name: "People", exact: true })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(palette).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  await expect(box(page)).toHaveValue("ask @");
  await box(page).pressSequentially("ch");
  await expect(offers(page)).toHaveCount(1);
  await page.keyboard.press("Alt+ArrowDown");
  await expect(box(page, "plans")).toBeFocused();
  await expect(offers(page)).toHaveCount(0);
});

test("a channel that one may see is offered and is a link @webkit", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await mia.api("channel.create", { name: "website" });
  await mia.api("channel.create", { name: "wages", kind: "private" });
  const his = await ben.open("/c/1"), hers = await mia.open("/c/1");
  await box(his).pressSequentially("see #w");
  await expect(offers(his)).toHaveText("website"); // he is not in it, and must not learn of the other one
  await box(his).press("Enter");
  await expect(box(his)).toHaveValue("see #website ");
  await box(his).press("Enter");
  await send(hers, "not #wages, as you know");
  await expect(message(hers, "not #wages, as you know").getByRole("link", { name: "#wages" })).toBeVisible();
  await expect(texts(his)).toHaveText(["see #website", "not #wages, as you know"]);
  await expect(message(his, "not #wages, as you know").getByRole("link")).toHaveCount(0);
  await his.getByRole("link", { name: "#website" }).click();
  await expect(his.getByRole("heading", { level: 1, name: "website" })).toBeVisible();
});

test("on a phone the list is as wide as the screen, and a press picks", async ({ server }) => {
  const mia = await server.setup();
  await server.join("ben", "Ben Okafor");
  const page = await mia.open("/c/1", { size: "phone" });
  await expect(page.getByRole("button", { name: "Mention someone" })).toHaveCount(0);
  await box(page).tap();
  await box(page).pressSequentially("@b");
  expect((await page.getByRole("listbox").boundingBox())!).toMatchObject({ x: 0, width: 390 });
  await offers(page).first().tap();
  await expect(box(page)).toHaveValue("@ben ");
  await expect(box(page)).toBeFocused();
});

test("E2-07 notify levels @webkit", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await mia.api("channel.create", { name: "random" });
  await ben.api("channel.join", { channel: "random" });
  const his = await ben.open("/c/1"), second = await ben.open("/c/random");
  const say = (text: string) => mia.api("message.send", { channel: 1, text });
  const bell = (page: Page) => page.getByRole("main").getByRole("button", { name: "Notifications" });
  const level = (page: Page, name: string) => page.getByRole("menuitemradio", { name, exact: true });
  const choose = async (page: Page, name: string) => { await bell(page).click(); await level(page, name).click(); };

  // Nothing sends notifications yet, and the menu does not promise any.
  await bell(his).click();
  await expect(his.getByRole("menu")).not.toContainText("Notify me");
  await expect(his.getByRole("menu").getByRole("group").first()).toHaveAccessibleDescription(/^moot can’t send notifications yet/);
  await his.keyboard.press("Escape");
  await expect(his.getByRole("menu")).toHaveCount(0);

  // His own level is mentions already: he hears of every message first, so that it is a change.
  await choose(his, "Every message");
  await choose(his, "Mentions");
  await row(his, "random").click();
  await say("Soup is on");
  for (const page of [his, second]) {
    await expect(row(page, "general, unread")).toHaveCSS("font-weight", "600");
    await expect(page).toHaveTitle("#random · Test");
  }
  await say("@ben, are you coming?");
  for (const page of [his, second]) {
    await expect(row(page, "general, 1 new for you")).toBeVisible();
    await expect(page).toHaveTitle("(1) #random · Test");
  }

  // With nothing it says nothing, of what is there already and of what comes: not in the sidebar, the tab or the shortcut. The server counts on.
  await row(his, "general, 1 new for you").click();
  await expect(message(his, "@ben, are you coming?")).toBeVisible();
  await choose(his, "Nothing");
  await expect(bell(his).locator("path")).toHaveCount(4); // the one with a line through it
  await row(his, "random").click();
  await say("@ben, last call");
  for (const page of [his, second]) {
    await expect(row(page, "general, quiet")).toHaveCSS("font-weight", "400");
    await expect(page).toHaveTitle("#random · Test");
    await expect(icon(page)).toHaveAttribute("href", "/favicon.svg");
  }
  expect((await ben.api("channel.show", { channel: 1 })).me).toMatchObject({ notify: "none", unread_count: 1, mention_count: 1 });

  // The other tab has the new level in its menu too, and with the next one what is waiting shows again.
  await row(second, "general, quiet").click();
  await bell(second).click();
  await expect(level(second, "Nothing")).toBeChecked();
  await expect(level(second, "Nothing")).toBeFocused();
  await second.keyboard.press("Escape");
  await expect(row(his, "general")).toHaveCount(0); // quiet still, now that it is read
  await row(second, "random").click();
  await say("@ben, the pan is empty");
  await ben.api("channel.set_notify", { channel: 1, notify: "mentions" });
  for (const page of [his, second]) await expect(row(page, "general, 1 new for you")).toBeVisible();
});
