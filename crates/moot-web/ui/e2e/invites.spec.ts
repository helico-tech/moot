import type { Locator, Page } from "@playwright/test";
import { box, message, send, toStart } from "./chat";
import { expect, passkeys, test } from "./fixtures";
import { openSetup } from "./operator-key";
import { SANNE, Person, PRIYA, signIn, SIZES } from "./person";

// How people get in (ui.md, 5.1, 5.9 and 5.13; docs/design/testing.md, section 4.4).

const heading = (page: Page, name: string) => page.getByRole("heading", { name, level: 1 });
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const field = (page: Page, name: string) => page.getByRole("textbox", { name, exact: true });
const general = (page: Page) => page.getByRole("main", { name: "#general" });
const dialog = (page: Page) => page.getByRole("dialog", { name: "Invite people" });
const link = (page: Page) => dialog(page).getByRole("group", { name: "Invite link" }).locator("code");
const invites = (page: Page) => page.getByRole("list", { name: "Open invites" }).getByRole("listitem");
/** The date there, as a browser in this suite sees it. */
const inDays = (days: number) => new Date(Date.now() + days * 86_400_000).toLocaleDateString("en-GB", { day: "numeric", month: "long", timeZone: "UTC" });
const MAKE = "Make a passkey";
/** Fills in the form of the invite page, and sends it. */
const join = async (page: Page, name: string, handle?: string) => {
  await field(page, "Your name").fill(name);
  if (handle) await field(page, "Handle").fill(handle);
  await button(page, MAKE).click();
};
/** Holds back what this operation answers, until the function that it gives is called. */
const holdBack = async (page: Page, op: string) => {
  let go = () => {};
  const held = new Promise<void>((then) => { go = then; });
  await page.route(`**/api/v1/${op}`, async (route) => { await held; await route.continue(); });
  return go;
};
/** The left edge and the middle of each of them, in the order of the page. */
const places = (of: Locator) => of.evaluateAll((all) => all.map((el) => { const { x, y, height } = el.getBoundingClientRect(); return [x, y + height / 2] as const; }));
const howMany = async (sanne: Person) => (await sanne.api("user.list", {})).count;

test.describe("a link that has ended", () => {
  const NOW = 1_773_325_800_000, DAY = 86_400_000; // 2026-03-12, 14:30 UTC
  test.use({ serve: { env: { MOOT_TEST_NOW: String(NOW) } } });

  test("E1-02 expired, used up, revoked invite @clock", async ({ page, server, expectErrors }) => {
    const sanne = await server.setup();
    const { url: old } = await sanne.api("invite.create", { days: 1, max_uses: 1 });
    await page.clock.setFixedTime(NOW);
    expectErrors(/401/, /410/);
    await passkeys(page);
    await page.goto(old);
    await expect(heading(page, "Join Test")).toBeVisible();
    await page.goto("about:blank");
    await server.restart({ MOOT_TEST_NOW: String(NOW + 2 * DAY) });
    await page.clock.setFixedTime(NOW + 2 * DAY);

    const { url: used } = await sanne.api("invite.create", { max_uses: 1 });
    await page.goto(used);
    await join(page, "Ben Okafor");
    await expect(general(page)).toBeVisible();
    await page.goto("about:blank"); // a page that finds itself signed out goes somewhere by itself
    await page.context().clearCookies();
    const { url: revoked, invite } = await sanne.api("invite.create", {});
    await sanne.api("invite.revoke", { invite_id: invite.id });
    const before = await howMany(sanne);

    for (const [url, how] of [[old, "has expired"], [used, "was already used"], [revoked, "was cancelled"]] as const) {
      await page.goto("about:blank");
      await page.goto(url);
      await expect(heading(page, `This invite ${how}`)).toBeVisible();
      await expect(page).toHaveTitle(`This invite ${how}`);
      await expect(page.getByText("Ask the person who sent it for a new one.")).toBeVisible();
      await expect(page.getByRole("textbox")).toHaveCount(0);
      await expect(page.getByRole("button")).toHaveCount(0);
    }
    expect(await howMany(sanne)).toBe(before);
  });
});

test("E1-01 invite to first message", async ({ page: ben, server, expectErrors }) => {
  const sanne = await server.setup(), page = await sanne.open("/"), opener = page.getByRole("navigation").getByRole("button", { name: "Invite people" });
  await opener.click();
  await button(page, "Create link").click();
  const url = (await link(page).textContent())!;
  await button(page, "Copy").click();
  await expect(button(page, "Copied")).toBeVisible();
  await button(page, "Done").click();
  await expect(opener).toBeFocused(); // the dialog is done with the focus
  await box(page).press("ControlOrMeta+v"); // what was copied, as a paste shows it
  await expect(box(page)).toHaveValue(url);
  await box(page).fill("");

  expectErrors(/401/);
  await passkeys(ben);
  await ben.goto(url);
  await expect(heading(ben, "Join Test")).toBeVisible();
  await expect(ben.getByText("Sanne de Vries invited you to the team chat.")).toBeVisible();
  await join(ben, "Ben Okafor", "ben");
  await expect(box(ben)).toBeFocused();
  await send(ben, "Hello everyone!");
  await expect(message(ben, "Hello everyone!")).toBeVisible();
  await expect(message(page, "Hello everyone!")).toHaveAccessibleName(/^Ben Okafor, /);
  await button(page, "2 people").click();
  await expect(page.getByRole("complementary").getByRole("list", { name: "People" }).getByRole("listitem")).toHaveText([/Ben Okaforactive@ben/, /Sanne de Vries/]);
});

test("E1-03 a handle that is taken", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), { url } = await sanne.api("invite.create", { max_uses: 1 });
  expectErrors(/401/, /409/);
  await passkeys(page);
  await page.goto(url);
  await expect(heading(page, "Join Test")).toBeVisible();
  await expect(page).toHaveTitle("Join Test");
  await expect(page.getByText("Sanne de Vries invited you to the team chat.")).toBeVisible();
  await expect(page).toHaveURL(server.at("/invite")); // without the token
  await expect(field(page, "Your name")).toBeFocused();
  await join(page, "Ben Okafor", "sanne");
  await expect(field(page, "Handle")).toHaveAccessibleDescription("That handle is taken. If it is yours, sign in.");
  await expect(field(page, "Handle")).toBeFocused();
  await expect(field(page, "Your name")).toHaveValue("Ben Okafor");
  await expect(field(page, "Handle")).toHaveValue("sanne");
  expect((await sanne.api("invite.list", {})).items[0]?.uses, "it cost no use").toBe(0);

  // Whoever has an account already finds the way to it.
  await page.getByRole("link", { name: "Sign in" }).click();
  await expect(page).toHaveURL("/login");
  await page.goBack();
  await expect(field(page, "Handle")).toHaveValue("sanne");

  await field(page, "Handle").fill("ben");
  await page.keyboard.press("Enter");
  await expect(box(page)).toBeFocused();
  await page.reload();
  await expect(button(page, "Ben Okafor")).toBeVisible();
});

test("what was wrong with a handle goes with it, also when the name brings another one", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), { url } = await sanne.api("invite.create", { max_uses: 1 }), wrong = page.getByRole("main").locator("[data-slot=field][data-invalid]");
  await server.join("daan-okafor", "Daan Okafor");
  expectErrors(/401/, /409/);
  await passkeys(page);
  await page.goto(url);
  await join(page, "Daan Okafor");
  await expect(field(page, "Handle")).toHaveAccessibleDescription("That handle is taken. If it is yours, sign in.");
  await field(page, "Your name").fill("Daan Obi");
  await expect(field(page, "Handle")).toHaveValue("daan-obi");
  await expect(field(page, "Handle")).toHaveAccessibleDescription("People use it to mention you: @daan-obi");
  await expect(wrong).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(box(page)).toBeFocused();
});

test("a link that comes after its dialog was closed is not in the next one", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/"), opens = page.getByRole("navigation").getByRole("button", { name: "Invite people" });
  const go = Promise.withResolvers<void>();
  await page.route("**/api/v1/invite.create", async (route) => { await go.promise; await route.continue(); });
  await opens.click();
  const asked = page.waitForRequest("**/api/v1/invite.create"), answer = page.waitForResponse("**/api/v1/invite.create");
  await button(page, "Create link").click();
  await asked;
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0);
  await opens.click();
  await expect(button(page, "Create link")).toBeEnabled();
  go.resolve();
  await answer;
  await button(page, "Create link").click(); // the second one has a link of its own
  await expect(link(page)).toBeVisible();
  expect((await sanne.api("invite.list", {})).items).toHaveLength(2);
});

test("a link from the dialog lets somebody in, and everyone sees them at once", async ({ page: ben, server, expectErrors }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  await expect(general(page)).toBeVisible();
  await expect(button(page, "1 person")).toBeVisible();
  await page.getByRole("navigation").getByRole("button", { name: "Invite people" }).click();
  const days = dialog(page).getByRole("textbox", { name: "How many days it works" }), uses = dialog(page).getByRole("textbox", { name: "How many people can use it" });
  await expect(days).toHaveValue("7");
  await expect(days).toBeFocused();
  await expect(uses).toHaveValue("10");
  for (const typed of ["31", "0", "", "a week"]) {
    await days.fill(typed);
    await page.keyboard.press("Enter");
    await expect(days).toHaveAccessibleDescription("Enter a number from 1 to 30.");
  }
  await page.keyboard.type("4"); // in place of what was wrong, and not behind it
  await expect(days).toHaveValue("4");
  await days.fill("30");
  await uses.fill("101");
  await page.keyboard.press("Enter");
  await expect(uses).toHaveAccessibleDescription("Enter a number from 1 to 100.");
  await expect(days).not.toHaveAccessibleDescription(/Enter/);
  await uses.fill("1");
  await expect(dialog(page).getByText(/^For\s*person$/)).toBeVisible(); // of 1
  await page.keyboard.press("Enter"); // as in every form

  await expect(button(page, "Copy")).toBeFocused(); // what was pressed is gone
  await expect(dialog(page)).toContainText(/^Invite peopleThis link works only on this computer\. Give moot an address with HTTPS that others can open, then make a new link\./);
  const how = dialog(page).getByRole("link", { name: "Run it for your team" }); // a part of the README
  await expect(how).toHaveAttribute("href", "https://github.com/helico-tech/moot#run-it-for-your-team");
  await expect(how).toHaveAttribute("target", "_blank");
  await expect(dialog(page)).toContainText(`Anyone with this link can join until ${inDays(30)}`);
  await expect(dialog(page)).toContainText(", 1 person at most. It is shown only once.");
  const url = (await link(page).textContent())!;
  expect(url).toMatch(new RegExp(`^${server.at("/invite")}#[\\w-]{43}$`));
  await page.mouse.click(5, 5); // a press beside it would lose the link
  await expect(dialog(page)).toBeVisible();
  await button(page, "Done").click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(page.getByRole("navigation").getByRole("button", { name: "Invite people" })).toBeFocused();

  expectErrors(/401/);
  await passkeys(ben);
  await ben.goto(url);
  await join(ben, "Ben Okafor");
  await expect(general(ben)).toBeVisible();
  await expect(ben).toHaveTitle("#general · Test");
  await expect(button(ben, "2 people")).toBeVisible();
  await button(page, "2 people").click();
  await expect(page.getByRole("complementary").getByRole("list", { name: "People" }).getByRole("listitem")).toHaveText([/Ben Okaforactive@ben-okafor/, /Sanne de Vries/]);

  // The next one starts over.
  await button(page, "Close").click();
  await page.getByRole("navigation").getByRole("button", { name: "Invite people" }).click();
  await expect(days).toHaveValue("7");
  await expect(link(page)).toHaveCount(0);
});

test("a link shows the address that people open, and says when it is only here", async ({ server }) => {
  test.skip(!!server.worker, "The Worker does not serve a second origin besides its configured address.");
  const sanne = await server.setup();
  await server.restart({ MOOT_URL: "https://chat.example.com" });
  const page = await sanne.open("/");
  await page.getByRole("main").getByRole("button", { name: "Invite people" }).click();
  await button(page, "Create link").click();
  await expect(link(page)).toHaveText(/^https:\/\/chat\.example\.com\/test\/invite#/);
  await expect(dialog(page)).toContainText(", 10 people at most.");
  await expect(dialog(page)).not.toContainText("only on this computer");
});

test("a link that cannot be made says why, and it can be tried again", async ({ server }) => {
  const sanne = await server.setup();
  for (let i = 0; i < 100; i++) await sanne.api("invite.create", {});
  const page = await sanne.open("/");
  sanne.expectErrors(/409/, /500/);
  await page.getByRole("main").getByRole("button", { name: "Invite people" }).click();
  await button(page, "Create link").click();
  await expect(dialog(page).getByRole("alert")).toHaveText("There are already 100 open invites. Revoke one first.");
  await sanne.api("invite.revoke", { invite_id: 1 });
  await page.route("**/api/v1/invite.create", (route) => route.fulfill({ status: 500 }), { times: 1 });
  await button(page, "Create link").click();
  await expect(dialog(page).getByRole("alert")).toHaveText("That didn’t work. Try again.");
  await button(page, "Create link").click();
  await expect(link(page)).toBeVisible();
  await expect(dialog(page).getByRole("alert")).toHaveCount(0);
});

test("a link that leads nowhere, and a page without one", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), { url } = await sanne.api("invite.create", {});
  expectErrors(/401/, /404/);
  await page.goto("/invite");
  await expect(heading(page, "Open the invite link")).toBeVisible();
  await expect(page.getByRole("textbox")).toHaveCount(0);
  await page.goto("/invite#wrong");
  await expect(heading(page, "This invite link doesn’t work")).toBeVisible();
  await expect(page.getByText("Ask the person who sent it for a new one.")).toBeVisible();
  // The right one, in the same tab: the browser does not load the page again for it.
  await page.evaluate((url) => { location.href = url; }, url);
  await expect(field(page, "Your name")).toBeFocused();
});

test("who is signed in already is told so, whatever the link", async ({ page, server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const { url } = await sanne.api("invite.create", {});
  const his = await ben.open(url);
  await expect(heading(his, "You’re already in Test")).toBeVisible();
  await expect(his.getByText("You’re signed in as Ben Okafor.")).toBeVisible();
  await expect(his.getByRole("textbox")).toHaveCount(0);
  await button(his, "Open moot").click();
  await expect(general(his)).toBeVisible();
  expect((await sanne.api("invite.list", {})).items[0]?.uses).toBe(0);
  await his.goto("/invite");
  await expect(button(his, "Open moot")).toBeVisible();
  await page.close();
});

test("a reload of the invite page loses neither the invite nor what is typed, and nothing of it stays", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), { url } = await sanne.api("invite.create", { max_uses: 1 });
  expectErrors(/401/);
  await passkeys(page);
  await page.goto(url);
  await field(page, "Your name").fill("Ben Okafor");
  await field(page, "Handle").fill("ben");
  await expect(page).toHaveURL(server.at("/invite"));
  await page.reload();
  await expect(heading(page, "Join Test")).toBeVisible();
  await expect(field(page, "Your name")).toHaveValue("Ben Okafor");
  await expect(field(page, "Handle")).toHaveValue("ben");
  await button(page, MAKE).click();
  await expect(general(page)).toBeVisible();
  expect(await page.evaluate(() => sessionStorage.length)).toBe(0);
});

test("an invite that ends while somebody types says so in place of the form", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), { url, invite } = await sanne.api("invite.create", {});
  expectErrors(/401/, /410/);
  await page.goto(url);
  await expect(field(page, "Your name")).toBeFocused();
  await sanne.api("invite.revoke", { invite_id: invite.id });
  await join(page, "Ben Okafor");
  await expect(heading(page, "This invite was cancelled")).toBeVisible();
  await expect(page.getByRole("textbox")).toHaveCount(0);
  expect(await howMany(sanne)).toBe(1);
});

test("an invite page that does not load says so, and tries again", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), { url } = await sanne.api("invite.create", {});
  expectErrors(/401/, /500/);
  let answer = () => {};
  const held = new Promise<void>((then) => { answer = then; });
  await page.route("**/api/v1/invite.show", async (route) => { await held; await route.fulfill({ status: 500 }); });
  await page.goto(url);
  await expect(page.getByRole("status", { name: "Loading" })).toBeVisible();
  answer();
  await expect(heading(page, "Can’t open this invite")).toBeVisible();
  await expect(page.getByText("That didn’t work. Try again.")).toBeVisible();
  await page.unroute("**/api/v1/invite.show");
  await button(page, "Try again").click();
  await expect(field(page, "Your name")).toBeFocused();
});

test("on a low screen no button of a form lies over a field", async ({ browser, server, watch, expectErrors }) => {
  expectErrors(/401/);
  const context = await browser.newContext({ ...SIZES.phone, baseURL: server.url }), page = await context.newPage();
  watch.listen(context);
  const holds = async (name: string) => {
    await expect(button(page, name)).toBeVisible();
    for (const [width, height] of [[390, 330], [390, 360], [390, 440], [390, 480], [664, 390], [390, 600]] as const) {
      await page.setViewportSize({ width, height });
      const covers = await button(page, name).evaluate((el) => {
        const { top, bottom } = el.getBoundingClientRect();
        return [...el.closest("form")!.querySelectorAll("input")].filter((input) => input.getBoundingClientRect().top < bottom && input.getBoundingClientRect().bottom > top).length;
      });
      expect(covers, `${name}, ${width}×${height}`).toBe(0);
    }
  };
  await openSetup(page, server);
  await holds(MAKE);
  // Where it stays in view nothing shows below it.
  expect(await button(page, MAKE).evaluate((el) => el.parentElement!.getBoundingClientRect().bottom)).toBe(600);
  const sanne = await server.setup();
  await sanne.api("workspace.update", { name: "Stroopwafel Software and the Canal Rowing Club of the Old Town" });
  await page.goto((await sanne.api("invite.create", {})).url);
  await holds(MAKE);
  // Where it stays in view nothing shows below it. With so long a name in its title this form is longer than the screen.
  await page.setViewportSize({ width: 320, height: 568 });
  expect(await button(page, MAKE).evaluate((el) => el.parentElement!.getBoundingClientRect().bottom)).toBe(568);
  await page.goto("/login");
  await holds("Sign in with a passkey");
  await context.close();
});

for (const [width, height] of [[390, 844], [320, 568]] as const) test.describe(`on a phone of ${width}×${height}`, () => {
  test.use({ ...SIZES.phone, viewport: { width, height } });

  test("the invite page fits, and its button stays in view", async ({ page, server, expectErrors }) => {
    const sanne = await server.setup(), { url } = await sanne.api("invite.create", {});
    expectErrors(/401/);
    await passkeys(page);
    await page.goto(url);
    await field(page, "Your name").tap();
    await page.keyboard.type("Ben Okafor");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await expect(button(page, MAKE)).toBeInViewport({ ratio: 1 });
    await button(page, MAKE).tap();
    await expect(general(page)).toBeVisible();
  });
});

test.describe("with the demo team", () => {
  test.use({ serve: { kind: "team" } });

  test("Invite people stands in four places, and each has the focus again", async ({ page, context, server }) => {
    await signIn(context, server);
    await page.goto("/c/general");
    const main = page.getByRole("main"), workspace = page.getByRole("button", { name: "Stroopwafel Software" });
    const closes = async (opener: ReturnType<typeof button>, where: string) => {
      await expect(dialog(page), where).toBeVisible();
      await expect(dialog(page).getByRole("textbox", { name: "How many days it works" }), where).toBeFocused();
      await page.keyboard.press("Escape");
      await expect(dialog(page), where).toHaveCount(0);
      await expect(opener, where).toBeFocused();
    };
    const row = page.getByRole("navigation").getByRole("button", { name: "Invite people" });
    await row.press("Enter");
    await closes(row, "the sidebar");
    const start = main.getByRole("button", { name: "Invite people" });
    await toStart(page);
    await start.click();
    await closes(start, "the start of #general");
    await workspace.click();
    await page.getByRole("menuitem", { name: "Invite people" }).click();
    await closes(workspace, "the workspace menu");
    await button(page, "11 people").click();
    const first = page.getByRole("complementary", { name: "People in #general" }).getByRole("listitem").first().getByRole("button", { name: "Invite people" });
    await first.click();
    await closes(first, "the people pane"); // the Esc has closed the dialog, and not the pane
  });

  test("the open invites: an admin has all of them, the others their own", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), priya = new Person(browser, server, PRIYA);
    const page = await sanne.open("/settings");
    await page.getByRole("link", { name: "Invites" }).click();
    await expect(page).toHaveTitle("(2) Invites · Stroopwafel Software");
    await expect(page.getByRole("link", { name: "Invites" })).toHaveAttribute("aria-current", "page");
    await expect(invites(page)).toHaveText([/^Made by Priya Nair0 of 1 used · Ends in 21 hours/, /^Made by Daan Visser0 of 10 used · Ends in 6 days/]);

    await button(page, "New invite").click();
    await button(page, "Create link").click();
    await expect(link(page)).toBeVisible();
    await button(page, "Done").click();
    await expect(invites(page)).toHaveText([/^Made by you0 of 10 used · Ends in 7 days/, /^Made by Priya Nair/, /^Made by Daan Visser/]);

    // Asks first, and Cancel is Cancel.
    const asks = page.getByRole("alertdialog", { name: "Revoke this invite?" }), revoke = invites(page).nth(1).getByRole("button", { name: "Revoke" });
    await expect(revoke).toHaveAccessibleName("Revoke the invite made by Priya Nair, 0 of 1 used, ends in 21 hours");
    await revoke.click();
    await expect(asks).toHaveAccessibleDescription("Made by Priya Nair, 0 of 1 used, ends in 21 hours. Nobody can join with it any more.");
    await asks.getByRole("button", { name: "Cancel" }).click();
    await expect(asks).toHaveCount(0);
    await expect(revoke).toBeFocused();
    await expect(invites(page)).toHaveCount(3);

    sanne.expectErrors(/500/);
    await page.route("**/api/v1/invite.revoke", (route) => route.fulfill({ status: 500 }), { times: 1 });
    await revoke.click();
    await asks.getByRole("button", { name: "Revoke" }).click();
    await expect(page.getByRole("alert")).toHaveText("That didn’t work. Try again.");
    await asks.getByRole("button", { name: "Revoke" }).click();
    await expect(asks).toHaveCount(0);
    await expect(invites(page)).toHaveText([/^Made by you/, /^Made by Daan Visser/]);
    await expect(button(page, "New invite")).toBeFocused(); // what was pressed is gone

    const hers = await priya.open("/settings/invites");
    await expect(heading(hers, "Invites")).toBeVisible();
    await expect(hers.getByRole("heading", { name: "No open invites" })).toBeVisible();
    await button(hers, "New invite").click();
    await button(hers, "Create link").click();
    await button(hers, "Done").click();
    await expect(invites(hers)).toHaveText([/^Made by you/]);
    // It is read again when it is opened.
    await page.getByRole("link", { name: "Workspace" }).click();
    await page.getByRole("link", { name: "Invites" }).click();
    await expect(invites(page)).toHaveCount(3);
    for (const person of [sanne, priya]) {
      expect(person.watch.take()).toEqual([]);
      await person.close();
    }
  });

  test("on a phone the open invites are one step further, and Revoke is behind ⋯", async ({ browser, server }) => {
    const priya = new Person(browser, server, PRIYA), page = await priya.open("/settings", { size: "phone" });
    await page.getByRole("link", { name: "Invites" }).tap();
    await invites(page).getByRole("button", { name: "More about the invite made by you" }).tap();
    await page.getByRole("menuitem", { name: "Revoke" }).tap();
    await page.getByRole("alertdialog", { name: "Revoke this invite?" }).getByRole("button", { name: "Revoke" }).tap();
    await expect(page.getByRole("heading", { name: "No open invites" })).toBeVisible();
    await expect(button(page, "Back to settings")).toBeFocused(); // what was pressed is gone
    await button(page, "Back to settings").tap();
    await expect(page.getByRole("link", { name: "Invites" })).toBeVisible();
    expect(priya.watch.take()).toEqual([]);
    await priya.close();
  });

  for (const size of ["desktop", "phone"] as const) test(`what comes takes the place of its skeleton, ${size}`, async ({ browser, server, page: nobody, expectErrors }) => {
    const sanne = new Person(browser, server, SANNE), { url } = await sanne.api("invite.create", {}), page = await sanne.open("/settings", { size });
    expectErrors(/401/);
    await nobody.setViewportSize(SIZES[size].viewport);
    /** Opens it, and compares the pieces of the skeleton with the parts that come there. */
    const check = async (page: Page, op: string, path: string, area: string, parts: string) => {
      const go = await holdBack(page, op), pieces = page.locator(`${area} [data-slot=skeleton]`);
      const asked = page.waitForRequest(`**/api/v1/${op}`);
      await page.goto(path);
      await asked; // by the page itself: until then another skeleton stands there, that of the app, and gives way to it
      await expect(pieces.first()).toBeVisible();
      const before = await places(pieces);
      go();
      await expect(pieces).toHaveCount(0);
      const after = (await places(page.locator(area).locator(parts))).slice(0, before.length);
      expect(after.length, path).toBeGreaterThan(4);
      const far = after.map(([x, y], i) => Math.max(Math.abs(x - before[i]![0]), Math.abs(y - before[i]![1])));
      expect(far.filter((px) => px > 4), `${path}: ${far.map(Math.round).join(" ")}`).toEqual([]); // ui.md, section 11, item 24
    };
    await check(page, "invite.list", "/settings/invites", "main", "button:text('New invite'), li [title]");
    await check(page, "token.list", "/settings/tokens", "main", "button:text('New token'), li [title]");
    await sanne.api("user.create_bot", { handle: "count-bot", name: "Count bot" });
    await sanne.api("token.create", { name: "deploys", user: "count-bot" });
    await check(page, "token.list", "/settings/bots", "main", "button:text('New bot'), [data-slot=avatar], li [title], button:text('New token')");
    await check(page, "webhook.list", "/settings/webhooks", "main", "button:text('New webhook'), h2, li :is([data-slot=avatar], [title])");
    await check(page, "channel.list_members", "/c/general/people", "aside", "ul[aria-label=People] :is([data-slot=avatar], [title])");
    await check(nobody, "invite.show", url, "main", "h1, h1 + p, label, [data-slot=input], [data-slot=field] p, form > p, button[type=submit]");
    expect(sanne.watch.take()).toEqual([]);
    await sanne.close();
  });

  test("after the first open invite the page has the focus: its button is gone", async ({ page, context, server }) => {
    await signIn(context, server, PRIYA);
    await page.goto("/settings/invites");
    const main = page.getByRole("main"), revoke = main.getByRole("button", { name: "Revoke" });
    for (;;) {
      await expect(main.getByRole("button", { name: "New invite" })).toBeVisible();
      if (await revoke.count() === 0) break;
      const left = await revoke.count();
      await revoke.first().click();
      await page.getByRole("alertdialog").getByRole("button", { name: "Revoke" }).click();
      await expect(revoke).toHaveCount(left - 1);
    }
    await main.getByRole("button", { name: "New invite" }).click();
    // The list comes late: somebody is done before it has the new one, and the button is still there.
    let come!: () => void;
    const late = new Promise<void>((go) => { come = go; });
    await page.route("**/invite.list", async (route) => { await late; await route.continue(); });
    await page.getByRole("button", { name: "Create link" }).click();
    await page.getByRole("button", { name: "Done" }).click();
    await expect(main.getByRole("button", { name: "New invite" })).toBeFocused();
    come();
    await expect(revoke).toHaveCount(1);
    await expect(main).toBeFocused();
  });

  test("invites that do not come: say so, and try again", async ({ page, context, server, expectErrors }) => {
    await signIn(context, server);
    expectErrors(/500/);
    await page.route("**/api/v1/invite.list", (route) => route.fulfill({ status: 500 }));
    await page.goto("/settings/invites");
    await expect(page.getByRole("heading", { name: "Can’t load the invites" })).toBeVisible();
    await page.unroute("**/api/v1/invite.list");
    await button(page, "Try again").click();
    await expect(invites(page)).toHaveCount(2);
    await expect(page.getByRole("main")).toBeFocused();
  });
});
