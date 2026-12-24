import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

// The frame around every screen (ui.md, sections 3 and 5.2). How it looks is in the pictures of `home`, `settings` and `not-found`.

const LIGHT = "rgb(255, 255, 255)", DARK = "rgb(25, 26, 30)"; // --bg
const PHONE = { width: 390, height: 844 };
const ground = (page: Page) => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
const barColours = (page: Page) => page.locator("meta[name=theme-color]").evaluateAll((metas) => metas.map((meta) => meta.getAttribute("content")));
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const home = (page: Page) => page.getByRole("heading", { name: "moot is running", level: 1 });

test("E0-08 the theme follows the system, or the choice", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/settings");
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

test("the theme can be chosen where the browser keeps nothing", async ({ page }) => {
  await page.addInitScript(() => Object.defineProperty(window, "localStorage", { get: () => { throw new DOMException("no", "SecurityError"); } }));
  await page.goto("/settings");
  await page.getByRole("radio", { name: "Dark" }).click();
  await expect(page.getByRole("radio", { name: "Dark" })).toBeChecked();
  expect(await ground(page)).toBe(DARK);
});

test("E0-10 an unknown address has a way home", async ({ page }) => {
  const lost = page.getByRole("main").getByRole("heading", { name: "This page doesn’t exist", level: 1 });
  expect((await page.goto("/nothing/here.there"))?.status()).toBe(200);
  await expect(lost).toBeVisible();
  await page.reload();
  await expect(lost).toBeVisible();
  await page.getByRole("button", { name: "Go to your messages" }).click();
  await expect(home(page)).toBeVisible();
  await expect(page).toHaveURL("/");
  await page.goBack();
  await expect(lost).toBeVisible();

  const api = await page.request.post("/api/nothing");
  expect([api.status(), (await api.json()).error.code]).toEqual([404, "not_found"]);
});

test("the sidebar has the name of the workspace, or moot's own", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("navigation").getByRole("button", { name: "moot", exact: true })).toBeVisible();
  await expect(page).toHaveTitle("moot");
});

test("a part of the app that does not load says so in its pane, and the rest works on @webkit", async ({ page, expectErrors }) => {
  expectErrors(/502/, /import|module script/i);
  const part = "**/assets/Settings*", main = page.getByRole("main"), broken = main.getByRole("heading", { name: "Something broke here", level: 2 });
  let opened = 0;
  page.on("domcontentloaded", () => { opened++; });
  await page.route(part, (route) => route.fulfill({ status: 502 }));
  await page.goto("/");
  await page.getByRole("button", { name: "moot", exact: true }).click();
  await page.getByRole("menuitem", { name: "Settings" }).click();
  await expect(broken).toBeVisible();
  await expect(main.getByRole("heading", { name: "Settings", level: 1 })).toBeVisible();
  expect(opened, "one reload, in case the server has a newer app").toBe(2);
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
  expect(opened, "and no other").toBe(3);
});

test("a part of the app that is gone after an upgrade brings the new app", async ({ page, expectErrors }) => {
  expectErrors(/404/, /import/);
  let opened = 0;
  page.on("domcontentloaded", () => { opened++; });
  await page.route("**/assets/Settings*", (route) => route.fulfill({ status: 404 }), { times: 1 });
  await page.goto("/settings");
  await expect(page.getByRole("radio", { name: "System" })).toBeVisible();
  expect(opened).toBe(2);
});

test("with the network gone the app stays, and goes on when it is back @webkit", async ({ page, context, server, expectErrors }) => {
  expectErrors(/internet|connection|network|import|module script|could not connect|WebKit encountered an internal error/i);
  const broken = page.getByRole("heading", { name: "Something broke here" }), system = page.getByRole("radio", { name: "System" });
  let opened = 0;
  page.on("domcontentloaded", () => { opened++; });
  const settings = async () => {
    await page.getByRole("button", { name: "moot", exact: true }).click();
    await page.getByRole("menuitem", { name: "Settings" }).click();
  };
  await page.goto("/");
  await expect(home(page)).toBeVisible();
  await context.setOffline(true);
  await settings();
  await expect(broken).toBeVisible();
  await context.setOffline(false);
  await page.getByRole("link", { name: "Back to chat" }).click();
  await server.stop(); // the same when only the server is gone
  await settings();
  await expect(broken).toBeVisible();
  await server.start();
  await button(page, "Try again").click();
  await expect(system).toBeVisible();
  expect(opened).toBe(1);
});

test.describe("with the demo team", () => {
  test.use({ serve: { kind: "team" } });

  test("the workspace menu leads to settings and back, with the keyboard alone @webkit", async ({ page, server, browserName }) => {
    const tab = browserName === "webkit" ? "Alt+Tab" : "Tab"; // Safari's way to the buttons
    const { version } = JSON.parse((await server.cli(["server", "info", "--json"])).stdout);
    await page.goto("/");
    const workspace = page.getByRole("button", { name: "Harbour Bikes" }), menu = page.getByRole("menu"), main = page.getByRole("main");
    await expect(workspace).toBeVisible();
    await expect(page).toHaveTitle("Harbour Bikes");
    await page.keyboard.press(tab);
    await expect(workspace).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(menu.getByRole("menuitem")).toHaveText(["Settings"]);
    await expect(menu).toContainText(`moot ${version}`);
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    await expect(workspace).toBeFocused();

    await page.keyboard.press("Enter");
    await expect(menu.getByRole("menuitem", { name: "Settings" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL("/settings");
    await expect(page).toHaveTitle("Settings · Harbour Bikes");
    await expect(menu).toHaveCount(0);
    await expect(main).toBeFocused(); // what was pressed is gone
    const system = page.getByRole("radio", { name: "System" });
    await expect(system).toBeVisible(); // it loads after the frame of the page
    await page.keyboard.press(tab);
    await expect(system).toBeFocused();
    await page.keyboard.press(`Shift+${tab}`);
    await expect(page.getByRole("link", { name: "Back to chat" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(home(page)).toBeVisible();
    await expect(main).toBeFocused();
    await expect(main).toHaveAccessibleName("Harbour Bikes");
  });

  test("a phone shows one pane at a time, and its back works @webkit", async ({ page }) => {
    await page.setViewportSize(PHONE);
    await page.goto("/");
    await page.getByRole("button", { name: "Harbour Bikes" }).click();
    await page.getByRole("menuitem", { name: "Settings" }).click();
    await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
    await expect(page.getByRole("navigation")).toHaveCount(0);
    await page.goBack();
    await expect(home(page)).toBeVisible();
    await page.goForward();
    await page.getByRole("button", { name: "Back to chat" }).click();
    await expect(home(page)).toBeVisible();
    await expect(page.getByRole("button", { name: "Harbour Bikes" })).toBeVisible();
    await page.goForward(); // the arrow went back, as the browser does
    await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();

    await page.goto("/nothing");
    await page.goto("/settings"); // nothing of ours comes before it
    await page.getByRole("button", { name: "Back to chat" }).click();
    await expect(home(page)).toBeVisible();
    await page.goBack();
    await expect(page.getByRole("heading", { name: "This page doesn’t exist" })).toBeVisible();
    await expect(page.locator("[data-slot=page-header]")).toHaveText("Harbour Bikes");
    await page.getByRole("button", { name: "Back to chat" }).click();
    await expect(home(page)).toBeVisible();
  });
});

test("the three layouts hold, and the window itself never scrolls", async ({ page }) => {
  for (const path of ["/", "/settings", "/nothing/here"]) {
    await page.goto(path);
    const main = page.getByRole("main");
    await expect(main).toBeVisible();
    for (const [width, height] of [[1920, 1080], [1100, 900], [1099, 900], [700, 900], [699, 900], [390, 844], [320, 568], [844, 200]] as const) {
      await page.setViewportSize({ width, height });
      const at = `${path} at ${width}×${height}`, box = (await main.boundingBox())!, sidebar = await page.getByRole("navigation").count();
      if (width >= 700) expect([box.x, box.y, box.width, box.height], at).toEqual([256, 0, width - 256, height]);
      else if (path === "/") expect([box.x, box.y, box.width, box.height, sidebar], at).toEqual([0, 52, width, height - 52, 1]);
      else expect([box.x, box.y, box.width, box.height, sidebar], at).toEqual([0, 0, width, height, 0]);
      const { scrollWidth, scrollHeight } = await page.evaluate(() => ({ scrollWidth: document.documentElement.scrollWidth, scrollHeight: document.documentElement.scrollHeight }));
      expect([scrollWidth, scrollHeight], at).toEqual([width, height]);
      expect(await main.evaluate((el) => [...el.querySelectorAll("div")].every((part) => part.scrollWidth <= part.clientWidth)), `${at}: nothing scrolls sideways`).toBe(true);
    }
  }
});
