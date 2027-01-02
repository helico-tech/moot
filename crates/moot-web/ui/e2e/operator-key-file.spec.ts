import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";

// The page that makes a key, as a downloaded file and at its own address. Neither server has it. No clipboard access or recordings.
test.use({ trace: "off", video: "off", screenshot: "off", offline: true });

const FILE = new URL("../../../../deploy/cloudflare/operator-key.html", import.meta.url), HOME = "https://helico-tech.github.io/moot/key";

test("the offline file makes a setup key or a timed rescue key", async ({ page }) => {
  const file = FILE.href;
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
      await page.getByLabel(/handle/).fill("sanne");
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
      return binding === `sanne:${time}:${key}` && time >= start && time <= Date.now();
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

test("the page makes a key at its own address, and nowhere else", async ({ page }) => {
  const asked: string[] = [], body = await readFile(FILE, "utf8"), make = page.getByRole("button", { name: "Make setup key" });
  await page.route("**/*", (route) => {
    asked.push(route.request().url());
    return route.fulfill({ contentType: "text/html", body: route.request().url().endsWith("/frame") ? `<iframe src="${HOME}"></iframe>` : body });
  });
  await page.goto(HOME);
  await make.click();
  await expect(page.getByRole("button", { name: "Copy Worker secret" })).toBeVisible();
  // Its policy stops a request before it is made.
  expect(await page.evaluate(() => fetch("/moot/other").then(() => "sent", () => "blocked"))).toBe("blocked");
  expect(asked).toEqual([HOME]);
  for (const other of ["https://helico-tech.github.io/other/key", "https://moot.example/moot/key"]) {
    await page.goto(other);
    await expect(page.getByRole("status")).toContainText(HOME);
    await expect(make).toBeHidden();
  }
  await page.goto("https://helico-tech.github.io/frame");
  await expect(page.frameLocator("iframe").getByRole("status")).toContainText(HOME);
  await expect(page.frameLocator("iframe").getByRole("button", { name: "Make setup key" })).toBeHidden();
});
