import type { Page } from "@playwright/test";

/** Count new documents, not late load notifications from an earlier navigation. */
export async function documentLoads(page: Page) {
  const key = "test.documentLoads";
  await page.addInitScript((key) => {
    if (window === window.top && location.origin !== "null") {
      sessionStorage.setItem(key, String(Number(sessionStorage.getItem(key)) + 1));
    }
  }, key);
  // A page on its way to the next document cannot be read: no number then, so a poll asks again and a single look fails.
  return () => page.evaluate((key) => Number(sessionStorage.getItem(key)), key)
    .catch((error: unknown) => { if (/context was destroyed/.test(String(error))) return "on its way"; throw error; });
}
