import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

// Back and Forward as everybody's browser has them: it keeps the page that one leaves, and shows it again as it was.
// Playwright turns that off, so here is a browser that has it on. docs/design/ui.md, section 3 ("Another workspace is another page load").
test.use({ launchOptions: { ignoreDefaultArgs: ["--disable-back-forward-cache"] } });

const name = (page: Page, workspace: string) => page.getByRole("button", { name: workspace, exact: true });
/** Goes back, and sees to it that the browser really had kept the page. */
async function back(page: Page) {
  await page.evaluate(() => { sessionStorage.removeItem("restored"); history.back(); });
  await expect.poll(() => page.evaluate(() => sessionStorage.getItem("restored")).catch(() => null), "the page was kept").toBe("yes");
}

test("Back to a page that the browser had kept loads it again", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("about:blank");
  await mia.api("workspace.create", { name: "Other", address: "other" });
  mia.expectErrors(/WebSocket .* Page entered Back-Forward Cache/); // it ends the stream of a page that it keeps
  await page.addInitScript(() => window.addEventListener("pageshow", ({ persisted }) => { if (persisted) sessionStorage.setItem("restored", "yes"); }));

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
