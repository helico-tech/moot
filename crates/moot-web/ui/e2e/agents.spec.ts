import { createHmac } from "node:crypto";
import { createServer, type IncomingHttpHeaders } from "node:http";
import type { AddressInfo } from "node:net";
import type { Page } from "@playwright/test";
import type { Output } from "../src/api/client";
import { box, message, send } from "./chat";
import { expect, passkeys, test, type TestServer } from "./fixtures";
import { picture } from "./given";
import { SANNE, Person, PRIYA, DAAN } from "./person";

// Programs that take part (testing.md, E4). What the commands print, over a restart too: crates/moot/tests/cli.rs.

/** Makes a token in the settings, as a person does, and signs the command line in with it. */
async function signIn(page: Page, server: TestServer) {
  await page.goto("/settings/tokens");
  await page.getByRole("button", { name: "New token", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "New access token" });
  await page.getByRole("textbox", { name: "Name" }).fill("laptop");
  await dialog.getByRole("button", { name: "Create" }).click();
  const token = (await dialog.getByRole("group", { name: "Access token" }).locator("code").textContent())!;
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(dialog).toHaveCount(0);
  const login = await server.cli(["login"], `${token}\n`);
  expect(login.code, login.stderr).toBe(0);
  return token;
}

test("the command line and the browser talk to each other", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const hers = await sanne.open("/"), his = await ben.open("/");
  const token = await signIn(his, server);
  await his.reload();
  await expect(his.getByRole("list", { name: "Access tokens" }).getByRole("listitem")).toHaveText([/^laptopWrite · 1 call in the last hour/]);
  expect(await his.content(), "the token shows once").not.toContain(token);

  const watch = server.follow(["watch", "--mentions"]);
  await expect.poll(() => watch.err).toEqual(["Watching Test as @ben. Ctrl+C stops it."]);
  const sent = await server.cli(["send", "general", "The build is done."]);
  expect(sent.code, sent.stderr).toBe(0);
  await expect(message(hers, "The build is done.")).toBeVisible();

  await send(hers, "Nice work.");
  await send(hers, "@ben is it out yet?");
  await expect.poll(() => watch.out).toHaveLength(1);
  expect(JSON.parse(watch.out[0]!)).toMatchObject({ type: "message.created", data: { message: { text: "@ben is it out yet?" } } });
});

test("a token that is revoked ends what watches with it", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  await signIn(page, server);
  const watch = server.follow(["watch"]);
  await expect.poll(() => watch.err).toHaveLength(1);
  await page.getByRole("button", { name: /^Revoke laptop/ }).click();
  await page.getByRole("alertdialog", { name: "Revoke “laptop”?" }).getByRole("button", { name: "Revoke" }).click();
  expect(await watch.ended).toBe(3);
  expect(watch.err[1]).toBe(`Your token does not work any more. Sign in again: moot login ${server.cliUrl}/test`);
});

// What an MCP client may expect: crates/moot-server/tests/it/mcp.rs.
test("E4-05 an agent lists the channels and sends through MCP", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const hers = await sanne.open("/"), { secret } = await ben.api("token.create", { name: "agent" });
  const tool = async (name: string, input: object) => {
    const response = await fetch(`${server.url}/test/mcp`, {
      method: "POST",
      headers: { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: `Bearer ${secret}` },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: input } }),
    });
    const { result } = (await response.json()) as { result: { isError: boolean; structuredContent: unknown } };
    expect(result.isError, JSON.stringify(result)).toBe(false);
    return result.structuredContent;
  };
  const { items } = (await tool("channel_list", {})) as Output<"channel.list">;
  expect(items.map(({ name }) => name)).toEqual(["general"]);
  await tool("message_send", { channel: items[0]!.id, text: "The build is done." });
  await expect(message(hers, "The build is done.")).toBeVisible();
  await expect(message(hers, "The build is done.")).toContainText("Ben Okafor");
});

// Bots, and the tokens that they sign in with (ui.md, 5.13).

const button = (page: Page, name: string | RegExp) => page.getByRole("button", { name, exact: true });
const field = (page: Page, name: string) => page.getByRole("dialog").getByRole("textbox", { name });
const secret = (page: Page) => page.getByRole("group", { name: "Access token" }).locator("code");
const card = (page: Page, name: string) => page.getByRole("list", { name: "Bots" }).locator("[data-slot=card]").filter({ has: page.getByRole("heading", { name, exact: true }) });
const tokens = (page: Page, name: string) => page.getByRole("list", { name: `Access tokens of ${name}` }).getByRole("listitem");
/** What a program does that has this token. */
const program = (url: string, token: string) => (op: string, input: object) =>
  fetch(`${url}/test/api/v1/${op}`, { method: "POST", headers: { "content-type": "application/json", authorization: `Bearer ${token}` }, body: JSON.stringify(input) });

test("E4-02 bot @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await sanne.open("/settings"), his = await ben.open("/c/general");
  await page.getByRole("link", { name: "Bots" }).click();
  await expect(page).toHaveTitle("Bots · Test");
  await expect(page.getByRole("heading", { name: "No bots yet" })).toBeVisible();

  await button(page, "New bot").click();
  await expect(field(page, "Name")).toBeFocused();
  await expect(page.getByRole("dialog", { name: "New bot" })).toHaveAccessibleDescription("It is in no channel at first. Add it where it should post.");
  await field(page, "Name").fill("Stock bot");
  await expect(field(page, "Handle")).toHaveValue("stock-bot"); // suggested, until somebody types one
  await page.keyboard.press("Enter");
  await expect(secret(page)).toHaveText(/^moot_.{43}$/);
  await expect(button(page, "Copy")).toBeFocused();
  const token = (await secret(page).textContent())!, bot = program(server.url, token);
  await button(page, "Done").click();
  await expect(button(page, "New bot")).toBeFocused();
  await expect(card(page, "Stock bot")).toContainText("Bot@stock-bot");
  await expect(tokens(page, "Stock bot")).toHaveText([/^First tokenWrite · Not used yet/]);
  expect(await page.content(), "it was shown only once").not.toContain(token);

  // It is in no channel, so it joins one. Then it posts, and Ben sees what it is.
  expect((await bot("message.send", { channel: "general", text: "12 crates left" })).status).toBe(403);
  expect((await bot("channel.join", { channel: "general" })).status).toBe(200);
  expect((await bot("message.send", { channel: "general", text: "12 crates left" })).status).toBe(200);
  const said = message(his, "12 crates left");
  await expect(said).toContainText("Stock botBot");
  await expect(box(his)).toBeVisible();

  // Who is no admin has no page for them.
  await his.goto("/settings");
  const links = his.getByRole("navigation", { name: "Settings" }).getByRole("link");
  await expect(links.filter({ hasText: "Access tokens" })).toBeVisible();
  await expect(links.filter({ hasText: "Bots" })).toHaveCount(0);
  await his.goto("/settings/bots");
  await expect(his.getByRole("heading", { name: "This page doesn’t exist", level: 1 })).toBeVisible();

  // Another token, and the first one stops.
  await page.reload();
  await expect(tokens(page, "Stock bot")).toHaveText([/^First tokenWrite · 3 calls in the last hour/]);
  await button(page, "New token for Stock bot").click();
  const dialog = page.getByRole("dialog", { name: "New token for Stock bot" });
  await expect(field(page, "Name")).toHaveValue("");
  await expect(field(page, "Handle")).toHaveCount(0);
  await field(page, "Name").fill("night count");
  // That of a bot does not manage.
  await expect(page.getByRole("dialog").getByRole("radio")).toHaveCount(2);
  await page.getByRole("radio", { name: "Read", exact: true }).click();
  await button(page, "Create").click();
  const second = (await secret(page).textContent())!;
  await button(page, "Done").click();
  await expect(dialog).toHaveCount(0);
  await expect(button(page, "New token for Stock bot")).toBeFocused();
  await expect(tokens(page, "Stock bot")).toHaveCount(2);
  await page.getByRole("button", { name: /^Revoke First token of Stock bot, Write · \d+ calls in the last hour$/ }).click();
  await page.getByRole("alertdialog", { name: "Revoke “First token”?" }).getByRole("button", { name: "Revoke" }).click();
  await expect(tokens(page, "Stock bot")).toHaveText([/^night countRead · Not used yet/]);
  await expect(button(page, "New token for Stock bot")).toBeFocused();
  expect((await bot("client.boot", {})).status).toBe(401);
  expect((await program(server.url, second)("client.boot", {})).status).toBe(200);
});

test("E4-07 a bot gets another name, handle, picture and status, is taken out, and comes back", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("user.create_bot", { handle: "stock-bot", name: "Stock bot" });
  const { secret } = await sanne.api("token.create", { name: "night count", user: "stock-bot" }), bot = program(server.url, secret);
  await bot("channel.join", { channel: "general" });
  await bot("message.send", { channel: "general", text: "12 crates left" });
  const page = await sanne.open("/settings/bots"), his = await ben.open("/c/general"), more = button(page, "More about Stock bot");
  sanne.expectErrors(/409/, /500/, /400/); // 400: what a deactivation would do is asked for first
  const edit = page.getByRole("dialog", { name: "Edit Stock bot" }), asks = page.getByRole("alertdialog", { name: "Deactivate Stock bot?" });

  await more.click();
  await page.getByRole("menuitem", { name: "Edit" }).click();
  await field(page, "Handle").fill("ben");
  await button(page, "Save changes").click();
  await expect(field(page, "Handle")).toHaveAccessibleDescription(/That handle is taken\./);
  await button(page, "Cancel").click();
  await expect(more).toBeFocused();
  await more.click();
  await page.getByRole("menuitem", { name: "Edit" }).click();
  await expect(field(page, "Handle")).toHaveValue("stock-bot");
  await field(page, "Name").fill("");
  await button(page, "Save changes").click();
  await expect(field(page, "Name")).toHaveAccessibleDescription(/Enter a name\./);
  await field(page, "Name").fill("Crate counter");
  await field(page, "Handle").fill("crates");
  await expect(field(page, "Status")).toHaveValue("");
  await expect(field(page, "Status")).toHaveAccessibleDescription(/What it does/);
  await field(page, "Status").fill("Counts the crates each night");
  await edit.locator("input[type=file]").setInputFiles(picture("crate.png", 64, 64));
  await expect(edit.getByRole("button", { name: "Remove" })).toBeVisible();
  await button(page, "Save changes").click();
  await expect(edit).toHaveCount(0);
  await expect(card(page, "Crate counter")).toContainText("@crates");
  await expect(card(page, "Crate counter").locator("img")).toBeVisible();
  await expect(message(his, "12 crates left")).toContainText("Crate counter");
  await message(his, "12 crates left").getByRole("button", { name: "Crate counter" }).first().click();
  await expect(his.getByRole("complementary", { name: "Profile" })).toContainText("Counts the crates each night");
  expect((await bot("client.boot", {})).status, "its token goes on").toBe(200);

  // Out. Another one stays, so that there is a list.
  await sanne.api("user.create_bot", { handle: "other", name: "Other bot" });
  await button(page, "More about Crate counter").click();
  await page.getByRole("menuitem", { name: "Deactivate" }).click();
  const out = page.getByRole("alertdialog", { name: "Deactivate Crate counter?" });
  await expect(asks).toHaveCount(0);
  await expect(out).toContainText("Its tokens stop working at once");
  await expect(out).toContainText("You can reactivate it here, and then make a new token.");
  await out.getByRole("button", { name: "Deactivate" }).click();
  await expect(out).toHaveCount(0);
  await expect(page.locator("[data-slot=card]")).toHaveCount(1);
  const back = button(page, "Reactivate Crate counter"), gone = page.getByRole("list", { name: "Deactivated" });
  await expect(back).toBeFocused(); // it went to the other list, and the focus with it
  await expect(gone.getByRole("listitem")).toHaveText([/Crate counterBot@crates/]);
  expect((await bot("client.boot", {})).status).toBe(401);
  await expect(message(his, "12 crates left")).toBeVisible();
  await page.goto("/settings/people");
  await expect(gone).toContainText("Crate counter");

  // Back, as it was. Its old token stays off, so it gets another one.
  await page.goto("/settings/bots");
  await page.route("**/api/v1/user.reactivate", (route) => route.fulfill({ status: 500 }), { times: 1 });
  await back.click();
  await expect(page.getByRole("status").or(page.getByRole("alert")).filter({ hasText: /\w/ }).first()).toBeVisible();
  await expect(back).toBeVisible();
  await back.click();
  await expect(gone).toHaveCount(0);
  await expect(card(page, "Crate counter")).toContainText("@crates");
  await expect(card(page, "Crate counter").locator("img")).toBeVisible();
  await expect(card(page, "Crate counter").getByText("No tokens", { exact: true })).toBeVisible(); // it had one
  await expect(button(page, "More about Crate counter")).toBeFocused();
  expect((await bot("client.boot", {})).status).toBe(401);
  await button(page, "New token for Crate counter").click();
  await field(page, "Name").fill("night count");
  await button(page, "Create").click();
  const again = program(server.url, (await page.getByRole("group", { name: "Access token" }).locator("code").textContent())!);
  await button(page, "Done").click();
  expect((await again("message.send", { channel: "general", text: "11 crates left" })).status).toBe(200);
  await expect(message(his, "11 crates left")).toHaveAccessibleName(/^Crate counter, /);
});

test("a bot goes into #general from the browser, and out of it", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await sanne.open("/settings/bots"), his = await ben.open("/c/general/people");
  const more = (page: Page) => page.getByRole("main").getByRole("button", { name: "More", exact: true });
  await expect(his.getByRole("complementary").getByRole("listitem")).toHaveCount(3); // the first one invites people, and there is no bot to add
  await button(page, "New bot").click();
  await field(page, "Name").fill("Stock bot");
  await button(page, "Create").click();
  await expect(page.getByRole("dialog", { name: "New bot" })).toContainText("Stock bot is in no channel yet. To add it, open the channel, press ⋯ and choose “Add people”. In #general that is “Add a bot”.");
  const bot = program(server.url, (await secret(page).textContent())!);
  await button(page, "Done").click();

  await page.goto("/c/general");
  await more(page).click();
  await expect(page.getByRole("menuitem")).toHaveText(["Invite people", "Add a bot", "Edit channel", "Copy link"]);
  await page.getByRole("menuitem", { name: "Add a bot" }).click();
  const add = page.getByRole("dialog", { name: "Add a bot" }), bots = add.getByRole("combobox", { name: "Bots" });
  await add.getByRole("button", { name: "Add" }).click();
  await expect(bots).toHaveAccessibleDescription("Pick at least one bot.");
  await bots.fill("deploystock");
  await expect(add.page().getByText("No bot matches “deploystock”")).toBeVisible();
  await bots.fill("stock");
  await bots.press("Enter");
  await add.getByRole("button", { name: "Add" }).click();
  await expect(add).toHaveCount(0);
  expect((await bot("message.send", { channel: "general", text: "12 crates left" })).status).toBe(200);
  await expect(message(page, "12 crates left")).toBeVisible();
  // All of them are in it.
  await more(page).click();
  await expect(page.getByRole("menuitem")).toHaveText(["Invite people", "Edit channel", "Copy link"]);
  await page.keyboard.press("Escape");

  // An admin takes it out, and nobody else. A person stays: everyone is in it.
  sanne.expectErrors(/400/); // what that would do is asked for first
  const people = (page: Page) => page.getByRole("complementary", { name: "People in #general" });
  await expect(people(his).getByRole("listitem")).toHaveText([/Invite people/, /./, /./, /Stock bot/]);
  await expect(people(his).getByRole("button", { name: /^More about/ })).toHaveCount(0);
  await page.goto("/c/general/people");
  await people(page).getByRole("listitem").filter({ hasText: "Stock bot" }).hover();
  await expect(people(page).getByRole("button", { name: /^More about/ })).toHaveCount(1);
  await button(page, "More about Stock bot").click();
  await page.getByRole("menuitem", { name: "Remove from channel" }).click();
  for (const where of [page, his]) await expect(people(where).getByRole("listitem")).toHaveText([/Invite people/, /Add a bot/, /./, /./]);
  expect((await bot("message.send", { channel: "general", text: "11 crates left" })).status).toBe(403);
  // Anybody puts it back.
  await people(his).getByRole("button", { name: "Add a bot" }).click();
  await his.getByRole("combobox", { name: "Bots" }).fill("stock");
  await his.getByRole("combobox", { name: "Bots" }).press("Enter");
  await his.getByRole("dialog").getByRole("button", { name: "Add" }).click();
  await expect.poll(async () => (await bot("message.send", { channel: "general", text: "11 crates left" })).status).toBe(200);

  // One that a webhook posts with is not taken out before somebody has read that the webhook stops then.
  const { post_url } = await sanne.api("webhook.create", { kind: "incoming", name: "CI", channel: "general" });
  const post = async () => (await fetch(post_url!, { method: "POST", body: JSON.stringify({ text: "built" }) })).status;
  await button(page, "More about CI").click();
  await page.getByRole("menuitem", { name: "Remove from channel" }).click();
  const asks = page.getByRole("alertdialog", { name: "Remove CI from #general?" });
  await expect(asks).toHaveAccessibleDescription("Its webhook stops until somebody adds the bot again.");
  await asks.getByRole("button", { name: "Cancel" }).click();
  await expect(button(page, "More about CI")).toBeFocused();
  expect(await post()).toBe(200);
  await button(page, "More about CI").click();
  await page.getByRole("menuitem", { name: "Remove from channel" }).click();
  await asks.getByRole("button", { name: "Remove" }).click();
  await expect(button(page, "More about CI")).toHaveCount(0);
  expect(await post()).toBe(403);
});

test("a new token shows also when the list of them fails meanwhile", async ({ server }) => {
  const sanne = await server.setup();
  const page = await sanne.open("/settings/bots");
  sanne.expectErrors(/500/);
  await page.route("**/api/v1/token.list", (route) => route.fulfill({ status: 500 }));
  await button(page, "New bot").click();
  await field(page, "Name").fill("Stock bot");
  await button(page, "Create").click();
  await expect(page.getByText("Can’t load the bots")).toBeVisible(); // behind it
  await expect(secret(page)).toHaveText(/^moot_.{43}$/);
  await page.unroute("**/api/v1/token.list");
  await button(page, "Done").click();
  await button(page, "Try again").click();
  await expect(tokens(page, "Stock bot")).toHaveText([/^First token/]);
});

test("a bot needs a name, and a handle that nobody has", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/settings/bots");
  await server.join("ben", "Ben Okafor");
  await button(page, "New bot").click();
  await button(page, "Create").click();
  await expect(field(page, "Name")).toHaveAccessibleDescription(/Enter a name\./);
  await expect(field(page, "Handle")).toHaveAccessibleDescription(/Enter a handle\./);
  sanne.expectErrors(/409/, /500/);
  await field(page, "Name").fill("Ben");
  await button(page, "Create").click();
  await expect(field(page, "Handle")).toHaveAccessibleDescription(/That handle is taken\./);
  await field(page, "Handle").fill("bens-bot");
  await expect(field(page, "Handle")).not.toHaveAccessibleDescription(/taken/); // that was about the other one

  // The bot is made, and its token is not: the form does not stay, as it would make another bot.
  await page.route("**/api/v1/token.create", (route) => route.fulfill({ status: 500 }), { times: 1 });
  await button(page, "Create").click();
  await expect(page.getByText("Ben is there, but it has no token. Make one with “New token”.")).toBeVisible();
  await expect(page.getByRole("dialog", { name: "New bot" })).toHaveCount(0);
  await expect(card(page, "Ben")).toContainText("No tokens");
});

test.describe("a session that is not fresh @clock", () => {
  const NOW = 1_773_325_800_000, LATER = NOW + 11 * 60_000;
  test.use({ serve: { env: { MOOT_TEST_NOW: String(NOW) } } });

  test("asks for the passkey once, and makes one bot", async ({ server }) => {
    const sanne = await server.setup(), page = await sanne.open("about:blank");
    await passkeys(page, sanne);
    await server.stop();
    await server.start({ MOOT_TEST_NOW: String(LATER) });
    await page.clock.setFixedTime(LATER);
    await page.goto("/settings/bots");
    sanne.expectErrors(/403/);
    await button(page, "New bot").click();
    await field(page, "Name").fill("Stock bot");
    await button(page, "Create").click();
    await button(page, "Use passkey").click();
    await expect(secret(page)).toHaveText(/^moot_/);
    await button(page, "Done").click();
    await expect(tokens(page, "Stock bot")).toHaveText([/^First token/]);
    await expect(page.locator("[data-slot=card]")).toHaveCount(1);
  });
});

test.describe("in the demo", () => {
  test.use({ serve: { kind: "team" } });

  test("on a phone, with a list that does not come at first", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), page = await sanne.open("/settings", { size: "phone" });
    sanne.expectErrors(/500/);
    await sanne.api("user.create_bot", { handle: "stock-bot", name: "Stock bot" }); // the one of the demo is that of a webhook, and has no tokens
    await page.route("**/api/v1/token.list", (route) => route.fulfill({ status: 500 }));
    await page.getByRole("link", { name: "Bots" }).tap();
    await expect(page.getByRole("heading", { name: "Can’t load the bots" })).toBeVisible();
    await page.unroute("**/api/v1/token.list");
    await button(page, "Try again").tap();
    await expect(card(page, "Stock bot")).toContainText("No tokens");
    await sanne.api("token.create", { name: "deploys", user: "stock-bot" });
    await page.reload();
    await button(page, "More about deploys of Stock bot, Write · Not used yet").tap();
    await page.getByRole("menuitem", { name: "Revoke" }).tap();
    await page.getByRole("alertdialog", { name: "Revoke “deploys”?" }).getByRole("button", { name: "Revoke" }).tap();
    await expect(card(page, "Stock bot")).toContainText("No tokens");

    // That of a webhook posts for it, and nothing else.
    const its = card(page, "Deploys");
    await expect(its).toContainText("Posts for a webhook, and has no tokens.");
    await expect(its.getByRole("button", { name: /token/ })).toHaveCount(0);
    await its.getByRole("button", { name: "More about Deploys" }).tap();
    await expect(page.getByRole("menuitem")).toHaveText(["Edit"]);
    await page.keyboard.press("Escape");
    await its.getByRole("link", { name: "See the webhooks" }).tap();
    await expect(page).toHaveTitle("(2) Webhooks · Stroopwafel Software");
    expect(sanne.watch.take()).toEqual([]);
    await sanne.close();
  });

  test("a bot is marked where people are picked, and in its direct message", async ({ browser, server }) => {
    const priya = new Person(browser, server, PRIYA), page = await priya.open("/c/general");
    await box(page).pressSequentially("@deploys");
    await expect(page.getByRole("option", { name: /Deploys/ })).toContainText("Bot");
    await expect(page.getByRole("option").locator("[data-slot=tag]")).toHaveText(["Bot"]);
    const { id } = await priya.api("dm.open", { users: ["deploys-bot"] });
    await page.goto(`/c/${id}`);
    await expect(page.getByRole("main").locator("header [data-slot=tag]").first()).toHaveText("Bot");
    await priya.close();
  });
});

// Webhooks. Every rule of one: crates/moot-server/tests/it/hooks.rs.

const rows = (page: Page, group: "Incoming" | "Outgoing") => page.getByRole("list", { name: group }).getByRole("listitem");
const dialog = (page: Page, kind: "incoming" | "outgoing") => page.getByRole("dialog", { name: `New ${kind} webhook` });
async function newWebhook(page: Page, kind: "Incoming" | "Outgoing") {
  await button(page, "New webhook").click();
  await page.getByRole("menuitem", { name: `${kind} webhook` }).click();
}
const shown = (page: Page, name: string) => page.getByRole("dialog").getByRole("group", { name }).locator("code");
const post = (url: string, text: string) => fetch(url, { method: "POST", body: JSON.stringify({ text }) });

test("another tool posts through an incoming webhook, until it is deleted", async ({ server }) => {
  // Open the chat first so Chromium doesn't throttle the settings tab's dialog transitions.
  const sanne = await server.setup(), chat = await sanne.open("/"), page = await sanne.open("/settings");
  await page.getByRole("link", { name: "Webhooks" }).click();
  await expect(page).toHaveTitle("Webhooks · Test");
  await expect(page.getByRole("heading", { name: "No webhooks yet" })).toBeVisible();

  await newWebhook(page, "Incoming");
  await expect(page.getByRole("textbox", { name: "Name" })).toBeFocused();
  await button(page, "Create").click();
  await expect(page.getByRole("textbox", { name: "Name" })).toHaveAccessibleDescription("Enter a name.");
  await expect(page.getByRole("combobox", { name: "Channel" })).toHaveAccessibleDescription("Pick a channel.");
  await page.getByRole("textbox", { name: "Name" }).fill("Build bot");
  await page.getByRole("combobox", { name: "Channel" }).fill("gen");
  await page.keyboard.press("Enter"); // picks it
  await page.keyboard.press("Enter"); // and sends the form
  await expect(shown(page, "Address")).toHaveText(new RegExp(`^${server.url}/test/hooks/[\\w-]{43}$`));
  await expect(button(page, "Copy").first()).toBeFocused();
  await expect(dialog(page, "incoming")).toContainText("Copy it now. You won’t see it again.");
  await expect(dialog(page, "incoming")).toContainText("Keep this address secret: whoever has it can post. There is no signature to check.");
  const url = (await shown(page, "Address").textContent())!;
  await expect(shown(page, "Command")).toHaveText(`curl -d '{"text": "Hello"}' ${url}`);
  await page.mouse.click(5, 5); // it does not close, because nobody has copied it yet
  await expect(shown(page, "Address")).toHaveText(url);
  await button(page, "Done").click();
  await expect(button(page, "New webhook")).toBeFocused();
  await expect(rows(page, "Incoming")).toHaveText([/Build bot#generalNothing has arrived yet/]);

  const answer = await post(url, "built");
  expect([answer.status, await answer.text()]).toEqual([200, "ok"]);
  await expect(message(chat, "built")).toBeVisible();
  await expect(message(chat, "built")).toContainText("Build bot");
  await page.reload();
  await expect(rows(page, "Incoming")).toContainText(/Last arrived .* · 1 in the last hour/);
  expect(await page.content(), "it was shown only once").not.toContain(url);

  // The next one starts anew.
  await newWebhook(page, "Incoming");
  await expect(page.getByRole("textbox", { name: "Name" })).toHaveValue("");
  await button(page, "Cancel").click();
  await expect(button(page, "New webhook")).toBeFocused();

  const asks = page.getByRole("alertdialog", { name: "Delete “Build bot”?" }), remove = button(page, "Delete Build bot, #general");
  await remove.click();
  await expect(asks).toHaveAccessibleDescription("Its address stops working at once.");
  await button(page, "Cancel").click();
  await expect(remove).toBeFocused();
  await remove.click();
  await asks.getByRole("button", { name: "Delete" }).click();
  await expect(page.getByRole("heading", { name: "No webhooks yet" })).toBeVisible();
  await expect(button(page, "New webhook")).toBeFocused();
  expect((await post(url, "built again")).status).toBe(404);
  await expect(message(chat, "built")).toBeVisible(); // what it wrote stays
});

for (const held of ["delete", "list"] as const) {
  test(`deleting the last webhook returns focus with the ${held} answer held back`, async ({ server }) => {
    const sanne = await server.setup();
    await sanne.api("webhook.create", { kind: "incoming", name: "CI", channel: "general" });
    const page = await sanne.open("/settings/webhooks");
    const asks = page.getByRole("alertdialog", { name: "Delete “CI”?" });
    const gone = page.getByRole("heading", { name: "No webhooks yet" });
    const remove = button(page, "Delete CI, #general");
    const deleted = Promise.withResolvers<void>(), listed = Promise.withResolvers<void>();
    const sendDelete = Promise.withResolvers<void>(), sendList = Promise.withResolvers<void>();
    await page.route("**/api/v1/webhook.delete", async (route) => {
      const response = await route.fetch();
      deleted.resolve();
      await sendDelete.promise;
      await route.fulfill({ response });
    });
    await remove.click();
    await page.route("**/api/v1/webhook.list", async (route) => {
      const response = await route.fetch();
      listed.resolve();
      if (held === "list") await sendList.promise;
      await route.fulfill({ response });
    });

    try {
      await asks.getByRole("button", { name: "Delete" }).click();
      await deleted.promise;
      // Escape closes the question, but cannot undo the deletion already made by the server.
      await page.keyboard.press("Escape");
      await expect(asks).toBeHidden();
      await expect(remove).toBeFocused();

      // Returning to this tab reads the list again, independently of the delete answer.
      await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange", { bubbles: true })));
      await listed.promise;
      if (held === "list") sendDelete.resolve();
      await expect(gone).toBeVisible();
      await expect(button(page, "New webhook")).toBeFocused();
      const last = page.waitForResponse(`**/api/v1/webhook.${held}`);
      sendDelete.resolve();
      sendList.resolve();
      await last;
      await expect(button(page, "New webhook")).toBeFocused();
    } finally {
      sendDelete.resolve();
      sendList.resolve();
    }
  });
}

test("an outgoing webhook tells another program, and one that is down slows nobody", async ({ server }) => {
  const got: { headers: IncomingHttpHeaders; body: string }[] = [], texts = () => got.map(({ body }) => (JSON.parse(body) as { data: { message?: { text: string } } }).data.message?.text);
  let down = false, refused = 0;
  const receiver = createServer((request, response) => {
    let body = "";
    request.on("data", (part: Buffer) => { body += part.toString(); });
    request.on("end", () => {
      if (down) refused++;
      else got.push({ headers: request.headers, body });
      response.writeHead(down ? 503 : 204).end();
    });
  });
  await new Promise<void>((ready) => receiver.listen(0, "127.0.0.1", ready));
  try {
    const port = (receiver.address() as AddressInfo).port;
    if (server.worker) server.worker.webhookPort = port;
    const url = server.worker ? "https://hooks.example/receive" : `http://localhost:${port}/moot`; // a name, so that the server looks it up
    const sanne = await server.setup(), page = await sanne.open("/settings/webhooks"), chat = await sanne.open("/");
    sanne.expectErrors(/400/);
    await newWebhook(page, "Outgoing");
    const field = page.getByRole("textbox", { name: "Address" });
    await expect(field).toHaveAccessibleDescription("It gets everything that happens in public channels.");
    await expect(field).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(field).toHaveAccessibleDescription("Enter an address.");
    await field.fill("status.example");
    await page.keyboard.press("Enter");
    await expect(field).toHaveAccessibleDescription("Enter an address that starts with https:// or http://.");
    if (server.worker) {
      // Even the server admin cannot send to a local destination on the Worker.
      await field.fill("https://localhost/receive");
      await page.keyboard.press("Enter");
      await expect(field).toHaveAccessibleDescription("Use a public HTTPS address without a username or password.");
    }
    await field.fill(url);
    await page.keyboard.press("Enter");
    await expect(shown(page, "Signing secret")).toHaveText(/^whsec_[\w+/]{43}=$/);
    await expect(dialog(page, "outgoing")).toContainText("this secret, the body as it came, and three headers:webhook-id webhook-timestamp webhook-signature");
    await expect(page.getByRole("link", { name: "What Standard Webhooks is" })).toHaveAttribute("href", "https://www.standardwebhooks.com");
    const secret = (await shown(page, "Signing secret").textContent())!;
    await button(page, "Done").click();
    await expect(rows(page, "Outgoing")).toHaveText([new RegExp(`^${new URL(url).hostname.replaceAll(".", "\\.")}Made by you, \\d+\\s\\w+, .*Delete$`)]); // and not the whole address: that is often a secret

    await send(chat, "The build is done.");
    await expect.poll(texts).toContain("The build is done.");
    const { headers, body } = got.at(-1)!, event = JSON.parse(body) as { seq: number; missed: boolean; workspace: object; channel: object; user: object };
    const key = Buffer.from(secret.slice("whsec_".length), "base64"), signed = `${headers["webhook-id"]}.${headers["webhook-timestamp"]}.${body}`;
    expect(headers["webhook-signature"]).toBe(`v1,${createHmac("sha256", key).update(signed).digest("base64")}`);
    expect(headers["webhook-id"]).toBe(`1-${event.seq}`);
    expect(event).toMatchObject({ type: "message.created", missed: false, workspace: { address: "test", url: `${server.url}/test` }, channel: { name: "general" }, user: { kind: "human" } });

    down = true;
    await send(chat, "Is anybody there?");
    await expect.poll(() => refused).toBeGreaterThan(0);
    const before = Date.now();
    await send(chat, "Chat goes on.");
    await expect(message(chat, "Chat goes on.")).toBeVisible();
    await sanne.api("message.send", { channel: "general", text: "And on." });
    await expect(message(chat, "And on.")).toBeVisible();
    expect(Date.now() - before, "nobody waits for the receiver").toBeLessThan(3000); // it is tried again after 5 seconds
    await page.reload();
    await expect(rows(page, "Outgoing")).toContainText("3 waiting");
    await expect(rows(page, "Outgoing")).toContainText(/Last failed .*The receiver refused the event\./);
    down = false;
    await expect.poll(texts, { timeout: 15_000 }).toEqual(["The build is done.", "Is anybody there?", "Chat goes on.", "And on."]);
    await page.reload();
    await expect(rows(page, "Outgoing")).toContainText("4 in the last hour");
    await expect(rows(page, "Outgoing")).not.toContainText("waiting");
  } finally {
    receiver.closeAllConnections();
    receiver.close();
  }
});

test("two outgoing webhooks to one host are told apart, also when one is deleted", async ({ server }) => {
  const sanne = await server.setup();
  const url = server.worker ? "https://hooks.example/receive" : "http://127.0.0.1:9/a";
  const host = new URL(url).hostname, pattern = host.replaceAll(".", "\\.");
  const make = (name?: string) => sanne.api("webhook.create", { kind: "outgoing", url, name });
  await make("Build board");
  await make("Status page");
  await make();
  const page = await sanne.open("/settings/webhooks"), when = /\d+\s\w+, \d+:\d\d/.source;
  await expect(rows(page, "Outgoing")).toHaveText([
    new RegExp(`^Build board${pattern} · Made by you, ${when}`), new RegExp(`^Status page${pattern} · Made by you, ${when}`), new RegExp(`^${pattern}Made by you, ${when}`),
  ]);
  await rows(page, "Outgoing").getByRole("button", { name: `Delete Status page, ${host} · Made by you` }).click();
  const asks = page.getByRole("alertdialog", { name: "Delete “Status page”?" });
  await expect(asks).toHaveAccessibleDescription(new RegExp(`^Made by you, ${when}.*\\. Events are no longer sent to ${pattern}\\.$`));
  await asks.getByRole("button", { name: "Delete" }).click();
  await expect(rows(page, "Outgoing")).toHaveText([/^Build board/, new RegExp(`^${pattern}`)]);
});

test("a long host stands there to its end, with who made it", async ({ server }) => {
  const sanne = await server.setup(), url = `https://hooks.slack.com.${"services.".repeat(10)}x.evil-collector.example/a`;
  await sanne.api("webhook.create", { kind: "outgoing", url, name: "Slack" });
  for (const size of ["desktop", "phone"] as const) {
    const page = await sanne.open("/settings/webhooks", { size }), line = rows(page, "Outgoing").getByText(/evil-collector\.example · Made by you, /);
    await expect(line).toBeVisible();
    expect(await line.evaluate((one) => one.scrollWidth <= one.clientWidth), size).toBe(true);
  }
});

test.describe("the webhooks of the demo", () => {
  test.use({ serve: { kind: "team" } });
  const HOST = "status.stroopwafel.example";

  test("an admin who does not run the server cannot send into its network", async ({ browser, server }) => {
    const publicOnly = "Use a public HTTPS address without a username or password.";
    const daan = new Person(browser, server, DAAN), page = await daan.open("/settings/webhooks"), field = page.getByRole("textbox", { name: "Address" });
    daan.expectErrors(/400/);
    await newWebhook(page, "Outgoing");
    await field.fill("http://127.0.0.1:9/a");
    await page.keyboard.press("Enter");
    await expect(field).toHaveAccessibleDescription(server.worker ? publicOnly : "Only an admin of this workspace who is a server admin too can send to an address in the server’s own network.");
    await field.fill("http://169.254.169.254/a");
    await page.keyboard.press("Enter");
    await expect(field).toHaveAccessibleDescription(server.worker ? publicOnly : "moot can’t send to an address that starts with 169.254 or fe80. Use another one.");
    await button(page, "Cancel").click();
    await expect(rows(page, "Outgoing")).toHaveCount(1);
    await daan.close();
  });

  test("on a phone Delete is behind ⋯, and only an admin gets there", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), priya = new Person(browser, server, PRIYA);
    const page = await sanne.open("/settings", { size: "phone" }), hers = await priya.open("/settings/webhooks");
    await expect(hers.getByRole("heading", { name: "This page doesn’t exist" })).toBeVisible();
    await page.getByRole("link", { name: "Webhooks" }).tap();
    await expect(rows(page, "Incoming")).toHaveText([/Deploys#deploys/]);
    sanne.expectErrors(/500/);
    await page.route("**/api/v1/webhook.delete", (route) => route.fulfill({ status: 500 }), { times: 1 });
    await rows(page, "Outgoing").getByRole("button", { name: `More about ${HOST}, Made by Daan Visser` }).tap();
    await page.getByRole("menuitem", { name: "Delete" }).tap();
    const asks = page.getByRole("alertdialog", { name: `Delete “${HOST}”?` });
    await expect(asks).toHaveAccessibleDescription(new RegExp(`^Made by Daan Visser, .+\\. Events are no longer sent to ${HOST}\\.$`));
    await asks.getByRole("button", { name: "Delete" }).tap();
    await expect(page.getByRole("alert")).toHaveText("That didn’t work. Try again.");
    await asks.getByRole("button", { name: "Delete" }).tap();
    await expect(page.getByRole("list", { name: "Outgoing" })).toHaveCount(0);
    await expect(rows(page, "Incoming")).toHaveCount(1);
    for (const person of [sanne, priya]) {
      expect(person.watch.take()).toEqual([]);
      await person.close();
    }
  });

  test("webhooks that do not come, one whose maker is no admin, and a private channel", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), page = await sanne.open("about:blank");
    sanne.expectErrors(/500/);
    await page.route("**/api/v1/webhook.list", (route) => route.fulfill({ status: 500 }));
    await page.goto("/settings/webhooks");
    await expect(page.getByRole("heading", { name: "Can’t load the webhooks" })).toBeVisible();
    await page.unroute("**/api/v1/webhook.list");
    await page.route("**/api/v1/webhook.list", async (route) => {
      const response = await route.fetch(), list = (await response.json()) as Output<"webhook.list">;
      const priya = (await sanne.api("user.list", {})).items.find(({ handle }) => handle === "priya")!;
      await route.fulfill({ response, json: { ...list, items: list.items.flatMap((one) => [{ ...one, created_by: priya.id }, ...(one.kind === "incoming" ? [{ ...one, id: 99, channel_id: 99_999 }] : [])]) } });
    });
    await button(page, "Try again").click();
    await expect(rows(page, "Outgoing")).toContainText("Stopped, because Priya Nair is no longer an admin. Make a new one.");
    await expect(rows(page, "Incoming")).toHaveText([/#deploys · Stopped, because Priya Nair is no longer an admin\. Make a new one\./, /In a private channel/]);
    await expect(page.getByRole("main")).toBeFocused();
    await sanne.close();
  });
});

test("E7-15 what a token may do", async ({ server }) => {
  const sanne = await server.setup(), daan = await server.join("daan", "Daan Visser");
  await sanne.api("user.set_role", { user: "daan", role: "admin" });
  const page = await daan.open("/settings/tokens"), hers = await sanne.open("/c/general");
  const make = async (name: string, may: string, days?: string) => {
    await button(page, "New token").click();
    await field(page, "Name").fill(name);
    await page.getByRole("radio", { name: may, exact: true }).click();
    if (days) await field(page, "Manage for how many days").fill(days);
    await button(page, "Create").click();
    const token = (await secret(page).textContent())!;
    await button(page, "Done").click();
    return program(server.url, token);
  };
  const manages = await make("clean-up", "Manage", "1"), writes = await make("deploys", "Write");
  const until = new Date(Date.now() + 86_400_000).toLocaleDateString("en-GB", { day: "numeric", month: "long", timeZone: "UTC" }).replace(" ", "\\s");
  await expect(page.getByRole("list", { name: "Access tokens" }).getByRole("listitem")).toHaveText([new RegExp(`^clean-upManage until ${until}.* · Not used yet`), /^deploysWrite · Not used yet/]);

  await send(hers, "Wrong channel, sorry.");
  await expect(message(hers, "Wrong channel, sorry.")).toBeVisible();
  const list = async () => (await sanne.api("message.list", { channel: "general" })).items;
  await expect.poll(async () => (await list()).length).toBeGreaterThan(0); // it shows before the server has it
  const message_id = (await list()).at(-1)!.id;
  const says = async (answer: Response) => ((await answer.json()) as { error: { message: string; field: string | null; open_url: string | null; about: { workspace: string; lines: string[] } | null } }).error;
  // The one that writes cannot, and hears where another one is made: on the page where he is.
  const no = await writes("message.delete", { message_id, sure: true });
  expect(no.status).toBe(403);
  expect(await says(no)).toMatchObject({ message: `This token may not do that. Make one that can: ${page.url()}`, open_url: page.url() });
  // The other one asks first, with the names.
  const asked = await manages("message.delete", { message_id });
  expect(asked.status).toBe(400);
  const { field: of, about } = await says(asked);
  expect([of, about!.workspace]).toEqual(["sure", "Test"]);
  expect(about!.lines[0]).toMatch(/^@sanne in #general, .*: “Wrong channel, sorry\.”$/);
  await expect(message(hers, "Wrong channel, sorry.")).toBeVisible();
  expect((await manages("message.delete", { message_id, sure: true })).status).toBe(200);
  await expect(message(hers, "Wrong channel, sorry.")).toHaveCount(0);
});

test("E7-18 a token of the server", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await ben.open("/settings/tokens"), hers = await sanne.open("/settings/people");
  await expect(hers.getByRole("main")).toContainText("@ben");
  await page.getByRole("link", { name: "access token of the server" }).click();
  await expect(page).toHaveURL(`${server.url}/account/tokens`);
  await expect(page).toHaveTitle("Access tokens of the server · moot");
  // Whoever runs nothing has only what is theirs.
  const nav = page.getByRole("navigation", { name: "Server settings" });
  await expect(nav.getByRole("link")).toHaveText([/^Access tokens/]);
  await expect(nav.getByRole("button")).toHaveText([/^Back to Test/]);

  await button(page, "New token").click();
  const dialog = page.getByRole("dialog", { name: "New access token" });
  await expect(dialog).toHaveAccessibleDescription("It opens no workspace.");
  await field(page, "Name").fill("laptop");
  await button(page, "Create").click();
  await expect(secret(page)).toHaveText(/^moot_server_.{43}$/);
  await expect(dialog).toContainText(`run this and paste the token: moot login ${server.url}For an agent`);
  await expect(dialog.getByText(`${server.url}/mcp`, { exact: true })).toBeVisible();
  const token = (await secret(page).textContent())!;
  await button(page, "Done").click();

  const login = await server.cli(["login"], `${token}\n`, server.url);
  expect(login.stderr).toContain(`Signed in to the server ${server.cliUrl} as @ben.`);
  const renamed = await server.cli(["account", "update", "--handle", "benny"]);
  expect(renamed.code, renamed.stderr).toBe(0);
  await expect(hers.getByRole("main")).toContainText("@benny"); // live
  expect(await server.cli(["workspace", "list"])).toEqual({ code: 3, stdout: "", stderr: "Only a server admin can do this.\n" });

  await page.reload();
  const rows = page.getByRole("list", { name: "Access tokens" }).getByRole("listitem");
  await expect(rows).toHaveText([/^laptopWrite · Last used today/]);
  expect(await page.content(), "it was shown only once").not.toContain(token);
  await button(page, "Revoke laptop, Write · Last used today").click();
  await page.getByRole("alertdialog", { name: "Revoke “laptop”?" }).getByRole("button", { name: "Revoke" }).click();
  await expect(page.getByRole("heading", { name: "No tokens yet" })).toBeVisible();
  const ended = `Your token does not work any more. Sign in again: moot login ${server.cliUrl}\n`;
  expect(await server.cli(["account", "show"])).toEqual({ code: 3, stdout: "", stderr: ended });
});
