import type { Page } from "@playwright/test";
import { box, tabBack } from "./chat";
import { expect, test } from "./fixtures";
import { OWNER, signIn, SIZES } from "./person";

// The way in: docs/design/testing.md, section 4.4. E0-08 and E0-10 are in shell.spec.ts.

const heading = (page: Page, name: string) => page.getByRole("heading", { name, level: 1 });
const field = (page: Page, name: string) => page.getByRole("textbox", { name, exact: true });
const start = (page: Page) => page.getByRole("button", { name: "Start moot" });
const enter = (page: Page) => page.getByRole("button", { name: "Sign in" });
const notice = (page: Page) => page.locator("[data-slot=form-notice]");
const general = (page: Page) => page.getByRole("main", { name: "#general" });
const kept = (page: Page) => page.evaluate(() => Object.keys(localStorage).sort());
const signOut = async (page: Page) => {
  await page.getByRole("button", { name: "Mia Larsen" }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
};
/** Fills in the form of the sign-in page, and sends it. */
const signInAs = async (page: Page, handle: string, password: string) => {
  await field(page, "Handle").fill(handle);
  await field(page, "Password").fill(password);
  await enter(page).click();
};

test("E0-01 first start @webkit", async ({ page, server, expectErrors }) => {
  const link = await server.setupLink;
  await page.goto(link);
  await expect(heading(page, "Set up moot")).toBeVisible();
  await expect(page).toHaveURL(`${server.url}/setup`); // without the token
  await expect(field(page, "Workspace name")).toBeFocused();
  await field(page, "Workspace name").fill("Harbour Bikes & Co");
  await expect(field(page, "Address")).toHaveValue("harbour-bikes-co");
  await field(page, "Address").fill("harbour-bikes");
  await field(page, "Workspace name").fill("Harbour Bikes"); // an address that was typed stays
  await field(page, "Your name").fill("Lucía Fernández");
  await expect(field(page, "Handle")).toHaveValue("lucia-fernandez");
  await field(page, "Handle").fill("lucia");
  await field(page, "Your name").fill("Lucía"); // a handle that was typed stays
  await expect(field(page, "Handle")).toHaveValue("lucia");
  await expect(field(page, "Handle")).toHaveAccessibleDescription("You sign in with it, and people use it to mention you: @lucia");
  await page.reload(); // as a phone does by itself, when one comes back from another app
  await expect(field(page, "Workspace name")).toHaveValue("Harbour Bikes");
  await expect(field(page, "Address")).toHaveValue("harbour-bikes");
  await expect(field(page, "Your name")).toHaveValue("Lucía");
  await expect(field(page, "Handle")).toHaveValue("lucia");
  await field(page, "Password").fill("ten or more");
  await start(page).click();

  const main = page.getByRole("main", { name: "#general" }), channel = page.getByRole("navigation").getByRole("link", { name: "general" });
  for (const reload of [false, true]) {
    if (reload) await page.reload();
    await expect(page.getByRole("button", { name: "Harbour Bikes" })).toBeVisible();
    await expect(channel).toHaveAttribute("aria-current", "page");
    await expect(main.getByText("This is the start of #general.")).toBeVisible();
    await expect(page).toHaveTitle("#general · Harbour Bikes");
    await expect(page).toHaveURL(`${server.url}/harbour-bikes/c/1`);
    await expect(box(page)).toBeFocused();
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
  await expect(heading(page, "Sign in to moot")).toBeVisible();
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

test("E0-03 sign in and out @webkit", async ({ page, context, server, browserName, expectErrors }) => {
  await server.setup();
  await signIn(context, server, OWNER);
  await page.goto("/settings");
  await page.getByRole("radio", { name: "Light" }).click();
  await page.getByRole("link", { name: "Back to chat" }).click();
  await expect(general(page)).toBeVisible();
  expect(await page.evaluate(() => document.cookie), "no script reads the cookie").toBe("");
  expect(await kept(page)).toEqual(["moot.1.last", "moot.theme", "moot.user", "moot.workspace"]);

  await signOut(page);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await expect(page).toHaveURL("/login");
  await expect(page).toHaveTitle("Sign in to moot");
  await expect(field(page, "Handle")).toBeFocused();
  await expect(notice(page)).toHaveCount(0); // they know that they did
  expect(await kept(page)).toEqual(["moot.theme"]);
  expect((await context.cookies()).map(({ name }) => name)).toEqual([]);

  expectErrors(/401/);
  await page.goBack();
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await expect(page).toHaveURL("/login");
  await expect(page.getByRole("navigation")).toHaveCount(0);

  await signInAs(page, " @Mia", OWNER.password);
  await page.waitForURL(server.at("/settings")); // where Back was going
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
  expect(await page.evaluate(() => document.cookie)).toBe("");

  // HTTPS is set up, and somebody opens moot on the plain address of the machine. Only Chromium knows the name of that.
  if (browserName === "webkit") return;
  await page.goto("about:blank");
  await server.restart({ MOOT_URL: "https://chat.example.com" });
  await page.goto(`${server.lanUrl}/login`);
  await signInAs(page, "mia", OWNER.password);
  await expect(general(page)).toBeVisible();
  await page.reload();
  await expect(general(page)).toBeVisible();
});

test("E0-05 a deep link when signed out", async ({ page, server, expectErrors }) => {
  const mia = await server.setup(), { workspace } = await mia.api("client.boot", {});
  const link = server.at(`/c/${workspace.general_id}?m=12#here`);
  expectErrors(/401/);
  await page.goto(link);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await expect(page).toHaveURL("/login");
  await expect(notice(page)).toHaveCount(0); // nobody was signed in here
  await page.reload();
  await signInAs(page, "mia", OWNER.password);
  await expect(general(page)).toBeVisible();
  await expect(page).toHaveURL(link);
});

test("E0-06 keyboard only", async ({ page, server }) => {
  const press = (...keys: string[]) => keys.reduce((before, key) => before.then(() => page.keyboard.press(key)), Promise.resolve());
  const type = (text: string) => page.keyboard.type(text);
  await page.goto(await server.setupLink);
  await expect(field(page, "Workspace name")).toBeFocused();
  await type("Harbour Bikes");
  await press("Tab");
  await expect(field(page, "Address")).toBeFocused();
  await press("Tab");
  await type("Mia Larsen");
  await press("Tab");
  await expect(field(page, "Handle")).toBeFocused();
  await type("mia"); // in the place of the one that was suggested
  await press("Tab");
  await expect(field(page, "Password")).toBeFocused();
  await type("ten or more");
  await press("Tab");
  await expect(page.getByRole("button", { name: "Show password" })).toBeFocused();
  await press("Tab");
  await expect(start(page)).toBeFocused();
  await press("Enter");
  await expect(box(page)).toBeFocused();

  await tabBack(page, page.getByRole("button", { name: "Mia Larsen" }));
  await press("Enter");
  await expect(page.getByRole("menuitem", { name: "Settings", exact: true })).toBeFocused();
  await press("ArrowDown", "Enter");
  await expect(heading(page, "Sign in to moot")).toBeVisible();

  // Sent too early: the first empty field has the focus.
  await expect(field(page, "Handle")).toBeFocused();
  await press("Enter");
  await expect(field(page, "Handle")).toHaveAccessibleDescription("Enter a handle.");
  await expect(field(page, "Password")).toHaveAccessibleDescription("Enter a password.");
  await expect(field(page, "Handle")).toBeFocused();
  await type("mia");
  await press("Enter");
  await expect(field(page, "Password")).toBeFocused();
  await press("Shift+Tab");
  await expect(field(page, "Handle")).toBeFocused();
  await press("Tab");
  await type("ten or more");
  await press("Tab", "Tab");
  await expect(enter(page)).toBeFocused();
  await press("Shift+Tab", "Shift+Tab", "Enter");
  await expect(general(page)).toBeVisible();
});

for (const [width, height] of [[390, 844], [320, 568]] as const) test.describe(`on a phone of ${width}×${height}`, () => {
  test.use({ ...SIZES.phone, viewport: { width, height } });

  test("E0-07 setup and sign in", async ({ page, server }) => {
    const fits = async (button: ReturnType<typeof start>) => {
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
      await expect(button).toBeInViewport({ ratio: 1 });
    };
    await page.goto(await server.setupLink);
    for (const [name, text] of [["Workspace name", "Harbour Bikes"], ["Your name", "Mia Larsen"], ["Password", "ten or more"]] as const) {
      await field(page, name).tap();
      await page.keyboard.type(text);
    }
    await fits(start(page));
    await start(page).tap();
    await page.getByRole("button", { name: "Back to your conversations" }).tap();
    await page.getByRole("button", { name: "Mia Larsen" }).tap(); // the face in the corner
    await page.getByRole("menuitem", { name: "Sign out" }).tap();
    await expect(heading(page, "Sign in to moot")).toBeVisible();
    await fits(enter(page));
    await signInAs(page, "mia-larsen", "ten or more");
    await expect(page.getByRole("link", { name: "general" })).toBeVisible();
  });
});

test.describe("with the limits on", () => {
  test.use({ serve: { env: { MOOT_TEST_LIMITS: "on" } } });

  test("E0-04 a wrong password", async ({ page, server, expectErrors }) => {
    await server.setup();
    await page.clock.install();
    await page.goto("/login");
    expectErrors(/401/, /429/);
    const wrong = "That handle and password don’t match.";
    for (const handle of ["nobody", "mia"]) {
      await signInAs(page, handle, "ten or less");
      await expect(notice(page)).toHaveText(wrong);
      await expect(field(page, "Handle")).toHaveValue(handle);
      await expect(field(page, "Password")).toHaveValue("");
      await expect(field(page, "Password")).toBeFocused();
    }

    // Nine more for Mia, and the tenth is not looked at.
    for (let tries = 1; tries <= 9; tries++) {
      const answer = page.waitForResponse("**/auth.login");
      await page.keyboard.type("ten or less");
      await page.keyboard.press("Enter");
      expect((await answer).status()).toBe(401);
      await expect(field(page, "Password")).toHaveValue("");
    }
    await page.keyboard.type(OWNER.password);
    await page.keyboard.press("Enter");
    await expect(notice(page)).toHaveText("Too many tries. Wait 1 minute and try again.");
    await expect(enter(page)).toBeDisabled();
    await expect(field(page, "Password")).toHaveValue(OWNER.password); // it was not looked at
    let sent = 0;
    page.on("request", () => { sent++; });
    await page.keyboard.press("Enter");
    await enter(page).click({ force: true });
    await page.clock.runFor(30_000);
    await expect(enter(page)).toBeDisabled();
    expect(sent).toBe(0);
    await page.clock.runFor(30_000);
    await expect(enter(page)).toBeEnabled();
    await expect(notice(page)).toHaveCount(0);
  });
});

test("E0-09 server goes away", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/"), bar = page.getByRole("main").getByRole("status");
  mia.expectErrors(/ERR_CONNECTION_REFUSED/);
  let opened = 0;
  page.on("domcontentloaded", () => { opened++; });
  await expect(general(page)).toBeVisible();
  await page.waitForLoadState("networkidle");
  await server.stop();
  await expect(bar).toHaveText("Reconnecting…");
  await server.start();
  await expect(bar).toHaveCount(0, { timeout: 10_000 }); // the next try is up to 8 s away
  expect(opened).toBe(0);
});

test("who is signed out elsewhere hears it, and comes back to the same page", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/settings"), tab = await mia.open("/");
  await expect(page.getByRole("radio", { name: "System" })).toBeVisible();
  await signOut(tab);
  await expect(heading(tab, "Sign in to moot")).toBeVisible();
  await expect(notice(tab)).toHaveCount(0);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await expect(notice(page)).toHaveText("You were signed out. Sign in to go on.");
  await signInAs(page, "mia", OWNER.password);
  await expect(page.getByRole("radio", { name: "System" })).toBeVisible(); // the address is there before the page is loaded
  await expect(page).toHaveURL(server.at("/settings"));

  // The same when moot is opened again after the session has ended.
  await page.goto("/c/general");
  await expect(general(page)).toBeVisible();
  await page.goto("/kit/lists");
  await page.context().clearCookies();
  mia.expectErrors(/401/);
  await page.goto("/settings");
  await expect(notice(page)).toHaveText("You were signed out. Sign in to go on.");
  await signInAs(page, "mia", OWNER.password);
  await expect(page.getByRole("radio", { name: "System" })).toBeVisible(); // the address is there before the page is loaded
  await expect(page).toHaveURL(server.at("/settings"));

  // Nobody can be deactivated in this version, so the stream is ours here. M5-02 has the real thing.
  await page.goto("/kit/lists");
  await page.routeWebSocket(/\/api\/v1\/events/, (socket) => { void socket.close({ code: 4401, reason: "deactivated" }); });
  await page.goto("/settings");
  await expect(heading(page, "There’s no workspace here for you")).toBeVisible();
  await expect(page.getByRole("navigation")).toHaveCount(0);
});

test("an address that starts with two slashes does not stop who signs in again", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open(`${server.url}/test//example.com/c/1`);
  mia.expectErrors(/401/);
  await expect(heading(page, "This page doesn’t exist")).toBeVisible();
  const out = await page.context().request.post("/api/v1/auth.logout", { data: {}, headers: { origin: server.url } });
  expect(out.ok()).toBe(true);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await signInAs(page, "mia", OWNER.password);
  await expect(heading(page, "This page doesn’t exist")).toBeVisible();
});

test("a sign-out that does not get through says so, and nothing is lost", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/");
  mia.expectErrors(/503/);
  await page.route("**/api/v1/auth.logout", (route) => route.fulfill({ status: 503 }));
  await signOut(page);
  await expect(page.getByRole("alert")).toHaveText("That didn’t work. Try again.");
  await expect(general(page)).toBeVisible();
  expect(await kept(page)).toEqual(["moot.1.last", "moot.user", "moot.workspace"]);
  await page.unroute("**/api/v1/auth.logout");
  await page.goto("/nothing/here"); // also from a page that needs no sign-in
  await signOut(page);
  await expect(page).toHaveURL("/login");
});

test("setup says what is wrong at the field, and keeps the rest", async ({ page, server, expectErrors }) => {
  await page.goto(await server.setupLink);
  await start(page).click();
  const wrong = page.getByRole("main").locator("[data-slot=field][data-invalid]");
  await expect(wrong).toHaveText([/Enter a name for the workspace\.$/, /Enter an address\.$/, /Enter a name\.$/, /Enter a handle\.$/, /Use at least 10 characters\.$/]);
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
  await mia.api("workspace.update", { name: "Harbour Bikes" });
  await expect(page.getByRole("button", { name: "Harbour Bikes" })).toBeVisible();
  await expect(page).toHaveTitle("#general · Harbour Bikes");
});
