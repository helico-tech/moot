import type { Page } from "@playwright/test";
import { box, tabBack } from "./chat";
import { expect, passkeys, SIGNED_OUT_ON_RESET, test } from "./fixtures";
import { picture } from "./given";
import { enterSetupKey, openSetup, pasteKey, privateAt } from "./operator-key";
import { stranger } from "./passkey";
import { signIn, SIZES } from "./person";

// The way in: docs/design/testing.md, section 4.4. E0-08 and E0-10 are in shell.spec.ts.

const heading = (page: Page, name: string) => page.getByRole("heading", { name, level: 1 });
const field = (page: Page, name: string) => page.getByRole("textbox", { name, exact: true });
const start = (page: Page) => page.getByRole("button", { name: "Make a passkey" });
const enter = (page: Page) => page.getByRole("button", { name: "Sign in with a passkey" });
const notice = (page: Page) => page.locator("[data-slot=form-notice]");
const general = (page: Page) => page.getByRole("main", { name: "#general" });
const kept = (page: Page) => page.evaluate(() => Object.keys(localStorage).sort());
const signOut = async (page: Page) => {
  await page.getByRole("button", { name: "Sanne de Vries" }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
};
test("E0-01 first start", async ({ page, server, expectErrors }) => {
  await passkeys(page);
  const link = await openSetup(page, server);
  await expect(heading(page, "Set up moot")).toBeVisible();
  await expect(page).toHaveURL(`${server.url}/setup`); // without the token
  await expect(field(page, "Workspace name")).toBeFocused();
  await field(page, "Workspace name").fill("Stroopwafel Software & Co");
  await expect(field(page, "Address")).toHaveValue("stroopwafel-software-co");
  await field(page, "Address").fill("stroopwafel");
  await field(page, "Workspace name").fill("Stroopwafel Software"); // an address that was typed stays
  await field(page, "Your name").fill("Fleur Daniëls");
  await expect(field(page, "Handle")).toHaveValue("fleur-daniels");
  await field(page, "Handle").fill("fleur");
  await field(page, "Your name").fill("Fleur"); // a handle that was typed stays
  await expect(field(page, "Handle")).toHaveValue("fleur");
  await expect(field(page, "Handle")).toHaveAccessibleDescription("People use it to mention you: @fleur");
  await page.reload(); // as a phone does by itself, when one comes back from another app
  if (server.worker) await enterSetupKey(page, server.worker.setupKey);
  await expect(field(page, "Workspace name")).toHaveValue("Stroopwafel Software");
  await expect(field(page, "Address")).toHaveValue("stroopwafel");
  await expect(field(page, "Your name")).toHaveValue("Fleur");
  await expect(field(page, "Handle")).toHaveValue("fleur");
  await expect(page.getByRole("main")).toContainText("You sign in with your finger, your face or a PIN. There is no password.");
  await start(page).click();

  const main = page.getByRole("main", { name: "#general" }), channel = page.getByRole("navigation").getByRole("link", { name: "general" });
  for (const reload of [false, true]) {
    if (reload) await page.reload();
    await expect(page.getByRole("button", { name: "Stroopwafel Software" })).toBeVisible();
    await expect(channel).toHaveAttribute("aria-current", "page");
    await expect(main.getByText("This is the start of #general.")).toBeVisible();
    await expect(page).toHaveTitle("#general · Stroopwafel Software");
    await expect(page).toHaveURL(`${server.url}/stroopwafel/c/1`);
    if (server.worker) await privateAt(page, "/stroopwafel/c/1", server.worker.setupKey);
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

test("E0-02 setup needs the host’s key or link", async ({ page, server, expectErrors }) => {
  await page.goto("/setup");
  await expect(heading(page, server.worker ? "Set up moot" : "Open the setup link")).toBeVisible();
  const main = page.getByRole("main");
  if (server.worker) {
    await expect(main).toContainText("Did you enter a setup key when you deployed? Use it here. If not, make one first.");
    await expect(main).toContainText("No setup key yet? Make one:");
    await expect(main.locator("ol > li")).toHaveText([
      "Open the key page. It makes the key in your browser and sends nothing.",
      "Choose Make setup key, then Copy Worker secret.",
      "In Cloudflare, open this Worker, then Settings, then Variables and Secrets. Add a secret named MOOT_SETUP_KEY, paste the key and press Deploy.",
      "Come back here and press Use a setup key.",
    ]);
    await expect(main).not.toContainText("setup-link");
  } else {
    await expect(main).toContainText("Run moot setup-link on the server and open the link it prints. If you already have the key from that link, you can use it instead.");
  }
  await expect(page.getByRole("textbox")).toHaveCount(0);

  expectErrors(/404/);
  await page.goto("/setup#wrong");
  await field(page, "Workspace name").fill("Stroopwafel Software");
  await field(page, "Your name").fill("Sanne");
  await start(page).click();
  await expect(heading(page, "This setup link doesn’t work")).toBeVisible();
  await expect(main).toContainText(server.worker ? "Reload this page and press Use a setup key." : "Run moot setup-link on the server. Open the new link it prints.");
  await expect(page.getByRole("textbox")).toHaveCount(0);

  if (server.worker) {
    await page.reload();
    await enterSetupKey(page, server.worker.setupKey);
  } else {
    // The right one, in the same tab: the browser does not load the page again for it.
    await page.evaluate((link) => { location.href = link; }, await server.setupLink);
  }
  await expect(field(page, "Workspace name")).toBeFocused();
});

test("E0-03 sign in and out", async ({ page, context, server, expectErrors }) => {
  const sanne = await server.setup();
  await signIn(context, server, sanne);
  await passkeys(page, sanne);
  await page.goto("/settings");
  await page.getByRole("radio", { name: "Light" }).click();
  await page.getByRole("link", { name: "Back to chat" }).click();
  await expect(general(page)).toBeVisible();
  expect(await page.evaluate(() => document.cookie), "no script reads the cookie").toBe("");
  await expect.poll(() => kept(page)).toEqual(["moot.1.last", "moot.theme", "moot.user", "moot.workspace"]);

  await signOut(page);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await expect(page).toHaveURL("/login");
  await expect(page).toHaveTitle("Sign in to moot");
  await expect(page.getByRole("textbox")).toHaveCount(0); // nothing to type
  await expect(notice(page)).toHaveCount(0); // they know that they did
  expect(await kept(page)).toEqual(["moot.theme"]);
  expect((await context.cookies()).map(({ name }) => name)).toEqual([]);

  expectErrors(/401/);
  await page.goBack();
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await expect(page).toHaveURL("/login");
  await expect(page.getByRole("navigation")).toHaveCount(0);

  await enter(page).click();
  await page.waitForURL(server.at("/settings/profile")); // where Back was going
  await expect(page.getByRole("heading", { name: "Profile" })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("heading", { name: "Profile" })).toBeVisible();
  expect(await page.evaluate(() => document.cookie)).toBe("");

  if (server.worker) return; // A Worker never accepts a second origin.
  // It gets a name and HTTPS. On the machine itself one opens it as before, with the passkey from there.
  await page.goto("about:blank");
  await server.restart({ MOOT_URL: "https://chat.example.com" });
  await context.clearCookies();
  await page.goto("/login");
  await enter(page).click();
  await expect(general(page)).toBeVisible();
  await page.reload();
  await expect(general(page)).toBeVisible();
});

test("E0-05 a deep link when signed out", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), { workspace } = await sanne.api("client.boot", {});
  const { id } = await sanne.api("message.send", { channel: workspace.general_channel_id, text: "Here it is" }); // one that is gone would leave the address
  const link = server.at(`/c/${workspace.general_channel_id}?m=${id}#here`);
  await passkeys(page, sanne);
  expectErrors(/401/);
  await page.goto(link);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await expect(page).toHaveURL("/login");
  await expect(notice(page)).toHaveCount(0); // nobody was signed in here
  await page.reload();
  await enter(page).click();
  await expect(general(page)).toBeVisible();
  await expect(page).toHaveURL(link);
});

test("the address of a file when signed out leads to the sign-in page, and from there to the file", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), png = picture("rack.png", 60, 40);
  const shown = await sanne.upload(png.name, png.mimeType, new Uint8Array(png.buffer)), saved = await sanne.upload("parts.zip", "application/zip", "PK");
  await sanne.api("message.send", { channel: 1, file_ids: [shown.id, saved.id] });
  await passkeys(page, sanne);
  expectErrors(/401/, /frame is sandboxed/);
  expect((await page.goto(server.at(shown.url)))!.status()).toBe(401);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await enter(page).click();
  await expect(page.locator("img")).toHaveJSProperty("naturalWidth", 60); // first: the address is there before the page is
  await expect(page).toHaveURL(server.at(shown.url));

  // One that the browser saves leaves the page where it is, and that goes on from there.
  await page.context().clearCookies();
  await page.goto(server.at(saved.url));
  const file = page.waitForEvent("download");
  await enter(page).click();
  expect((await file).suggestedFilename()).toBe("parts.zip");
  await expect(heading(page, "You’re signed in")).toBeVisible();
  await page.getByRole("button", { name: "Go to your messages" }).click();
  await expect(general(page)).toBeVisible();
});

test("E0-06 keyboard only", async ({ page, server, expectErrors }) => {
  const press = (...keys: string[]) => keys.reduce((before, key) => before.then(() => page.keyboard.press(key)), Promise.resolve());
  const type = (text: string) => page.keyboard.type(text);
  await passkeys(page);
  await openSetup(page, server);
  await expect(field(page, "Workspace name")).toBeFocused();
  await type("Stroopwafel Software");
  await press("Tab");
  await expect(field(page, "Address")).toBeFocused();
  await press("Tab");
  await type("Sanne de Vries");
  await press("Tab");
  await expect(field(page, "Handle")).toBeFocused();
  await type("sanne"); // in the place of the one that was suggested
  await press("Tab");
  await expect(start(page)).toBeFocused();
  // Sent too early: the first empty field has the focus.
  await press("Shift+Tab", "Backspace", "Enter");
  await expect(field(page, "Handle")).toHaveAccessibleDescription("Enter a handle. People use it to mention you.");
  await expect(field(page, "Handle")).toBeFocused();
  await type("sanne");
  if (server.worker) await pasteKey(page.getByLabel("Setup key"), server.worker.setupKey);
  await press("Tab", "Enter");
  await expect(box(page)).toBeFocused();

  await tabBack(page, page.getByRole("button", { name: "Sanne de Vries" }));
  await press("Enter");
  await expect(page.getByRole("menuitem", { name: "Set a status" })).toBeFocused();
  expectErrors(SIGNED_OUT_ON_RESET);
  await press("ArrowDown", "ArrowDown", "Enter");
  await expect(heading(page, "Sign in to moot")).toBeVisible();

  await press("Tab");
  await expect(enter(page)).toBeFocused();
  await press("Enter");
  await expect(general(page)).toBeVisible();
});

for (const [width, height] of [[390, 844], [320, 568]] as const) test.describe(`on a phone of ${width}×${height}`, () => {
  test.use({ ...SIZES.phone, viewport: { width, height } });

  test("E0-07 setup and sign in", async ({ page, server, expectErrors }) => {
    const fits = async (button: ReturnType<typeof start>) => {
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
      await expect(button).toBeInViewport({ ratio: 1 });
    };
    await passkeys(page);
    await openSetup(page, server);
    for (const [name, text] of [["Workspace name", "Stroopwafel Software"], ["Your name", "Sanne de Vries"]] as const) {
      await field(page, name).tap();
      await page.keyboard.type(text);
    }
    await fits(start(page));
    await start(page).tap();
    await page.getByRole("button", { name: "Back to your conversations" }).tap();
    await page.getByRole("button", { name: "Sanne de Vries" }).tap(); // the face in the corner
    expectErrors(SIGNED_OUT_ON_RESET);
    await page.getByRole("menuitem", { name: "Sign out" }).tap();
    await expect(heading(page, "Sign in to moot")).toBeVisible();
    await fits(enter(page));
    await enter(page).tap();
    await expect(page.getByRole("link", { name: "general" })).toBeVisible();
  });
});

test.describe("with the limits on", () => {
  test.use({ serve: { env: { MOOT_TEST_LIMITS: "on" } } });

  test("E0-04 no passkey", async ({ page, server, expectErrors }) => {
    await server.setup();
    const device = await passkeys(page, stranger());
    await page.clock.install();
    await page.goto("/login");
    expectErrors(/401/, /429/);
    // It does not know the finger.
    await device.refuse();
    for (let tries = 0; tries < 2; tries++) {
      await enter(page).click();
      await expect(notice(page)).toHaveText("No passkey was used. Try again, or see below.");
      await expect(enter(page)).toBeEnabled();
    }
    await expect(page.getByRole("main")).toContainText("If you run this server: moot sign-in-link <handle>");
    await device.refuse(false);
    await enter(page).click();
    await expect(notice(page)).toHaveText("moot does not know this passkey. It may have been removed, or made at another address.");
    await expect(enter(page)).toBeEnabled();

    // The bucket gets one back each second, so somebody has to go on asking.
    let on = true;
    const request = () => page.request.post(`${server.url}/api/v1/auth.start`, { data: {}, headers: { origin: server.url } });
    const ask = async () => { while (on) await request(); };
    const flood = [ask(), ask()];
    try {
      await expect.poll(async () => (await request()).status()).toBe(429);
      await enter(page).click();
      await expect(notice(page)).toHaveText(/^Too many tries\. Wait \d seconds? and try again\.$/);
    } finally { on = false; await Promise.all(flood); }
    await expect(enter(page)).toBeDisabled();
    let sent = 0;
    page.on("request", () => { sent++; });
    await enter(page).click({ force: true });
    await expect(enter(page)).toBeDisabled();
    expect(sent).toBe(0);
    await page.clock.runFor(10_000);
    await expect(enter(page)).toBeEnabled();
    await expect(notice(page)).toHaveCount(0);
  });
});

test("E0-09 server goes away", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/"), bar = page.getByRole("main").getByRole("status");
  sanne.expectErrors(/ERR_CONNECTION_REFUSED/);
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
  const sanne = await server.setup(), page = await sanne.open("/settings"), tab = await sanne.open("/");
  await passkeys(page, sanne);
  await expect(page.getByRole("radio", { name: "System" })).toBeVisible();
  await signOut(tab);
  await expect(heading(tab, "Sign in to moot")).toBeVisible();
  await expect(notice(tab)).toHaveCount(0);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await expect(notice(page)).toHaveText("You were signed out. Sign in to go on.");
  await enter(page).click();
  await expect(page.getByRole("radio", { name: "System" })).toBeVisible(); // the address is there before the page is loaded
  await expect(page).toHaveURL(server.at("/settings/profile"));

  // What was open over the page is not there again.
  await page.goto("/c/general");
  await expect(general(page)).toBeVisible();
  await page.keyboard.press("ControlOrMeta+/");
  await expect(page.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeVisible();
  const out = await page.context().request.post("/api/v1/auth.logout", { data: {}, headers: { origin: server.url } });
  expect(out.ok()).toBe(true);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await enter(page).click();
  await expect(general(page)).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // The same when moot is opened again after the session has ended.
  await page.goto("/kit/lists");
  await page.context().clearCookies();
  sanne.expectErrors(/401/);
  await page.goto("/settings");
  await expect(notice(page)).toHaveText("You were signed out. Sign in to go on.");
  await enter(page).click();
  await expect(page.getByRole("radio", { name: "System" })).toBeVisible(); // the address is there before the page is loaded
  await expect(page).toHaveURL(server.at("/settings/profile"));

  // The stream is ours here, for the page that it closes on first. E5-03 has the real thing.
  await page.goto("/kit/lists");
  await page.routeWebSocket(/\/api\/v1\/events/, (socket) => { void socket.close({ code: 4401, reason: "deactivated" }); });
  await page.goto("/settings");
  await expect(heading(page, "There’s no workspace here for you")).toBeVisible();
  await expect(page.getByRole("navigation")).toHaveCount(0);
});

test("an address that starts with two slashes does not stop who signs in again", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open(`${server.url}/test//example.com/c/1`);
  await passkeys(page, sanne);
  sanne.expectErrors(/401/);
  await expect(heading(page, "This page doesn’t exist")).toBeVisible();
  const out = await page.context().request.post("/api/v1/auth.logout", { data: {}, headers: { origin: server.url } });
  expect(out.ok()).toBe(true);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await enter(page).click();
  await expect(heading(page, "This page doesn’t exist")).toBeVisible();
});

test("a sign-out that does not get through says so, and nothing is lost", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  sanne.expectErrors(/503/);
  await page.route("**/api/v1/auth.logout", (route) => route.fulfill({ status: 503 }));
  await signOut(page);
  await expect(page.getByRole("alert")).toHaveText("That didn’t work. Try again.");
  await expect(general(page)).toBeVisible();
  expect(await kept(page)).toEqual(["moot.1.last", "moot.user", "moot.workspace"]);
  await page.unroute("**/api/v1/auth.logout");
  await page.goto("/nothing/here"); // also from a page that needs no sign-in
  sanne.expectErrors(SIGNED_OUT_ON_RESET);
  await signOut(page);
  await expect(page).toHaveURL("/login");
});

test("setup says what is wrong at the field, and keeps the rest", async ({ page, server, expectErrors }) => {
  await openSetup(page, server);
  await start(page).click();
  const wrong = page.getByRole("main").locator("[data-slot=field][data-invalid]");
  await expect(wrong).toHaveText([/Enter a name for the workspace\.$/, /Enter an address\.$/, /Enter a name\.$/, /Enter a handle\. People use it to mention you\.$/]);
  await expect(field(page, "Workspace name")).toBeFocused();

  await field(page, "Workspace name").fill("Stroopwafel Software");
  await field(page, "Your name").fill("Sanne");
  await field(page, "Handle").fill("all");
  await expect(wrong).toHaveCount(0); // each at the first letter
  if (server.worker) await pasteKey(page.getByLabel("Setup key"), server.worker.setupKey);
  expectErrors(/400/);
  await page.keyboard.press("Enter");
  await expect(field(page, "Handle")).toHaveAccessibleDescription("That handle is taken.");
  await expect(field(page, "Handle")).toBeFocused();
  await expect(field(page, "Workspace name")).toHaveValue("Stroopwafel Software");
});

test("a double click sets up once, and a late answer says nothing about what was typed since", async ({ page, server, expectErrors }) => {
  let sent = 0, answer = () => {};
  const held = new Promise<void>((then) => { answer = then; });
  await page.route("**/api/v1/setup.start", async (route) => { sent++; await held; await route.continue(); });
  await passkeys(page);
  await openSetup(page, server);
  await field(page, "Workspace name").fill("Stroopwafel Software");
  await field(page, "Your name").fill("Sanne");
  await field(page, "Handle").fill("all");
  await start(page).dblclick();
  await page.keyboard.press("Enter");
  await field(page, "Handle").fill("sanne");
  expectErrors(/400/);
  answer();
  await expect(start(page)).not.toHaveAttribute("aria-busy");
  await expect(page.locator("[data-invalid]")).toHaveCount(0);
  expect(sent).toBe(1);
  if (server.worker) await pasteKey(page.getByLabel("Setup key"), server.worker.setupKey);
  await start(page).click();
  await expect(page.getByRole("main", { name: "#general" })).toBeVisible();
  expect(sent).toBe(2);
});

test("what the server says at the start does not come: say so, and try again", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  sanne.expectErrors(/503/);
  await page.route("**/api/v1/client.boot", (route) => route.fulfill({ status: 503 }));
  await page.goto("/");
  await expect(heading(page, "Can’t load your messages")).toBeVisible();
  await page.unroute("**/api/v1/client.boot");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("main", { name: "#general" })).toBeVisible();
});

test("an event changes the page without a reload", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  const opens = page.waitForEvent("websocket");
  await page.goto("/");
  const { payload } = await (await opens).waitForEvent("framereceived");
  expect(JSON.parse(String(payload)).type, "the server's own stream").toBe("presence");
  const me = await sanne.api("client.boot", {});
  expect(me.channels.map(({ name }) => name)).toEqual(["general"]);
  await sanne.api("workspace.update", { name: "Stroopwafel Software" });
  await expect(page.getByRole("button", { name: "Stroopwafel Software" })).toBeVisible();
  await expect(page).toHaveTitle("#general · Stroopwafel Software");
});
