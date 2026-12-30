import { expect, type Locator, type Page } from "@playwright/test";
import type { Server } from "./server";

// Unlike fill(), evaluate does not include the supplied key in a failed action’s call log.
export async function pasteKey(field: Locator, key: string) {
  await expect(field).toHaveAttribute("type", "password");
  await field.evaluate((input: HTMLInputElement, text) => {
    input.value = text;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  }, key);
}

// Compare booleans only: neither the key nor the contents of a tab belong in a failure report.
export async function privateAt(page: Page, path: string, key: string) {
  expect(await page.evaluate(({ path, key }) => {
    const entries = window.navigation.entries().map(entry => [entry.url, entry.getState()]);
    return location.pathname === path && !location.search && !location.hash &&
      !JSON.stringify([entries, history.state, localStorage, sessionStorage]).includes(key);
  }, { path, key })).toBe(true);
}

/** A reload keeps the account fields but never the operator key. */
export async function enterSetupKey(page: Page, key: string) {
  await page.getByRole("button", { name: "Use a setup key" }).press("Enter");
  const field = page.getByLabel("Setup key");
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("");
  await pasteKey(field, key);
  await field.press("Enter");
  await expect(page.getByLabel("Workspace name")).toBeFocused();
  await privateAt(page, "/setup", key);
}

/** Only native has a setup link. Return the address to revisit after setup. */
export async function openSetup(page: Page, server: Server) {
  const address = server.worker ? server.at("/setup") : await server.setupLink;
  await page.goto(address);
  if (server.worker) await enterSetupKey(page, server.worker.setupKey);
  return address;
}
