import type { Page } from "@playwright/test";
import { expect, passkeys, test } from "./fixtures";
import { pasteKey, privateAt } from "./operator-key";

// Even a test key belongs only in the field and the POST body, never in a recording.
test.use({ trace: "off", video: "off", screenshot: "off" });

const WRONG = "not-a-real-operator-key".padEnd(43, "_");
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

test("a setup key opens the usual form; a retry keeps the account fields but never the key", async ({ page, server, expectErrors }) => {
  const device = await passkeys(page);
  const key = page.getByLabel("Setup key"), next = button(page, "Continue"), make = button(page, "Make a passkey");
  await page.goto("/login");
  await page.getByRole("link", { name: "Set up moot" }).click();
  await button(page, "Use a setup key").click();
  await expect(key).toBeFocused();
  await expect(key).toHaveAttribute("type", "password");
  await pasteKey(key, WRONG + "extra");
  await next.click();
  await expect(key).toHaveValue("");
  await expect(key).toHaveAttribute("aria-invalid", "true");
  await pasteKey(key, WRONG);
  await next.click();
  const workspace = page.getByLabel("Workspace name");
  await expect(workspace).toBeFocused();
  await privateAt(page, "/setup", WRONG);
  await page.reload();
  await button(page, "Use a setup key").click();
  await expect(key).toHaveValue("");
  await pasteKey(key, WRONG);
  await next.click();
  await workspace.fill("Test");
  await page.getByLabel("Your name").fill("Mia");
  expectErrors(/404/);
  await make.click();
  await expect(page.getByText(/That setup key didn’t work/)).toBeVisible();
  await expect(key).toBeFocused();
  await expect(key).toHaveValue("");
  await expect(workspace).toHaveValue("Test");
  await privateAt(page, "/setup", WRONG);
  const valid = await server.setupToken();
  await pasteKey(key, valid);
  await privateAt(page, "/setup", valid);
  await device.refuse();
  await make.click();
  await expect(page.getByRole("alert")).toHaveText("No passkey was made. Try again.");
  await expect(key).toHaveValue("");
  await expect(workspace).toHaveValue("Test");
  await device.refuse(false);
  await pasteKey(key, valid);
  await make.click();
  await expect(page.getByRole("main", { name: "#general" })).toBeVisible();
  await privateAt(page, "/test/c/1", valid);
});

test("a refused setup link does not hide key entry on the next visit", async ({ page, server, expectErrors }) => {
  if (!server.worker) await server.setupLink;
  await page.goto("/setup#wrong");
  await page.getByLabel("Workspace name").fill("Test");
  await page.getByLabel("Your name").fill("Mia");
  expectErrors(/404/);
  await button(page, "Make a passkey").click();
  await expect(page.getByRole("heading", { name: "This setup link doesn’t work" })).toBeVisible();
  await page.reload();
  await button(page, "Use a setup key").click();
  await expect(page.getByLabel("Setup key")).toHaveValue("");
});

test("a rescue key needs a press, can be corrected and leads to a new passkey", async ({ page, server, expectErrors }) => {
  await server.setup();
  await passkeys(page);
  let calls = 0, deployment = "version-one";
  await page.route("**/api/v1/server.info", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, headers: { ...response.headers(), "Moot-Deployment": deployment } });
  });
  page.on("request", (request) => { if (request.url().endsWith("/auth.use_link")) calls++; });
  const key = page.getByLabel("Rescue key"), use = button(page, "Sign in on this device");
  await page.goto("/link");
  await expect(page.getByText("Deployment: version-one")).toBeVisible();
  await expect(key).toHaveAttribute("type", "password");
  await pasteKey(key, WRONG);
  await privateAt(page, "/link", WRONG);
  deployment = "version-two";
  await page.reload();
  await expect(page.getByText("Deployment: version-two")).toBeVisible();
  await expect(key).toHaveValue("");
  await pasteKey(key, `mia:123:${WRONG}`);
  await use.click();
  await expect(key).toHaveValue("");
  await pasteKey(key, WRONG);
  expect(calls).toBe(0);
  expectErrors(/404/);
  await use.click();
  await expect(page.getByText(/That rescue key didn’t work/)).toBeVisible();
  await expect(key).toBeFocused();
  await expect(key).toHaveValue("");
  await privateAt(page, "/link", WRONG);
  const valid = new URL(await server.link("mia")).hash.slice(1);
  await pasteKey(key, valid);
  await use.click();
  await expect(page.getByRole("heading", { name: "You’re signed in, Mia" })).toBeVisible();
  await privateAt(page, "/link", valid);
  expect(calls).toBe(2);
  await button(page, "Make a passkey").click();
  await expect(page.getByRole("main", { name: "#general" })).toBeVisible();
});
