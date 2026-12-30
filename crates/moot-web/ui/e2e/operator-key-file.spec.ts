import { expect, test } from "@playwright/test";

// A downloaded operator file, not a page on either server. No clipboard access or recordings.
test.use({ trace: "off", video: "off", screenshot: "off", offline: true });

test("the offline file makes a setup key or a timed rescue key", async ({ page }) => {
  const file = new URL("../../../../deploy/cloudflare/operator-key.html", import.meta.url).href;
  const requests: string[] = [];
  page.on("request", request => requests.push(new URL(request.url()).protocol));
  await page.clock.install({ time: new Date("2026-12-30T12:00:00Z") });
  await page.clock.pauseAt(new Date("2026-12-30T12:01:00Z"));
  for (const purpose of ["setup", "rescue"]) {
    await page.goto(file);
    if (purpose === "rescue") {
      for (const handle of ["wrong:handle", "everyone"]) {
        await page.getByLabel(/handle/).fill(handle);
        await page.getByRole("button", { name: "Make rescue key" }).click();
        await expect(page.getByRole("button", { name: "Copy Worker secret" })).toBeHidden();
      }
      await page.getByLabel(/handle/).fill("mia");
    }
    // Check inside the page. Return no secrets, even in a failing assertion.
    expect(await page.evaluate(purpose => {
      const copies: string[] = [];
      Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text: string) => { copies.push(text); } } });
      const start = Date.now();
      for (const id of [purpose, "worker", "moot"]) document.getElementById(id)!.click();
      const [binding, key] = copies;
      if (copies.length !== 2 || !binding || !key || !/^[\w-]{42}[AEIMQUYcgkosw048]$/.test(key)) return false;
      if ([document.documentElement.outerHTML, location.href, JSON.stringify(history.state)].some(text => text.includes(key))) return false;
      if (purpose === "setup") return key === binding;
      const time = Number(binding.split(":")[1]);
      return binding === `mia:${time}:${key}` && time >= start && time <= Date.now();
    }, purpose)).toBe(true);
    await expect(page.getByText(`MOOT_${purpose.toUpperCase()}_KEY`)).toBeVisible();
  }
  await page.clock.fastForward(599_999);
  await page.getByRole("button", { name: "Copy Worker secret" }).click();
  await expect(page.getByRole("status")).toHaveText("Worker secret copied.");
  await page.clock.fastForward(1);
  await expect(page.getByRole("button", { name: "Copy key for moot" })).toBeHidden();
  await expect(page.getByRole("status")).toContainText("no longer holds a key");
  expect(requests.every(protocol => protocol === "file:")).toBe(true);
});
