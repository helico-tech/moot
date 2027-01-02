import type { Output } from "../src/api/client";
import { expect, test } from "./fixtures";

test("How it is: copy the check, log more for a while, see it again and end it", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/server/workspaces");
  const check = page.waitForResponse("**/api/v1/server.check");
  await page.getByRole("link", { name: "How it is" }).click();
  const { report } = await (await check).json() as Output<"server.check">;
  await expect(page.getByText("All is well.")).toBeVisible();
  await page.evaluate(() => { navigator.clipboard.writeText = async (text) => { document.body.dataset.copied = text; }; });
  await page.getByRole("button", { name: "Copy for a bug report" }).click();
  expect(await page.evaluate(() => document.body.dataset.copied)).toBe(report);
  expect(report).not.toMatch(/Sanne|localhost|Test/);
  await page.evaluate(() => { navigator.clipboard.writeText = () => Promise.reject(new DOMException("No.", "NotAllowedError")); });
  await page.getByRole("button", { name: "Copy for a bug report" }).click();
  await expect(page.getByRole("group", { name: "Copy for a bug report" }).locator("code")).toHaveText(report);

  const log = page.getByRole("textbox", { name: "Log level" }), slow = page.getByRole("textbox", { name: "Count a request as slow after" });
  const duration = page.getByRole("textbox", { name: "How long" }), more = page.getByRole("button", { name: "Log more" });
  await expect(page.getByText(/With http=debug the log says what is asked and when, and not by whom/)).toBeVisible();
  await log.fill("http=debug,push=debug");
  await slow.fill("200ms");
  await duration.fill("25h");
  sanne.expectErrors(/400/);
  await more.click();
  await expect(duration).toHaveAttribute("aria-invalid", "true");
  await duration.fill("2h");
  await more.click();
  const active = page.getByText(/^Changed by account 1 until/), end = page.getByRole("button", { name: "End now" });
  await expect(active).toBeVisible();
  await page.reload();
  await expect(active).toBeVisible();
  await expect(page.getByText(/^Now:/)).toContainText("http=debug");
  await expect(page.getByText(/^Now:/)).toContainText("200ms");
  // Submitting a blank form is not a request to stop.
  await more.click();
  await expect(log).toHaveAttribute("aria-invalid", "true");
  await expect(end).toBeVisible();
  await end.click();
  await expect(page.getByText(/^Now:/)).toHaveText("Now: info · Slow requests: 1s");
  await expect(end).toHaveCount(0);
  expect((await sanne.api("server.check", {})).log.by_id).toBeNull();
  await slow.fill("300ms");
  await more.click();
  await expect(active).toBeVisible();
  await expect(page.getByText(/^Now:/)).toHaveText("Now: info · Slow requests: 300ms");
});

test("older problems and finding one by request number", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/server/workspaces");
  const entry = await page.locator('script[src*="/assets/index-"]').first().getAttribute("src");
  const script = new URL(entry!, server.url).pathname;
  const numbers = [];
  for (let line = 1; line <= 6; line++) {
    const response = await page.request.post(`${server.url}/api/v1/client.report`, {
      headers: { origin: server.url },
      data: { kind: "crash", page: "/", error: "TypeError", version: "this", location: `${script}:${line}:1` },
    });
    expect(response.status()).toBe(200);
    numbers.push(response.headers()["x-request-id"]!);
  }
  await page.getByRole("link", { name: "How it is" }).click();
  const problems = page.getByRole("list", { name: "Problems" });
  await expect(problems.getByRole("listitem")).toHaveCount(5);
  await page.getByRole("button", { name: "Show older problems" }).click();
  await expect(problems).toContainText(numbers[0]!);
  await page.getByLabel("Request number").fill(numbers[0]!);
  await page.getByRole("button", { name: "Filter" }).click();
  await expect(problems.getByRole("listitem")).toHaveCount(1);
  await expect(problems).toContainText(numbers[0]!);
});

test("a server warning reaches an admin on the phone, not a member", async ({ server, page: login }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  if (server.worker) {
    // There is no process that can end uncleanly. Three provider failures raise an admin warning.
    await server.restart({ MOOT_OIDC_ISSUER: "http://localhost:1", MOOT_OIDC_CLIENT_ID: "moot", MOOT_OIDC_CLIENT_SECRET: "not-a-real-secret", MOOT_OIDC_NAME: "Stroopwafel ID" });
    for (let n = 0; n < 3; n++) {
      await login.goto("/login");
      await login.getByRole("button", { name: "Sign in with Stroopwafel ID" }).click();
      await expect(login.getByText(/can’t reach Stroopwafel ID/)).toBeVisible();
    }
  } else {
    await server.crash();
    await server.start();
  }
  const page = await sanne.open("/", { size: "phone" }), member = await ben.open("/", { size: "phone" });
  const workspace = page.getByRole("button", { name: "Test", exact: true });
  await expect(workspace).toHaveAccessibleDescription("The server needs attention.");
  await workspace.click();
  const link = page.getByRole("menuitem", { name: "Server settings" });
  await expect(link).toHaveAccessibleDescription("The server needs attention.");
  await link.click();
  await page.getByRole("link", { name: /How it is.*needs attention/ }).click();
  await expect(page.getByText(server.worker ? /Sign-ins are failing/ : /The last run ended unexpectedly/)).toBeVisible();
  await expect(page.getByText("All is well.")).toHaveCount(0);
  await page.getByRole("button", { name: "Back to workspaces" }).click();
  await expect(page.getByRole("heading", { name: "Workspaces" })).toBeVisible();

  const his = member.getByRole("button", { name: "Test", exact: true });
  await his.click();
  await expect(member.getByRole("menuitem", { name: "Invite people" })).toBeVisible();
  await expect(his).not.toHaveAttribute("aria-description");
  await expect(member.getByRole("menuitem", { name: "Server settings" })).toHaveCount(0);
  await member.goto("/server/health");
  await expect(member.getByRole("heading", { name: "This page doesn’t exist" })).toBeVisible();
});
