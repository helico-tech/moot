import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

// The way in: docs/design/testing.md, section 4.4. E0-08 and E0-10 are in shell.spec.ts.

const heading = (page: Page, name: string) => page.getByRole("heading", { name, level: 1 });
const field = (page: Page, name: string) => page.getByRole("textbox", { name, exact: true });
const start = (page: Page) => page.getByRole("button", { name: "Start moot" });

test("E0-01 first start @webkit", async ({ page, server, expectErrors }) => {
  const link = await server.setupLink;
  await page.goto(link);
  await expect(heading(page, "Set up moot")).toBeVisible();
  await expect(page).toHaveURL(`${server.url}/setup`); // without the token
  await expect(field(page, "Workspace name")).toBeFocused();
  await field(page, "Workspace name").fill("Harbour Bikes");
  await field(page, "Your name").fill("Lucía Fernández");
  await expect(field(page, "Handle")).toHaveValue("lucia-fernandez");
  await field(page, "Handle").fill("lucia");
  await field(page, "Your name").fill("Lucía"); // a handle that was typed stays
  await expect(field(page, "Handle")).toHaveValue("lucia");
  await expect(field(page, "Handle")).toHaveAccessibleDescription("People use it to mention you: @lucia");
  await field(page, "Password").fill("ten or more");
  await start(page).click();

  const main = page.getByRole("main", { name: "#general" }), channel = page.getByRole("navigation").getByRole("link", { name: "general" });
  for (const reload of [false, true]) {
    if (reload) await page.reload();
    await expect(page.getByRole("button", { name: "Harbour Bikes" })).toBeVisible();
    await expect(channel).toHaveAttribute("aria-current", "page");
    await expect(main.getByText("This is the start of #general.")).toBeVisible();
    await expect(page).toHaveTitle("#general · Harbour Bikes");
    if (!reload) await expect(main).toBeFocused(); // what was pressed is gone
  }

  await page.goto(link);
  await expect(heading(page, "moot is already set up")).toBeVisible();
  await expect(page.getByRole("textbox")).toHaveCount(0);
  await page.getByRole("button", { name: "Sign in" }).click(); // somebody who is signed in is in
  await expect(main).toBeVisible();

  await page.context().clearCookies();
  expectErrors(/401/);
  await page.goto(link);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(heading(page, "Sign in to Harbour Bikes")).toBeVisible();
  await expect(page).toHaveURL("/login");
});

test("E0-02 setup needs the link", async ({ page, server, expectErrors }) => {
  await page.goto("/setup");
  await expect(heading(page, "Open the setup link")).toBeVisible();
  await expect(page.getByRole("main")).toContainText("Run moot setup-link on the server for a new one.");
  await expect(page.getByRole("textbox")).toHaveCount(0);

  expectErrors(/404/);
  await page.goto("/setup#wrong");
  await field(page, "Workspace name").fill("Harbour Bikes");
  await field(page, "Your name").fill("Mia");
  await field(page, "Password").fill("ten or more");
  await start(page).click();
  await expect(heading(page, "This setup link doesn’t work")).toBeVisible();
  await expect(page.getByRole("main")).toContainText("Run moot setup-link on the server for a new one.");
  await expect(page.getByRole("textbox")).toHaveCount(0);

  // The right one, in the same tab: the browser does not load the page again for it.
  await page.evaluate((link) => { location.href = link; }, await server.setupLink);
  await expect(field(page, "Workspace name")).toBeFocused();
});

test("setup says what is wrong at the field, and keeps the rest", async ({ page, server, expectErrors }) => {
  await page.goto(await server.setupLink);
  await start(page).click();
  const wrong = page.getByRole("main").locator("[data-slot=field][data-invalid]");
  await expect(wrong).toHaveText([/Enter a name\.$/, /Enter a name\.$/, /Enter a handle\.$/, /Use at least 10 characters\.$/]);
  await expect(field(page, "Workspace name")).toBeFocused();

  await field(page, "Workspace name").fill("Harbour Bikes");
  await field(page, "Your name").fill("Mia");
  await field(page, "Handle").fill("all");
  await field(page, "Password").fill("ten or more");
  await expect(wrong).toHaveCount(0); // each at the first letter
  expectErrors(/400/);
  await page.keyboard.press("Enter");
  await expect(field(page, "Handle")).toHaveAccessibleDescription("That handle is taken.");
  await expect(field(page, "Handle")).toBeFocused();
  await expect(field(page, "Password")).toHaveValue("ten or more");
});

test("a double click sets up once, and a late answer says nothing about what was typed since", async ({ page, server, expectErrors }) => {
  let sent = 0, answer = () => {};
  const held = new Promise<void>((then) => { answer = then; });
  await page.route("**/api/v1/setup.complete", async (route) => { sent++; await held; await route.continue(); });
  await page.goto(await server.setupLink);
  await field(page, "Workspace name").fill("Harbour Bikes");
  await field(page, "Your name").fill("Mia");
  await field(page, "Handle").fill("all");
  await field(page, "Password").fill("ten or more");
  await start(page).dblclick();
  await page.keyboard.press("Enter");
  await field(page, "Handle").fill("mia");
  expectErrors(/400/);
  answer();
  await expect(page.getByRole("button", { name: "Start moot" })).not.toHaveAttribute("aria-busy");
  await expect(page.locator("[data-invalid]")).toHaveCount(0);
  expect(sent).toBe(1);
  await start(page).click();
  await expect(page.getByRole("main", { name: "#general" })).toBeVisible();
  expect(sent).toBe(2);
});

test("what the server says at the start does not come: say so, and try again", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/kit/lists");
  mia.expectErrors(/503/);
  await page.route("**/api/v1/client.boot", (route) => route.fulfill({ status: 503 }));
  await page.goto("/");
  await expect(heading(page, "Can’t load your messages")).toBeVisible();
  await page.unroute("**/api/v1/client.boot");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("main", { name: "#general" })).toBeVisible();
});

test("an event changes the page without a reload", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/kit/lists");
  const opens = page.waitForEvent("websocket");
  await page.goto("/");
  const { payload } = await (await opens).waitForEvent("framereceived");
  expect(JSON.parse(String(payload)).type, "the server's own stream").toBe("ping");
  const me = await mia.api("client.boot", {});
  expect(me.channels.map(({ name }) => name)).toEqual(["general"]);
  // Nothing in this version changes a workspace that is set up, so the stream is ours here. M1-03 has the real thing.
  const sent: ((event: object) => void)[] = [];
  await page.routeWebSocket(/\/api\/v1\/events/, (socket) => { sent.push((event) => socket.send(JSON.stringify(event))); });
  await page.reload();
  await expect.poll(() => sent.length).toBe(1);
  sent[0]!({ seq: me.seq + 1, at: 1, type: "workspace.updated", data: { workspace: { ...me.workspace, name: "Harbour Bikes" } } });
  await expect(page.getByRole("button", { name: "Harbour Bikes" })).toBeVisible();
  await expect(page).toHaveTitle("#general · Harbour Bikes");
});
