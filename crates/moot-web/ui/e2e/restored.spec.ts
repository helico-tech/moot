import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

// Back and Forward as everybody's browser has them: it keeps the page that one leaves, and shows it again as it was.
// Playwright turns that off, so here is a browser that has it on. docs/design/ui.md, section 3 ("Another workspace is another page load").
test.use({ launchOptions: { ignoreDefaultArgs: ["--disable-back-forward-cache"] } });

const name = (page: Page, workspace: string) => page.getByRole("button", { name: workspace, exact: true });
const noteKept = (page: Page) => page.addInitScript(() => window.addEventListener("pageshow", ({ persisted }) => { if (persisted) sessionStorage.setItem("restored", "yes"); }));
/** Goes back, and sees to it that the browser really had kept the page. */
async function back(page: Page) {
  await page.evaluate(() => { sessionStorage.removeItem("restored"); history.back(); });
  // When it had not, the browser says why: the address, what stood in the way, and the same of frames.
  await expect.poll(() => page.evaluate(() => sessionStorage.getItem("restored") ?? JSON.stringify((performance.getEntriesByType("navigation")[0] as PerformanceNavigationTiming & { notRestoredReasons?: unknown })?.notRestoredReasons ?? "no reason")).catch(() => null), "the page was kept").toBe("yes");
}

test("Back to a page that the browser had kept loads it again", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("about:blank");
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  sanne.expectErrors(/WebSocket .* Page entered Back-Forward Cache/); // it ends the stream of a page that it keeps
  await noteKept(page);

  // The dialog that made a workspace is over, and the new one is in the list.
  await page.goto(`${server.url}/server/workspaces`);
  await page.getByRole("button", { name: "New workspace" }).click();
  await page.getByRole("textbox", { name: "Name" }).fill("Third");
  await page.getByRole("button", { name: "Create workspace" }).click();
  await expect(name(page, "Third")).toBeVisible();
  await back(page);
  await expect(page.getByRole("list", { name: "Workspaces" }).getByRole("listitem")).toHaveCount(3);
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // The workspace that one came back to is the last one that this browser had.
  await page.goto(server.at("/c/1"));
  await page.getByRole("button", { name: "Test", exact: true }).click();
  await page.getByRole("menuitem", { name: "Other" }).click();
  await expect(name(page, "Other")).toBeVisible();
  await back(page);
  await expect(name(page, "Test")).toBeVisible();
  await page.goto(`${server.url}/`);
  await expect(page).toHaveURL(server.at("/c/1"));
});

test("while it loads again, a page shows its background and nothing of the old one", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("about:blank"), list = page.getByRole("list", { name: "Workspaces" });
  sanne.expectErrors(/WebSocket .* Page entered Back-Forward Cache/);
  await page.emulateMedia({ colorScheme: "dark" }); // white is what a browser paints by itself
  await noteKept(page);
  // Playwright's own screenshot waits for the page that is on its way.
  const devtools = await page.context().newCDPSession(page), picture = async () => (await devtools.send("Page.captureScreenshot")).data;

  await page.goto(`${server.url}/server/workspaces`);
  await expect(list).toBeVisible();
  await page.evaluate(() => document.getElementById("root")!.remove());
  const empty = await picture();
  await page.reload();
  await expect(list).toBeVisible();
  await page.goto(server.at("/c/1"));
  await expect(name(page, "Test")).toBeVisible();

  // A capture started during the history traversal can wait for the wrong document.
  await devtools.send("Page.enable");
  let restored: string | undefined;
  devtools.on("Page.frameNavigated", ({ frame, type }) => {
    if (frame.url === `${server.url}/server/workspaces`) restored = type;
  });
  server.pause();
  try {
    await page.evaluate(() => { history.back(); });
    await expect.poll(async () => ({
      restored,
      background: restored === "BackForwardCacheRestore" && (await picture()) === empty,
    }), "only the background of the restored document is there").toEqual({ restored: "BackForwardCacheRestore", background: true });
  } finally { server.resume(); }
  await expect(list).toBeVisible();
  expect(await page.evaluate(() => sessionStorage.getItem("restored")), "the page was kept").toBe("yes");
});
