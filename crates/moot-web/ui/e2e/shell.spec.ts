import type { Page, Route } from "@playwright/test";
import { box, tabBack } from "./chat";
import { expect, test } from "./fixtures";
import { documentLoads } from "./navigation";
import { SANNE, Person, signIn } from "./person";

// The frame around every screen (ui.md, sections 3 and 5.2). How it looks is in the pictures of `home`, `settings` and `not-found`.

const LIGHT = "rgb(255, 255, 255)", DARK = "rgb(25, 26, 30)"; // --bg
const PHONE = { width: 390, height: 844 };
const ground = (page: Page) => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
const barColours = (page: Page) => page.locator("meta[name=theme-color]").evaluateAll((metas) => metas.map((meta) => meta.getAttribute("content")));
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const home = (page: Page) => page.getByRole("main", { name: "#general" });

test("E0-08 the theme follows the system, or the choice", async ({ server }) => {
  const page = await (await server.setup()).open("/settings");
  await page.emulateMedia({ colorScheme: "light" });
  const theme = page.getByRole("radiogroup", { name: "Theme" }), choice = (name: string) => theme.getByRole("radio", { name });
  await expect(choice("System")).toBeChecked();
  expect(await ground(page)).toBe(LIGHT);
  await page.emulateMedia({ colorScheme: "dark" });
  expect(await ground(page)).toBe(DARK);
  await page.emulateMedia({ colorScheme: "light" });
  expect(await ground(page)).toBe(LIGHT);

  await choice("Dark").click();
  await expect(choice("Dark")).toBeChecked();
  expect(await ground(page)).toBe(DARK);
  expect(await page.evaluate(() => localStorage.getItem("moot.theme"))).toBe("dark");

  // The page is read and none of the app has run: a theme that the app sets comes too late.
  await page.addInitScript(() => document.addEventListener("readystatechange", () => {
    const { dataset } = document.documentElement;
    dataset.first ??= `${document.readyState}, ${dataset.theme}`;
  }));
  await page.reload();
  await expect(choice("Dark")).toBeChecked();
  expect(await page.locator("html").getAttribute("data-first"), "no light flash").toBe("interactive, dark");
  expect(await ground(page)).toBe(DARK);
  expect(await barColours(page)).toEqual(["#141518", "#141518"]);

  await choice("System").click();
  expect(await ground(page)).toBe(LIGHT);
  expect(await barColours(page)).toEqual(["#f6f6f8", "#141518"]);
});

test("another tab follows a change of the theme", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/settings"), other = await sanne.open("/settings");
  await other.emulateMedia({ colorScheme: "light" });
  await expect(other.getByRole("radio", { name: "System" })).toBeChecked();
  await page.getByRole("radio", { name: "Dark" }).click();
  await expect(other.getByRole("radio", { name: "Dark" })).toBeChecked();
  expect(await ground(other)).toBe(DARK);
  await page.getByRole("radio", { name: "System" }).click();
  await expect(other.getByRole("radio", { name: "System" })).toBeChecked();
  expect(await ground(other)).toBe(LIGHT);
});

test("where the browser keeps nothing the theme can be chosen, and `/` leads somewhere", async ({ server }) => {
  const page = await (await server.setup()).open("/kit/lists");
  await page.addInitScript(() => Object.defineProperty(window, "localStorage", { get: () => { throw new DOMException("no", "SecurityError"); } }));
  await page.goto("/settings");
  await page.getByRole("radio", { name: "Dark" }).click();
  await expect(page.getByRole("radio", { name: "Dark" })).toBeChecked();
  expect(await ground(page)).toBe(DARK);
  await page.goto("/");
  await expect(home(page)).toBeVisible();
});

test("E0-10 an unknown address has a way home", async ({ server, page: stranger, expectErrors }) => {
  const page = await (await server.setup()).open("/");
  const lost = page.getByRole("main").getByRole("heading", { name: "This page doesn’t exist", level: 1 });
  expect((await page.goto("/nothing/here.there"))?.status()).toBe(200);
  await expect(lost).toBeVisible();
  await page.reload();
  await expect(lost).toBeVisible();
  await page.getByRole("button", { name: "Go to your messages" }).click();
  await expect(home(page)).toBeVisible();
  await expect(page).toHaveURL(/\/c\/\d+$/);
  await page.goBack();
  await expect(lost).toBeVisible();

  // A conversation that is not there has a page of its own, and so has every address for somebody who is not signed in.
  await page.goto("/c/12345");
  await page.getByRole("main", { name: "There’s nothing here for you" }).getByRole("button", { name: "Go to your messages" }).click();
  await expect(home(page)).toBeVisible();
  expectErrors(/401/);
  await stranger.goto("/nothing/here");
  await expect(stranger.getByRole("heading", { name: "This page doesn’t exist" })).toBeVisible();
  await expect(stranger.getByRole("navigation")).toHaveCount(0);
  await stranger.getByRole("button", { name: "Go to your messages" }).click();
  await expect(stranger).toHaveURL("/login");

  const api = await page.request.post("/api/nothing");
  expect([api.status(), (await api.json()).error.code]).toEqual([404, "not_found"]);
});

test("`/` leads to the conversation that was open last, and a name to its channel", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/general");
  await expect(home(page)).toBeVisible();
  await expect(page).toHaveURL(/\/c\/\d+$/);
  const general = new URL(page.url()).pathname;
  await expect.poll(() => page.evaluate(() => localStorage.getItem("moot.1.last"))).toBe(general.split("/").at(-1));
  await page.evaluate(() => localStorage.setItem("moot.1.last", "12345")); // one that is gone
  await page.goto("/");
  await expect(page).toHaveURL(general);
  await expect(page.getByRole("link", { name: "general" })).toHaveAttribute("aria-current", "page");
  await expect(box(page)).toBeFocused(); // one can write at once
});

test("the way from a channel's name to its id takes the focus from nothing", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  // Somebody is on a row of the sidebar as soon as it is there, which is just before the address changes.
  await page.addInitScript(() => {
    const look = new MutationObserver(() => {
      const row = [...document.querySelectorAll<HTMLElement>("nav button")].find((el) => el.textContent!.includes("Invite people"));
      if (!row) return;
      look.disconnect();
      row.focus();
    });
    look.observe(document, { childList: true, subtree: true });
  });
  await page.goto("/c/general");
  await expect(home(page)).toBeVisible();
  await expect(page).toHaveURL(/\/c\/\d+$/);
  await expect(page.getByRole("navigation").getByRole("button", { name: "Invite people" })).toBeFocused();
});

test("a part of the app that does not load says so in its pane, and the rest works on @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  sanne.expectErrors(/502/, /import|module script/i);
  const part = "**/assets/Settings*", main = page.getByRole("main"), broken = main.getByRole("heading", { name: "Something broke here", level: 2 });
  const opened = await documentLoads(page);
  await page.route(part, (route) => route.fulfill({ status: 502 }));
  await page.goto("/");
  await page.getByRole("button", { name: "Test", exact: true }).click();
  await page.getByRole("menuitem", { name: "Settings", exact: true }).click();
  await expect(broken).toBeVisible();
  await expect(main.getByRole("heading", { name: "Profile", level: 1 })).toBeVisible();
  expect(await opened(), "one reload, in case the server has a newer app").toBe(2);
  if (server.worker) await expect.poll(() => server.log()).toMatch(/kind: 'asset'[^}]*page: '\/settings\/profile'/);
  else await expect.poll(() => server.log()).toContain("kind=asset page=/settings/profile");
  await button(page, "Try again").click();
  await expect(main).toBeFocused();
  await expect(broken).toBeVisible();
  await page.getByRole("link", { name: "Back to chat" }).click();
  await expect(home(page)).toBeVisible();

  await page.goto("/settings");
  await expect(broken).toBeVisible();
  await page.unroute(part);
  await button(page, "Try again").click();
  await expect(page.getByRole("radio", { name: "System" })).toBeVisible();
  await expect(broken).toHaveCount(0);
  expect(await opened(), "and no other").toBe(3);
});

/** The file with the dialogs that make something. */
const LATER = "**/assets/later-parts*";
/** Holds it back until what this gives is called. */
async function holdLater(page: Page) {
  let let_go!: () => void;
  const gate = new Promise<void>((go) => { let_go = go; });
  await page.route(LATER, async (route) => { await gate; await route.continue(); });
  return async () => { const came = page.waitForResponse(LATER); let_go(); await (await came).finished(); };
}

/** What waited for an answer that has come has had its turn. */
const settled = (page: Page) => page.evaluate(() => new Promise((then) => setTimeout(() => requestAnimationFrame(() => setTimeout(then)))));

test("the dialogs come once the first screen is there, without a press or a key", async ({ server }) => {
  const sanne = await server.setup();
  await sanne.api("message.send", { channel: 1, text: "Hello" });
  const page = await sanne.open("/kit/lists"), LIST = "**/api/v1/message.list", at: string[] = [];
  page.on("request", (request) => { const name = /later-parts|message\.list/.exec(request.url())?.[0]; if (name) at.push(name); });
  let answer!: () => void;
  const held = new Promise<void>((go) => { answer = go; });
  await page.route(LIST, async (route) => { await held; await route.continue(); });
  await page.goto("/c/1");
  await expect(home(page)).toBeVisible();
  await expect(page.getByRole("navigation").getByRole("button", { name: "Invite people" })).toBeVisible();
  await page.evaluate(() => new Promise((then) => requestIdleCallback(then))); // idle, but not there yet
  expect(at).toEqual(["message.list"]);
  const come = page.waitForResponse(LATER, { timeout: 3000 }); // and not some seconds after it
  answer();
  await (await come).finished();
  expect(at).toEqual(["message.list", "later-parts"]);
  // So it opens also when there is no connection any more.
  sanne.expectErrors(/ERR_INTERNET_DISCONNECTED/);
  await page.context().setOffline(true);
  await page.getByRole("navigation").getByRole("button", { name: "Invite people" }).click();
  await expect(page.getByRole("dialog", { name: "Invite people" })).toBeVisible();
});

test("a dialog that is slow to come opens for the last press, and over nothing that somebody has gone on to", async ({ server }) => {
  const sanne = await server.setup(), { id: crew } = await sanne.api("channel.create", { name: "crew", kind: "public" }), page = await sanne.open("/kit/lists");
  const side = page.getByRole("navigation"), dialogs = page.locator("[data-slot=dialog][data-open]"), add = side.getByRole("button", { name: "New channel" }), invite = side.getByRole("button", { name: "Invite people" });
  const start = async (at = "/c/1") => {
    await page.unrouteAll({ behavior: "ignoreErrors" });
    const come = await holdLater(page);
    await page.goto(at);
    await expect(box(page, at === "/c/1" ? "general" : "crew")).toBeFocused();
    return async () => { await come(); await settled(page); };
  };

  // Whoever goes on to write: all of it is in the message, and Enter sends that.
  let come = await start();
  await add.click();
  await expect(add).toHaveAttribute("aria-busy", "true");
  await expect(add).toBeFocused();
  await box(page).click();
  await expect(add, "it is over").not.toHaveAttribute("aria-busy");
  await page.keyboard.type("The van leaves ");
  await come();
  await page.keyboard.type("at eight.");
  await expect(box(page)).toHaveValue("The van leaves at eight.");
  await expect(dialogs).toHaveCount(0);
  await add.click(); // now it is there
  await expect(dialogs).toHaveAccessibleName("New channel");

  // Two presses: the last one. And once more on the same is the same press.
  come = await start();
  await add.click();
  await invite.click();
  await expect(add).not.toHaveAttribute("aria-busy");
  await expect(invite).toHaveAttribute("aria-busy", "true");
  await invite.click();
  await expect(invite).toHaveAttribute("aria-busy", "true");
  await come();
  await expect(dialogs).toHaveCount(1);
  await expect(dialogs).toHaveAccessibleName("Invite people");
  await page.keyboard.press("Escape");
  await expect(dialogs).toHaveCount(0);
  await expect(invite).toBeFocused();
  await expect(invite).not.toHaveAttribute("aria-busy");

  // The palette in between has what is typed.
  come = await start();
  await add.click();
  await page.keyboard.press("ControlOrMeta+K");
  await page.keyboard.type("crew");
  await come();
  await expect(dialogs).toHaveCount(1);
  await expect(page.getByRole("combobox", { name: "Jump to or search" })).toHaveValue("crew");
  await page.keyboard.press("Escape");
  await expect(dialogs).toHaveCount(0);

  // Another page, with the browser's own button: that is no press and no key in here.
  come = await start();
  await side.getByRole("link", { name: "crew" }).click();
  await expect(box(page, "crew")).toBeFocused();
  await add.click();
  await page.goBack();
  await expect(home(page)).toBeVisible();
  await come();
  await expect(dialogs).toHaveCount(0);

  // From a menu, which is gone by then: its button is busy.
  come = await start(`/c/${crew}`);
  const more = page.getByRole("main").getByRole("button", { name: "More", exact: true });
  await more.click();
  await page.getByRole("menuitem", { name: "Edit channel" }).click();
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(more).toHaveAttribute("aria-busy", "true");
  await expect(more).toBeFocused();
  await page.keyboard.press("Shift"); // nobody has gone on with this alone
  await come();
  await expect(dialogs).toHaveAccessibleName("Edit channel");
  await page.keyboard.press("Escape");
  await expect(more).toBeFocused();

  // From the palette, which waits for it. Whoever closes it wants no dialog.
  for (const stays of [true, false]) {
    come = await start();
    await page.keyboard.press("ControlOrMeta+K");
    await page.keyboard.type("new channel");
    await page.keyboard.press("Enter");
    await expect(page.locator("[role=option][aria-busy=true]")).toHaveText("New channel");
    if (!stays) {
      await page.keyboard.press("Escape");
      await expect(dialogs).toHaveCount(0);
    }
    await come();
    if (stays) await expect(dialogs).toHaveAccessibleName("New channel");
    await expect(dialogs).toHaveCount(stays ? 1 : 0);
  }

  // By its keys: while it is on its way, and then from the palette, whose place it takes.
  come = await start();
  await page.keyboard.press("ControlOrMeta+Shift+K");
  await come();
  for (const again of [true, false]) {
    await expect(dialogs).toHaveAccessibleName("New message");
    await expect(page.getByRole("combobox", { name: "To" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(dialogs).toHaveCount(0);
    await expect(box(page)).toBeFocused();
    if (!again) break;
    await page.keyboard.press("ControlOrMeta+K");
    await expect(page.getByRole("combobox", { name: "Jump to or search" })).toBeFocused();
    await page.keyboard.press("ControlOrMeta+Shift+K");
  }
});

test("what is typed behind the keys of a new message is for that, however slow it comes", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists"), keys = page.keyboard, to = page.getByRole("combobox", { name: "To" }), dialog = page.getByRole("dialog", { name: "New message" });
  await server.join("ben", "Ben Okafor");
  await server.join("cara", "Cara Lind");
  const start = async () => {
    await page.unrouteAll({ behavior: "ignoreErrors" });
    const come = await holdLater(page);
    await page.goto("/c/1");
    await expect(box(page)).toBeFocused();
    return come;
  };

  // From the message box, and from the palette, which gives the focus back to that.
  for (const palette of [false, true]) {
    const come = await start();
    if (palette) {
      await keys.press("ControlOrMeta+K");
      await expect(page.getByRole("combobox", { name: "Jump to or search" })).toBeFocused();
    }
    await keys.press("ControlOrMeta+Shift+K");
    if (palette) await expect(box(page)).toBeFocused();
    await keys.type("cax");
    await keys.press("Backspace");
    await keys.press("Enter");
    await expect(box(page)).toHaveValue("");
    await come();
    await expect(to).toBeFocused();
    await expect(to).toHaveValue("ca");
    await expect(page.getByRole("option")).toHaveText(/Cara Lind/);
    await keys.press("Enter");
    await expect(dialog.getByRole("button", { name: /Cara Lind/ })).toBeVisible();
    await keys.press("Escape");
    await expect(dialog).toHaveCount(0);
    // The next one starts anew.
    await keys.press("ControlOrMeta+Shift+K");
    await expect(to).toHaveValue("");
    await keys.press("Escape");
  }

  // Esc, and one writes on where one was.
  const come = await start();
  await keys.press("ControlOrMeta+Shift+K");
  await keys.type("be");
  await keys.press("Escape");
  await keys.type("The van is back.");
  await come();
  await settled(page);
  await expect(dialog).toHaveCount(0);
  await expect(box(page)).toHaveValue("The van is back.");
  expect((await sanne.api("message.list", { channel: 1 })).items).toEqual([]);
});

test("a dialog that does not come says so, to whoever still waits for it", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists"), dialog = page.getByRole("dialog", { name: "Invite people" });
  const invite = page.getByRole("navigation").getByRole("button", { name: "Invite people" }), failed = page.getByRole("alert").filter({ hasText: "That didn’t work. Try again." });
  let opened = 0;
  sanne.expectErrors(/502/, /import|module script/i);
  await page.route(LATER, (route) => route.fulfill({ status: 502 }));
  await page.goto("/");
  await expect(home(page)).toBeVisible();
  page.on("domcontentloaded", () => { opened++; });
  await invite.click();
  await expect.poll(() => opened, "one reload, in case the server has a newer app").toBe(1);
  await expect(home(page)).toBeVisible();
  await invite.click();
  await expect(failed).toBeVisible();
  await expect(invite).not.toHaveAttribute("aria-busy");
  await expect(dialog).toHaveCount(0);
  await failed.getByRole("button", { name: "Close notice" }).click();

  // Whoever has gone on hears nothing of it.
  await page.unroute(LATER);
  let refuse!: () => void;
  const gate = new Promise<void>((go) => { refuse = go; });
  await page.route(LATER, async (route) => { await gate; await route.fulfill({ status: 502 }); });
  await invite.click();
  await box(page).click();
  const refused = page.waitForResponse(LATER);
  refuse();
  await refused;
  await settled(page);
  await page.keyboard.type("Hello");
  await expect(box(page)).toHaveValue("Hello");
  await expect(page.locator("[data-slot=toast]")).toHaveCount(0);

  await page.unroute(LATER);
  await invite.click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(invite).toBeFocused();
  expect(opened, "and no other").toBe(1);
});

test("what breaks says so in its own place, and the rest goes on @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  sanne.expectErrors(/TypeError|is not|undefined|error occurred/i);
  await sanne.api("message.send", { channel: 1, text: "Hello" });
  const main = page.getByRole("main"), broken = page.getByRole("heading", { name: "Something broke here", level: 2 });
  // The messages: the header, the sidebar and the way to another page are still there.
  const LIST = "**/api/v1/message.list", BOOT = "**/api/v1/client.boot";
  const report = page.waitForResponse("**/api/v1/client.report");
  let reports = 0;
  page.on("request", (request) => { if (request.url().endsWith("/api/v1/client.report")) reports++; });
  await page.route(LIST, (route) => route.fulfill({ json: { messages: "none" } }));
  await page.goto("/c/1");
  await expect(main.getByRole("heading", { name: "Something broke here", level: 2 })).toBeVisible();
  const failures = () => server.worker ? server.log().match(/event: 'app\.failed'[^}]*/g) ?? []
    : server.log().split("\n").filter((line) => line.includes(" app.failed "));
  await expect.poll(failures).toHaveLength(1);
  if (server.worker) expect(failures()[0]).toMatch(/kind: 'crash'[^}]*page: '\/c\/:channel'[^}]*error: 'TypeError'/);
  else expect(failures()[0]).toContain("kind=crash page=/c/:channel error=TypeError");
  const response = await report, request = response.request();
  expect(response.status()).toBe(200);
  expect(await request.headerValue("referer")).toBeNull();
  expect(await request.headerValue("origin")).toBe(server.url);
  expect(reports).toBe(1);
  const build = await page.locator('script[type="module"]').getAttribute("src");
  expect(build).toMatch(/^\/assets\/index-[\w-]{8}\.js$/);
  expect(request.postDataJSON()).toMatchObject({ build, page: "/c/:channel", version: "this", location: expect.stringMatching(/^\/assets\/[^/]+\.js:\d+:\d+$/) });
  await expect(main.getByRole("heading", { name: "general", level: 1 })).toBeVisible();
  await page.unroute(LIST);
  await button(page, "Try again").click();
  await expect(page.getByText("Hello")).toBeVisible();
  await expect(broken).toHaveCount(0);

  // The sidebar: the conversation is still there, and one can write.
  await page.route(BOOT, async (route) => {
    const response = await route.fetch(), boot = (await response.json()) as { channels: object[] };
    await route.fulfill({ response, json: { ...boot, channels: [...boot.channels, { ...boot.channels[0], id: 99, name: 5 }] } });
  });
  await page.goto("/c/1");
  await expect(broken).toBeVisible();
  await expect(main.getByRole("heading", { name: "Something broke here" })).toHaveCount(0);
  await main.getByRole("textbox").fill("Still here");
  await main.getByRole("textbox").press("Enter");
  await expect(main.getByText("Still here")).toBeVisible();
});

test("a page that is left while a part of it is on its way does not say that the part failed @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1"), asked = Promise.withResolvers<void>(), late = Promise.withResolvers<void>();
  await page.route(/\/assets\/Lists-/, async (route) => {
    asked.resolve();
    await late.promise;
    await route.continue().catch(() => {}); // nobody waits for it any more
  });
  await page.goto("/kit/lists", { waitUntil: "commit" }); // the page can wait with its `load` for the part that is held back
  await asked.promise;
  await page.goto("/c/1");
  await expect(box(page)).toBeVisible();
  late.resolve();
}); // and nothing on the console: `server` looks

test("leaving while a part of the app is on its way is no failure, and who stays still gets it @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists"), part = "**/assets/Settings*", system = page.getByRole("radio", { name: "System" });
  /** Holds back the next answer with the part. */
  const hold = async () => {
    const asked = Promise.withResolvers<Route>();
    await page.route(part, (route) => asked.resolve(route), { times: 1 });
    await page.goto("/settings", { waitUntil: "commit" }); // as above
    return asked.promise;
  };
  await hold();
  await page.goto("/"); // Safari gives up the part here; nothing may say that it broke, not on the console either
  await expect(home(page)).toBeVisible();

  const held = await hold();
  sanne.expectErrors(/^failed: .*Settings-/, /Failed to load resource|access control/); // the one that is cut off below
  let opened = 0;
  page.on("domcontentloaded", () => { opened++; });
  await page.evaluate(() => { dispatchEvent(new Event("beforeunload")); }); // as for a download
  await held.abort();
  await expect(system).toBeVisible({ timeout: 10_000 });
  expect(opened, "without a reload").toBe(0);

  // One can also have left before the part is asked for, here while the app still starts.
  const boot = Promise.withResolvers<void>(), booting = Promise.withResolvers<void>();
  await page.route("**/api/v1/client.boot", async (route) => { booting.resolve(); await boot.promise; await route.continue(); }, { times: 1 });
  await page.route(part, (route) => route.abort(), { times: 1 });
  await page.goto("/settings");
  await booting.promise;
  opened = 0;
  await page.evaluate(() => { dispatchEvent(new Event("beforeunload")); });
  boot.resolve();
  await expect(system).toBeVisible({ timeout: 10_000 });
  expect(opened, "without a reload").toBe(0);
});

test("a part of the app that is gone after an upgrade brings the new app", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  sanne.expectErrors(/404/, /import/);
  let opened = 0;
  page.on("domcontentloaded", () => { opened++; });
  await page.route("**/assets/Settings*", (route) => route.fulfill({ status: 404 }), { times: 1 });
  await page.goto("/settings");
  await expect(page.getByRole("radio", { name: "System" })).toBeVisible();
  expect(opened).toBe(2);
});

test("with the network gone the app stays, and goes on when it is back @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists"), context = page.context();
  sanne.expectErrors(/internet|connection|network|TLS handshake|INCOMPLETE_CHUNKED|import|module script|could not connect|WebKit encountered an internal error/i);
  const broken = page.getByRole("heading", { name: "Something broke here" }), system = page.getByRole("radio", { name: "System" });
  const opened = await documentLoads(page);
  const settings = async () => {
    await page.getByRole("button", { name: "Test", exact: true }).click();
    await page.getByRole("menuitem", { name: "Settings", exact: true }).click();
  };
  await page.goto("/");
  await expect(home(page)).toBeVisible();
  await context.setOffline(true);
  await settings();
  await expect(broken).toBeVisible();
  expect(await opened(), "without a network").toBe(1);
  await context.setOffline(false);
  await page.getByRole("link", { name: "Back to chat" }).click();
  await server.stop(); // the same when only the server is gone
  await settings();
  await expect(broken).toBeVisible();
  expect(await opened(), "without the server").toBe(1);
  await server.start();
  await button(page, "Try again").click();
  await expect(system).toBeVisible();
  expect(await opened(), "with the server back").toBe(1);
});

for (const [width, height] of [[1280, 900], [1280, 420], [390, 844], [390, 480]] as const) test(`toasts leave a dialog free, also below the bar: ${width}×${height}`, async ({ server }) => {
  const sanne = await server.setup(), { id: message_id } = await sanne.api("message.send", { channel: 1, text: "Lunch?" }), page = await sanne.open("/c/1"), context = page.context();
  for (const emoji of ["🎉", "👍", "👀"]) await sanne.api("message.react", { message_id, emoji });
  await page.setViewportSize({ width, height });
  sanne.expectErrors(/400/, /ERR_INTERNET_DISCONNECTED/, /ERR_CONNECTION_REFUSED/);
  const chips = page.getByRole("group", { name: "Reactions" }).getByRole("button", { name: /you reacted$/ }), toasts = page.locator("[data-slot=toast]").filter({ visible: true }), dialog = page.locator("[data-slot=dialog]");
  // What was pressed before the dialog opens is refused when it is there.
  let refuse: (() => void)[] = [], says = (n: number) => `The server is busy with number ${n}.`;
  await page.route("**/api/v1/message.unreact", async (route) => {
    const n = refuse.length + 1;
    await new Promise<void>((go) => refuse.push(go));
    await route.fulfill({ status: 400, json: { error: { code: "invalid", message: says(n) } } });
  });
  await expect(chips).toHaveCount(3);
  await page.waitForLoadState("networkidle");
  const edit = async () => {
    await page.getByRole("button", { name: "More", exact: true }).first().click();
    await page.getByRole("menuitem", { name: "Edit channel" }).click();
    await expect(dialog).toBeVisible();
  };
  await edit(); // it is there before the connection is gone
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await context.setOffline(true);
  await server.stop();
  await expect(page.getByText("Reconnecting…").or(page.getByText(/^Can’t reach moot/)).first()).toBeVisible({ timeout: 10_000 });

  /** Every toast is whole on the screen, and lies on nothing of the dialog, which is whole on the screen as well. */
  const free = async (what: string, texts: string[]) => {
    await expect(toasts, what).toHaveText(texts);
    await expect.poll(() => dialog.evaluate((el) => {
      const rect = (of: Element) => of.getBoundingClientRect(), popup = rect(el), wrong: string[] = [];
      // On a phone the palette is a page of its own: there it is about what is in it.
      const parts = popup.top <= 0 ? [...el.querySelectorAll("input, button, [role=option]")].filter((part) => part.checkVisibility()).map(rect) : [popup];
      if (popup.top < 0 || popup.bottom > innerHeight) wrong.push(`the dialog is at ${popup.top} to ${popup.bottom}`);
      for (const toast of document.querySelectorAll("[data-slot=toast]:not([data-limited])")) {
        const { top, bottom, left, right } = rect(toast);
        if (top < 0 || bottom > innerHeight) wrong.push(`a toast is at ${top} to ${bottom}`);
        for (const part of parts) if (part.top < bottom && part.bottom > top && part.left < right && part.right > left) wrong.push(`a toast at ${top} to ${bottom} lies on what is at ${part.top} to ${part.bottom}`);
      }
      return wrong;
    }), what).toEqual([]);
  };
  const phone = width < 700, opens: [string, () => Promise<void>][] = [
    ["a form", edit],
    ["the palette", () => page.keyboard.press("ControlOrMeta+K")],
    ["the shortcuts, which are long", () => page.keyboard.press("ControlOrMeta+/")],
  ];
  for (const [what, open] of opens) {
    refuse = [];
    for (let n = 1; n <= 3; n++) {
      await chips.first().click(); // it goes, or is not mine any more
      await expect.poll(() => refuse.length).toBe(n);
    }
    await open();
    await expect(dialog).toBeVisible();
    refuse[0]!();
    await free(`${what}, one toast`, [says(1)]);
    refuse[1]!();
    await free(`${what}, two`, [says(2), says(1)]); // or the third can be the first to come in
    refuse[2]!();
    await free(`${what}, three`, [says(3), says(2), says(1)]);
    if (what === "a form") await expect(dialog.getByRole("button", { name: "Save", exact: true })).toBeInViewport({ ratio: 1 });
    // Without the dialog they are back below the header, or the search box.
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    expect((await toasts.first().boundingBox())!.y).toBeGreaterThan(phone ? 50 : 52);
    for (const n of [3, 2, 1]) await toasts.filter({ hasText: says(n) }).getByRole("button", { name: "Close notice" }).click();
    await expect(page.locator("[data-slot=toast]")).toHaveCount(0);
  }

  // The same error again takes the place of the first one.
  says = () => "That didn’t work. Try again.";
  refuse = [];
  for (let n = 1; n <= 3; n++) {
    await chips.first().click();
    await expect.poll(() => refuse.length).toBe(n);
  }
  for (const [i, no] of refuse.entries()) { no(); await expect(chips).toHaveCount(i + 1); }
  await expect(page.locator("[data-slot=toast]")).toHaveText(["That didn’t work. Try again."]);
});

test.describe("with the demo team", () => {
  test.use({ serve: { kind: "team" } });
  test.beforeEach(({ context, server }) => signIn(context, server));

  for (const [width, height] of [[1280, 720], [390, 844]] as const) test(`toasts leave a dialog free in the server’s settings too: ${width}×${height}`, async ({ page, server, expectErrors }) => {
    expectErrors(/500/);
    await page.setViewportSize({ width, height });
    await page.route("**/api/v1/account.sign_in_link", (route) => route.fulfill({ status: 500, json: { error: { code: "internal", message: "no" } } }));
    await page.goto(`${server.url}/server/people`);
    await page.getByRole("button", { name: "More about Priya Nair" }).click();
    await page.getByRole("menuitem", { name: "Make a sign-in link" }).click();
    const dialog = page.locator("[data-slot=dialog]"), toast = page.locator("[data-slot=toast]");
    await dialog.getByRole("button", { name: "Create link" }).click();
    await expect(toast).toBeVisible();
    await expect.poll(async () => (await toast.boundingBox())!.y, "at the top of the window").toBe(8);
    await expect.poll(async () => { const { y, height } = (await toast.boundingBox())!; return (await dialog.boundingBox())!.y - y - height; }, "above the dialog").toBeGreaterThanOrEqual(0);
  });

  test("the workspace menu leads to settings and back, with the keyboard alone @webkit", async ({ page, server, browserName }) => {
    const tab = browserName === "webkit" ? "Alt+Tab" : "Tab"; // Safari's way to the buttons
    const { version } = JSON.parse((await server.cli(["server", "info", "--json"])).stdout);
    await page.goto("/");
    const workspace = page.getByRole("button", { name: "Stroopwafel Software" }), menu = page.getByRole("menu"), main = page.getByRole("main");
    await expect(home(page)).toBeVisible();
    await expect(page).toHaveTitle("(2) #general · Stroopwafel Software");
    await expect(box(page)).toBeFocused();
    await tabBack(page, workspace, tab);
    await page.keyboard.press("Enter");
    await expect(menu.getByRole("menuitem")).toHaveText([/^Canal Rowing Club/, /^Stroopwafel Software/, "Invite people", "Browse channels", "Settings", "Keyboard shortcuts", "New workspace", "Server settings"]);
    await expect(menu).toContainText(`moot ${version}`);
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    await expect(workspace).toBeFocused();

    await page.keyboard.press("Enter");
    await expect(menu.getByRole("menuitem", { name: "Canal Rowing Club" })).toBeFocused();
    for (let steps = 0; steps < 4; steps++) await page.keyboard.press("ArrowDown");
    await expect(menu.getByRole("menuitem", { name: "Settings", exact: true })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL(server.at("/settings/profile"));
    await expect(page).toHaveTitle("(2) Profile · Stroopwafel Software");
    await expect(menu).toHaveCount(0);
    await expect(main).toBeFocused(); // what was pressed is gone
    const first = page.getByRole("button", { name: "Change picture" });
    await expect(first).toBeVisible(); // it loads after the frame of the page
    await page.keyboard.press(tab);
    await expect(first).toBeFocused();
    for (const name of ["Workspace", "Who did what", "Webhooks", "Bots", "Invites", "People", "Access tokens", "Notifications", "Account", "Profile", "Back to chat"]) {
      await page.keyboard.press(`Shift+${tab}`);
      await expect(page.getByRole("link", { name })).toBeFocused();
    }
    await page.keyboard.press("Enter");
    await expect(home(page)).toBeVisible();
    await expect(box(page)).toBeFocused();
    await expect(main).toHaveAccessibleName("#general");
  });

  test("a press on the arrow back that began before the page was there counts, once @webkit", async ({ page }) => {
    await page.setViewportSize(PHONE);
    await page.goto("/nothing");
    await page.goto("/settings/people");
    const arrow = page.getByRole("button", { name: /^Back to/ });
    await expect(page.getByRole("heading", { name: "People" })).toBeVisible();
    const gate = Promise.withResolvers<void>();
    await page.route("**/api/v1/client.boot", async (route) => { await gate.promise; await route.continue(); });
    await page.goto("/settings");
    await expect(arrow).toBeVisible();
    await expect(page.getByRole("heading", { name: "Settings" })).toHaveCount(0); // the frame
    const { x, y, width, height } = (await arrow.boundingBox())!;
    await page.mouse.move(x + width / 2, y + height / 2);
    await page.mouse.down();
    gate.resolve();
    await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
    await page.mouse.up();
    await expect(page.getByRole("main", { name: "Stroopwafel Software" }).getByRole("link", { name: "general" })).toBeVisible();
    await page.goBack(); // it gave way once, and not to the page before as well
    await expect(page.getByRole("heading", { name: "People" })).toBeVisible();
  });

  test("a phone shows one pane at a time, and its back works @webkit", async ({ page, server }) => {
    const list = page.getByRole("main", { name: "Stroopwafel Software" }), general = list.getByRole("link", { name: "general" }), channel = home(page);
    const back = (name: string) => page.getByRole("button", { name }).click();
    await page.setViewportSize(PHONE);
    await page.goto("/");
    await expect(general).toBeVisible();
    await expect(page).toHaveURL(server.at("/"));
    await expect(page).toHaveTitle("(2) Stroopwafel Software");
    await general.click();
    await expect(box(page)).toBeFocused();
    await expect(page.getByRole("navigation")).toHaveCount(0);
    await back("Back to your conversations");
    await expect(general).toBeVisible();
    await page.goForward(); // the arrow went back, as the browser does
    await expect(channel).toBeVisible();
    await page.goBack();

    await page.getByRole("button", { name: "Stroopwafel Software" }).click();
    await page.getByRole("menuitem", { name: "Settings", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
    await expect(page.getByRole("navigation")).toHaveCount(0);
    await back("Back to chat");
    await expect(general).toBeVisible();
    await page.goForward();
    await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();

    await page.goto("/nothing");
    await page.goto("/settings"); // nothing of ours comes before it
    await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
    await back("Back to chat");
    await expect(general).toBeVisible();
    await page.goBack();
    await expect(page.getByRole("heading", { name: "This page doesn’t exist" })).toBeVisible();
    await expect(page.locator("[data-slot=page-header]")).toHaveText("Stroopwafel Software");
    await back("Back to chat");
    await expect(general).toBeVisible();

    // A window that becomes wide shows what a wide one has at this address.
    await page.setViewportSize({ width: 1100, height: 900 });
    await expect(channel).toBeVisible();
    await expect(page.getByRole("navigation")).toBeVisible();
  });

  test("the focus is not lost when the window crosses to the other layout", async ({ page }) => {
    await page.goto("/settings");
    const main = page.getByRole("main"), arrow = page.getByRole("button", { name: "Back to settings" });
    await expect(page.getByRole("radio", { name: "System" })).toBeVisible();
    await page.keyboard.press("Tab"); // nobody has pressed anything, so the page starts at its top
    await expect(page.getByRole("link", { name: "Back to chat" })).toBeFocused();
    await page.setViewportSize(PHONE);
    await expect(main).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(arrow).toBeFocused();
    await page.setViewportSize({ width: 1100, height: 900 });
    await expect(main).toBeFocused();
    // What is still there keeps it.
    await page.getByRole("radio", { name: "System" }).focus();
    await page.setViewportSize(PHONE);
    await expect(arrow).toBeVisible();
    await expect(page.getByRole("radio", { name: "System" })).toBeFocused();
  });

  test("Back closes what is open over the page first, and the page stays @webkit", async ({ page }) => {
    const website = page.getByRole("main", { name: "#website" }), ideas = page.getByRole("main", { name: "#ideas" }), row = (name: string) => page.getByRole("navigation").getByRole("link", { name, exact: true });
    await page.goto("/c/general");
    await row("website, 1 new for you").click();
    await expect(website).toBeVisible();
    await row("ideas").click();
    await expect(ideas).toBeVisible();
    const form = page.getByRole("dialog", { name: "New channel" }), address = page.url();
    await page.getByRole("navigation").getByRole("button", { name: "New channel" }).click();
    const field = form.getByRole("textbox", { name: "Name" });
    await expect(field).toBeFocused();
    await page.keyboard.type("plans");
    await expect(field).toHaveValue("plans");
    await page.evaluate(() => history.back());
    await expect(form).toHaveCount(0);
    await expect(page).toHaveURL(address);
    await expect(ideas).toBeVisible();
    await expect(page.getByRole("navigation").getByRole("button", { name: "New channel" })).toBeFocused();

    // The palette, and then nothing: each takes one Back.
    await page.keyboard.press("ControlOrMeta+k");
    await expect(page.getByRole("combobox")).toBeFocused();
    await page.evaluate(() => history.back());
    await expect(page.getByRole("combobox")).toHaveCount(0);
    await expect(page).toHaveURL(address);
    await page.goBack();
    await expect(website).toBeVisible();
    await page.goForward();
    await expect(ideas).toBeVisible();
  });

  test("on a phone Back closes a sheet first, and the next one leaves the page @webkit", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), page = await sanne.open("/", { size: "phone" }), menu = page.getByRole("menu");
    await page.getByRole("link", { name: "website, 1 new for you", exact: true }).tap();
    await expect(page.getByRole("main", { name: "#website" })).toBeVisible();
    await page.getByRole("button", { name: "More", exact: true }).tap();
    await expect(menu).toBeVisible();
    // Once one sees that it has closed, the browser is back at this page, and the next Back can come.
    expect(await page.evaluate(() => new Promise<string>((done) => {
      new MutationObserver(() => { if (!document.querySelector("[role=menu][data-open]")) done(location.pathname); }).observe(document.body, { subtree: true, childList: true, attributes: true });
      history.back();
    }))).toBe(`${server.workspace}/c/3`);
    await expect(menu).toHaveCount(0);
    await expect(page.getByRole("main", { name: "#website" })).toBeVisible();
    await page.goBack();
    await expect(page.getByRole("navigation")).toBeVisible();
    await sanne.close();
  });

  test("on the first page of a visit Back closes what is open too, and only the next one leaves moot @webkit", async ({ browser, server, page: desktop }) => {
    const sanne = new Person(browser, server, SANNE), phone = await sanne.open("/kit/foundations", { size: "phone" }), back = (page: Page) => page.evaluate(() => history.back());
    await phone.goto("/");
    const sheet = phone.getByRole("dialog", { name: "New message" }), to = sheet.getByRole("combobox");
    for (let times = 0; times < 2; times++) {
      await phone.getByRole("button", { name: "New message" }).tap();
      await to.fill("sam");
      await back(phone);
      await expect(sheet).toHaveCount(0);
      await expect(phone.getByRole("navigation")).toBeVisible();
    }
    await back(phone);
    await expect(phone).toHaveURL("/kit/foundations");
    await sanne.close();

    // Closed in another way, it takes no Back along. Nor does one that led to another page.
    await desktop.goto("/kit/foundations");
    await desktop.goto("/c/1");
    await expect(box(desktop)).toBeFocused(); // the keys do nothing before moot is there
    const palette = desktop.getByRole("combobox");
    await desktop.keyboard.press("ControlOrMeta+k");
    await expect(palette).toBeFocused();
    await back(desktop);
    await expect(palette).toHaveCount(0);
    await expect(desktop).toHaveURL(server.at("/c/1"));
    await desktop.keyboard.press("ControlOrMeta+k");
    await palette.fill("ideas");
    await expect(desktop.getByRole("option").and(desktop.locator("[data-highlighted]"))).toHaveText("ideas");
    await desktop.keyboard.press("Enter");
    await expect(desktop.getByRole("main", { name: "#ideas" })).toBeVisible();
    await back(desktop);
    await expect(desktop.getByRole("main", { name: "#general" })).toBeVisible();
    await desktop.getByRole("button", { name: "More", exact: true }).click();
    await expect(desktop.getByRole("menu")).toBeVisible();
    await desktop.keyboard.press("Escape");
    await expect(desktop.getByRole("menu")).toHaveCount(0);
    await back(desktop);
    await expect(desktop).toHaveURL("/kit/foundations");
  });

  test("a dialog stays, with what is typed in it, when the window crosses to the other layout @webkit", async ({ page }) => {
    await page.setViewportSize(PHONE);
    await page.goto("/");
    const form = page.getByRole("dialog", { name: "New channel" }), name = form.getByRole("textbox", { name: "Name" });
    await page.getByRole("button", { name: "New channel" }).click();
    await name.fill("plans");
    await page.setViewportSize({ width: 850, height: 400 });
    await expect(page.locator("[data-slot=composer]")).toBeAttached(); // behind it a wide window has a conversation
    await expect(name).toHaveValue("plans");
    await expect(name).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(form).toHaveCount(0);
    await expect(page.locator(":focus")).toBeVisible(); // what opened it is gone

    // A link that is shown only once.
    await page.getByRole("navigation").getByRole("button", { name: "Invite people" }).click();
    await page.getByRole("button", { name: "Create link" }).click();
    const link = page.getByRole("dialog", { name: "Invite people" }).getByRole("group", { name: "Invite link" }).locator("code"), made = await link.textContent();
    await page.setViewportSize(PHONE);
    await expect(page.locator("[data-slot=composer] textarea")).toBeVisible();
    await expect(link).toHaveText(made!);
  });

  test("a new message stays, with who was picked, when the window crosses to the other layout", async ({ page }) => {
    await page.setViewportSize(PHONE);
    await page.goto("/");
    const form = page.getByRole("dialog", { name: "New message" });
    await page.getByRole("button", { name: "New message" }).click();
    await expect(form.getByRole("combobox", { name: "To" })).toBeFocused();
    await page.keyboard.type("daan");
    await expect(page.getByRole("option", { name: "Daan Visser" })).toHaveAttribute("data-highlighted"); // Enter picks nobody who is not in sight
    await page.keyboard.press("Enter");
    await expect(form.getByRole("button", { name: "Remove Daan Visser" })).toBeVisible();
    await page.setViewportSize({ width: 900, height: 400 });
    await expect(page.locator("[data-slot=composer]")).toBeAttached(); // `/` has given way to a conversation
    await expect(page).toHaveURL(/\/c\/\d+$/);
    await expect(form.getByRole("button", { name: "Remove Daan Visser" })).toBeVisible();
  });

  test("settings are there at once when they are opened from the menu", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByRole("log").getByRole("article").last()).toBeVisible(); // the conversation says that it is loading too
    const file = page.waitForResponse("**/assets/Settings*");
    await page.getByRole("button", { name: "Stroopwafel Software" }).click();
    await (await file).finished();
    // Whether the page ever says that it is loading: nothing is. For how long says more of the machine than of the page.
    await page.evaluate(() => {
      const seen = window as { busy?: boolean };
      seen.busy = false;
      new MutationObserver(() => { seen.busy ||= document.querySelector("main [aria-busy=true]") !== null; }).observe(document.body, { childList: true, subtree: true });
    });
    await page.getByRole("menuitem", { name: "Settings", exact: true }).click();
    await expect(page.getByRole("radio", { name: "System" })).toBeVisible();
    await page.getByRole("link", { name: "Workspace" }).click();
    await expect(page.getByRole("textbox", { name: "Name" })).toBeFocused();
    expect(await page.evaluate(() => (window as { busy?: boolean }).busy)).toBe(false);
  });

  for (const path of ["/", "/c/general", "/channels", "/settings", "/settings/profile", "/settings/bots", "/settings/invites", "/settings/tokens", "/settings/webhooks", "/settings/workspace", "/nothing/here"]) test(`the three layouts hold, and the window itself never scrolls: ${path}`, async ({ page }) => {
    for (const [width, height] of [[1920, 1080], [1100, 900], [1099, 900], [700, 900], [699, 900], [390, 844], [320, 568], [844, 200]] as const) {
      await page.setViewportSize({ width, height });
      await page.goto(path);
      const main = page.getByRole("main"), at = `${path} at ${width}×${height}`;
      await expect(main).toBeVisible();
      await expect(page.locator("[aria-busy=true]")).toHaveCount(0);
      const { x, y, width: wide, height: high } = (await main.boundingBox())!, sidebar = await page.getByRole("navigation").count();
      if (width >= 700) expect([x, y, wide, high, sidebar], at).toEqual([256, 0, width - 256, height, 1]);
      else expect([x, y, wide, high, sidebar], at).toEqual([0, 0, width, height, path === "/" ? 1 : 0]);
      const { scrollWidth, scrollHeight } = await page.evaluate(() => ({ scrollWidth: document.documentElement.scrollWidth, scrollHeight: document.documentElement.scrollHeight }));
      expect([scrollWidth, scrollHeight], at).toEqual([width, height]);
      // The text of a field lies over the 1 px border of its box on purpose.
      expect(await main.evaluate((el) => [...el.querySelectorAll("div:not([data-slot=input])")].every((part) => part.scrollWidth <= part.clientWidth)), `${at}: nothing scrolls sideways`).toBe(true);
    }
  });
});
