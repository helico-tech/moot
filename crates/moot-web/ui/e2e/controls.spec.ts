import type { Locator, Page } from "@playwright/test";
import { expect, test } from "./fixtures";
import { SIZES } from "./person";

// How the controls of ui.md, section 4, behave, on the page that shows them all. How they look is in the pictures of `kit/controls`.

/** The sample of a control in this state, in this part of the page. */
const sample = (page: Page, part: string, state: string) =>
  page.locator("section", { has: page.getByRole("heading", { name: part, exact: true }) }).getByRole("listitem").filter({ hasText: new RegExp(`${state}$`) }).first();

const LINK = /^https:\/\/chat\.harbourbikes\.example\/invite#[\w-]+$/;
const selected = (page: Page) => page.evaluate(() => String(getSelection()));

test("a copy field copies, and says so for two seconds", async ({ page, server }) => {
  for (const address of [server.url, server.lanUrl]) { // with a clipboard, and on plain HTTP, where a browser has none
    await page.goto(`${address}/kit/controls`);
    const field = sample(page, "Copy field", "At rest"), status = page.getByRole("textbox", { name: "Status" });
    await status.fill("Something else"); // so that what is pasted below was copied here
    await status.press("ControlOrMeta+a");
    await status.press("ControlOrMeta+c");
    await field.getByRole("button", { name: "Copy" }).click();
    await expect(field.getByRole("button", { name: "Copied" })).toBeVisible();
    await status.fill("");
    await status.press("ControlOrMeta+v");
    await expect(status).toHaveValue(LINK);
    await expect(field.getByRole("button", { name: "Copy", exact: true })).toBeVisible();
  }
});

test("a copy field that may not copy selects the text and says which keys to press", async ({ page, server }) => {
  await page.goto(`${server.lanUrl}/kit/controls`);
  await page.evaluate(() => { document.execCommand = () => false; });
  const field = sample(page, "Copy field", "At rest"), button = field.getByRole("button");
  await button.click();
  await expect(button).toHaveText(/^Press (⌘C|Ctrl C)$/);
  expect(await selected(page)).toMatch(LINK);
  for (const [colorScheme, text, tint] of [["light", "rgb(30, 31, 36)", "0.12"], ["dark", "rgb(232, 233, 237)", "0.22"]] as const) { // --text on --selected
    await page.emulateMedia({ colorScheme });
    const look = await field.locator("code").evaluate((el) => { const { color, backgroundColor } = getComputedStyle(el, "::selection"); return [color, backgroundColor]; });
    expect(look, colorScheme).toEqual([text, expect.stringContaining(`/ ${tint})`)]);
  }
  await page.keyboard.press("ControlOrMeta+c");
  await expect(button).toHaveText("Copied");
});

test("on a touch screen there are no keys to press: it says to hold the text", async ({ browser, server, watch }) => {
  const context = await browser.newContext({ ...SIZES.phone, baseURL: server.url }), page = await context.newPage();
  watch.listen(context);
  await page.goto(`${server.lanUrl}/kit/controls`);
  await page.evaluate(() => { document.execCommand = () => false; });
  const button = sample(page, "Copy field", "At rest").getByRole("button");
  await button.tap();
  await expect(button).toHaveText("Hold to copy");
  expect(await selected(page)).toMatch(LINK);
  await context.close();
});

test("each press on Copy starts the two seconds again", async ({ page, server }) => {
  await page.clock.install({ time: 0 });
  await page.goto(`${server.lanUrl}/kit/controls`); // without a clipboard to wait for, the press is done when `click` is
  await page.clock.pauseAt(60_000);
  const button = sample(page, "Copy field", "At rest").getByRole("button");
  for (let press = 0; press < 2; press++) {
    await button.click();
    await expect(button).toHaveText("Copied");
    await page.clock.runFor(1500);
  }
  await expect(button).toHaveText("Copied");
  await page.clock.runFor(500);
  await expect(button).toHaveText("Copy");
});

test("an error belongs to its control", async ({ page }) => {
  await page.goto("/kit/controls");
  for (const [part, state, role, error] of [
    ["Input", "Prefix, error", "textbox", "There is already a channel called #website."],
    ["Password input", "lg, error", "textbox", "Use at least 10 characters."],
    ["Text area", "Error", "textbox", "Use at most 300 characters."],
    ["Select", "Error", "combobox", "Pick a role."],
    ["Check box", "Error", "checkbox", "Pick at least one."],
    ["Radio group", "Error", "radiogroup", "Pick one."],
    ["Segmented", "Error", "radiogroup", "Pick one."],
  ] as const) {
    const control = sample(page, part, state).getByRole(role);
    await expect(control, part).toHaveAccessibleDescription(error);
    await expect(control, part).toHaveAttribute("aria-invalid", "true");
  }
  await expect(sample(page, "Input", "Prefix, hint").getByRole("textbox")).toHaveAccessibleDescription("You sign in with it, and people use it to mention you: @mia");
});

test("with the system's own colours one still sees what is on, chosen and done", async ({ page }) => {
  await page.emulateMedia({ forcedColors: "active" });
  await page.goto("/kit/controls");
  const ground = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  const css = (at: Locator, of: "backgroundColor" | "borderTopColor" | "borderTopWidth", part?: string) => at.evaluate((el, [of, part]) => getComputedStyle(el, part)[of], [of, part] as const);
  const colour = (at: Locator) => css(at, "backgroundColor");
  const hasEdge = async (at: Locator, what: string, part?: string) => {
    expect(await css(at, "borderTopWidth", part), what).not.toBe("0px"); // without one, its colour is that of the text
    expect(await css(at, "borderTopColor", part), what).not.toBe(ground);
  };

  const switches = page.getByRole("switch");
  await expect(switches.first()).toBeVisible(); // `all` does not wait for the page
  for (const toggle of await switches.all()) {
    await hasEdge(toggle, "the edge of a switch");
    expect(await colour(toggle.locator("> span")), "its thumb").not.toBe(await colour(toggle));
  }
  const radio = sample(page, "Radio group", "In a field").getByRole("radio", { checked: true });
  expect(await colour(radio.locator("> span")), "the dot of a radio").not.toBe(await colour(radio));
  const segments = sample(page, "Segmented", "At rest");
  await hasEdge(segments.getByRole("radio", { checked: true }), "the edge of the chosen segment", "::after");
  const line = page.getByRole("progressbar", { name: "Uploading photo.png" }).locator("> div");
  expect(await colour(line), "the line of a progress").not.toBe(ground);
  expect(await colour(line.locator("> *")), "what is done of it").not.toBe(await colour(line));
});

test("the button in a field that is disabled does nothing @webkit", async ({ page }) => {
  await page.goto("/kit/controls");
  const search = sample(page, "Input", "Search, disabled"), clear = search.locator("[data-slot=icon-button]");
  await clear.click({ force: true });
  await expect(search.getByRole("textbox")).toHaveValue("invoice");
  await clear.focus();
  await expect(clear).not.toBeFocused();

  const password = sample(page, "Password input", "Disabled"), eye = password.locator("[data-slot=icon-button]");
  await eye.click({ force: true });
  await expect(password.locator("input")).toHaveAttribute("type", "password");
  await eye.focus();
  await expect(eye).not.toBeFocused();
});

test("every control works with the keyboard alone", async ({ page }) => {
  await page.goto("/kit/controls");
  const keys = page.keyboard;

  const box = sample(page, "Check box", "At rest").getByRole("checkbox");
  await box.focus();
  await keys.press("Space");
  await expect(box).toBeChecked();

  const privately = sample(page, "Switch", "At rest").getByRole("switch");
  await privately.focus();
  await keys.press("Space");
  await expect(privately).toBeChecked();

  const notify = sample(page, "Radio group", "In a field").getByRole("radiogroup", { name: "Notify me about" });
  await notify.getByRole("radio", { name: "Mentions, direct messages and my threads" }).focus();
  await keys.press("ArrowDown");
  await expect(notify.getByRole("radio", { name: "Every message" })).toBeChecked();
  await expect(notify.getByRole("radio", { name: "Every message" })).toHaveAccessibleDescription("Also from channels where nobody writes to you.");

  const theme = page.getByRole("radiogroup", { name: "Theme" });
  await theme.getByRole("radio", { name: "System" }).focus();
  await keys.press("ArrowRight");
  await expect(theme.getByRole("radio", { name: "Light" })).toBeChecked();
  await keys.press("Tab"); // the group is one stop
  await expect(theme.getByRole("radio", { name: "Dark" })).not.toBeFocused();

  const role = sample(page, "Select", "Nothing picked").getByRole("combobox", { name: "Role" });
  await role.focus();
  await keys.press("Enter");
  await expect(page.getByRole("option", { name: "Owner" })).toBeDisabled();
  await expect(page.getByRole("option", { name: "Member" })).toBeFocused(); // before that, the arrow goes to the first one
  await keys.press("ArrowDown");
  await keys.press("Enter");
  await expect(role).toHaveText("Admin");
  await expect(role).toBeFocused();

  const search = sample(page, "Input", "Search, filled").getByRole("textbox", { name: "Search" });
  await search.focus();
  await keys.press("Tab");
  await keys.press("Enter"); // on "Clear"
  await expect(search).toHaveValue("");
  await expect(search).toBeFocused();
});

test("a press on the label of a field gives its control the focus, and changes nothing @webkit", async ({ page }) => {
  await page.goto("/kit/controls");
  await sample(page, "Input", "At rest").getByText("Your name").click();
  await expect(sample(page, "Input", "At rest").getByRole("textbox")).toBeFocused();

  const role = sample(page, "Select", "At rest");
  await role.getByText("Role", { exact: true }).click();
  await expect(role.getByRole("combobox")).toBeFocused();
  await expect(page.getByRole("listbox")).toHaveCount(0);

  const theme = page.getByRole("radiogroup", { name: "Theme" }), dark = theme.getByRole("radio", { name: "Dark" });
  await dark.click();
  await page.getByText("Theme", { exact: true }).click();
  await expect(dark).toBeFocused();
  await expect(dark).toBeChecked();
});

test("a password can be read and hidden again @webkit", async ({ page }) => {
  await page.goto("/kit/controls");
  const field = sample(page, "Password input", "md"), password = field.getByRole("textbox", { name: "Current password" });
  await expect(password).toHaveAttribute("type", "password");
  await field.getByRole("button", { name: "Show password" }).click();
  await expect(password).toHaveAttribute("type", "text");
  await field.getByRole("button", { name: "Hide password" }).click();
  await expect(password).toHaveAttribute("type", "password");
});

test("a list is as wide as its select, and picks with the mouse @webkit", async ({ page }) => {
  await page.goto("/kit/controls");
  const role = sample(page, "Select", "At rest").getByRole("combobox", { name: "Role" });
  await role.click();
  const [list, control] = [await page.getByRole("listbox").locator("..").boundingBox(), await role.boundingBox()];
  expect(list!.width).toBeCloseTo(control!.width, 0);
  await page.getByRole("option", { name: "Admin" }).click();
  await expect(role).toHaveText("Admin");
});

test("a button that is disabled or busy can have the focus, so that a tooltip can say why, and does nothing", async ({ page }) => {
  await page.goto("/kit/controls");
  for (const state of ["At rest", "Disabled", "Loading"]) {
    const button = sample(page, "Button", state).getByRole("button", { name: "Create channel" });
    await button.focus();
    await expect(button).toBeFocused();
    await expect(button).toBeEnabled({ enabled: state === "At rest" });
    // Whether a press goes through: a form that the button sends would be sent.
    const through = await button.evaluate((el) => el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true })));
    expect(through).toBe(state === "At rest");
  }
});

test("a tooltip waits 400 ms, and none between two controls", async ({ page }) => {
  await page.clock.install({ time: 0 });
  await page.goto("/kit/controls");
  await page.clock.pauseAt(60_000);
  const send = sample(page, "Icon button", "At rest").getByRole("button"), next = sample(page, "Icon button", "Hover").getByRole("button");
  const tip = page.locator("[data-slot=tooltip]").filter({ hasText: "Send" });
  await send.hover();
  await page.clock.runFor(390);
  await expect(tip).toHaveCount(0);
  await page.clock.runFor(20);
  await expect(tip).toBeVisible();
  await next.hover();
  await page.clock.runFor(20);
  await expect(next).toHaveAttribute("data-popup-open");
});

test("a tooltip comes with the mouse and the keyboard, and not with a finger", async ({ page, browser, server }) => {
  await page.goto("/kit/controls");
  const tip = page.locator("[data-slot=tooltip]").filter({ hasText: "Add an emoji" });
  const button = page.getByRole("button", { name: "Add an emoji" });
  await button.hover();
  await expect(tip).toBeVisible();
  await page.mouse.move(0, 0);
  await expect(tip).toBeHidden();
  await page.getByRole("textbox", { name: "Status" }).focus();
  await page.keyboard.press("Tab");
  await expect(tip).toBeVisible();

  const phone = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, reducedMotion: "reduce" });
  const page2 = await phone.newPage();
  await page2.goto(`${server.url}/kit/controls`);
  await page2.getByRole("button", { name: "Add an emoji" }).tap();
  await expect(page2.getByRole("button", { name: "Add an emoji" })).toBeFocused();
  await expect(page2.locator("[data-slot=tooltip]").filter({ hasText: "Add an emoji" })).toHaveCount(0);
  await phone.close();
});
