import { expect, type Page } from "@playwright/test";

/** Scrolls a conversation up to its first message, and page after page comes on the way. */
export async function toStart(page: Page) {
  const list = page.getByRole("log");
  await expect(async () => {
    await list.evaluate((el) => { el.scrollTop = 0; });
    await expect(list.getByRole("heading", { level: 2 })).toBeInViewport({ timeout: 100 });
  }).toPass({ intervals: [0] });
}
