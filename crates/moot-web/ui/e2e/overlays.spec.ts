import type { Locator, Page } from "@playwright/test";
import { expect, test } from "./fixtures";

// How lists and everything that opens behave (ui.md, sections 4 and 5), on the pages of the kit. How they look is in the pictures of `kit/lists`, `kit/overlays`, `kit/dialog` and `kit/confirm`.

const button = (page: Page | Locator, name: string) => page.getByRole("button", { name, exact: true });
const focusIsIn = (at: Locator) => at.evaluate((el) => el.contains(document.activeElement));
/** A press on the foot of a button. On a desktop it is all that a list leaves in sight of the button below its field. */
const pressFoot = async (page: Page, at: Locator) => { const { x, y, width, height } = (await at.boundingBox())!; await page.mouse.click(x + width / 2, y + height - 1); };

test("a dialog keeps the focus inside, and gives it back when it closes @webkit", async ({ page, browserName }) => {
  await page.goto("/kit/dialogs");
  const tab = browserName === "webkit" ? "Alt+Tab" : "Tab"; // Safari's way to the buttons
  const opens = button(page, "New channel"), dialog = page.getByRole("dialog", { name: "New channel" });
  await opens.focus();
  await page.keyboard.press("Enter");
  await expect(dialog.getByRole("textbox", { name: "Name" })).toBeFocused();
  for (const keys of [tab, `Shift+${tab}`]) {
    const stops = new Set<string>();
    for (let i = 0; i < 12; i++) {
      await page.keyboard.press(keys);
      await expect.poll(() => focusIsIn(dialog)).toBe(true);
      stops.add(await page.evaluate(() => document.activeElement!.id || document.activeElement!.textContent!));
    }
    expect(stops.size, "name, topic, private, cancel, create and the ✕").toBe(6);
  }
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(opens).toBeFocused();
});

test("Enter sends the form of a dialog, and the error is at its field", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New channel").click();
  const name = page.getByRole("dialog").getByRole("textbox", { name: "Name" });
  await name.press("Enter");
  await expect(name).toHaveAccessibleDescription("There is already a channel called #website.");
  await expect(name).toBeFocused();
});

test("the samples answer as the real ones will", async ({ page }) => {
  await page.goto("/kit/dialogs");
  const dialog = page.locator("[data-slot=dialog]"), name = dialog.getByRole("textbox", { name: "Name" });
  await button(page, "New channel").click();
  await name.fill("  ");
  await name.press("Enter");
  await expect(name).toHaveAccessibleDescription("Enter a name.");
  await name.fill("website");
  await expect(name).not.toHaveAccessibleDescription(/./); // not wrong any more, as far as one knows
  await name.press("Enter");
  await expect(name).toHaveAccessibleDescription("There is already a channel called #website.");
  await name.fill("shop");
  await name.press("Enter");
  await expect(dialog).toHaveCount(0);

  await button(page, "New message").click();
  const to = dialog.getByRole("combobox", { name: "To" });
  await button(dialog, "Open").click();
  await expect(to).toHaveAccessibleDescription("Pick at least one person.");
  await expect(to).toBeFocused();
  await to.fill("daan");
  await page.getByRole("option", { name: "Daan Visser" }).click();
  await expect(to).not.toHaveAccessibleDescription(/./);
  await to.press("Enter");
  await expect(page.getByText("Opened with Daan Visser.")).toBeVisible();

  await button(page, "Delete message").click();
  await button(dialog, "Delete").click();
  await expect(button(dialog, "Delete")).toHaveAttribute("aria-busy", "true");
  await expect(dialog).toHaveCount(0);
});

test("after an error the wrong field has the focus, the second time too, and typing goes on where one is @webkit", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New channel").click();
  const dialog = page.getByRole("dialog"), name = dialog.getByRole("textbox", { name: "Name" }), topic = dialog.getByRole("textbox", { name: "Topic" });
  for (let i = 0; i < 2; i++) {
    await topic.click();
    await button(dialog, "Create channel").click({ clickCount: i + 1 }); // a second press while it works goes nowhere
    await expect(name).toBeFocused();
  }
  await topic.click();
  await page.keyboard.type("Shop");
  await expect(topic).toHaveValue("Shop");
  await expect(topic).toBeFocused();
});

test("a double click sends a form once", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New message").click();
  const dialog = page.getByRole("dialog"), to = dialog.getByRole("combobox", { name: "To" });
  await to.fill("daan");
  await page.getByRole("option", { name: "Daan Visser" }).click();
  await button(dialog, "Open").dblclick();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("Opened with Daan Visser.")).toHaveCount(1);
});

test("Esc closes the top layer only", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New message").click();
  const dialog = page.getByRole("dialog", { name: "New message" }), to = dialog.getByRole("combobox", { name: "To" });
  await to.fill("pri");
  await expect(page.getByRole("option", { name: "Priya Nair" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("listbox")).toHaveCount(0);
  await expect(dialog).toBeVisible();
  await expect(to).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(button(page, "New message")).toBeFocused();
});

test("Esc keeps what was chosen, and still closes the dialog", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New message").click();
  const dialog = page.getByRole("dialog"), to = dialog.getByRole("combobox", { name: "To" });
  await to.fill("priya");
  await expect(page.getByRole("option", { name: "Priya Nair" })).toHaveAttribute("data-highlighted"); // Enter picks nobody who is not in sight
  await to.press("Enter");
  await expect(button(dialog, "Remove Priya Nair")).toBeVisible();
  await to.press("Escape");
  await expect(dialog).toHaveCount(0);

  await page.goto("/kit/overlays");
  const channel = page.locator("[data-slot=combobox] input").and(page.getByRole("combobox", { name: "Channel" })).nth(1);
  await expect(channel).toHaveValue("general");
  await channel.focus();
  await channel.press("Escape");
  await expect(channel).toHaveValue("general");
  await channel.fill(""); // this is how one takes it out
  await expect(channel).toHaveValue("");
});

test("a dialog that asks, opened from a menu: Cancel has the focus, and the button of the menu gets it back @webkit", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "More").focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("menuitem", { name: "Copy text" })).toBeFocused();
  await page.keyboard.press("End");
  await expect(page.getByRole("menuitem", { name: "Delete" })).toBeFocused();
  await page.keyboard.press("Enter");
  const asks = page.getByRole("alertdialog", { name: "Delete this message?" });
  await expect(asks).toHaveAccessibleDescription("It goes away for everyone.");
  await expect(button(asks, "Cancel")).toBeFocused();
  await page.mouse.click(5, 5); // beside it: that is no answer
  await expect(asks).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(asks).toHaveCount(0);
  await expect(button(page, "More")).toBeFocused();
});

test("a confirmation keeps the focus after a press beside it, and the page behind gets none @webkit", async ({ page, browserName }) => {
  await page.goto("/kit/dialogs");
  const tab = browserName === "webkit" ? "Alt+Tab" : "Tab"; // Safari's way to the buttons
  await button(page, "Say an error").click();
  const opens = button(page, "Delete message");
  await opens.click();
  const asks = page.getByRole("alertdialog"), cancel = button(asks, "Cancel");
  await expect(cancel).toBeFocused();
  await page.mouse.click(60, 700);
  await expect(cancel).toBeFocused();
  for (const keys of [tab, `Shift+${tab}`]) {
    for (let i = 0; i < 4; i++) {
      await page.keyboard.press(keys);
      await expect.poll(() => focusIsIn(asks)).toBe(true);
    }
  }
  const toast = page.locator("[data-slot=toast]"); // what speaks can be closed, also now
  await button(toast, "Close notice").click();
  await expect(toast).toHaveCount(0);
  await expect(asks).toBeVisible();
  // Nor when the focus is lost all the same, as after a visit to the address bar.
  const behind = page.locator("button", { hasText: "Delete message" }); // it has no role while it is inert
  await behind.evaluate((el: HTMLElement) => { (document.activeElement as HTMLElement).blur(); el.focus(); });
  await expect(behind).not.toBeFocused();
  await page.keyboard.press(tab);
  await expect.poll(() => focusIsIn(asks)).toBe(true);
  await button(asks, "Cancel").click();
  await expect(asks).toHaveCount(0);
  await expect(opens).toBeFocused();
  await expect(page.locator("[inert]")).toHaveCount(0);
});

test("a press beside a form closes it, unless something is typed in it", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New channel").click();
  const dialog = page.getByRole("dialog"), topic = dialog.getByRole("textbox", { name: "Topic" });
  await expect(dialog).toBeVisible();
  await page.mouse.click(5, 5);
  await expect(dialog).toHaveCount(0);

  await button(page, "New channel").click();
  await topic.fill("Everything about the new shop");
  await page.mouse.click(5, 5);
  await expect(topic).toBeFocused();
  await expect(topic).toHaveValue("Everything about the new shop");
  await page.keyboard.press("Escape"); // that is no slip of the finger
  await expect(dialog).toHaveCount(0);
  await button(page, "New channel").click(); // and the next one starts afresh
  await expect(topic).toHaveValue("");
  await page.mouse.click(5, 5);
  await expect(dialog).toHaveCount(0);
});

test("a menu picks with the keyboard, and a popover opens and closes", async ({ page }) => {
  await page.goto("/kit/dialogs");
  const keys = page.keyboard, bell = button(page, "Notifications");
  await bell.focus();
  await keys.press("Enter");
  const menu = page.getByRole("menu");
  await expect(menu.getByRole("menuitemradio", { name: "Mentions", exact: true })).toBeChecked();
  await expect(menu.getByRole("menuitemradio", { name: "Mentions", exact: true })).toBeFocused(); // before that no key is for the menu
  await keys.press("ArrowUp");
  await expect(menu.getByRole("menuitemradio", { name: "Every message" })).toBeFocused();
  await keys.press("End");
  await expect(menu.getByRole("menuitemradio", { name: "Nothing" })).toBeFocused();
  await keys.press("Enter");
  await expect(menu).toHaveCount(0);
  await expect(bell).toBeFocused();
  await keys.press("Enter");
  await expect(menu.getByRole("menuitemradio", { name: "Nothing" })).toBeChecked();
  await expect(menu.getByRole("menuitemradio", { name: "Nothing" })).toBeFocused();
  await keys.press("Escape");
  await expect(bell).toBeFocused();
  // With a press too, and it stays there.
  await bell.click();
  await expect(menu.getByRole("menuitemradio", { name: "Nothing" })).toBeFocused();
  await keys.press("ArrowUp");
  await expect(menu.getByRole("menuitemradio", { name: "Mentions", exact: true })).toBeFocused();
  await keys.press("Escape");

  const who = button(page, "Who reacted");
  await who.focus();
  await keys.press("Enter");
  await expect(page.getByRole("dialog", { name: "Reactions" })).toBeVisible();
  await keys.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(who).toBeFocused();
});

test("one person and Enter twice is enough @webkit", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New message").click();
  const dialog = page.getByRole("dialog"), to = dialog.getByRole("combobox", { name: "To" });
  await to.pressSequentially("@pri"); // by handle; "Priya" finds her too
  await expect(page.getByRole("option")).toHaveCount(1);
  await to.press("Enter");
  await expect(button(dialog, "Remove Priya Nair")).toBeVisible();
  await expect(to).toHaveValue("");
  await to.press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("Opened with Priya Nair.")).toBeVisible();
});

test("nobody is ready for Enter while nothing is typed", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New message").click();
  const dialog = page.getByRole("dialog"), to = dialog.getByRole("combobox", { name: "To" }), ready = page.locator("[role=option][data-highlighted]");
  await to.fill("daan");
  await expect(ready).toHaveCount(1);
  await to.fill("");
  await expect(page.getByRole("option")).not.toHaveCount(1);
  await expect(ready).toHaveCount(0);
  await to.press("Enter");
  await expect(to).toHaveAccessibleDescription("Pick at least one person.");
  await expect(button(dialog, "Remove Sanne de Vries")).toHaveCount(0);
  await to.press("ArrowDown"); // whoever goes to somebody has them ready
  await to.press("ArrowDown");
  await expect(ready).toHaveCount(1);
});

test("Enter sends nothing while the text matches nobody", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New message").click();
  const dialog = page.getByRole("dialog"), to = dialog.getByRole("combobox", { name: "To" });
  await to.fill("pri");
  await expect(page.getByRole("option", { name: "Priya Nair" })).toHaveAttribute("data-highlighted"); // Enter picks nobody who is not in sight
  await to.press("Enter");
  await expect(button(dialog, "Remove Priya Nair")).toBeVisible();
  await to.pressSequentially("tmo");
  await expect(page.getByText("Nobody matches “tmo”")).toBeVisible();
  for (let i = 0; i < 2; i++) {
    await to.press("Enter");
    await expect(to).toHaveValue("tmo");
    await expect(page.getByText("Nobody matches “tmo”")).toBeVisible();
  }
  await expect(dialog).toBeVisible();
  await expect(page.locator("[data-slot=toast]")).toHaveCount(0);
  await to.fill("");
  await to.press("Enter"); // nothing typed any more: the form goes
  await expect(page.getByText("Opened with Priya Nair.")).toBeVisible();

  await page.goto("/kit/overlays");
  // The open menu in the kit takes focus on its first frame.
  await expect(page.getByRole("menuitemradio", { checked: true })).toBeFocused();
  await page.locator("[data-slot=combobox] input").and(page.getByRole("combobox", { name: "Channel" })).nth(1).fill("mny"); // over "general"
  await page.keyboard.press("Enter");
  await expect(page.getByText("No channel matches “mny”")).toBeVisible();
  await expect(page.locator(":focus")).toHaveValue("mny");
});

test("Tab picks who is ready, and goes on @webkit", async ({ page, browserName }) => {
  await page.goto("/kit/dialogs");
  const tab = browserName === "webkit" ? "Alt+Tab" : "Tab"; // Safari's way to the buttons
  await button(page, "New message").click();
  const dialog = page.getByRole("dialog"), to = dialog.getByRole("combobox", { name: "To" }), open = button(dialog, "Open");
  await to.fill("daa");
  await expect(page.getByRole("option", { name: "Daan Visser" })).toHaveAttribute("data-highlighted");
  await page.keyboard.press(tab);
  await expect(button(dialog, "Remove Daan Visser")).toBeVisible();
  await expect(to).toHaveValue("");
  await expect(open).toBeFocused();
  await page.keyboard.press(`Shift+${tab}`);
  await expect(to).toBeFocused();
  await page.keyboard.press(tab); // nothing typed: nobody picked
  await expect(open).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByText("Opened with Daan Visser.")).toBeVisible();
});

test("what was typed stays when the focus leaves, and the form does not go without it @webkit", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New message").click();
  const dialog = page.locator("[data-slot=dialog]"), to = page.getByRole("combobox", { name: "To" }), open = dialog.locator("button[type=submit]");
  const press = () => pressFoot(page, open);
  await to.fill("priya");
  await page.getByRole("option", { name: "Priya Nair" }).click();
  await to.pressSequentially("tmo");
  await expect(page.getByText("Nobody matches “tmo”")).toBeVisible();
  await dialog.locator("h2").click(); // beside the list
  await expect(page.getByRole("listbox")).toHaveCount(0);
  await expect(to).toHaveValue("tmo");
  for (let i = 0; i < 2; i++) {
    await press();
    await expect(page.getByText("Nobody matches “tmo”")).toBeVisible();
    await expect(to).toBeFocused();
    await expect(to).toHaveValue("tmo");
  }
  await expect(page.locator("[data-slot=toast]")).toHaveCount(0);
  await to.fill("br");
  await expect(page.getByRole("option", { name: "Bram Jansen" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("listbox")).toHaveCount(0);
  await press(); // somebody is found: the list opens with him ready
  await expect(page.getByRole("option", { name: "Bram Jansen" })).toHaveAttribute("data-highlighted");
  await to.press("Enter");
  await expect(to).toHaveValue("");
  await press();
  await expect(page.getByText("Opened with Priya Nair, Bram Jansen.")).toBeVisible();

  await page.goto("/kit/overlays");
  const channel = page.locator("[data-slot=combobox] input").and(page.getByRole("combobox", { name: "Channel" })).nth(1);
  await channel.fill("mny");
  await page.keyboard.press("Tab");
  await expect(channel).toHaveValue("mny");
  await channel.fill("mon");
  await page.keyboard.press("Tab");
  await expect(channel).toHaveValue("money");
});

test("the button of a form takes who is highlighted along, and says so when the text matches nobody @webkit", async ({ page }) => {
  await page.goto("/kit/dialogs");
  const dialog = page.locator("[data-slot=dialog]"), to = page.getByRole("combobox", { name: "To" }), list = page.getByRole("listbox");
  const press = () => pressFoot(page, dialog.locator("button[type=submit]"));
  await button(page, "New message").click();
  await to.fill("daan");
  await expect(page.getByRole("option", { name: "Daan Visser" })).toHaveAttribute("data-highlighted");
  await press();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("Opened with Daan Visser.")).toBeVisible();

  await page.goto("/kit/dialogs");
  await button(page, "New message").click();
  const isRefused = async (typed: string, why: string) => {
    for (const send of [press, () => to.press("Enter"), press]) {
      await to.fill("");
      await to.fill(typed);
      await expect(page.getByText(`Nobody matches “${typed}”`)).toBeVisible();
      for (let i = 0; i < 2; i++) { // and the second time too
        await send();
        await expect(list).toHaveCount(0);
        await expect(to).toHaveAccessibleDescription(why);
        await expect(to).toHaveValue(typed);
        await expect(to).toBeFocused();
      }
    }
  };
  await isRefused("zzz", "Pick at least one person.");
  await to.fill("priya");
  await expect(page.getByRole("option", { name: "Priya Nair" })).toHaveAttribute("data-highlighted"); // Enter picks nobody who is not in sight
  await to.press("Enter");
  await expect(button(dialog, "Remove Priya Nair")).toBeVisible();
  await isRefused("tmo", "Nobody matches “tmo”"); // somebody was picked, so that is not what is wrong
  await expect(page.locator("[data-slot=toast]")).toHaveCount(0);
  await to.fill("br");
  await expect(page.getByRole("option", { name: "Bram Jansen" })).toHaveAttribute("data-highlighted");
  await press();
  await expect(page.getByText("Opened with Priya Nair, Bram Jansen.")).toBeVisible();
});

test("people are chosen, leave the list, and can be taken out again", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "New message").click();
  const dialog = page.getByRole("dialog"), to = dialog.getByRole("combobox", { name: "To" });
  for (const name of ["Daan Visser", "Bram Jansen", "Sanne de Vries"]) {
    await to.click();
    await page.getByRole("option", { name }).click();
    await expect(button(dialog, `Remove ${name}`)).toBeVisible();
  }
  await to.fill("daan");
  await expect(page.getByText("Daan Visser is already picked.")).toBeVisible();
  await to.fill("");
  await to.press("Backspace"); // the last one
  await expect(button(dialog, "Remove Sanne de Vries")).toHaveCount(0);
  await button(dialog, "Remove Daan Visser").click();
  await expect(dialog.getByRole("button", { name: /^Remove/ })).toHaveCount(1);
  await expect(button(dialog, "Remove Bram Jansen")).toBeVisible();
});

test("a list that opened upwards goes below its field when the window has room for it again", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 400 });
  await page.goto("/kit/overlays");
  // The open menu in the kit takes focus on its first frame.
  await expect(page.getByRole("menuitemradio", { checked: true })).toBeFocused();
  const channel = page.locator("[data-slot=combobox] input").and(page.getByRole("combobox", { name: "Channel" })).first();
  await channel.evaluate((el) => el.scrollIntoView({ block: "end" }));
  await channel.fill("mon");
  const list = page.locator("[data-side]", { has: page.getByRole("option", { name: "money" }) }).last();
  await expect(list).toHaveAttribute("data-side", "top");
  await page.setViewportSize({ width: 1000, height: 700 });
  await expect(list).toHaveAttribute("data-side", "bottom");
  await expect(list.getByRole("option")).toHaveAttribute("data-highlighted");
});

test("a command list: the field keeps the focus, the first row is ready, arrows move and Enter picks", async ({ page }) => {
  await page.goto("/kit/overlays");
  const field = page.getByRole("combobox", { name: "Jump to or search" }), list = page.getByRole("listbox", { name: "Channels, people and actions" });
  const ready = list.locator("[data-highlighted]");
  await expect(ready).toHaveText(/Sanne de Vries/);
  await field.press("ArrowDown");
  await expect(ready).toHaveText(/Jeroen/);
  await expect(field).toHaveAttribute("aria-activedescendant", (await ready.getAttribute("id"))!);
  await field.press("ArrowUp");
  await expect(ready).toHaveText(/Sanne de Vries/);
  await field.press("ArrowDown");
  await field.press("ArrowDown");
  await field.press("Enter");
  await expect(field).toHaveValue("money");
  await expect(field).toBeFocused();
});

test("a toast stays 5 seconds, an error 10, and there are three at most", async ({ page }) => {
  await page.clock.install({ time: 0 });
  await page.goto("/kit/dialogs");
  await page.clock.pauseAt(60_000);
  const toasts = page.locator("[data-slot=toast]"), says = (name: string) => button(page, name).click();
  await says("Say something");
  await expect(toasts).toHaveText(["Saved."]);
  await expect(page.getByRole("heading")).toHaveText(["Dialogs"]); // a toast is not one
  await page.mouse.move(700, 700); // the mouse on a toast holds it
  await page.clock.runFor(4900);
  await expect(toasts).toHaveCount(1);
  await page.clock.runFor(200);
  await expect(toasts).toHaveCount(0);

  await says("Say an error");
  await page.clock.runFor(9900);
  await expect(page.getByRole("alert")).toHaveText("That didn’t work. Try again.");
  await page.clock.runFor(200);
  await expect(toasts).toHaveCount(0);
  await says("Say an error");
  await button(toasts, "Close notice").click();
  await page.clock.runFor(200); // it fades out
  await expect(toasts).toHaveCount(0);

  for (let i = 0; i < 4; i++) await says("Say something");
  await expect(toasts.filter({ visible: true })).toHaveCount(3);
});

test("the button of a toast does its work and closes it", async ({ page }) => {
  await page.goto("/kit/dialogs");
  await button(page, "Leave #random").click();
  await button(page, "Undo").click();
  await expect(page.locator("[data-slot=toast]")).toHaveText(["You are back in #random."]);
});

test("F6 goes to the button of the newest toast, and back @webkit", async ({ page }) => {
  await page.goto("/kit/dialogs");
  const keys = page.keyboard, leave = button(page, "Leave #random"), toasts = page.locator("[data-slot=toast]"), area = page.getByRole("region", { name: "Notifications" });
  await leave.focus();
  await keys.press("Enter");
  await expect(button(toasts, "Undo")).toBeVisible(); // who presses F6 has seen it; 5 ms after Enter it can still have to come
  await keys.press("F6");
  await expect(button(toasts, "Undo")).toBeFocused();
  expect(await area.evaluate((el) => getComputedStyle(el).outlineStyle)).toBe("none");
  await keys.press("F6");
  await expect(leave).toBeFocused();
  await keys.press("F6");
  await keys.press("Enter"); // it does its work and goes; what it says next has no button
  await expect(toasts).toHaveText(["You are back in #random."]);
  await expect(leave).toBeFocused();
  await keys.press("F6");
  await expect(toasts).toBeFocused();
  expect(await toasts.evaluate((el) => getComputedStyle(el).outlineWidth), "a ring around the toast").toBe("2px");
  await keys.press("Escape");
  await expect(toasts).toHaveCount(0);
  await expect(leave).toBeFocused();

  await button(page, "Say an error").click();
  await button(page, "New channel").click();
  const name = page.getByRole("dialog").getByRole("textbox", { name: "Name" });
  await expect(name).toBeFocused();
  await keys.press("F6"); // over a dialog too
  await expect(button(toasts, "Close notice")).toBeFocused();
  await keys.press("Enter");
  await expect(toasts).toHaveCount(0);
  await expect(name).toBeFocused();
});

test("Tab goes past the toasts, and from one to the next once one is there @webkit", async ({ page, browserName }) => {
  const tab = browserName === "webkit" ? "Alt+Tab" : "Tab";
  await page.goto("/kit/dialogs");
  const keys = page.keyboard, toasts = page.locator("[data-slot=toast]"), last = button(page, "Leave #random"); // of the page
  await button(page, "Say an error").click();
  await last.click();
  await expect(toasts).toHaveCount(2);
  await last.focus();
  for (let n = 0; n < 4; n++) {
    await keys.press(tab);
    await expect(toasts.locator(":focus")).toHaveCount(0);
  }
  await last.focus();
  await keys.press("F6");
  await expect(button(toasts, "Undo")).toBeFocused();
  await keys.press(tab);
  await expect(button(toasts, "Close notice")).toBeFocused();
  await keys.press("F6");
  await expect(last).toBeFocused();
});

test("Esc on a toast closes that toast and nothing else @webkit", async ({ page }) => {
  await page.goto("/kit/dialogs");
  const keys = page.keyboard, toasts = page.locator("[data-slot=toast]"), tip = page.locator("[data-slot=tooltip]");
  const [dialog, asks] = [page.getByRole("dialog", { name: "New channel" }), page.getByRole("alertdialog")];
  const name = dialog.getByRole("textbox", { name: "Name" });
  for (const [says, first] of [["Say something", toasts], ["Leave #random", button(toasts, "Undo")], ["Say an error", button(toasts, "Close notice")]] as const) {
    await button(page, says).click();
    await button(page, "New channel").click();
    await expect(name).toBeFocused(); // by itself, before a key is for the toast
    await name.fill("bikes-of-the-shop");
    await keys.press("F6");
    await expect(first).toBeFocused();
    if (says === "Say an error") await expect(tip).toHaveText("Close notice"); // it goes with the toast, and does not keep it
    await keys.press("Escape");
    await expect(toasts, says).toHaveCount(0);
    await expect(tip).toHaveCount(0);
    await expect(name, says).toBeFocused();
    await expect(name).toHaveValue("bikes-of-the-shop");
    await keys.press("Escape"); // and the next one is for the dialog
    await expect(dialog).toHaveCount(0);
  }

  await button(page, "Leave #random").click();
  await button(page, "Delete message").click();
  await expect(button(asks, "Cancel")).toBeFocused();
  await keys.press("F6");
  await keys.press("Escape");
  await expect(toasts).toHaveCount(0);
  await expect(button(asks, "Cancel")).toBeFocused();
});

test("a sidebar row says what one sees, and shows a name that is cut whole", async ({ page }) => {
  await page.clock.install();
  await page.goto("/kit/lists");
  for (const name of ["deploys, unread", "website, 3 new for you", "random, quiet", "Daan Visser, 1 new for you, active", "Deploys"]) {
    await expect(page.getByRole("link", { name, exact: true }), name).toHaveCount(1);
  }
  await expect(page.getByRole("link", { name: "general", exact: true })).toHaveAttribute("aria-current", "page");
  const tip = page.locator("[data-slot=tooltip]");
  await page.getByRole("link", { name: "website, 3 new for you" }).hover();
  await page.clock.runFor(600); // longer than a tooltip takes
  await expect(tip).toHaveCount(0);
  await page.getByRole("link", { name: /^customer-support/ }).hover();
  await page.clock.runFor(600);
  await expect(tip).toHaveText("customer-support-and-refund-requests-europe-2026");
});

test("a skeleton shows nothing for 150 ms", async ({ page }) => {
  await page.goto("/kit/lists");
  const at = (time: number) => page.locator("[data-slot=skeleton]").first().evaluate((el: HTMLElement, time) => {
    el.style.animation = "none"; // from the start again: an animation that is over is not in the list
    el.getBoundingClientRect();
    el.style.animation = "";
    for (const animation of el.getAnimations()) { animation.pause(); animation.currentTime = time; }
    return getComputedStyle(el).opacity;
  }, time);
  for (const reducedMotion of ["reduce", "no-preference"] as const) {
    await page.emulateMedia({ reducedMotion });
    expect(await at(140)).toBe("0");
    expect(Number(await at(160))).toBeGreaterThan(0.9);
  }
});

test("with the system's own colours one still sees where one is", async ({ page }) => {
  await page.emulateMedia({ forcedColors: "active" });
  await page.goto("/kit/lists");
  const border = (name: string) => page.getByRole("link", { name, exact: true }).evaluate((el) => getComputedStyle(el).borderTopWidth);
  expect(await border("general")).toBe("1px");
  expect(await border("money")).toBe("0px");
  await page.goto("/kit/overlays");
  const outline = (row: Locator) => row.evaluate((el) => { const { outlineStyle, outlineWidth } = getComputedStyle(el); return `${outlineStyle} ${outlineWidth}`; });
  const rows = page.getByRole("listbox", { name: "Channels, people and actions" }).getByRole("option");
  expect(await outline(rows.first())).toBe("solid 2px");
  expect(await outline(rows.last())).toMatch(/^none/);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("dialogs, menus, lists and popovers are sheets @webkit", async ({ page }) => {
    /** At the bottom, as wide as the screen, with round corners at the top, over a scrim. A press on that closes it. */
    const isSheet = async (sheet: Locator, closes = true) => {
      await expect(sheet).toBeVisible();
      const { width, height } = page.viewportSize()!;
      const place = async () => { const box = (await sheet.boundingBox())!; return [box.x, box.width, Math.round(box.y + box.height)]; };
      await expect.poll(place, "once it has slid in").toEqual([0, width, height]);
      expect(await sheet.evaluate((el) => { const s = getComputedStyle(el); return [s.borderTopLeftRadius, s.borderBottomLeftRadius]; })).toEqual(["12px", "0px"]);
      await page.touchscreen.tap(width / 2, 20);
      await expect(sheet).toHaveCount(closes ? 0 : 1);
    };
    await page.goto("/kit/dialogs");
    for (const [opens, slot] of [["New channel", "dialog"], ["Sheet", "sheet"], ["More", "menu"], ["Notifications", "menu"], ["Who reacted", "popover"]] as const) {
      await button(page, opens).tap();
      await isSheet(page.locator(`[data-slot=${slot}]`));
    }
    await button(page, "More").tap();
    expect((await page.getByRole("menuitem").first().boundingBox())!.height).toBe(48);
    await page.touchscreen.tap(200, 20);
    await button(page, "Delete message").tap();
    await isSheet(page.getByRole("alertdialog"), false);
    const [first, second] = [await button(page, "Delete").boundingBox(), await button(page, "Cancel").boundingBox()];
    expect(first!.y, "the button that does it is on top").toBeLessThan(second!.y);
    expect([first!.width, second!.width], "both are as wide as the sheet lets them").toEqual([342, 342]);
    await button(page, "Cancel").tap();
    await expect(page.getByRole("alertdialog")).toHaveCount(0);

    await page.goto("/kit/controls");
    await page.getByRole("combobox", { name: "Role" }).first().tap();
    await isSheet(page.getByRole("listbox").locator(".."));
  });

  test("a list opens below its field, also for one who types before the sheet has come in @webkit", async ({ page }) => {
    const to = page.getByRole("combobox", { name: "To" }), daan = page.getByRole("option", { name: "Daan Visser" });
    for (const reducedMotion of ["no-preference", "reduce"] as const) {
      await page.emulateMedia({ reducedMotion });
      await page.goto("/kit/dialogs");
      await button(page, "New message").tap();
      await to.fill("daan");
      await expect(daan).toHaveAttribute("data-highlighted");
      await expect(page.locator("[data-side]", { has: daan }).last(), reducedMotion).toHaveAttribute("data-side", "bottom");
      await to.press("Enter");
      await expect(button(page, "Remove Daan Visser")).toBeVisible();
    }
  });

  test("a sheet makes room for a list: it covers neither the title nor the field, and nothing moves away from a finger @webkit", async ({ page }) => {
    const sheet = page.locator("[data-slot=dialog]"), field = sheet.locator("[data-slot=combobox]"), to = page.getByRole("combobox", { name: "To" });
    const place = async (at: Locator) => (await at.boundingBox())!;
    for (const height of [844, 508]) { // the second with the keyboard of the phone open
      await page.setViewportSize({ width: 390, height });
      await page.goto("/kit/dialogs");
      await button(page, "New message").tap();
      await to.fill("daan");
      await page.getByRole("option", { name: "Daan Visser" }).tap();
      await to.pressSequentially("a");
      const list = page.locator("[data-side]", { has: page.getByRole("option") }).last();
      await expect(list).toHaveAttribute("data-side", "bottom");
      const [box, top] = [await place(list), await place(field)], send = await place(sheet.locator("button[type=submit]"));
      expect(box.y).toBeGreaterThanOrEqual(top.y + top.height);
      expect(box.y + box.height, "nor the button").toBeLessThanOrEqual(send.y);
      expect((await place(sheet)).y).toBeGreaterThanOrEqual(Math.floor(height / 10));
      const { x, y, width } = await place(sheet.locator("[aria-label=Close]"));
      await page.touchscreen.tap(x + width / 2, y + 8); // near its edge: it must still be there when the list has closed
      await expect(sheet).toHaveCount(0);
    }
  });

  test("an error stays right below its field in a sheet that has grown, and goes at the first letter @webkit", async ({ page }) => {
    await page.goto("/kit/dialogs");
    await button(page, "New message").tap();
    const sheet = page.locator("[data-slot=dialog]"), field = sheet.locator("[data-slot=combobox]"), open = sheet.locator("button[type=submit]");
    const to = page.getByRole("combobox", { name: "To" }), error = sheet.getByText("Pick at least one person.");
    const top = async () => (await sheet.boundingBox())!.y;
    const isBelow = async () => {
      await expect(error).toBeVisible();
      await expect(page.getByRole("listbox")).toHaveCount(0);
      const [box, said] = [(await field.boundingBox())!, (await error.boundingBox())!];
      expect(said.y - box.y - box.height).toBeCloseTo(4);
    };
    await open.tap();
    await isBelow();
    const before = await top();
    await to.pressSequentially("d");
    await expect(error).toHaveCount(0);
    await expect(page.getByRole("option", { name: "Daan Visser" })).toBeVisible();
    const grown = await top();
    expect(grown, "it has grown").toBeLessThan(before - 100);
    for (let i = 0; i < 2; i++) { // the same error again, for a form that is sent again
      await to.fill("");
      await open.tap();
      await isBelow();
      expect(await top(), "it stands in the room of the list").toBe(grown);
      await to.pressSequentially("d");
      await expect(error).toHaveCount(0);
    }
  });

  test("one tap on the button of a form is enough while the list is open @webkit", async ({ page }) => {
    const sheet = page.locator("[data-slot=dialog]"), open = sheet.locator("button[type=submit]"), to = page.getByRole("combobox", { name: "To" });
    await page.goto("/kit/dialogs");
    await button(page, "New message").tap();
    await to.fill("zzz");
    await expect(page.getByText("Nobody matches “zzz”")).toBeVisible();
    await open.tap();
    await expect(page.getByRole("listbox")).toHaveCount(0);
    await expect(to).toHaveAccessibleDescription("Pick at least one person.");
    await to.fill("daan");
    await expect(page.getByRole("option", { name: "Daan Visser" })).toHaveAttribute("data-highlighted");
    await open.tap();
    await expect(sheet).toHaveCount(0);
    await expect(page.getByText("Opened with Daan Visser.")).toBeVisible();
  });
});

test("one Esc closes a dialog and the tooltip of its button @webkit", async ({ page }) => {
  await page.goto("/kit/dialogs");
  const dialog = page.getByRole("dialog", { name: "New channel" }), tip = page.locator("[data-slot=tooltip]");
  await button(page, "New channel").click();
  await button(dialog, "Close").hover();
  await expect(tip).toHaveText("Close");
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(tip).toHaveCount(0);
});
