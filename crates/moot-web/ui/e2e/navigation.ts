import type { Page } from "@playwright/test";

/** Count new documents, not late load notifications from an earlier navigation. */
export async function documentLoads(page: Page) {
  const key = "test.documentLoads";
  await page.addInitScript((key) => {
    if (window === window.top && location.origin !== "null") {
      sessionStorage.setItem(key, String(Number(sessionStorage.getItem(key)) + 1));
    }
  }, key);
  return () => page.evaluate((key) => Number(sessionStorage.getItem(key)), key);
}
