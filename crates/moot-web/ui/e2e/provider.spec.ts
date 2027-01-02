import type { Page } from "@playwright/test";
import { expect, passkeys, test } from "./fixtures";
import { loginProvider } from "./provider";

// A login provider beside passkeys: docs/design/contract.md, section 6; docs/design/testing.md, section 4.4 and 9.8.

const heading = (page: Page, name: string) => page.getByRole("heading", { name, exact: true });
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const notice = (page: Page) => page.locator("[data-slot=form-notice]");
const general = (page: Page) => page.getByRole("main", { name: "#general" });
const WITH = "Sign in with Stroopwafel ID", PASSKEY = "Sign in with a passkey";
/** The provider's own page: somebody says who they are. */
const say = async (page: Page, what: string) => { await expect(heading(page, "Stroopwafel ID")).toBeVisible(); await page.getByRole("link", { name: what, exact: true }).click(); };
const signOut = async (page: Page) => {
  await page.goto("/settings/account");
  await page.getByRole("list", { name: "Where you are signed in" }).getByRole("listitem").filter({ hasText: "This device" }).getByRole("button", { name: /^Sign out/ }).click();
  await expect(heading(page, "Sign in to moot")).toBeVisible();
};

test.describe("E7-13 a login provider @clock", () => {
  const NOW = 1_773_325_800_000, LATER = NOW + 11 * 60_000;

  test("joining, signing in, and a passkey later", async ({ page, server, expectErrors }) => {
    await using provider = await loginProvider(["cara"]);
    provider.at(NOW);
    await server.restart({ ...provider.env, MOOT_TEST_NOW: String(NOW) });
    const sanne = await server.setup(), { url } = await sanne.api("invite.create", {});
    await page.clock.setFixedTime(NOW);
    expectErrors(/401/, /403/, /409/);

    // She types only her name and handle. What is missing is said before she goes anywhere.
    await page.goto(url);
    await button(page, WITH).click();
    await expect(page.getByRole("textbox", { name: "Your name" })).toBeFocused();
    await expect(page.getByRole("main")).toContainText("Enter a name.");
    await page.getByRole("textbox", { name: "Your name" }).fill("Cara de Vries");
    await page.getByRole("textbox", { name: "Handle" }).fill("sanne");
    await button(page, WITH).click();
    await expect(page.getByRole("main")).toContainText("That handle is taken.");
    await page.getByRole("textbox", { name: "Handle" }).fill("cara");
    await button(page, WITH).click();
    // She would rather not: all of it is still there.
    await say(page, "No");
    await expect(notice(page)).toHaveText("You did not sign in with Stroopwafel ID.");
    await expect(page).toHaveURL(`${server.url}/test/invite`);
    await expect(page.getByRole("textbox", { name: "Your name" })).toHaveValue("Cara de Vries");
    await expect(page.getByRole("textbox", { name: "Handle" })).toHaveValue("cara");
    await button(page, WITH).click();
    await say(page, "I am cara");
    await expect(general(page)).toBeVisible();
    expect(await page.evaluate(() => sessionStorage.length), "nothing of the invite stays").toBe(0);
    expect(provider.visits.map(({ scope }) => scope)).toEqual(["openid", "openid"]);
    expect(JSON.stringify(provider.visits), "the provider gets to know nothing of the invite").not.toContain(new URL(url).hash.slice(1));

    // Out, and in again, to where she was going.
    await signOut(page);
    await page.goto("/settings/account");
    await expect(heading(page, "Sign in to moot")).toBeVisible();
    await button(page, WITH).click();
    await say(page, "No");
    await expect(notice(page)).toHaveText("You did not sign in with Stroopwafel ID.");
    await page.reload();
    await expect(notice(page)).toHaveCount(0);
    await button(page, WITH).click();
    await say(page, "I am cara");
    const group = page.getByRole("region", { name: WITH });
    await expect(group).toContainText("Your account is connected. To disconnect it, make a passkey first.");
    await expect(group.getByRole("button")).toHaveCount(0);

    // Eleven minutes later she makes a passkey: first the provider wants to see her. An open page would miss the server while it is away.
    await page.goto("about:blank");
    await server.stop();
    await server.start({ ...provider.env, MOOT_TEST_NOW: String(LATER) });
    provider.at(LATER);
    await page.clock.setFixedTime(LATER);
    await page.goto("/settings/account");
    await passkeys(page);
    const again = page.getByRole("alertdialog", { name: "Sign in with Stroopwafel ID again" });
    await button(page, "Make a passkey here").click();
    await expect(again).toContainText("You come back to this page. Then do it once more.");
    await button(page, "Cancel").click();
    await expect(again).toHaveCount(0);
    await expect(button(page, "Make a passkey here")).toBeFocused();
    await button(page, "Make a passkey here").click();
    await button(page, "Go to Stroopwafel ID").click();
    await say(page, "No");
    await expect(page.getByText("You did not sign in with Stroopwafel ID.")).toHaveCount(1);
    await expect(page).toHaveURL(`${server.url}/test/settings/account`);
    await button(page, "Make a passkey here").click();
    await button(page, "Go to Stroopwafel ID").click();
    expect(provider.visits.at(-1)).toMatchObject({ prompt: "login", max_age: "0" });
    await say(page, "I am cara");
    await expect(page).toHaveURL(`${server.url}/test/settings/account`);
    await button(page, "Make a passkey here").click();
    await expect(page.getByRole("list", { name: "Passkeys" })).toContainText("This device");

    // With that she can do without the provider.
    await group.getByRole("button", { name: "Disconnect" }).click();
    const asks = page.getByRole("alertdialog", { name: "Disconnect Stroopwafel ID?" });
    await expect(asks).toContainText("you are signed out everywhere but here");
    await asks.getByRole("button", { name: "Disconnect" }).click();
    await expect(group).toContainText("Connect your account there, and you can sign in with it too.");
    await expect(group.getByRole("button", { name: "Connect" })).toBeFocused();
    await signOut(page);
    await button(page, WITH).click();
    await say(page, "I am cara");
    await expect(notice(page)).toContainText("Your account at Stroopwafel ID is not connected with an account here.");
    await button(page, PASSKEY).click();
    await expect(general(page)).toBeVisible();

    await page.goto("about:blank");
    await server.stop();
    expect(server.log()).not.toBe("");
    expect(provider.secrets.length).toBeGreaterThan(20);
    for (const secret of provider.secrets) expect(server.log()).not.toContain(secret);
  });
});

test("E7-14 connecting one", async ({ page, server, expectErrors }) => {
  await using provider = await loginProvider(["ben", "dan", "eve"]);
  await server.restart(provider.env);
  await server.setup();
  const ben = await server.join("ben", "Ben Okafor"), eve = await server.join("eve", "Eve Moreau");
  for (const who of [ben, eve]) {
    const page = await who.open("/settings/account"), group = page.getByRole("region", { name: WITH });
    await group.getByRole("button", { name: "Connect" }).click();
    await say(page, "I am ben");
    await expect(page).toHaveURL(`${server.url}/test/settings/account`);
    // Of one account there, only one here.
    if (who === ben) await expect(group).toContainText("Your account is connected.");
    else await expect(page.getByText("Your account at Stroopwafel ID is connected with another account here.")).toBeVisible();
    await expect(group.getByRole("button")).toHaveText([who === ben ? "Disconnect" : "Connect"]);
  }

  // In a new browser he is Ben, and Dan is nobody.
  expectErrors(/401/);
  await page.goto("/login");
  await button(page, WITH).click();
  await say(page, "I am dan");
  await expect(notice(page)).toContainText("Do you have a passkey? Sign in with it, and connect Stroopwafel ID in Settings, Account.");
  await expect(page).toHaveURL(`${server.url}/login`);
  await page.goto("/");
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  // Back from there by the browser's own button: the page is ready for another press.
  await button(page, WITH).click();
  await expect(heading(page, "Stroopwafel ID")).toBeVisible();
  await page.goBack();
  await expect(button(page, WITH)).not.toHaveAttribute("aria-busy");
  await button(page, WITH).click();
  await say(page, "I am ben");
  await expect(general(page)).toBeVisible();
  await expect(page.getByRole("button", { name: "Ben Okafor" })).toBeVisible();
});

test("without a login provider nothing of it is there", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), { url } = await sanne.api("invite.create", {}), account = await sanne.open("/settings/account");
  expectErrors(/401/);
  await page.goto("/login");
  await expect(page.getByRole("button")).toHaveText([PASSKEY]);
  await page.goto(url);
  await expect(page.getByRole("button")).toHaveText(["Make a passkey"]);
  await expect(account.getByRole("list", { name: "Where you are signed in" })).toBeVisible();
  await expect(account.getByRole("region", { name: /^Sign in with/ })).toHaveCount(0);
  await expect(account.getByRole("button", { name: "Connect" })).toHaveCount(0);
});

test.describe("a provider with the longest name", () => {
  const NAME = "The Stroopwafel Software Cooperative ID";
  test.use({ viewport: { width: 320, height: 640 }, serve: { env: { MOOT_OIDC_ISSUER: "http://localhost:1", MOOT_OIDC_CLIENT_ID: "moot", MOOT_OIDC_CLIENT_SECRET: "not-a-real-secret", MOOT_OIDC_NAME: NAME.slice(0, 40) } } });

  test("fits on a small phone, and one that is down says so", async ({ page, server }) => {
    await server.setup();
    await page.goto("/login");
    const provider = page.getByRole("button", { name: /^Sign in with The Stroopwafel/ });
    await expect(provider).toBeVisible();
    expect(await provider.evaluate((el) => el.scrollWidth <= el.clientWidth && el.getBoundingClientRect().right <= innerWidth - 24)).toBe(true);
    await provider.click();
    await expect(notice(page)).toHaveText(`moot can’t reach ${NAME.slice(0, 40)} right now. Try again later.`);
    await expect(provider).not.toHaveAttribute("aria-busy");
  });
});
