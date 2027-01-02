import type { Locator, Page } from "@playwright/test";
import { expect, passkeys, test } from "./fixtures";
import { SANNE, Person, PRIYA } from "./person";

// Access tokens (ui.md, 5.13). What a program does with one: crates/moot/tests/cli.rs.

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const field = (page: Page) => page.getByRole("textbox", { name: "Name" });
const dialog = (page: Page) => page.getByRole("dialog", { name: "New access token" });
const secret = (page: Page) => dialog(page).getByRole("group", { name: "Access token" }).locator("code");
const tokens = (page: Page) => page.getByRole("list", { name: "Access tokens" }).getByRole("listitem");
/** What the server says to a program that has this token. */
const withToken = (url: string, token: string) =>
  fetch(`${url}/test/api/v1/client.boot`, { method: "POST", headers: { "content-type": "application/json", authorization: `Bearer ${token}` }, body: "{}" });

test("a new token is shown once, works, and stops when it is revoked", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/settings");
  await page.getByRole("link", { name: "Access tokens" }).click();
  await expect(page).toHaveTitle("Access tokens · Test");
  await expect(page.getByRole("heading", { name: "No tokens yet" })).toBeVisible();

  await button(page, "New token").click();
  await expect(field(page)).toBeFocused();
  await expect(dialog(page)).toHaveAccessibleDescription("For Test only.");
  await button(page, "Create").click();
  await expect(field(page)).toHaveAccessibleDescription(/Enter a name\./);
  await field(page).fill("laptop");
  await page.keyboard.press("Enter");
  await expect(secret(page)).toHaveText(/^moot_.{43}$/);
  await expect(button(page, "Copy")).toBeFocused();
  await expect(dialog(page)).toContainText("Copy it now. You won’t see it again.");
  await expect(dialog(page)).toContainText(`run this and paste the token: moot login ${server.url}/test`);
  await expect(dialog(page)).toContainText(`${server.url}/test/mcp`);
  const token = (await secret(page).textContent())!;
  // A press beside it does not cost what nobody has copied yet.
  await page.mouse.click(5, 5);
  await expect(secret(page)).toHaveText(token);
  await button(page, "Done").click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(button(page, "New token")).toBeFocused();
  await expect(tokens(page)).toHaveText([/^laptopWrite · Not used yet/]);
  expect((await withToken(server.url, token)).status).toBe(200);
  await page.reload();
  await expect(tokens(page)).toHaveText([/^laptopWrite · 1 call in the last hour/]);
  expect(await page.content(), "it was shown only once").not.toContain(token);

  // The next one starts anew. What it may do: Write is chosen, and only one that may manage has days.
  const level = (name: string) => page.getByRole("radio", { name, exact: true }), days = page.getByRole("textbox", { name: "Manage for how many days" });
  await button(page, "New token").click();
  await expect(field(page)).toHaveValue("");
  await expect(page.getByRole("radiogroup", { name: "What it may do" })).toBeVisible();
  await expect(level("Write")).toBeChecked();
  await expect(level("Write")).toHaveAccessibleDescription("Also write messages, and change what is yours");
  await expect(days).toHaveCount(0);
  await level("Manage").click();
  await expect(days).toHaveValue("7");
  await field(page).fill("clean-up");
  for (const wrong of ["", "0", "91", "x"]) {
    await days.fill(wrong);
    await button(page, "Create").click();
    await expect(days).toHaveAccessibleDescription(/Enter a number from 1 to 90\./);
    await expect(days).toBeFocused();
  }
  await expect(dialog(page)).toContainText("days. After that it can still write.");
  await days.fill("1");
  await expect(dialog(page)).toContainText("day. After that it can still write.");
  await button(page, "Cancel").click();
  // Enter sends it from a radio too.
  await button(page, "New token").click();
  await expect(level("Write")).toBeChecked();
  await field(page).fill("reader");
  await level("Read").click();
  await page.keyboard.press("Enter");
  await expect(secret(page)).toHaveText(/^moot_/);
  await button(page, "Done").click();
  await expect(tokens(page)).toHaveText([/^laptop/, /^readerRead · Not used yet/]);
  await button(page, "Revoke reader, Read · Not used yet").click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Revoke" }).click();
  await expect(tokens(page)).toHaveCount(1);

  const asks = page.getByRole("alertdialog", { name: "Revoke “laptop”?" }), revoke = page.getByRole("button", { name: /^Revoke laptop, Write · \d+ calls? in the last hour$/ });
  await revoke.click();
  await expect(asks).toHaveAccessibleDescription("Anything using it stops working at once.");
  await asks.getByRole("button", { name: "Cancel" }).click();
  await expect(revoke).toBeFocused();
  await revoke.click();
  await asks.getByRole("button", { name: "Revoke" }).click();
  await expect(page.getByRole("heading", { name: "No tokens yet" })).toBeVisible();
  await expect(button(page, "New token")).toBeFocused();
  expect((await withToken(server.url, token)).status).toBe(401);
});

test("on a small phone the days of Manage come into view, and what is wrong with them", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/settings/tokens", { size: "phone" });
  await page.setViewportSize({ width: 360, height: 640 });
  await button(page, "New token").click();
  const manage = page.getByRole("radio", { name: "Manage", exact: true }), line = dialog(page).getByText("After that it can still write.");
  const inView = (what: Locator) => expect.poll(() => what.evaluate((line) => {
    const { left, right, top, bottom } = line.getBoundingClientRect(), middle = (left + right) / 2;
    return [top + 2, bottom - 2].every((y) => line.contains(document.elementFromPoint(middle, y)));
  })).toBe(true);
  await manage.click();
  await expect(manage).toBeFocused();
  await inView(line);

  await field(page).fill("laptop");
  const days = page.getByRole("textbox", { name: "Manage for how many days" });
  await days.fill("0");
  await button(page, "Create").click();
  await expect(days).toBeFocused();
  await inView(dialog(page).getByText("Enter a number from 1 to 90."));
});

test("the page of the server is for everybody, also on a phone @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const his = await ben.open(`${server.url}/account/tokens`, { size: "phone" });
  await expect(his.getByRole("main", { name: "Access tokens of the server" })).toContainText("It opens no workspace.");
  await button(his, "New token").tap();
  await expect(his.getByRole("radio", { name: "Read", exact: true })).toHaveAccessibleDescription("Look at your account, your passkeys and where you are signed in");
  await expect(his.getByRole("radio", { name: "Write", exact: true })).toHaveAccessibleDescription("Also change your handle, and name your passkeys");
  const manage = { name: "Manage", exact: true };
  await expect(his.getByRole("radio", manage)).toHaveAccessibleDescription("Do everything that you may do. For the big things it still asks you");
  await button(his, "Cancel").tap();
  await button(his, "Back to Test").tap();
  await expect(his).toHaveURL(`${server.url}/test`);

  // A server admin comes there from the workspaces, and back to them.
  const hers = await sanne.open(`${server.url}/server/workspaces`, { size: "phone" });
  await hers.getByRole("link", { name: /^Access tokens/ }).tap();
  await expect(hers.getByRole("main", { name: "Access tokens of the server" })).toBeFocused();
  await button(hers, "New token").tap();
  await expect(hers.getByRole("radio", manage)).toHaveAccessibleDescription("Do everything that you may do, also with workspaces and people. For the big things it still asks you");
  await button(hers, "Cancel").tap();
  await button(hers, "Back to workspaces").tap();
  await expect(hers.getByRole("main", { name: "Workspaces" })).toBeVisible();
});

test("the page of the server when nobody is signed in, and when the list does not come", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup();
  expectErrors(/401/, /503/);
  await passkeys(page, sanne);
  await page.route("**/api/v1/account.list_tokens", (route) => route.fulfill({ status: 503 }));
  await page.goto(`${server.url}/account/tokens`);
  await expect(page).toHaveURL(`${server.url}/login`);
  await button(page, "Sign in with a passkey").click();
  await expect(page.getByRole("heading", { name: "Can’t load the access tokens" })).toBeVisible();
  await page.unroute("**/api/v1/account.list_tokens");
  await button(page, "Try again").click();
  await expect(page.getByRole("heading", { name: "No tokens yet" })).toBeVisible();
});

test.describe("a session that is not fresh @clock", () => {
  const NOW = 1_773_325_800_000, LATER = NOW + 11 * 60_000;
  test.use({ serve: { env: { MOOT_TEST_NOW: String(NOW) } } });

  test("asks for the passkey, and then the token is there", async ({ server }) => {
    const sanne = await server.setup(), page = await sanne.open("about:blank");
    await passkeys(page, sanne);
    await server.stop();
    await server.start({ MOOT_TEST_NOW: String(LATER) });
    await page.clock.setFixedTime(LATER);
    await page.goto("/settings/tokens");
    sanne.expectErrors(/403/);
    const again = page.getByRole("alertdialog", { name: "Use your passkey again" });
    const create = async () => {
      await button(page, "New token").click();
      await field(page).fill("laptop");
      await button(page, "Create").click();
      await expect(again).toBeVisible();
      await expect(dialog(page)).toHaveCount(0);
    };
    await create();
    await button(page, "Cancel").click();
    await expect(again).toHaveCount(0);
    await expect(button(page, "New token")).toBeFocused();
    await expect(tokens(page)).toHaveCount(0);

    await create();
    await button(page, "Use passkey").click();
    await expect(secret(page)).toHaveText(/^moot_/);
    await expect(again).toHaveCount(0);
    await expect(button(page, "Copy")).toBeFocused();
    await button(page, "Done").click();
    await expect(tokens(page)).toHaveText([/^laptop/]);
    await expect(button(page, "New token")).toBeFocused();
  });
});

test.describe("in the demo", () => {
  test.use({ serve: { kind: "team" } });

  test("everybody has their own, and on a phone Revoke is behind ⋯", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), priya = new Person(browser, server, PRIYA);
    const page = await sanne.open("/settings", { size: "phone" }), hers = await priya.open("/settings/tokens");
    await expect(hers.getByRole("heading", { name: "No tokens yet" })).toBeVisible();
    await page.getByRole("link", { name: "Access tokens" }).tap();
    await expect(tokens(page)).toHaveText([/^laptopWrite · Last used (today|yesterday)/, /^daily reportRead · Not used yet/, /^clean-upManage until \d+\s.* · Last used (today|yesterday)/]);
    sanne.expectErrors(/500/);
    await page.route("**/api/v1/token.revoke", (route) => route.fulfill({ status: 500 }), { times: 1 });
    await tokens(page).getByRole("button", { name: "More about daily report, Read · Not used yet" }).tap();
    await page.getByRole("menuitem", { name: "Revoke" }).tap();
    const revoke = page.getByRole("alertdialog", { name: "Revoke “daily report”?" }).getByRole("button", { name: "Revoke" });
    await revoke.tap();
    await expect(page.getByRole("alert")).toHaveText("That didn’t work. Try again.");
    await revoke.tap();
    await expect(tokens(page)).toHaveText([/^laptop/, /^clean-up/]);
    for (const person of [sanne, priya]) {
      expect(person.watch.take()).toEqual([]);
      await person.close();
    }
  });

  test("tokens that do not come: say so, and try again", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), page = await sanne.open("about:blank");
    sanne.expectErrors(/500/);
    await page.route("**/api/v1/token.list", (route) => route.fulfill({ status: 500 }));
    await page.goto("/settings/tokens");
    await expect(page.getByRole("heading", { name: "Can’t load the access tokens" })).toBeVisible();
    await page.unroute("**/api/v1/token.list");
    await button(page, "Try again").click();
    await expect(tokens(page)).toHaveCount(3);
    await expect(page.getByRole("main")).toBeFocused();
    await sanne.close();
  });
});
