import type { Page } from "@playwright/test";
import { box } from "./chat";
import { expect, passkeys, test } from "./fixtures";
import { under } from "./passkey";
import { signIn } from "./person";

// Passkeys, and the one-use link of whoever has none: docs/design/ui.md, section 5.1; docs/design/testing.md, section 4.4.

const heading = (page: Page, name: string) => page.getByRole("heading", { name, level: 1 });
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const notice = (page: Page) => page.locator("[data-slot=form-notice]");
const general = (page: Page) => page.getByRole("main", { name: "#general" });
const SIGN_IN = "Sign in with a passkey", USE = "Sign in on this device", MAKE = "Make a passkey";

test("a sign-in link signs in once, and then this browser gets a passkey", async ({ page, server, expectErrors }) => {
  const mia = await server.setup(), device = await passkeys(page), link = await server.link("mia");
  await page.goto(link);
  await expect(heading(page, USE)).toBeVisible();
  await expect(page).toHaveURL(`${server.url}/link`); // without the token
  await page.reload();
  await button(page, USE).click();
  await expect(heading(page, "You’re signed in, Mia")).toBeVisible();
  await page.reload(); // as a phone does by itself
  await expect(heading(page, "You’re signed in, Mia")).toBeVisible();
  expect(await page.evaluate(() => sessionStorage.length), "nothing of the link stays").toBe(0);

  await device.refuse();
  await button(page, MAKE).click();
  await expect(notice(page)).toHaveText("No passkey was made. Try again.");
  await device.refuse(false);
  await button(page, MAKE).click();
  await expect(general(page)).toBeVisible();
  const { items } = await mia.api("passkey.list", {});
  expect(items.map(({ name }) => name).sort()).toEqual([expect.stringMatching(/^Chrome on \w+$/), "Passkey"]);

  // It works, and the link does not any more.
  expectErrors(/401/, /404/);
  await page.context().clearCookies();
  await page.goto("/login");
  await button(page, SIGN_IN).click();
  await expect(general(page)).toBeVisible();
  await page.goto(link);
  await button(page, USE).click();
  await expect(heading(page, "This link doesn’t work any more")).toBeVisible();
  await expect(page.getByRole("button")).toHaveCount(0);
  // The next one, in the same tab: the browser does not load the page again for it.
  await page.evaluate((url) => { location.href = url; }, await server.link("mia"));
  await button(page, USE).click();
  await button(page, MAKE).click();
  await expect(notice(page)).toHaveText("This device already has a passkey for you.");
  await button(page, "Not on this device").click();
  await expect(general(page)).toBeVisible();
});

test("while the browser asks, the button says so, and another press asks nothing", async ({ page, server }) => {
  const mia = await server.setup();
  await passkeys(page, mia);
  await page.addInitScript(() => {
    const get = navigator.credentials.get.bind(navigator.credentials), asked: (() => void)[] = [];
    Object.assign(window, { asked });
    navigator.credentials.get = async (options) => { await new Promise<void>((go) => asked.push(go)); return get(options); };
  });
  const asked = () => page.evaluate(() => (window as unknown as { asked: (() => void)[] }).asked.length);
  await page.goto("/login");
  await button(page, SIGN_IN).focus();
  await page.keyboard.press("Enter");
  const asks = button(page, "Look at your browser…");
  await expect(asks).toHaveAttribute("aria-busy", "true");
  await expect(asks).toBeFocused();
  await page.keyboard.press("Enter");
  await asks.click({ force: true });
  expect(await asked()).toBe(1);
  await page.evaluate(() => (window as unknown as { asked: (() => void)[] }).asked[0]!());
  await expect(general(page)).toBeVisible();
});

test("E7-10 where passkeys cannot work", async ({ page, server, expectErrors }) => {
  const setup = await server.setupLink, away = (url: string) => url.replace(server.url, server.lanUrl);
  const says = async (title: string, ...parts: string[]) => {
    await expect(heading(page, title)).toBeVisible();
    for (const part of parts) await expect(page.getByRole("main")).toContainText(part);
    await expect(page.locator("form, input, main button")).toHaveCount(0);
  };
  await page.goto(away(setup));
  await says("moot needs HTTPS here");
  const mia = await server.setup(), { url: invite } = await mia.api("invite.create", {}), link = await server.link("mia");
  const asked: string[] = [];
  page.on("request", (request) => { if (request.url().includes("/api/v1/")) asked.push(request.url().split("/api/v1/")[1]!); });

  const all = [`${server.url}/login`, setup, invite, link];
  for (const url of all) {
    await page.goto("about:blank");
    await page.goto(away(url));
    await says("moot needs HTTPS here", `On the computer that runs moot, open ${server.url}. For everybody else, put HTTPS in front of it.`);
    await expect(page.getByRole("link", { name: "How to do that" })).toHaveAttribute("href", "https://github.com/helico-tech/moot#run-it-for-your-team");
  }

  // Secure to the browser, and not an address of moot: as behind HTTPS without MOOT_URL.
  for (const url of all) {
    await page.goto("about:blank");
    await page.goto(url.replace("//localhost", "//moot.localhost"));
    await says("Passkeys do not work at this address", `Open moot at ${server.url}. Whoever runs it sets the address with MOOT_URL.`);
    expect(await page.evaluate(() => isSecureContext)).toBe(true);
    await expect(page.getByRole("link", { name: server.url })).toHaveAttribute("href", url); // the same page there, with its token
  }

  const old = await page.context().newPage();
  await old.addInitScript(() => { Reflect.deleteProperty(window, "PublicKeyCredential"); });
  for (const url of all) {
    await old.goto("about:blank");
    await old.goto(url);
    await expect(heading(old, "This browser can’t use passkeys")).toBeVisible();
    await expect(old.getByRole("main")).toContainText("Update it, or open moot in a new Chrome, Edge, Firefox or Safari.");
    await expect(old.locator("form, input, main button")).toHaveCount(0);
  }
  expect(new Set(asked), "nothing but what the server says to everyone").toEqual(new Set(["server.info"]));

  // This one goes to `localhost` by itself, and nothing of the link was used up.
  expectErrors(/404/);
  await page.goto(link.replace("//localhost", "//127.0.0.1"));
  await expect(page).toHaveURL(`${server.url}/link`);
  await button(page, USE).click();
  await expect(heading(page, "You’re signed in, Mia")).toBeVisible();
});

test("E7-10 an address of numbers has no passkeys, also with HTTPS", async ({ page, server }) => {
  for (const origin of ["https://192.168.1.2", "https://[::1]"]) {
    await under(page, server, origin);
    await page.goto(`${origin}/login`);
    await expect(heading(page, "moot needs HTTPS here")).toBeVisible();
    expect(await page.evaluate(() => isSecureContext), origin).toBe(true); // so it is the address that says it
    await expect(page.locator("form, input, main button")).toHaveCount(0);
  }
});

test("a command that a page shows has the address of that page", async ({ page, server }) => {
  await page.goto("/login");
  await expect(page.getByText("Open the setup link it printed, or run moot setup-link")).toBeVisible();
  await under(page, server, "https://chat.example.com");
  await page.goto("https://chat.example.com/login");
  await expect(page.getByRole("main")).toContainText("moot sign-in-link <handle> --url https://chat.example.com");
});

test("a workspace's own page sends whoever has an account to sign in, and back", async ({ page, server, expectErrors }) => {
  const mia = await server.setup(), { url } = await mia.api("invite.create", {});
  await passkeys(page, mia);
  expectErrors(/401/);
  await page.goto(url);
  await page.getByRole("link", { name: "Sign in" }).click();
  await expect(page).toHaveURL("/login");
  await button(page, SIGN_IN).click();
  await expect(page).toHaveURL(server.at("/invite"));
  await expect(heading(page, "You’re already in Test")).toBeVisible();
});

test.describe("the demo", () => {
  test.use({ serve: { kind: "team" } });

  test("E7-11 the demo", async ({ page, server, expectErrors }) => {
    expectErrors(/401/);
    // Nobody needs a passkey here, so the browser may be an old one.
    await page.addInitScript(() => { Reflect.deleteProperty(window, "PublicKeyCredential"); });
    await page.goto("/c/random");
    await expect(heading(page, "Look around as")).toBeVisible();
    await expect(page.getByRole("main")).toContainText("This is a made-up team. Nothing you do here is kept.");
    const people = page.getByRole("main").getByRole("listitem");
    await expect(people).toHaveCount(11); // Noor is deactivated, and Vera is only at the other workspace
    await expect(people.first()).toHaveText("MLMia LarsenOwner");
    await page.getByRole("button", { name: "Priya Nair" }).click();
    await expect(box(page, "random")).toBeVisible(); // where they were going
    await expect(button(page, "Priya Nair")).toBeVisible();
    await page.goto(`${server.lanUrl}/login`);
    await expect(heading(page, "moot needs HTTPS here")).toBeVisible();
  });
});

test("E7-11 a server with a data folder has no such list", async ({ page, context, server }) => {
  await signIn(context, server, await server.setup());
  await page.goto("/login");
  await expect(button(page, SIGN_IN)).toBeVisible();
  await expect(page.getByRole("listitem")).toHaveCount(0);
});
