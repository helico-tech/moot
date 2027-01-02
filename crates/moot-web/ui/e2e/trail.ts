import type { BrowserContext, Page } from "@playwright/test";

type Trailed = Window & { trail?: string[] };

/** Keeps the last keys with a name, and where the focus went, for who reads why a test failed. Never a letter: it could be of a key that somebody types. */
export const follow = (pages: BrowserContext | Page) => pages.addInitScript(() => {
  const trail: string[] = [], note = (what: string) => { trail.push(`${Math.round(performance.now())} ${what}`); if (trail.length > 12) trail.shift(); };
  const on = ({ target }: Event) => target instanceof HTMLElement ? target.dataset.slot ?? target.tagName : "page";
  Object.assign(window, { trail });
  window.addEventListener("keydown", (event) => { if (event.key.length > 1) note(`${event.key} on ${on(event)}, toasts: ${document.querySelectorAll("[data-slot=toast]").length}`); }, true);
  window.addEventListener("focusin", (event) => note(`focus to ${on(event)}`), true);
});

export const soon = <T>(work: Promise<T>) => Promise.race([work, new Promise<undefined>((done) => setTimeout(done, 3000))]).catch(() => undefined);

/** Where the focus is, and how it got there. Nothing when the page is closed or hangs. */
export const trailOf = (page: Page) => soon(page.evaluate(() => {
  const { tagName, dataset, role } = document.activeElement as HTMLElement;
  return `window ${document.hasFocus() ? "has" : "without"} focus, on ${[tagName, role, dataset.slot].filter(Boolean).join(" ")}; toasts: ${document.querySelectorAll("[data-slot=toast]").length}; before that: ${(window as Trailed).trail?.join(" | ")}`;
}));
