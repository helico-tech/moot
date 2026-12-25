import { expect, type Locator, type Page } from "@playwright/test";

/* What a conversation is used with, in every test: docs/design/testing.md, section 4.2. */

/** The box that one writes in. */
export const box = (page: Page, channel = "general") => page.getByRole("textbox", { name: `Message #${channel}`, exact: true });

/** Writes it key by key and sends it, as a person does: with Enter, and on a touch screen with the button. */
export async function send(page: Page, text: string) {
  const field = page.getByRole("main").getByRole("textbox", { name: /^Message / });
  await field.pressSequentially(text);
  if (await page.evaluate(() => matchMedia("(pointer: coarse)").matches)) await page.getByRole("button", { name: "Send", exact: true }).tap();
  else await field.press("Enter");
}

/** The message with exactly this text. */
export const message = (page: Page, text: string) => page.getByRole("article").filter({ has: page.locator("[data-slot=message-text]").getByText(text, { exact: true }) });
/** The texts of the messages that are on the page, in their order. */
export const texts = (page: Page) => page.locator("[data-slot=message-text]");

/** Goes back with Tab, control by control, until this one has the focus. */
export async function tabBack(page: Page, to: Locator, tab = "Tab") {
  for (let steps = 0; steps < 40; steps++) {
    if (await to.evaluate((el) => el === document.activeElement)) return;
    await page.keyboard.press(`Shift+${tab}`);
  }
  await expect(to).toBeFocused();
}

/** Scrolls a conversation up to its first message, and page after page comes on the way. */
export async function toStart(page: Page) {
  const list = page.getByRole("log");
  await expect(async () => {
    await list.evaluate((el) => { el.scrollTop = 0; });
    await expect(list.getByRole("heading", { level: 2 })).toBeInViewport({ timeout: 100 });
  }).toPass({ intervals: [0] });
}
