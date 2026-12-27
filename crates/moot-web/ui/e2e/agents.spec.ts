import type { Page } from "@playwright/test";
import { box, message, send } from "./chat";
import { expect, passkeys, test, type TestServer } from "./fixtures";
import { MIA, Person, PRIYA } from "./person";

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
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const hers = await mia.open("/"), his = await ben.open("/");
  const token = await signIn(his, server);
  await his.reload();
  await expect(his.getByRole("list", { name: "Access tokens" }).getByRole("listitem")).toHaveText([/^laptopLast used today/]);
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
  const mia = await server.setup(), page = await mia.open("/");
  await signIn(page, server);
  const watch = server.follow(["watch"]);
  await expect.poll(() => watch.err).toHaveLength(1);
  await page.getByRole("button", { name: /^Revoke laptop/ }).click();
  await page.getByRole("alertdialog", { name: "Revoke “laptop”?" }).getByRole("button", { name: "Revoke" }).click();
  expect(await watch.ended).toBe(3);
  expect(watch.err[1]).toBe(`Your token does not work any more. Sign in again: moot login ${server.url}/test`);
});

// Bots, and the tokens that they sign in with (ui.md, 5.13).

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const field = (page: Page, name: string) => page.getByRole("dialog").getByRole("textbox", { name });
const secret = (page: Page) => page.getByRole("group", { name: "Access token" }).locator("code");
const card = (page: Page, name: string) => page.getByRole("list", { name: "Bots" }).locator("[data-slot=card]").filter({ has: page.getByRole("heading", { name, exact: true }) });
const tokens = (page: Page, name: string) => page.getByRole("list", { name: `Access tokens of ${name}` }).getByRole("listitem");
/** What a program does that has this token. */
const program = (url: string, token: string) => (op: string, input: object) =>
  fetch(`${url}/test/api/v1/${op}`, { method: "POST", headers: { "content-type": "application/json", authorization: `Bearer ${token}` }, body: JSON.stringify(input) });

test("E4-02 bot @webkit", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await mia.open("/settings"), his = await ben.open("/c/general");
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
  await expect(tokens(page, "Stock bot")).toHaveText([/^First tokenNot used yet/]);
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
  await expect(tokens(page, "Stock bot")).toHaveText([/^First tokenLast used today/]);
  await button(page, "New token for Stock bot").click();
  const dialog = page.getByRole("dialog", { name: "New token for Stock bot" });
  await expect(field(page, "Name")).toHaveValue("");
  await expect(field(page, "Handle")).toHaveCount(0);
  await field(page, "Name").fill("night count");
  await button(page, "Create").click();
  const second = (await secret(page).textContent())!;
  await button(page, "Done").click();
  await expect(dialog).toHaveCount(0);
  await expect(button(page, "New token for Stock bot")).toBeFocused();
  await expect(tokens(page, "Stock bot")).toHaveCount(2);
  await button(page, "Revoke First token of Stock bot, Last used today").click();
  await page.getByRole("alertdialog", { name: "Revoke “First token”?" }).getByRole("button", { name: "Revoke" }).click();
  await expect(tokens(page, "Stock bot")).toHaveText([/^night count/]);
  await expect(button(page, "New token for Stock bot")).toBeFocused();
  expect((await bot("client.boot", {})).status).toBe(401);
  expect((await program(server.url, second)("client.boot", {})).status).toBe(200);
});

test("a bot needs a name, and a handle that nobody has", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/settings/bots");
  await server.join("ben", "Ben Okafor");
  await button(page, "New bot").click();
  await button(page, "Create").click();
  await expect(field(page, "Name")).toHaveAccessibleDescription(/Enter a name\./);
  await expect(field(page, "Handle")).toHaveAccessibleDescription(/Enter a handle\./);
  mia.expectErrors(/409/, /500/);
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
  await expect(card(page, "Ben")).toContainText("No tokens yet");
});

test.describe("a session that is not fresh @clock", () => {
  const NOW = 1_773_325_800_000, LATER = NOW + 11 * 60_000;
  test.use({ serve: { env: { MOOT_TEST_NOW: String(NOW) } } });

  test("asks for the passkey once, and makes one bot", async ({ server }) => {
    const mia = await server.setup(), page = await mia.open("about:blank");
    await passkeys(page, mia);
    await server.stop();
    await server.start({ MOOT_TEST_NOW: String(LATER) });
    await page.clock.setFixedTime(LATER);
    await page.goto("/settings/bots");
    mia.expectErrors(/403/);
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
    const mia = new Person(browser, server, MIA), page = await mia.open("/settings", { size: "phone" });
    mia.expectErrors(/500/);
    await page.route("**/api/v1/token.list", (route) => route.fulfill({ status: 500 }));
    await page.getByRole("link", { name: "Bots" }).tap();
    await expect(page.getByRole("heading", { name: "Can’t load the bots" })).toBeVisible();
    await page.unroute("**/api/v1/token.list");
    await button(page, "Try again").tap();
    await expect(card(page, "Workshop bot")).toContainText("No tokens yet");
    await mia.api("token.create", { name: "deploys", user: "workshop-bot" });
    await page.reload();
    await button(page, "More about deploys of Workshop bot, Not used yet").tap();
    await page.getByRole("menuitem", { name: "Revoke" }).tap();
    await page.getByRole("alertdialog", { name: "Revoke “deploys”?" }).getByRole("button", { name: "Revoke" }).tap();
    await expect(card(page, "Workshop bot")).toContainText("No tokens yet");
    expect(mia.watch.take()).toEqual([]);
    await mia.close();
  });

  test("a bot is marked where people are picked, and in its direct message", async ({ browser, server }) => {
    const priya = new Person(browser, server, PRIYA), page = await priya.open("/c/general");
    await box(page).pressSequentially("@workshop");
    await expect(page.getByRole("option", { name: /Workshop bot/ })).toContainText("Bot");
    await expect(page.getByRole("option").locator("[data-slot=tag]")).toHaveText(["Bot"]);
    const { id } = await priya.api("dm.open", { users: ["workshop-bot"] });
    await page.goto(`/c/${id}`);
    await expect(page.getByRole("main").locator("header [data-slot=tag]").first()).toHaveText("Bot");
    await priya.close();
  });
});
