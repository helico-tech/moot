import type { Page } from "@playwright/test";
import { expect, passkeys, test } from "./fixtures";
import { pasteKey, privateAt } from "./operator-key";

// Even a test key belongs only in the field and the POST body, never in a recording.
test.use({ trace: "off", video: "off", screenshot: "off" });

const WRONG = "not-a-real-operator-key".padEnd(43, "_");
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

test("a setup key opens the usual form; a retry keeps the account fields but never the key", async ({ page, server, expectErrors }) => {
  const device = await passkeys(page);
  if (!server.worker) await page.route("**/api/v1/server.info", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, headers: { ...response.headers(), "Moot-Deployment": "setup" } });
  });
  const key = page.getByLabel("Setup key"), next = button(page, "Continue"), make = button(page, "Make a passkey");
  await page.goto("/login");
  await page.getByRole("link", { name: "Set up moot" }).click();
  await button(page, "Use a setup key").click();
  await expect(key).toBeFocused();
  await expect(key).toHaveAttribute("type", "password");
  const hint = /Paste the 43-character key you saved as MOOT_SETUP_KEY ?\. Cloudflare doesn’t show it again\. Lost it\? Go back and make a new one\./;
  await expect(key).toHaveAccessibleDescription(new RegExp(`^${hint.source}$`));
  await pasteKey(key, WRONG + "extra");
  await next.click();
  await expect(key).toHaveValue("");
  await expect(key).toHaveAttribute("aria-invalid", "true");
  await expect(key).toHaveAccessibleDescription(new RegExp(`^Enter the setup key\\. ${hint.source}$`));
  await button(page, "Back").click();
  await button(page, "Use a setup key").click();
  await expect(key).toHaveValue("");
  await expect(key).not.toHaveAttribute("aria-invalid", "true");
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
  await page.getByRole("link", { name: "Make a new one" }).click();
  await button(page, "Use a setup key").click();
  await expect(key).toHaveValue("");
  await pasteKey(key, valid);
  await next.click();
  await expect(workspace).toHaveValue("Test");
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
  const key = page.getByLabel("Rescue key", { exact: true }), use = button(page, "Sign in on this device");
  await page.goto("/link");
  const source = page.getByRole("link", { name: "key page", exact: true });
  await expect(source).toHaveAttribute("href", "https://github.com/helico-tech/moot/blob/main/deploy/cloudflare/operator-key.html");
  await expect(source).toHaveAttribute("target", "_blank");
  await expect(page.locator("ol > li")).toHaveText([
    "On the key page, press Download raw file.",
    "Open the downloaded file in your browser.",
    "Type your handle and press Make rescue key. You have 10 minutes from now.",
    "In Cloudflare, open this Worker, then Settings, then Variables and Secrets. Add a secret named MOOT_RESCUE_KEY. Paste the long text from Copy Worker secret and press Deploy.",
    "Press Copy key for moot and paste the rescue key below. It works once.",
  ]);
  await expect(page.getByText("Running version. It changes after you deploy.", { exact: true })).toBeVisible();
  await expect(page.locator("code").getByText("version-one", { exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Sign in with a rescue key" })).toBeVisible();
  await expect(page.getByText("For a server admin who lost their passkey. Anyone else: ask a server admin for a sign-in link.")).toBeVisible();
  await expect(page.getByRole("link", { name: "Go to sign in" })).toHaveAttribute("href", "/login");
  const hint = "Use Copy key for moot, or paste only the 43 characters after the last colon in the Worker secret.";
  await expect(key).toHaveAttribute("type", "password");
  await pasteKey(key, WRONG);
  await privateAt(page, "/link", WRONG);
  deployment = "version-two";
  await page.reload();
  const receipt = page.locator("code").getByText("version-two", { exact: true });
  await expect(receipt).toBeVisible();
  await expect(key).toHaveValue("");
  await pasteKey(key, `mia:123:${WRONG}`);
  await use.click();
  await expect(key).toHaveValue("");
  await expect(key).toHaveAttribute("aria-invalid", "true");
  await expect(key).toHaveAccessibleDescription(`Enter the rescue key. ${hint}`);
  await expect(receipt).toBeVisible();
  await pasteKey(key, WRONG);
  expect(calls).toBe(0);
  expectErrors(/404/);
  await use.click();
  await expect(key).toHaveAccessibleDescription(`That rescue key didn’t work. ${hint} Check it or make a new one.`);
  await expect(receipt).toBeVisible();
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
