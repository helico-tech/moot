import { stat } from "node:fs/promises";
import type { Page } from "@playwright/test";
import { box, texts } from "./chat";
import { expect, test } from "./fixtures";
import { atHome, signIn, DAAN } from "./person";
import type { Output } from "../src/api/client";
import { BINARY, Server } from "./server";

/*
 * The budgets of docs/design/testing.md, section 10, on the release binary: `just speed`. All rows are measured before
 * any can fail, so the table is always whole. Times are for an Apple silicon laptop.
 */

/** A KB is 1000 bytes. */
const KB = 1000;

/** Every page tells when it was pressed last, and its tasks of more than 50 ms: a shorter one is not reported. Times are in ms since 1970, so those of two browsers compare. */
type Told = { pressed: number; tasks: number[] };
const tell = () => {
  const told: Told = { pressed: 0, tasks: [] };
  Object.assign(window, { told });
  for (const kind of ["keydown", "click"]) document.addEventListener(kind, (event) => { told.pressed = performance.timeOrigin + event.timeStamp; }, true);
  new PerformanceObserver((list) => { for (const { duration } of list.getEntries()) told.tasks.push(duration); }).observe({ type: "longtask" });
};
const told = (page: Page) => page.evaluate(() => (window as unknown as { told: Told }).told);
const forget = (page: Page) => page.evaluate(() => { (window as unknown as { told: Told }).told.tasks.length = 0; });

/** Looks out for a last message like this, or for any. What it gives says when that was on the screen. */
async function lookOut(page: Page, last = "") {
  const seen = await page.evaluateHandle((last) => ({
    at: new Promise<number>((then) => {
      const look = () => {
        const text = [...document.querySelectorAll("[data-slot=message-text]")].at(-1)?.textContent;
        if (!text?.includes(last)) return;
        watch.disconnect();
        requestAnimationFrame(() => setTimeout(() => then(performance.timeOrigin + performance.now()))); // after it is drawn
      };
      const watch = new MutationObserver(look);
      watch.observe(document, { childList: true, subtree: true });
      look();
    }),
  }), last);
  return () => seen.evaluate(({ at }) => at);
}

const team = { kind: "team", env: { MOOT_METRICS: "127.0.0.1:0" } } as const;
test.use({ serve: team });

test("the budgets hold", async ({ page, context, server, browser }) => {
  test.setTimeout(60_000);
  await signIn(context, server);
  const rows: { what: string; measured: number; budget: number; unit: "ms" | "KB" | "MB" }[] = [];

  // The server of this test has already started once: the first time macOS looks through a new binary.
  const starts: number[] = [];
  for (let i = 0; i < 5; i++) {
    const begin = performance.now();
    const server = await Server.start(team);
    try {
      expect((await fetch(`${server.url}/healthz`)).status).toBe(200);
      starts.push(performance.now() - begin);
    } finally {
      await server.remove();
    }
  }
  rows.push({ what: "start to /healthz, demo, slowest of 5", measured: Math.max(...starts), budget: 300, unit: "ms" });

  await page.goto("/", { waitUntil: "networkidle" });
  // It comes when the browser is idle, and on a busy machine that can be after the network was.
  await page.waitForFunction(() => performance.getEntriesByType("resource").some(({ name }) => name.includes("/later-parts")));
  // Without what comes behind it: the dialogs, and what only they need. Theirs is the first of those files.
  const files = await page.evaluate(() => {
    const all = performance.getEntriesByType("resource") as PerformanceResourceTiming[], later = all.find(({ name }) => name.includes("/later-parts"));
    return all.filter(({ startTime }) => later && startTime < later.startTime).map((file) => ({ url: file.name, bytes: file.encodedBodySize }));
  });
  for (const [what, ending, budget] of [["JavaScript", ".js", 340], ["CSS", ".css", 20]] as const) {
    const sent = files.filter(({ url }) => url.endsWith(ending)).reduce((sum, { bytes }) => sum + bytes, 0);
    expect(sent, `${what} of the web app; is it in this binary?`).toBeGreaterThan(0);
    rows.push({ what: `${what} for the first screen, as sent`, measured: sent / KB, budget, unit: "KB" });
  }

  rows.push({ what: "the release binary", measured: (await stat(BINARY)).size / KB / KB, budget: 20, unit: "MB" });

  // Sanne writes, and Daan has the same channel open.
  await context.addInitScript(tell);
  const other = atHome(await browser.newContext(), server);
  await signIn(other, server, DAAN);
  const his = await other.newPage(), mine: number[] = [], others: number[] = [];
  for (const where of [page, his]) await where.goto("/c/general");
  for (const where of [page, his]) await expect(texts(where).last()).toBeVisible();
  for (let i = 1; i <= 20; i++) {
    const text = `On my way, stop ${i} of 20.`, [here, there] = [await lookOut(page, text), await lookOut(his, text)];
    await box(page).fill(text);
    await box(page).press("Enter");
    const [me, him] = await Promise.all([here(), there()]), { pressed } = await told(page);
    mine.push(me - pressed);
    others.push(him - pressed);
  }
  await other.close();
  const p95 = (all: number[]) => all.toSorted((a, b) => a - b)[Math.ceil(all.length * 0.95) - 1]!;
  rows.push({ what: "Enter to shown in another browser, p95 of 20", measured: p95(others), budget: 150, unit: "ms" });
  rows.push({ what: "Enter to my own message shown, p95 of 20", measured: p95(mine), budget: 50, unit: "ms" });

  const boot = (await (await context.request.post(server.at("/api/v1/client.boot"), { data: {}, headers: { origin: server.url } })).json()) as Output<"client.boot">;
  const channels = new Map(boot.channels.map(({ name, id }) => [name, id]));
  // Each opens at its newest message, and not at the first unread one.
  for (const name of ["website", "deploys", "random"]) await context.request.post(server.at("/api/v1/channel.mark_read"), { data: { channel: channels.get(name)! }, headers: { origin: server.url } });
  // From one channel to the next in the sidebar, first those that have not been open yet.
  for (const [what, budget] of [["not seen before", 200], ["seen before", 100]] as const) {
    const times: number[] = [];
    for (const name of ["random", "website", "platform", "deploys", "general"]) {
      if (what === "not seen before" && name === "general") continue;
      const last = (await context.request.post(server.at("/api/v1/message.list"), { data: { channel: channels.get(name)!, limit: 1 }, headers: { origin: server.url } }).then((answer) => answer.json()) as Output<"message.list">).items[0]!.text;
      const shown = await lookOut(page, last.split("\n")[0]);
      await page.getByRole("navigation").getByRole("link", { name }).click();
      times.push(await shown() - (await told(page)).pressed);
    }
    rows.push({ what: `switch to a channel ${what}, slowest`, measured: Math.max(...times), budget, unit: "ms" });
  }

  // The browser loads the other one: the press is noted on the page that goes.
  const moves: number[] = [];
  for (const name of ["Canal Rowing Club", "Stroopwafel Software", "Canal Rowing Club"]) {
    await page.getByRole("navigation").getByRole("button").first().click();
    const link = page.getByRole("menuitem", { name });
    await expect(link).toBeVisible();
    await page.evaluate(() => document.addEventListener("click", (event) => sessionStorage.setItem("pressed", String(performance.timeOrigin + event.timeStamp)), { capture: true, once: true }));
    const [loaded] = await Promise.all([page.waitForEvent("domcontentloaded"), link.click()]);
    const shown = await lookOut(loaded);
    moves.push(await shown() - Number(await loaded.evaluate(() => sessionStorage.getItem("pressed"))));
  }
  rows.push({ what: "going to another workspace, slowest of 3", measured: Math.max(...moves), budget: 1000, unit: "ms" });

  // A slow machine that has never been here: nothing is in its cache.
  const opened: number[] = [];
  for (let i = 0; i < 3; i++) {
    const fresh = atHome(await browser.newContext(), server);
    await fresh.addInitScript(tell);
    await signIn(fresh, server);
    const slow = await fresh.newPage();
    await (await fresh.newCDPSession(slow)).send("Emulation.setCPUThrottlingRate", { rate: 4 });
    await slow.goto("/c/general", { waitUntil: "commit" });
    const shown = await lookOut(slow);
    opened.push(await shown() - await slow.evaluate(() => performance.timeOrigin));
    if (i < 2) { await fresh.close(); continue; }

    await expect(box(slow)).toBeFocused();
    await slow.waitForLoadState("networkidle");
    expect((await told(slow)).tasks.length, "a page that opens has long tasks: are they told?").toBeGreaterThan(0);
    await forget(slow);
    await slow.keyboard.type("The van leaves at eight, and there is room for two more people and one cargo bike. Who would like to come?".slice(0, 100));
    rows.push({ what: "longest task over 50 ms while typing, 4x slower", measured: Math.max(0, ...(await told(slow)).tasks), budget: 50, unit: "ms" });

    await forget(slow);
    await slow.getByRole("log").hover();
    await expect(async () => {
      await slow.mouse.wheel(0, -600);
      await expect(slow.getByRole("log").getByRole("heading", { level: 2 })).toBeInViewport({ timeout: 50 });
    }).toPass({ intervals: [0], timeout: 30_000 });
    rows.push({ what: "the same while scrolling to the first message", measured: Math.max(0, ...(await told(slow)).tasks), budget: 100, unit: "ms" });
    await fresh.close();
  }
  rows.push({ what: "address to messages, 4x slower, slowest of 3", measured: Math.max(...opened), budget: 1500, unit: "ms" });

  const line = (what: string, measured: string, budget: string) => `${what.padEnd(50)}${measured.padStart(12)}${budget.padStart(12)}`;
  const over = rows.filter(({ measured, budget }) => measured > budget);
  console.log(["", line("", "measured", "budget"), ...rows.map((row) =>
    line(row.what, `${row.measured.toFixed(1)} ${row.unit}`, `${row.budget} ${row.unit}`) + (over.includes(row) ? "  too much" : ""))].join("\n"));
  expect(over.map(({ what }) => what), "past the budget").toEqual([]);
});
