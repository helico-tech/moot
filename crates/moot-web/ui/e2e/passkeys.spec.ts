import type { Locator, Page } from "@playwright/test";
import type { Op, Output } from "../src/api/client";
import { box, message, send } from "./chat";
import { expect, passkeys, SIGNED_OUT_ON_RESET, test } from "./fixtures";
import { under } from "./passkey";
import { atHome, signIn } from "./person";

// Passkeys, and the one-use link of whoever has none: docs/design/ui.md, section 5.1; docs/design/testing.md, section 4.4.

const heading = (page: Page, name: string) => page.getByRole("heading", { name, level: 1 });
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const notice = (page: Page) => page.locator("[data-slot=form-notice]");
const general = (page: Page) => page.getByRole("main", { name: "#general" });
const SIGN_IN = "Sign in with a passkey", USE = "Sign in on this device", MAKE = "Make a passkey";

test("a sign-in link signs in once, and then this browser gets a passkey", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), device = await passkeys(page), link = await server.link("sanne");
  await page.goto(link);
  await expect(heading(page, USE)).toBeVisible();
  await expect(page).toHaveURL(`${server.url}/link`); // without the token
  await page.reload();
  await button(page, USE).click();
  await expect(heading(page, "You’re signed in, Sanne")).toBeVisible();
  await page.reload(); // as a phone does by itself
  await expect(heading(page, "You’re signed in, Sanne")).toBeVisible();
  expect(await page.evaluate(() => sessionStorage.length), "nothing of the link stays").toBe(0);

  await device.refuse();
  await button(page, MAKE).click();
  await expect(notice(page)).toHaveText("No passkey was made. Try again.");
  await device.refuse(false);
  await button(page, MAKE).click();
  await expect(general(page)).toBeVisible();
  const { items } = await sanne.api("passkey.list", {});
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
  await page.evaluate((url) => { location.href = url; }, await server.link("sanne"));
  await button(page, USE).click();
  await button(page, MAKE).click();
  await expect(notice(page)).toHaveText("This device already has a passkey for you.");
  await button(page, "Not on this device").click();
  await expect(general(page)).toBeVisible();
});

test("while the browser asks, the button says so, and another press asks nothing", async ({ page, server }) => {
  const sanne = await server.setup();
  await passkeys(page, sanne);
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

/** The rows of a list on the page Account. */
const rows = (page: Page, list: "Passkeys" | "Where you are signed in") => page.getByRole("list", { name: list }).getByRole("listitem");
const more = (page: Page, name: string, item: string) => page.getByRole("button", { name: `More about ${name}`, exact: true }).click().then(() => page.getByRole("menuitem", { name: item }).click());
const AGAIN = "Use your passkey again";
/** Holds the first answer of this operation back until `go`, which waits until the page has it. What is asked for after it goes on at once. */
async function held(page: Page, op: Op) {
  let go = () => {};
  const free = new Promise<void>((done) => { go = done; }), path = `**/api/v1/${op}`;
  await page.route(path, async (route) => { const response = await route.fetch(); await free; await route.fulfill({ response }); }, { times: 1 });
  const asked = page.waitForRequest(path);
  return { asked, go: async () => { const answer = page.waitForResponse(path); go(); await (await answer).finished(); } };
}
/** The sign-in link that a dialog shows. */
const shown = (dialog: Locator) => dialog.getByRole("group", { name: "Sign-in link" }).locator("code");

test("E7-07 a second device", async ({ browser, server, expectErrors, page: phone }) => {
  await server.setup();
  const ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/settings/account"), dialog = page.getByRole("dialog", { name: "Add a device" });
  await expect(rows(page, "Passkeys")).toHaveText([/^PasskeyThis deviceLast used today/]);
  await button(page, "Add a device").click();
  await expect(dialog).toContainText("Send it only to yourself: whoever opens it is you.");
  const link = (await dialog.getByRole("group", { name: "Sign-in link" }).locator("code").textContent())!;

  await passkeys(phone);
  await phone.goto(link);
  await button(phone, USE).click();
  await button(phone, MAKE).click();
  await expect(general(phone)).toBeVisible();
  // Both lists know of it when the dialog has gone.
  await button(dialog.page(), "Done").click();
  await expect(button(page, "Add a device")).toBeFocused();
  await expect(rows(page, "Passkeys")).toHaveCount(2);
  await expect(rows(page, "Where you are signed in")).toHaveCount(3);
  expectErrors(/404/, /401/);
  await phone.goto(link);
  // Not for how long: a link that a program asked for ends sooner.
  await expect(phone.getByText("This link works once, and only for a short time.")).toBeVisible();
  await button(phone, USE).click();
  await expect(heading(phone, "This link doesn’t work any more")).toBeVisible();
  await expect(phone.getByText("A sign-in link works once, and only for a short time. Make a new one where you are signed in, or ask a server admin.", { exact: true })).toBeVisible();

  // Out, and in with it.
  await phone.goto("/settings/account");
  await rows(phone, "Where you are signed in").filter({ hasText: "This device" }).getByRole("button", { name: /^Sign out/ }).click();
  await expect(heading(phone, "Sign in to moot")).toBeVisible();
  await expect(notice(phone)).toHaveCount(0);
  await button(phone, SIGN_IN).click();
  await expect(general(phone)).toBeVisible();
  await phone.goto("/settings/account");
  await expect(rows(phone, "Passkeys")).toHaveText([/^Chrome on \w+This deviceLast used today/, /^PasskeyLast used today/]);
  await expect(button(phone, "Make a passkey here")).toHaveCount(0);

  await more(phone, "Passkey", "Rename");
  await phone.getByRole("textbox", { name: "Name" }).fill("The old laptop");
  await button(phone, "Save").last().click();
  await expect(phone.getByRole("dialog")).toHaveCount(0);
  await expect(phone.getByRole("button", { name: "More about The old laptop" })).toBeFocused();
  await more(phone, "The old laptop", "Remove");
  const asks = phone.getByRole("alertdialog", { name: "Remove “The old laptop”?" });
  await expect(asks).toContainText("you are signed out everywhere but here");
  ben.expectErrors(SIGNED_OUT_ON_RESET);
  await asks.getByRole("button", { name: "Remove" }).click();
  await expect(rows(phone, "Passkeys")).toHaveText([/^Chrome on \w+This device/]);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await expect(notice(page)).toHaveText("You were signed out. Sign in to go on.");

  // Whoever has it gets in nowhere.
  const thief = await atHome(await browser.newContext({ baseURL: server.url }), server).newPage();
  await passkeys(thief, ben);
  await thief.goto("/login");
  await button(thief, SIGN_IN).click();
  await expect(notice(thief)).toContainText("moot does not know this passkey.");
  await thief.context().close();
});

test.describe("E7-08 the last passkey, and a fresh one @clock", () => {
  const NOW = 1_773_325_800_000, LATER = NOW + 11 * 60_000;
  test.use({ serve: { env: { MOOT_TEST_NOW: String(NOW) } } });

  test("asks for the passkey first, and signs no other tab out", async ({ server }) => {
    const sanne = await server.setup(), page = await sanne.open("about:blank"), tab = await sanne.open("about:blank"), device = await passkeys(page, sanne);
    await server.stop();
    await server.start({ MOOT_TEST_NOW: String(LATER) });
    for (const one of [page, tab]) await one.clock.setFixedTime(LATER);
    await page.goto("/settings/account");
    await tab.goto("/");
    await expect(general(tab)).toBeVisible();
    await page.getByRole("button", { name: "More about Passkey" }).click();
    await expect(page.getByRole("menu")).toContainText("This is your last passkey here. Add another one first.");
    await expect(page.getByRole("menuitem")).toHaveText(["Rename"]);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menu")).toHaveCount(0);

    sanne.expectErrors(/403/);
    const again = page.getByRole("alertdialog", { name: AGAIN }), link = page.getByRole("dialog", { name: "Add a device" });
    await button(page, "Add a device").click();
    await expect(again).toContainText("So that nobody else can do this while you are away from your screen.");
    await button(page, "Cancel").click();
    await expect(again).toHaveCount(0);
    await expect(button(page, "Add a device")).toBeFocused();
    await expect(button(page, "Add a device")).not.toHaveAttribute("aria-busy");
    await expect(link).toHaveCount(0);

    await button(page, "Add a device").click();
    await device.refuse();
    await button(page, "Use passkey").click();
    await expect(again.getByRole("alert")).toHaveText("No passkey was used. Try again.");
    await device.refuse(false);
    await button(page, "Use passkey").click();
    // What was pressed goes on by itself.
    await expect(link.getByRole("group", { name: "Sign-in link" })).toBeVisible();
    await expect(again).toHaveCount(0);
    await button(page, "Done").click();
    await expect(button(page, "Add a device")).toBeFocused();
    // Now it is a fresh one, and the other tab of this browser goes on with the new cookie.
    await button(page, "Add a device").click();
    await expect(link).toBeVisible();
    await send(tab, "Still here");
    await expect(message(tab, "Still here")).toBeVisible();
  });

  test("the question for the passkey stays until what was pressed is done", async ({ server }) => {
    const sanne = await server.setup();
    await server.join("ben", "Ben Okafor");
    const page = await sanne.open("about:blank");
    await passkeys(page, sanne);
    await server.stop();
    await server.start({ MOOT_TEST_NOW: String(LATER) });
    await page.clock.setFixedTime(LATER);
    await page.goto(`${server.url}/server/people`);
    sanne.expectErrors(/403/);
    const again = page.getByRole("alertdialog", { name: AGAIN }), link = page.getByRole("dialog"), use = button(page, "Use passkey");
    await more(page, "Ben Okafor", "Make a sign-in link");
    await button(page, "Create link").click();
    await expect(again).toBeVisible();
    const first = await held(page, "account.sign_in_link");
    await use.click();
    await first.asked;
    await expect(again, "the page is not free before the link is there").toHaveAttribute("data-open");
    await expect(use).toHaveAttribute("aria-busy", "true");

    // Whoever closes it then wants no link any more.
    await button(page, "Cancel").click();
    await expect(again).toHaveCount(0);
    await expect(page.getByRole("button", { name: "More about Ben Okafor" })).toBeFocused();
    await first.go();
    await more(page, "Ben Okafor", "Make a sign-in link");
    await expect(link).toHaveCount(0);
    const answer = page.waitForResponse("**/api/v1/account.sign_in_link");
    await button(page, "Create link").click(); // the passkey is a fresh one by now
    await expect(shown(link)).toHaveText(((await (await answer).json()) as Output<"account.sign_in_link">).url);
    await expect(again).toHaveCount(0);
  });

  test("with the passkey of somebody else the page is theirs", async ({ server }) => {
    const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("about:blank");
    await passkeys(page, ben);
    await server.stop();
    await server.start({ MOOT_TEST_NOW: String(LATER) });
    await page.clock.setFixedTime(LATER);
    await page.goto("/settings/account");
    await expect(page.getByText("You are @sanne in all your workspaces.")).toBeVisible();
    sanne.expectErrors(/403/);
    await button(page, "Add a device").click();
    await button(page, "Use passkey").click();
    await expect(page.getByText("You are @ben in all your workspaces.")).toBeVisible();
    await expect(page.getByRole("dialog")).toHaveCount(0);
  });
});

test("E7-09 lost everything", async ({ server, page: fresh, expectErrors }) => {
  const sanne = await server.setup(), daan = await server.join("daan", "Daan Visser"), page = await sanne.open("/server/people");
  await expect(page.getByRole("listitem")).toHaveText([/^Daan Visser@daan · Test$/, /^Sanne de VriesServer admin@sanne · Test$/]);
  await page.getByRole("button", { name: "More about Sanne de Vries" }).click();
  await expect(page.getByRole("menuitem")).toHaveText(["Make a sign-in link"]); // the only one stays one
  await page.keyboard.press("Escape");
  await more(page, "Daan Visser", "Make server admin");
  await page.getByRole("alertdialog", { name: "Make Daan Visser a server admin?" }).getByRole("button", { name: "Make server admin" }).click();
  await expect(page.getByRole("listitem").first()).toContainText("Server admin");
  await expect(page.getByRole("button", { name: "More about Daan Visser" })).toBeFocused();

  await daan.api("workspace.create", { name: "Other", address: "other" });
  const ben = await server.join("ben", "Ben Okafor"), { url } = await daan.in("/other")("invite.create", {});
  await ben.api("invite.join", { url });
  const left = await daan.api("account.sign_in_link", { account: "sanne" });
  await page.reload();
  await more(page, "Daan Visser", "No longer server admin");
  const takes = page.getByRole("alertdialog", { name: "Take server admin away from Daan Visser?" });
  await expect(takes).toContainText("Every sign-in link that nobody has used yet stops working. Make new ones.");
  await takes.getByRole("button", { name: "Take away" }).click();
  await expect(page.getByText("Server admin", { exact: true })).toHaveCount(1);

  await page.getByRole("textbox", { name: "Find someone" }).fill("ben");
  await expect(page.getByRole("listitem")).toHaveText([/^Ben Okafor@ben · Other, Test$/]);
  await more(page, "Ben Okafor", "Make a sign-in link");
  const asks = page.getByRole("alertdialog", { name: "Make a sign-in link for Ben Okafor?" });
  await expect(asks).toContainText("Whoever opens it is signed in as Ben, in every workspace Ben is in. Give it to Ben and nobody else. It works once, for one hour. It stops when you sign out.");
  await asks.getByRole("button", { name: "Create link" }).click();
  const link = (await page.getByRole("dialog", { name: "Sign-in link for Ben Okafor" }).locator("code").textContent())!;

  // Daan owns a workspace that Ben is in, and that is nothing here.
  const his = await daan.open(`${server.url}/other/`);
  await his.getByRole("button", { name: /^Other/ }).click();
  await expect(his.getByRole("menuitem", { name: "Settings", exact: true })).toBeVisible();
  await expect(his.getByRole("menuitem", { name: "Server settings" })).toHaveCount(0);
  await his.goto("/server/people");
  await expect(heading(his, "This page doesn’t exist")).toBeVisible();
  for (const ask of [() => daan.api("account.sign_in_link", { account: "ben" }), () => daan.api("account.list", {}), () => daan.api("account.set_admin", { account: "ben", server_admin: true })]) {
    await expect(ask()).rejects.toThrow("Only a server admin can do this.");
  }

  expectErrors(/404/);
  await passkeys(fresh);
  await fresh.goto(left.url);
  await button(fresh, USE).click();
  await expect(heading(fresh, "This link doesn’t work any more")).toBeVisible();
  await fresh.goto(link);
  await button(fresh, USE).click();
  await button(fresh, MAKE).click();
  await fresh.getByRole("list", { name: "Your workspaces" }).getByRole("link", { name: "Other" }).click();
  await expect(general(fresh)).toBeVisible();
  await expect(fresh).toHaveURL(`${server.url}/other/c/1`);
});

test("an answer that comes late is for the question that it was asked with, and for that person", async ({ server }) => {
  const sanne = await server.setup();
  for (const [handle, name] of [["anna", "Anna Weber"], ["ben", "Ben Okafor"]] as const) await server.join(handle, name);
  const page = await sanne.open(`${server.url}/server/people`), links = page.getByRole("dialog"), asks = page.getByRole("alertdialog");

  // A link for the wrong person: cancelled, and then the right one.
  const link = await held(page, "account.sign_in_link");
  await more(page, "Anna Weber", "Make a sign-in link");
  await button(page, "Create link").click();
  await link.asked;
  await button(page, "Cancel").click();
  await expect(asks).toHaveCount(0);
  await more(page, "Ben Okafor", "Make a sign-in link");
  await expect(asks).toHaveAccessibleName("Make a sign-in link for Ben Okafor?");
  await expect(button(page, "Create link"), "nothing was asked for him yet").not.toHaveAttribute("aria-busy");
  await link.go();
  await expect(links, "nobody wants the link for Anna any more").toHaveCount(0);
  await expect(asks).toHaveAccessibleName("Make a sign-in link for Ben Okafor?");
  const answer = page.waitForResponse("**/api/v1/account.sign_in_link");
  await button(page, "Create link").click();
  const his = (await (await answer).json()) as Output<"account.sign_in_link">;
  await expect(links).toHaveAccessibleName("Sign-in link for Ben Okafor");
  await expect(shown(links)).toHaveText(his.url);
  await button(page, "Done").click();
  await expect(links).toHaveCount(0);

  // And one of another kind closes only its own question. What it did shows all the same.
  const admin = await held(page, "account.set_admin");
  await more(page, "Anna Weber", "Make server admin");
  await button(page, "Make server admin").click();
  await admin.asked;
  await page.keyboard.press("Escape");
  await expect(asks).toHaveCount(0);
  await more(page, "Ben Okafor", "Make a sign-in link");
  await admin.go();
  await expect(page.locator("li", { hasText: "Anna Weber" })).toContainText("Server admin");
  await expect(asks).toHaveAccessibleName("Make a sign-in link for Ben Okafor?");
});

test("a link for another device does not open over what somebody does since", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/settings/account"), link = await held(page, "account.sign_in_link");
  const rename = page.getByRole("dialog"), name = rename.getByRole("textbox", { name: "Name" });
  await button(page, "Add a device").click();
  await link.asked;
  await more(page, "Passkey", "Rename");
  await name.press("ControlOrMeta+a");
  await name.pressSequentially("My lap");
  await link.go();
  await expect(page.locator("button", { hasText: "Add a device" })).not.toHaveAttribute("aria-busy");
  await page.keyboard.type("top");
  await expect(name).toHaveValue("My laptop");
  await expect(rename).toHaveAccessibleName("Rename this passkey");
  await page.keyboard.press("Escape");
  await expect(rename).toHaveCount(0);
  await more(page, "Passkey", "Rename");
  await expect(name, "what was not saved is forgotten").toHaveValue("Passkey");
});

test("a new handle is in every workspace, live", async ({ server }) => {
  const sanne = await server.setup();
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  const ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/settings/account"), other = await sanne.open(`${server.url}/other/settings/account`), his = await ben.open("/c/1/people");
  await expect(other.getByText("You are @sanne in all your workspaces.")).toBeVisible();
  const field = page.getByRole("textbox", { name: "Handle" });
  sanne.expectErrors(/409/, /400/);
  await field.fill("");
  await button(page, "Save").click();
  await expect(page.getByText("Enter a handle.")).toBeVisible();
  await field.fill("ben");
  await field.press("Enter");
  await expect(page.getByText("That handle is taken.")).toBeVisible();
  await expect(field).toBeFocused();
  await field.fill("Sanne-L");
  await field.press("Enter");
  await expect(page.getByText("Saved.")).toBeVisible();
  await expect(field).toHaveValue("sanne-l");
  await expect(other.getByText("You are @sanne-l in all your workspaces.")).toBeVisible();
  await expect(other.getByRole("textbox", { name: "Handle" })).toHaveValue("sanne-l");
  await expect(his.getByRole("complementary")).toContainText("@sanne-l");
});

test("whoever came in by a link makes a passkey in Account", async ({ page, server }) => {
  const sanne = await server.setup(), device = await passkeys(page);
  await page.goto(await server.link("sanne"));
  await button(page, USE).click();
  await button(page, "Not on this device").click();
  await expect(general(page)).toBeVisible();
  await page.goto("/settings/account");
  await expect(rows(page, "Passkeys")).toHaveCount(1);
  // Without one the page says so, and why.
  await device.refuse();
  await button(page, "Make a passkey here").click();
  await expect(notice(page)).toHaveText("No passkey was made. Try again.");
  await device.refuse(false);
  await device.has(sanne);
  await button(page, "Make a passkey here").click();
  await expect(notice(page)).toHaveText("This device already has a passkey for you.");
  await expect(rows(page, "Passkeys")).toHaveCount(1);
  await device.forget();
  await button(page, "Make a passkey here").click();
  await expect(rows(page, "Passkeys").filter({ hasText: "This device" })).toHaveText(/^Chrome on \w+This device/);
  await expect(button(page, "Make a passkey here")).toHaveCount(0);
  await expect(notice(page)).toHaveCount(0);
  await expect(page.getByRole("main")).toBeFocused();
});

test("nothing on the page Account moves when the passkeys come after the sessions", async ({ page, context, server }) => {
  const sanne = await server.setup(), list = await held(page, "passkey.list");
  await signIn(context, server, sanne);
  const sessions = page.waitForResponse("**/api/v1/auth.list_sessions"), drawn = () => page.evaluate(() => new Promise((then) => requestAnimationFrame(() => requestAnimationFrame(then))));
  const top = (el: Locator) => el.evaluate((el) => el.getBoundingClientRect().top);
  await page.goto("/settings/account");
  await sessions;
  await expect(page.getByRole("status", { name: "Loading" }).first()).toBeVisible();
  await drawn();
  const below = page.getByRole("heading", { name: "Where you are signed in" }), before = await below.count() ? await top(below) : undefined;
  await list.go();
  await expect(rows(page, "Passkeys")).toHaveCount(1);
  await expect(rows(page, "Where you are signed in")).not.toHaveCount(0);
  expect(before ?? await top(below)).toBe(await top(below));
});

test("E7-10 where passkeys cannot work", async ({ page, server, expectErrors }) => {
  test.skip(!!server.worker, "The Worker only serves its configured HTTPS origin, never a LAN or alias address.");
  const setup = await server.setupLink, away = (url: string) => url.replace(server.url, server.lanUrl);
  const says = async (title: string, ...parts: string[]) => {
    await expect(heading(page, title)).toBeVisible();
    for (const part of parts) await expect(page.getByRole("main")).toContainText(part);
    await expect(page.locator("form, input, main button")).toHaveCount(0);
  };
  await page.goto(away(setup));
  await says("moot needs HTTPS here");
  const sanne = await server.setup(), { url: invite } = await sanne.api("invite.create", {}), link = await server.link("sanne");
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

  expect(new Set(asked), "nothing but what the server says to everyone").toEqual(new Set(["server.info"]));

  // This one goes to `localhost` by itself, and nothing of the link was used up.
  expectErrors(/404/);
  await page.goto(link.replace("//localhost", "//127.0.0.1"));
  await expect(page).toHaveURL(`${server.url}/link`);
  await button(page, USE).click();
  await expect(heading(page, "You’re signed in, Sanne")).toBeVisible();
});

test("E7-10 a browser without passkeys at the configured address", async ({ page, server }) => {
  const setup = server.worker ? server.at("/setup") : await server.setupLink;
  const sanne = await server.setup(), { url: invite } = await sanne.api("invite.create", {}), link = await server.link("sanne");
  const asked: string[] = [];
  page.on("request", (request) => { if (request.url().includes("/api/v1/")) asked.push(request.url().split("/api/v1/")[1]!); });
  await page.addInitScript(() => { Reflect.deleteProperty(window, "PublicKeyCredential"); });
  for (const url of [`${server.url}/login`, setup, invite, link]) {
    await page.goto("about:blank");
    await page.goto(url);
    await expect(heading(page, "This browser can’t use passkeys")).toBeVisible();
    await expect(page.getByRole("main")).toContainText("Update it, or open moot in a new Chrome, Edge, Firefox or Safari.");
    await expect(page.locator("form, input, main button")).toHaveCount(0);
  }
  expect(new Set(asked), "nothing but what the server says to everyone").toEqual(new Set(["server.info"]));
});

test("E7-10 an address of numbers has no passkeys, also with HTTPS", async ({ page, server }) => {
  for (const origin of ["https://192.168.1.2", "https://[::1]"]) {
    await under(page, server, origin);
    await page.goto(`${origin}/login`);
    await expect(heading(page, "moot needs HTTPS here")).toBeVisible();
    expect(await page.evaluate(() => isSecureContext), origin).toBe(true); // so it is the address that says it
    await expect(page.locator("form, input, main button")).toHaveCount(0);
  }
  // Leave the page before removing its route: otherwise its idle imports can escape the fixture.
  await page.goto("about:blank");
  await page.unrouteAll({ behavior: "wait" });
});

test("a command that a page shows has the address of that page", async ({ page, server }) => {
  await page.goto("/login");
  if (server.worker) {
    await expect(page.getByText("Set up moot to create the first account.")).toBeVisible();
    await expect(page.getByRole("main")).not.toContainText("setup-link");
  } else {
    await expect(page.getByText("Run moot setup-link on the server, and open the link it prints.")).toBeVisible();
  }
  await under(page, server, "https://chat.example.com");
  await page.goto("https://chat.example.com/login");
  await expect(page.getByRole("main")).toContainText("moot sign-in-link <handle> --url https://chat.example.com");
  await page.goto("about:blank");
  await page.unrouteAll({ behavior: "wait" });
});

test("a workspace's own page sends whoever has an account to sign in, and back", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), { url } = await sanne.api("invite.create", {});
  await passkeys(page, sanne);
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
    test.skip(!!server.worker, "Only --demo allows signing in by picking a name.");
    expectErrors(/401/);
    // Nobody needs a passkey here, so the browser may be an old one.
    await page.addInitScript(() => { Reflect.deleteProperty(window, "PublicKeyCredential"); });
    await page.goto("/c/random");
    await expect(heading(page, "Look around as")).toBeVisible();
    await expect(page.getByRole("main")).toContainText("This is a made-up team. Nothing you do here is kept.");
    const people = page.getByRole("main").getByRole("listitem");
    await expect(people).toHaveCount(11); // Noor is in no workspace any more, and Vera is only in the other one
    await expect(people.first()).toHaveText("SVSanne de VriesOwner");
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
