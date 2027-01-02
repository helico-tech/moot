import type { Page } from "@playwright/test";
import { box, message, send, tabBack } from "./chat";
import { expect, SIGNED_OUT_ON_RESET, test } from "./fixtures";
import { callerOf, SANNE, Person, signIn } from "./person";

/* Everything without a mouse: docs/design/ui.md, sections 5.12 and 7. */

const palette = (page: Page) => page.getByRole("dialog", { name: "Jump to or search" });
const rows = (page: Page) => palette(page).getByRole("option");
const heading = (page: Page, name: string) => page.getByRole("heading", { name, exact: true });
const voice = (page: Page, how: "polite" | "assertive") => page.locator(`[data-slot=voice][aria-live=${how}]`);

test("E1-17 keyboard only @webkit", async ({ page, context, server }) => {
  const sanne = await server.setup(), keys = page.keyboard;
  await sanne.api("channel.create", { name: "random", topic: "" });
  await signIn(context, server, sanne);
  await page.goto("/");
  await expect(box(page)).toBeFocused();

  await keys.press("ControlOrMeta+k");
  await expect(page.getByRole("combobox", { name: "Jump to or search" })).toBeFocused();
  await keys.press("Escape");
  await expect(palette(page)).toHaveCount(0);
  await expect(box(page)).toBeFocused();

  await keys.press("ControlOrMeta+k");
  await keys.type("ran");
  await expect(rows(page)).toHaveText(["random", "Search messages for “ran”"]);
  await keys.press("Enter");
  await expect(palette(page)).toHaveCount(0);
  await expect(box(page, "random")).toBeFocused();
  await keys.type("Without a mouse");
  await keys.press("Enter");
  await expect(message(page, "Without a mouse")).toBeVisible();

  // A dialog that the palette opens gives the focus back to the box.
  const dialog = page.getByRole("dialog", { name: "New channel" });
  const newChannel = async () => {
    await keys.press("ControlOrMeta+k");
    await keys.type("new ch");
    await keys.press("Enter");
    await expect(palette(page)).toHaveCount(0);
    await expect(dialog.getByRole("textbox", { name: "Name" })).toBeFocused();
  };
  await newChannel();
  await keys.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(box(page, "random")).toBeFocused();
  await newChannel();
  await keys.type("plans");
  await keys.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(box(page, "plans")).toBeFocused();

  await keys.press("ControlOrMeta+/");
  await expect(heading(page, "Keyboard shortcuts")).toBeVisible();
  await keys.press("Escape");
  await expect(heading(page, "Keyboard shortcuts")).toHaveCount(0);
  await expect(box(page, "plans")).toBeFocused();
});

test("what is typed right behind the keys of the palette is in its field @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  await expect(box(page)).toBeFocused();
  const has = await page.evaluate(async () => {
    const apple = /Mac/.test(navigator.platform);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", metaKey: apple, ctrlKey: !apple }));
    await new Promise((then) => { const { port1, port2 } = new MessageChannel(); port1.onmessage = then; port2.postMessage(0); }); // before the next frame
    return document.activeElement?.getAttribute("role");
  });
  expect(has).toBe("combobox");
});

test("Esc gives the focus to the page when the box that had it before the palette is gone", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "money", kind: "private" });
  await sanne.api("channel.add_member", { channel: id, user: "ben" });
  const page = await ben.open(`/c/${id}`);
  await expect(box(page, "money")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+k");
  await expect(palette(page)).toBeVisible();
  await sanne.api("channel.remove_member", { channel: id, user: "ben" });
  await expect(page.locator('textarea[aria-label="Message #general"]')).toBeAttached(); // behind the palette, which stays
  await expect(palette(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(palette(page)).toHaveCount(0);
  await expect(box(page)).toBeFocused();
});

test("new messages, a failure and the connection are said to who hears the page", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("message.send", { channel: 1, text: "from before" });
  const page = await ben.open("/");
  await expect(message(page, "from before")).toBeVisible();
  await page.clock.install();
  await sanne.api("message.send", { channel: 1, text: "can you check the numbers" });
  await expect(voice(page, "polite")).toHaveText("Sanne de Vries: can you check the numbers");
  await page.clock.runFor(5_000);
  expect(await voice(page, "polite").textContent()).toBe(""); // it goes again, or one would come upon it later
  await send(page, "my own");
  for (let n = 1; n <= 4; n++) await sanne.api("message.send", { channel: 1, text: `number ${n}` });
  await expect(voice(page, "polite")).toHaveText("4 new messages");

  ben.expectErrors(/500/, /ERR_CONNECTION_REFUSED/);
  await page.route("**/api/v1/message.send", (route) => route.fulfill({ status: 500 }));
  await send(page, "lost");
  await expect(voice(page, "assertive")).toHaveText("Message not sent");
  await page.clock.runFor(5_000);
  expect(await voice(page, "assertive").textContent()).toBe("");
  await page.waitForLoadState("networkidle");
  await server.stop();
  await expect(voice(page, "assertive")).toHaveText("Connection lost", { timeout: 10_000 });
  await server.start();
  await expect(voice(page, "assertive")).toContainText("Connected", { timeout: 15_000 });
});

test("the keys that work everywhere work from Send too, while there is nothing to send @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/"), send = page.getByRole("button", { name: "Send", exact: true });
  await expect(box(page)).toBeFocused();
  await send.focus();
  await expect(send).toBeDisabled();
  await page.keyboard.press("ControlOrMeta+k");
  await expect(palette(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(send).toBeFocused();
  for (const key of ["Enter", "Space"]) await page.keyboard.press(key);
  await expect(page.getByRole("article")).toHaveCount(0);
  await page.keyboard.press("F6");
  await expect(page.getByRole("navigation").locator(":focus")).toBeVisible();
});

test("while messages keep coming, who hears the page is told in between", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/");
  await expect(box(page)).toBeFocused();
  // Never as much as half a second without another one.
  await expect(async () => {
    await sanne.api("message.send", { channel: 1, text: "one more" });
    expect(await voice(page, "polite").textContent()).toMatch(/new messages|Sanne de Vries: one more/);
  }).toPass({ intervals: [200], timeout: 10_000 });
});

test.describe("with the demo team", () => {
  test.use({ serve: { kind: "team" } });
  test.beforeEach(({ context, server }) => signIn(context, server));

  test("the palette finds channels and actions, best match first, and says when there is nothing", async ({ page, context, server, expectErrors }) => {
    await page.goto("/");
    const keys = page.keyboard, field = page.getByRole("combobox", { name: "Jump to or search" }), ready = rows(page).and(page.locator("[data-highlighted]"));
    await expect(box(page)).toBeFocused();
    await page.getByRole("button", { name: "Jump to or search" }).click();
    await expect(field).toBeFocused();
    await expect(palette(page).getByRole("group")).toHaveCount(3);
    await expect(palette(page).getByRole("group", { name: "Unread" }).getByRole("option")).toHaveText([/website/, /Daan Visser/, /deploys/]); // the newest message first
    await expect(palette(page).getByRole("group", { name: "Recent" }).getByRole("option", { name: "random" })).toHaveCount(1); // of that one she hears nothing
    for (const name of ["website", "Daan Visser", "deploys"]) await expect(palette(page).getByRole("group", { name: "Recent" }).getByRole("option", { name })).toHaveCount(0);
    await expect(palette(page).getByRole("group", { name: "Recent" }).getByRole("option", { name: "general" })).toHaveCount(0); // one is there
    await expect(palette(page).getByRole("group", { name: "Actions" }).getByRole("option")).toHaveText([/New message/, /New channel/, /Browse channels/, /Invite people/, /^People/, /Notifications/, /Settings/, /Keyboard shortcuts/, /light theme/, /dark theme/, /Sign out/]);
    await keys.type("dEp");
    await expect(rows(page)).toHaveText([/^deploys$/, /Deploys/, "Search messages for “dEp”"]);
    await expect(rows(page).first().locator("b")).toHaveText("dep");
    await field.fill("b"); // those after the first have it, and do not start with it
    await expect(rows(page)).toHaveText([/Bram Jansen@bram/, /Deploys/, /Jeroen van Oldenbarnevelt-Hoogendoorn/, /Priya Nair, Bram Jansen/, "website", /Browse channels/, /Keyboard shortcuts/, "Search messages for “b”"]);
    await field.fill("desi"); // a public one that Sanne is not in
    await expect(rows(page)).toHaveText(["design", "Search messages for “desi”"]);
    await field.fill("hack"); // archived
    await expect(rows(page)).toHaveText(["Search messages for “hack”"]);
    await expect(ready).toHaveCount(1); // Enter goes there
    await field.fill("?"); // punctuation counts when there is nothing else
    await expect(rows(page)).toHaveText(["Search messages for “?”"]);
    await field.fill("-");
    await expect(rows(page)).toHaveText([/^customer-support/, /Deploys/, /Jeroen van Oldenbarnevelt-Hoogendoorn/, "Search messages for “-”"]);
    await palette(page).getByRole("button", { name: "Clear" }).click();
    await expect(field).toHaveValue("");
    await expect(field).toBeFocused();
    await field.fill("#");
    await expect(palette(page).getByRole("group")).toHaveCount(2); // the channels, and the search

    // Each opening starts anew, and the box has the focus again.
    await keys.press("Escape");
    await expect(palette(page)).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Jump to or search" })).toBeFocused();
    await keys.press("ControlOrMeta+k");
    await expect(field).toHaveValue("");
    await expect(ready).toHaveCount(1);
    await keys.press("ControlOrMeta+k"); // and the same keys close it
    await expect(palette(page)).toHaveCount(0);

    const does = async (text: string) => { await keys.press("ControlOrMeta+k"); await field.fill(text); await expect(ready).toHaveText(new RegExp(text)); await keys.press("Enter"); await expect(palette(page)).toHaveCount(0); };
    await does("dark theme");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await does("Settings");
    await expect(heading(page, "On this device")).toBeVisible();
    await expect(page.getByRole("main")).toBeFocused(); // and not its first control
    await does("Browse channels");
    await expect(page).toHaveURL(server.at("/channels"));
    await expect(page.getByRole("main")).toBeFocused();
    await does("Browse channels"); // from itself
    await expect(page.getByRole("main")).toBeFocused();
    // A dialog gives it back as it was: to all of the page.
    const gives = async (name: string) => {
      await expect(page.getByRole("dialog", { name })).toBeVisible();
      await keys.press("Escape");
      await expect(page.getByRole("dialog")).toHaveCount(0);
      await expect(page.getByRole("main")).toBeFocused();
    };
    await keys.press("ControlOrMeta+/");
    await gives("Keyboard shortcuts");
    for (const name of ["Invite people", "New channel"]) { await does(name); await gives(name); }
    await does("design"); // no box to write in
    await expect(page.getByRole("main", { name: "#design" })).toBeFocused();
    await does("Invite people");
    await expect(page.getByRole("dialog", { name: "Invite people" })).toBeVisible();
    await keys.press("ControlOrMeta+k"); // nothing opens over a dialog
    await expect(palette(page)).toHaveCount(0);
    await keys.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0); // until it is gone it is still a dialog
    await does("general"); // from another page
    await expect(box(page)).toBeFocused();
    await does("general"); // and from itself
    await expect(box(page)).toBeFocused();
    // Nothing had the focus: the page has it then, and not the link that skips to it.
    for (const name of ["Invite people", "New channel"]) {
      await box(page).blur();
      await does(name);
      await expect(page.getByRole("dialog", { name })).toBeVisible();
      await keys.press("Escape");
      await expect(page.getByRole("dialog")).toHaveCount(0);
      await expect(box(page)).toBeFocused();
    }
    await does("shortcuts");
    await expect(page.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeFocused(); // nothing in it to type in, and the ✕ would show its tooltip
    await page.goBack();
    await expect(heading(page, "Keyboard shortcuts")).toHaveCount(0);
    expectErrors(SIGNED_OUT_ON_RESET);
    await does("Sign out");
    await expect(page).toHaveURL("/login");
    expect((await context.cookies()).length).toBe(0);
  });

  test("the keys go from conversation to conversation, and Esc to the newest message", async ({ page }) => {
    await page.goto("/");
    const keys = page.keyboard, title = page.getByRole("main");
    await expect(box(page)).toBeFocused();
    const names = await page.getByRole("group", { name: "Channels" }).getByRole("link").allTextContents(); // not before they are there
    await box(page).fill("half a message");
    await keys.press("Alt+ArrowUp");
    await expect(title).toHaveAccessibleName("#deploys");
    await expect(box(page, "deploys")).toBeFocused();
    await keys.press("Alt+ArrowDown");
    await expect(box(page)).toHaveValue("half a message");
    await keys.press("Alt+ArrowUp");
    await expect(title).toHaveAccessibleName("#deploys");
    for (let n = 0; n < names.length; n++) await keys.press("Alt+ArrowUp"); // it stops at the first
    await expect(page.getByRole("navigation").getByRole("link").first()).toHaveAttribute("aria-current", "page");
    await page.goto("/settings");
    await expect(page.getByRole("radio", { name: "System" })).toBeVisible();
    await keys.press("Alt+ArrowDown");
    await expect(page.getByRole("navigation").getByRole("link").first()).toHaveAttribute("aria-current", "page");

    await page.goto("/c/general");
    const latest = page.getByRole("button", { name: "Jump to latest" });
    await expect(box(page)).toBeFocused();
    await expect(page.getByRole("log").getByRole("article").last()).toBeInViewport();
    await page.getByRole("log").evaluate((el) => { el.scrollTop = el.scrollHeight / 2; });
    await expect(latest).toBeVisible();
    await page.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
    await expect(page.getByRole("menu")).toBeVisible();
    await keys.press("ControlOrMeta+k"); // nor over a menu
    await keys.press("Escape"); // closes that and nothing else
    await expect(page.getByRole("menu")).toHaveCount(0);
    await expect(palette(page)).toHaveCount(0);
    await expect(latest).toBeVisible();
    await keys.press("Escape");
    await expect(latest).toHaveCount(0);
  });

  test("Esc on an old message goes to the newest, and takes the focus along when that has to be loaded", async ({ page, server }) => {
    const { items: [{ id } = { id: 0 }] } = await callerOf(server, SANNE)("message.list", { channel: 1, limit: 200 }); // the first of these is several pages back
    await page.goto(`/c/1?m=${id}`);
    const old = page.locator(`article:has([data-message='${id}']), article[data-message='${id}']`), latest = page.getByRole("button", { name: "Jump to latest" });
    await expect(latest).toBeVisible();
    await old.focus();
    await page.keyboard.press("Escape");
    await expect(latest).toHaveCount(0);
    await expect(old).toHaveCount(0);
    const keys = page.keyboard, log = page.getByRole("log"), articles = log.getByRole("article"), last = articles.last();
    const there = async (how: string) => {
      await expect(last, how).toBeFocused();
      await expect(last, how).toBeInViewport({ ratio: 1 });
      expect(await last.evaluate((el) => el.matches(":focus-visible")), `${how}: a ring`).toBe(true);
      await expect(latest, how).toHaveCount(0);
    };
    await there("on a message");
    await keys.press("ArrowUp");
    await expect(articles.nth(-2)).toBeFocused();

    // The same on the button, which goes away with the press: the newest are not loaded, and then they are.
    await page.goto(`/c/1?m=${id}`);
    await latest.focus();
    await keys.press("Escape");
    await there("on the button");
    await log.evaluate((el) => { el.scrollTop -= 1500; });
    await latest.focus();
    await keys.press("Escape");
    await there("on the button, all loaded");

    // Who is in the message box stays there.
    await page.goto(`/c/1?m=${id}`);
    await expect(latest).toBeVisible();
    await box(page).focus();
    await keys.press("Escape");
    await expect(latest).toHaveCount(0);
    await expect(last).toBeInViewport({ ratio: 1 });
    await expect(box(page)).toBeFocused();
  });

  test("the keys that scroll the messages take the focus along @webkit", async ({ page }) => {
    await page.goto("/c/general");
    const keys = page.keyboard, last = page.getByRole("log").getByRole("article").last(), on = page.getByRole("log").locator("article:focus"), id = () => on.getAttribute("data-message").then(Number);
    await expect(last).toBeInViewport();
    await last.focus();
    const newest = await id();
    await keys.press("PageUp");
    await keys.press("PageUp");
    await keys.press("ArrowUp");
    await expect.poll(id).toBeLessThan(newest);
    await expect(on).toBeInViewport({ ratio: 1 });
    const above = await id();
    await keys.press("ArrowUp");
    await expect.poll(id).toBeLessThan(above);
    await expect(on).toBeInViewport({ ratio: 1 });
    // What is pressed right behind them is not for the message that is gone from the screen.
    await on.evaluate((el) => new Promise<void>((done) => {
      const press = (key: string) => el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true })), { port1, port2 } = new MessageChannel();
      port1.onmessage = () => { if (document.activeElement !== el) return done(); press("Delete"); port2.postMessage(0); };
      press("End");
      port2.postMessage(0);
    })); // at every moment until the focus has come along
    await expect.poll(id).toBeGreaterThan(above);
    await expect(on).toBeInViewport({ ratio: 1 });
    await expect(page.getByRole("alertdialog")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Jump to latest" })).toHaveCount(0);
    const below = await id();
    await keys.press("Home");
    await expect.poll(id).toBeLessThan(below);
    await expect(on).toBeInViewport({ ratio: 1 });
    const top = await id();
    await keys.press("PageDown");
    await keys.press("Space");
    await expect.poll(id).toBeGreaterThan(top);
    await expect(on).toBeInViewport({ ratio: 1 });
  });

  test("older messages arriving between Page Down and Space keep the reader in place @webkit", async ({ page }) => {
    await page.goto("/c/general");
    const keys = page.keyboard, log = page.getByRole("log"), last = log.getByRole("article").last(), on = log.locator("article:focus"), id = () => on.getAttribute("data-message").then(Number);
    await expect(last).toBeInViewport();
    await last.focus();
    const newest = await id(), list = "**/api/v1/message.list", answer = Promise.withResolvers<void>();
    await page.route(list, async (route) => {
      const response = await route.fetch();
      await answer.promise;
      await route.fulfill({ response });
    });
    const requested = page.waitForRequest(list), arrived = page.waitForResponse(list);
    await keys.press("Home");
    await requested;
    await expect.poll(id).toBeLessThan(newest);
    await expect(on).toBeInViewport({ ratio: 1 });
    const top = await id(), height = () => log.evaluate((el) => el.scrollHeight), before = await height();
    // The browser has moved the list but has not reported the scroll when the older page arrives.
    await log.evaluate((el) => el.addEventListener("scroll", (event) => event.stopImmediatePropagation(), { capture: true, once: true }));
    await keys.press("PageDown");
    const firstSeen = () => log.evaluate((el) => {
      const top = el.getBoundingClientRect().top;
      const row = [...el.querySelectorAll("article")].find((row) => row.getBoundingClientRect().bottom > top)!;
      return { id: row.dataset.message, y: row.getBoundingClientRect().top };
    });
    const afterDown = await firstSeen();
    answer.resolve();
    await (await arrived).finished();
    await log.evaluate(async (el) => {
      for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame);
      el.dispatchEvent(new Event("scroll"));
    });
    await expect.poll(height).toBeGreaterThan(before + 1000);
    await expect.poll(id).toBeGreaterThan(top);
    const afterLoad = await firstSeen();
    expect(afterLoad.id).toBe(afterDown.id);
    expect(Math.abs(afterLoad.y - afterDown.y)).toBeLessThan(2);
    const next = await id();
    await keys.press("Space");
    await expect.poll(id).toBeGreaterThan(next);
    await expect(on).toBeInViewport({ ratio: 1 });
  });

  test("Esc takes the focus of a message along to the newest one @webkit", async ({ page }) => {
    await page.goto("/c/general");
    const keys = page.keyboard, log = page.getByRole("log"), last = log.getByRole("article").last(), on = log.locator("article:focus"), id = () => on.getAttribute("data-message").then(Number);
    await expect(last).toBeInViewport();
    await last.focus();
    const newest = await id();
    for (const key of ["PageUp", "PageUp"]) await keys.press(key);
    await expect.poll(id).toBeLessThan(newest);
    await keys.press("Escape");
    await expect.poll(id).toBe(newest);
    await expect(on).toBeInViewport({ ratio: 1 });
    await keys.press("Escape"); // there already, and the keys still work
    await keys.press("ArrowUp");
    await expect.poll(id).toBeLessThan(newest);
    await expect(page.getByRole("button", { name: "Jump to latest" })).toHaveCount(0);
    // While a page still turns too: Esc ends that, and the next key is not lost.
    await last.focus();
    for (const key of ["PageUp", "Escape", "ArrowUp"]) await keys.press(key);
    await expect.poll(id).toBeLessThan(newest);
    await expect(page.getByRole("button", { name: "Jump to latest" })).toHaveCount(0);
  });

  test("the way to the messages moves nothing, and starts at the first new one @webkit", async ({ page, browserName }) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/c/deploys");
    const keys = page.keyboard, log = page.getByRole("log"), first = page.locator("[data-index]").filter({ has: page.getByRole("separator", { name: /New$/ }) }).getByRole("article"), top = () => log.evaluate((el) => el.scrollTop);
    await expect(first).toBeInViewport({ ratio: 1 });
    await expect(box(page, "deploys")).toBeFocused();
    const before = await top();
    await keys.press("Shift+F6");
    await expect(first).toBeFocused();
    expect(await top()).toBe(before);
    await box(page, "deploys").focus();
    await tabBack(page, first, browserName === "webkit" ? "Alt+Tab" : "Tab");
    expect(await top()).toBe(before);
  });

  test("from a toast the way back is to the message whose button said it @webkit", async ({ page }) => {
    await page.goto("/c/general");
    const keys = page.keyboard, last = page.getByRole("log").getByRole("article").last(), toasts = page.locator("[data-slot=toast]");
    await expect(last).toBeInViewport();
    for (const back of ["F6", "Shift+F6", "Escape"]) {
      await last.focus();
      await keys.press("Shift+F6"); // a key, so that its toolbar shows
      await keys.press("F6");
      await expect(last).toBeFocused();
      await last.getByRole("button", { name: /^More about/ }).focus();
      await keys.press("Enter");
      await expect(page.getByRole("menuitem", { name: "Copy text" })).toBeFocused();
      await keys.press("Enter");
      await expect(last.getByRole("button", { name: /^More about/ })).toBeFocused();
      await expect(toasts).toHaveCount(1);
      await keys.press("F6");
      await expect(toasts).toBeFocused();
      await keys.press(back);
      await expect(last, back).toBeFocused();
      if (back !== "Escape") { await keys.press("F6"); await keys.press("Escape"); }
      await expect(toasts).toHaveCount(0);
      await expect(last).toBeFocused();
    }
  });

  test("F6 goes from area to area, and Tab in the order of the screen @webkit", async ({ page, browserName }) => {
    const tab = browserName === "webkit" ? "Alt+Tab" : "Tab"; // Safari's way to the links
    await page.goto("/c/general/people");
    const keys = page.keyboard, side = page.getByRole("navigation"), pane = page.getByRole("complementary"), general = side.getByRole("link", { name: "general" });
    const last = page.getByRole("log").getByRole("article").last();
    await expect(pane.getByRole("listitem").nth(1)).toBeVisible();
    await expect(last).toBeInViewport();
    await box(page).focus();
    for (const area of [pane, general, last, box(page), pane]) { await keys.press("F6"); await expect(area).toBeFocused(); }
    for (const area of [box(page), last, general, pane]) { await keys.press("Shift+F6"); await expect(area).toBeFocused(); }

    await page.getByRole("button", { name: "Close" }).click();
    await page.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
    await page.getByRole("menuitem", { name: "Copy link" }).click();
    await expect(page.getByRole("menu")).toHaveCount(0);
    await expect(page.locator("[data-slot=toast]")).toBeVisible();
    await box(page).focus();
    await keys.press("F6"); // a toast comes first
    await expect(page.locator("[data-slot=toast]")).toBeFocused();
    await keys.press("F6");
    await expect(box(page)).toBeFocused();

    // The list is one stop, and the arrows go through it.
    await general.focus();
    await keys.press("ArrowDown");
    await expect(general).not.toBeFocused();
    await expect(side.locator("li a:focus")).toHaveCount(1);
    await keys.press("End");
    await expect(side.getByRole("button", { name: "Invite people" })).toBeFocused();
    await keys.press("ArrowDown");
    await expect(side.getByRole("button", { name: "Invite people" })).toBeFocused();
    await keys.press(tab);
    await expect(side.getByRole("button", { name: "Sanne de Vries" })).toBeFocused();
    for (const back of [side.getByRole("button", { name: "New message" }), general]) {
      await keys.press(`Shift+${tab}`);
      await expect(back).toBeFocused();
    }

    // From the top of the page.
    await page.reload();
    await expect(box(page)).toBeFocused();
    await page.evaluate(() => (document.activeElement as HTMLElement).blur());
    const skip = page.getByRole("link", { name: "Skip to the conversation" }), main = page.getByRole("main");
    await skip.focus();
    await expect(skip).toBeInViewport({ ratio: 1 });
    for (const next of [side.getByRole("button", { name: "Stroopwafel Software" }), side.getByRole("button", { name: "Jump to or search" }), side.getByRole("button", { name: "New channel" }), general]) {
      await keys.press(tab);
      await expect(next).toBeFocused();
    }
    await skip.focus();
    await keys.press("Enter");
    await expect(main).toBeFocused();
    await keys.press(tab);
    await expect(main.getByRole("button", { name: "11 people" })).toBeFocused();
    await keys.press(tab);
    await expect(main.getByRole("button", { name: "Notifications" })).toBeFocused();
    await keys.press(tab);
    await keys.press(tab);
    await expect(last).toBeFocused();
  });

  test("what is opened while the app still starts stays when the conversation comes", async ({ page }) => {
    const started = Promise.withResolvers<void>();
    await page.route("**/api/v1/client.boot", async (route) => { await started.promise; await route.continue(); });
    await page.goto("/");
    await page.getByRole("button", { name: "Loading" }).click();
    await page.getByRole("menuitem", { name: "Keyboard shortcuts" }).click();
    await expect(page.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeVisible();
    started.resolve();
    await expect(page).toHaveTitle("(2) #general · Stroopwafel Software");
    await expect(page).toHaveURL(/\/c\/\d+$/);
    await expect(page.locator("main article").last()).toBeAttached();
    await expect(page.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeVisible();
  });

  for (const [key, name] of [["k", "Jump to or search"], ["/", "Keyboard shortcuts"]] as const) test(`what a key opens while the app still starts gives the focus to the conversation: ${name}`, async ({ page }) => {
    const started = Promise.withResolvers<void>(), dialog = page.getByRole("dialog", { name });
    await page.route("**/api/v1/client.boot", async (route) => { await started.promise; await route.continue(); });
    await page.goto("/");
    await expect(page.getByRole("button", { name: "Loading" })).toBeVisible();
    await page.keyboard.press(`ControlOrMeta+${key}`);
    await expect(dialog).toBeVisible();
    started.resolve();
    await expect(page.locator('textarea[aria-label="Message #general"]')).toBeAttached();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(box(page)).toBeFocused();
  });

  test("the shortcuts open from the menu too, and list what there is", async ({ page }) => {
    await page.goto("/");
    const workspace = page.getByRole("button", { name: "Stroopwafel Software" }), dialog = page.getByRole("dialog", { name: "Keyboard shortcuts" });
    await workspace.click();
    await page.getByRole("menuitem", { name: "Keyboard shortcuts" }).click();
    await expect(dialog.getByRole("heading", { level: 3 })).toHaveText(["Everywhere", "In the message box", "On a message"]);
    await expect(dialog).toContainText("Search messages");
    await expect(dialog).toContainText("Previous, next unread conversation");
    // In a low window it scrolls, also with the keys alone.
    await page.setViewportSize({ width: 1280, height: 500 });
    const last = dialog.getByText("Delete", { exact: true }).first();
    await expect(last).not.toBeInViewport();
    await page.keyboard.press("Tab");
    await expect(dialog.getByRole("button", { name: "Close" })).toBeFocused();
    await page.keyboard.press("Tab");
    await page.keyboard.press("End");
    await expect(last).toBeInViewport();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(workspace).toBeFocused();
  });

  test("on a phone the palette is a page of its own, and leads on @webkit", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), page = await sanne.open("/", { size: "phone" });
    await page.getByRole("button", { name: "Jump to or search" }).tap();
    await expect.poll(() => palette(page).boundingBox()).toEqual({ x: 0, y: 0, width: 390, height: 844 }); // once it has come in
    await palette(page).getByRole("button", { name: "Close" }).tap();
    await expect(palette(page)).toHaveCount(0);
    await page.getByRole("button", { name: "Jump to or search" }).tap();
    await page.getByRole("combobox", { name: "Jump to or search" }).fill("web");
    await rows(page).first().tap();
    await expect(page.getByRole("main", { name: "#website" })).toBeFocused();
    await page.goBack();
    await expect(page.getByRole("button", { name: "Jump to or search" })).toBeVisible();
    await sanne.close();
    expect(sanne.watch.take()).toEqual([]);
  });
});
