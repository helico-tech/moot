import { createHash } from "node:crypto";
import { globSync, mkdirSync, rmSync } from "node:fs";
import path from "node:path";
import type { Page } from "@playwright/test";
import { expect, test } from "../fixtures";
import { signIn, SIZES as WINDOWS } from "../person";
import { fileName, FOLDER, PICTURES, type Picture, type Size, type Theme } from "./report";
import { focusScan, inWords, notchScan, uxScan, watchLayout } from "./scan";
import { IN_BETWEEN, screens, SWEPT, type Screen } from "./screens";

/* Every row of the screen catalogue, in both sizes and both themes, with the UX scan on each (testing.md, section 6). */

const NOW = 1_773_325_800_000; // Thursday 2026-03-12, 14:30 UTC, for the server and the browser: two runs give the same screens

const SIZES = {
  // SHOT_SCALE=2 is for the pictures of the product site.
  desktop: { ...WINDOWS.desktop, deviceScaleFactor: Number(process.env.SHOT_SCALE ?? 1) },
  phone: WINDOWS.phone,
};
/** At and just below each breakpoint of ui.md, and at the ends of what people have. The narrow ones are phones. */
const WIDTHS = { desktop: [700, 1024, 1099, 1100, 1920], phone: [320, 699] };

/** Fonts and images are there, nothing is busy, the mouse is out of the way or where the screen wants it, and the last frame is drawn. */
async function settled(page: Page, { busy, rest }: Pick<Screen, "busy" | "rest">) {
  if (rest) await rest(page).hover();
  else await page.mouse.move(0, 0);
  // A page that has not drawn yet passes every check. A right pane can lie over the `main`.
  await expect(page.locator("main, aside").filter({ visible: true }).first()).toBeVisible();
  if (!busy) await expect(page.locator("[aria-busy=true]")).toHaveCount(0);
  await page.evaluate(async () => {
    const near = (img: HTMLImageElement) => {
      if (img.loading !== "lazy") return true;
      // One that is scrolled out of its list, under the header, does not load either.
      let { top, bottom } = img.getBoundingClientRect();
      [top, bottom] = [Math.max(top, 0), Math.min(bottom, innerHeight)];
      for (let up = img.parentElement; up; up = up.parentElement) {
        if (getComputedStyle(up).overflowY === "visible") continue;
        const box = up.getBoundingClientRect();
        [top, bottom] = [Math.max(top, box.top), Math.min(bottom, box.bottom)];
      }
      return top < bottom;
    };
    await document.fonts.ready;
    await Promise.all([...document.images].filter((img) => near(img) && !img.complete).map((img) => new Promise((done) => { img.onload = img.onerror = done; })));
    for (let frame = 0; frame < 2; frame++) await new Promise(requestAnimationFrame);
  });
}

/** What the page says, with what stands in its fields. */
const says = (page: Page) => page.evaluate(() => {
  const fields = [...document.querySelectorAll<HTMLInputElement>("input, textarea")].filter((el) => el.checkVisibility());
  return [document.body.innerText, ...fields.map((el) => el.value || el.placeholder)].filter(Boolean).join("\n");
});

async function photograph(page: Page, screen: Screen, size: Size, theme: Theme): Promise<Picture> {
  await settled(page, screen);
  const file = fileName(screen.id, size, theme);
  // Chromium draws 16 384 px and then starts again at the top. A page of the kit that is higher on a phone is taken at 1×.
  const scale = await page.evaluate(() => innerHeight * devicePixelRatio > 16_384) ? "css" : "device";
  const picture = await page.screenshot({ path: path.join(FOLDER, file), scale, animations: "disabled", caret: "hide" });
  const sha256 = createHash("sha256").update(picture).digest("hex");
  // The page of a binary without the web app has the system's font (ui.md, 5.14).
  const findings = await uxScan(page, { inter: screen.server !== "no-ui" });
  return { id: screen.id, size, theme, file, sha256, text: await says(page), findings: findings.map(inWords) };
}

// GitHub gives each of three machines a third of this list. Take every third screen, and both its sizes: those of a conversation stand
// together in the catalogue, and take the longest.
const mixed = [0, 1, 2].flatMap((third) => screens.filter((_, i) => i % 3 === third));
for (const screen of mixed) for (const size of (["desktop", "phone"] as const).filter((size) => (screen.only ?? size) === size)) test.describe(() => {
  test.use({ ...SIZES[size], colorScheme: "light", serviceWorkers: screen.workers ? "allow" : "block", serve: { kind: screen.server ?? "team", env: { MOOT_TEST_NOW: String(NOW), ...screen.env } } });

  test(`${screen.id} ${size}`, async ({ page, context, server, watch }, info) => {
    mkdirSync(FOLDER, { recursive: true });
    // When this run fails before the picture, the one of an earlier run must not pass for it.
    const mine = size === "desktop" ? (["desktop", "middle"] as const) : ([size] as const);
    for (const old of mine) for (const file of globSync(`${fileName(screen.id, old, "*")}`, { cwd: FOLDER })) rmSync(path.join(FOLDER, file));

    const taken: Picture[] = [];
    const note = (...lines: string[]) => taken.at(-1)?.findings.push(...lines);
    const heard = () => note(...watch.take().map((line) => `console: ${line}`));
    try {
      watch.allow(...(screen.allow ?? []));
      await watchLayout(context);
      await page.clock.setFixedTime(NOW);
      if ((screen.server ?? "team") === "team" && screen.as !== "nobody") await signIn(context, server, screen.as);
      await screen.before?.(page, server);
      const path = typeof screen.path === "string" ? screen.path : await screen.path(server);
      await page.goto(screen.at === "server" ? server.url + path : path);
      await settled(page, screen); // a person also waits for the page before pressing something
      await screen.reach?.(page, server);
      await settled(page, screen);
      // The kit is photographed whole: as a window that is as high as the page, so that the scan can reach all of it.
      if (screen.id.startsWith("kit/")) {
        const height = await page.evaluate(() => document.documentElement.scrollHeight);
        await page.setViewportSize({ width: SIZES[size].viewport.width, height });
      }

      const both = async (as: Size) => {
        for (const theme of ["light", "dark"] as const) {
          await page.emulateMedia({ colorScheme: theme });
          taken.push(await photograph(page, screen, as, theme));
          heard();
        }
      };
      await both(size);
      if (size === "desktop" && IN_BETWEEN.includes(screen.id)) {
        await page.setViewportSize({ width: 900, height: 900 });
        await both("middle");
      }
      if (SWEPT.includes(screen.id)) for (const width of WIDTHS[size]) {
        await page.setViewportSize({ width, height: SIZES[size].viewport.height });
        await settled(page, screen);
        note(...(await uxScan(page)).map((f) => `${inWords(f)} (in a window ${width} px wide)`));
      }
      if (size === "phone") {
        await page.setViewportSize(SIZES.phone.viewport);
        note(...(await notchScan(page)).map(inWords));
      }
      if (size === "desktop") {
        await page.setViewportSize(SIZES.desktop.viewport);
        const focus = await focusScan(page);
        for (const picture of taken) if (picture.size === "desktop") picture.findings.push(...focus[picture.theme].map(inWords));
      }
      heard();
    } finally {
      await info.attach(PICTURES, { body: JSON.stringify(taken), contentType: "application/json" });
    }
    expect(taken.flatMap(({ theme, findings }) => findings.map((line) => `${theme}: ${line}`)), "the UX scan").toEqual([]);
  });
});
