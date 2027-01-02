import type { Page } from "@playwright/test";
import { box, message, send } from "./chat";
import { expect, passkeys, test } from "./fixtures";
import { NOOR, signIn } from "./person";

// Several workspaces on one server: docs/design/ui.md, sections 3 ("Routes"), 5.2, 5.13 and 5.15.

/** The menu behind the name of the workspace. The name says so when another one has something new. */
const ELSEWHERE = ", something new in another workspace";
const name = (page: Page, workspace: string, news = false) => page.getByRole("button", { name: workspace + (news ? ELSEWHERE : ""), exact: true });
async function menuOf(page: Page, workspace: string) {
  await page.getByRole("button", { name: new RegExp(`^${workspace}`) }).click();
  const menu = page.getByRole("menu");
  await expect(menu).toBeVisible();
  return menu;
}
const switchTo = async (page: Page, from: string, to: string) => (await menuOf(page, from)).getByRole("menuitem", { name: to }).click();

test("E7-01 two workspaces, each with its own channels, people and drafts @webkit", async ({ server }) => {
  const sanne = await server.setup();
  await server.join("ben", "Ben Okafor");
  const page = await sanne.open(), dialog = page.getByRole("dialog", { name: "New workspace" });
  await send(page, "Hello Test");
  await box(page).fill("only for Test");

  const menu = await menuOf(page, "Test");
  await expect(menu.getByRole("group", { name: "Workspaces" }), "with one there is nothing to choose").toHaveCount(0);
  await menu.getByRole("menuitem", { name: "New workspace" }).click();
  await dialog.getByRole("button", { name: "Create workspace" }).click();
  await expect(dialog).toContainText("Enter a name.");
  await expect(dialog).toContainText("Enter an address.");
  sanne.expectErrors(/409/);
  await dialog.getByRole("textbox", { name: "Name" }).fill("Test");
  await expect(dialog.getByRole("textbox", { name: "Address" })).toHaveValue("test");
  await dialog.getByRole("button", { name: "Create workspace" }).click();
  await expect(dialog).toContainText("There is already a workspace at this address.");
  await dialog.getByRole("textbox", { name: "Name" }).fill("Other");
  await expect(dialog).not.toContainText("There is already a workspace at this address."); // it was said of the other address
  await dialog.getByRole("button", { name: "Create workspace" }).click();

  await expect(page).toHaveURL(`${server.url}/other/c/1`);
  await expect(name(page, "Other")).toBeVisible();
  await expect(box(page)).toHaveValue("");
  await send(page, "Hello Other");
  await expect(message(page, "Hello Other")).toBeVisible();
  await expect(message(page, "Hello Test")).toHaveCount(0);
  await sanne.in("/other")("channel.create", { name: "sails" });
  await page.getByRole("navigation").getByRole("link", { name: "sails" }).click();
  await box(page, "sails").fill("only for Other");
  const { items: people } = await sanne.in("/other")("user.list", {});
  expect(people.map(({ handle }) => handle)).toEqual(["sanne"]);

  await switchTo(page, "Other", "Test");
  await expect(page).toHaveURL(server.at("/c/1"));
  await expect(box(page)).toHaveValue("only for Test");
  await expect(message(page, "Hello Test")).toBeVisible();
  await expect(message(page, "Hello Other")).toHaveCount(0);
  await expect(page.getByRole("navigation").getByRole("link", { name: "sails" })).toHaveCount(0);

  await switchTo(page, "Test", "Other");
  await expect(page).toHaveURL(`${server.url}/other/c/2`); // where she was
  await expect(box(page, "sails")).toHaveValue("only for Other");
  const again = await menuOf(page, "Other");
  await expect(again.getByRole("group", { name: "Workspaces" }).getByRole("menuitem")).toHaveText([/^Other/, /^Test/]);
  await expect(again.getByRole("menuitem", { name: "Other" })).toHaveAttribute("aria-current", "true");
  await page.keyboard.press("Escape");
  await expect(again).toHaveCount(0);

  await page.goBack();
  await expect(name(page, "Test")).toBeVisible();
  await expect(page).toHaveURL(server.at("/c/1"));
  await expect(box(page)).toHaveValue("only for Test");
  await page.goForward();
  await expect(name(page, "Other")).toBeVisible();
  await expect(box(page, "sails")).toHaveValue("only for Other");
});

test("what is still to be sent when Back leaves a workspace goes to that workspace", async ({ server }) => {
  const sanne = await server.setup();
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  const page = await sanne.open();
  await expect(name(page, "Test")).toBeVisible();
  // As goTo of lib/address.ts does it. With the pages between signing out in one and in to the other gone, the two are neighbours in one document.
  await page.evaluate(() => { history.pushState({ usr: null, idx: history.state.idx + 1 }, "", "/other/c/1"); location.reload(); });
  await expect(name(page, "Other")).toBeVisible();

  let answer = () => {}, load = () => {};
  const answered = new Promise<void>((go) => { answer = go; }), loads = new Promise<void>((go) => { load = go; });
  await page.route("**/message.send", async (route) => { await answered; await route.continue(); }, { times: 1 });
  await page.route(server.at("/c/1"), async (route) => { await loads; await route.continue(); });
  await send(page, "one for Other");
  await send(page, "two for Other"); // it waits for the first one
  const asked = page.waitForRequest(server.at("/c/1"));
  await page.evaluate(() => history.back());
  await asked;
  const second = page.waitForResponse((response) => response.url().endsWith("/message.send") && response.request().postData()!.includes("two for Other"));
  answer();
  expect((await second).url()).toBe(`${server.url}/other/api/v1/message.send`);
  load();
  await expect(name(page, "Test")).toBeVisible();
  const said = async (workspace: string) => (await sanne.in(workspace)("message.list", { channel: 1 })).items.map(({ text }) => text);
  expect(await said("/other")).toEqual(["one for Other", "two for Other"]);
  expect(await said("/test")).toEqual([]);
});

test("E7-02 something new in another workspace @clock", async ({ server }) => {
  const sanne = await server.setup();
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  const ben = await server.join("ben", "Ben Okafor", "/other"), page = await sanne.open("about:blank");
  await page.clock.install();
  await page.goto("/");
  await expect(name(page, "Test")).toBeVisible();
  await expect(box(page)).toBeFocused();

  // In a minute at most, while she looks at it.
  await ben.in("/other")("message.send", { channel: 1, text: "Anyone here?" });
  await page.clock.runFor(61_000);
  await expect(name(page, "Test", true)).toBeVisible();
  await expect(page).toHaveTitle("#general · Test"); // the tab is about this one
  let menu = await menuOf(page, "Test");
  await expect(menu.getByRole("menuitem", { name: "Other, unread" })).toBeVisible();
  await expect(menu.locator("[data-slot=count-pill]")).toHaveCount(0);

  // The menu asks when it opens.
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await ben.in("/other")("message.send", { channel: 1, text: "@sanne, are you?" });
  menu = await menuOf(page, "Test");
  await expect(menu.getByRole("menuitem", { name: "Other, 1 new for you" })).toBeVisible();
  await menu.getByRole("menuitem", { name: "Other" }).click();

  // And it goes when she has read it.
  await expect(message(page, "Anyone here?")).toBeVisible();
  await expect.poll(async () => (await sanne.api("account.show", {})).workspaces.map(({ unread, mention_count }) => [unread, mention_count])).toEqual([[false, 0], [false, 0]]);
  await switchTo(page, "Other", "Test");
  await expect(name(page, "Test")).toBeVisible();

  // And at once when the tab is shown again.
  await ben.in("/other")("message.send", { channel: 1, text: "Good." });
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange", { bubbles: true })));
  await expect(name(page, "Test", true)).toBeVisible();
});

test("E7-04 signing out in one workspace is signing out in all @webkit", async ({ server }) => {
  const sanne = await server.setup();
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  const here = await sanne.open(), there = await sanne.open(`${server.url}/other`);
  for (const [page, workspace] of [[here, "Test"], [there, "Other"]] as const) await expect(name(page, workspace)).toBeVisible();
  sanne.expectErrors(/401/);
  await here.getByRole("navigation").getByRole("button", { name: "Sanne de Vries" }).click();
  await here.getByRole("menuitem", { name: "Sign out" }).click();
  for (const page of [here, there]) await expect(page).toHaveURL(`${server.url}/login`);
});

test("E7-05 a workspace that is not there for you says so, and leads to one that is", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  const his = await ben.open(), said: string[] = [];
  ben.expectErrors(/404/);
  for (const at of ["other/c/1", "nothing/", "c/7"]) { // one he is not in, one that is not there, and an address from before there were workspaces
    await his.goto(`${server.url}/${at}`);
    await expect(his.getByRole("heading", { name: "There’s no workspace here for you" })).toBeVisible();
    await expect(his.getByRole("navigation")).toHaveCount(0);
    said.push(await his.getByRole("main").innerText());
  }
  expect(new Set(said).size, "it tells nobody which of them there are").toBe(1);
  await his.getByRole("button", { name: "Go to your workspaces" }).click();
  await expect(his).toHaveURL(server.at("/c/1"));

  // Who is not signed in goes to sign in first, and is then where they were going.
  expectErrors(/401/, /404/);
  await passkeys(page, sanne);
  await page.goto(`${server.url}/other/channels`);
  await expect(page).toHaveURL("/login");
  await page.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(page).toHaveURL(`${server.url}/other/channels`);
  await expect(name(page, "Other")).toBeVisible();
});

test("E7-03 joining with the account one has is one press @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  const { url } = await sanne.in("/other")("invite.create", { max_uses: 1 });
  const hers = await sanne.open(`${server.url}/other`), his = await ben.open(url);
  await expect(hers.getByRole("button", { name: "1 person", exact: true })).toBeVisible();

  await expect(his.getByRole("heading", { name: "Join Other" })).toBeVisible();
  await expect(his.getByRole("main")).toContainText("Sanne de Vries invited you to the team chat.");
  await expect(his.getByRole("main")).toContainText("You’re signed in as Ben Okafor.");
  await expect(his.getByRole("textbox")).toHaveCount(0);
  await his.getByRole("button", { name: "Join", exact: true }).click();
  await expect(name(his, "Other")).toBeVisible();
  await expect(his).toHaveURL(`${server.url}/other/c/1`);
  await expect(hers.getByRole("button", { name: "2 people", exact: true })).toBeVisible();
  await send(his, "Hello Other");
  await expect(message(hers, "Hello Other")).toHaveAccessibleName(/^Ben Okafor, /);

  // It is the one account, which now has two workspaces. And nothing of the invite stays.
  expect(await his.evaluate(() => sessionStorage.length)).toBe(0);
  const { items: people } = await sanne.in("/other")("user.list", {});
  expect(people.map(({ handle, role }) => [handle, role])).toEqual([["sanne", "owner"], ["ben", "member"]]);
  await switchTo(his, "Other", "Test");
  await expect(name(his, "Test")).toBeVisible();
});

test("E7-12 who is signed out signs in, and is back at the invite", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), cara = await server.join("cara", "Cara Diaz");
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  const { url } = await sanne.in("/other")("invite.create", { max_uses: 1 });
  expectErrors(/401/);
  await passkeys(page, cara);
  await page.goto(url);
  await expect(page.getByRole("textbox", { name: "Your name" })).toBeVisible();
  await page.getByRole("link", { name: "Sign in" }).click();
  await expect(page).toHaveURL(`${server.url}/login`);
  await page.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(page).toHaveURL(`${server.url}/other/invite`);
  await expect(page.getByRole("main")).toContainText("You’re signed in as Cara Diaz.");
  await page.getByRole("button", { name: "Join", exact: true }).click();
  await expect(name(page, "Other")).toBeVisible();
  const { items: people } = await sanne.in("/other")("user.list", {});
  expect(people.map(({ handle }) => handle)).toEqual(["sanne", "cara"]);
});

test("the invite page for who is signed in: somebody else, an answer that does not come, and an invite that ends", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  const { url, invite } = await sanne.in("/other")("invite.create", {}), page = await ben.open("about:blank");
  const join = page.getByRole("button", { name: "Join", exact: true });

  // Without knowing who is there it asks nobody to make an account.
  ben.expectErrors(/503/, /410/, /401/);
  await page.route("**/api/v1/account.show", (route) => route.fulfill({ status: 503 }));
  await page.goto(url);
  await expect(page.getByRole("heading", { name: "Can’t open this invite" })).toBeVisible();
  await page.unroute("**/api/v1/account.show");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(join).toBeVisible();

  await page.route("**/api/v1/invite.join", (route) => route.fulfill({ status: 503 }), { times: 1 });
  await join.click();
  await expect(page.getByRole("alert")).toHaveText("That didn’t work. Try again.");
  await sanne.in("/other")("invite.revoke", { invite_id: invite.id });
  await join.click();
  await expect(page.getByRole("heading", { name: "This invite was cancelled" })).toBeVisible();

  // Somebody else at this computer goes on with the same invite.
  await page.goto((await sanne.in("/other")("invite.create", {})).url);
  await expect(page.getByRole("main")).toContainText("Not you?");
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page.getByRole("textbox", { name: "Your name" })).toBeFocused();
  await expect(page).toHaveURL(`${server.url}/other/invite`);
  await expect(page.getByRole("heading", { name: "Join Other" })).toBeVisible();
});

test("`/` leads to the only workspace, to the one that was open last, or to the list @webkit", async ({ server }) => {
  const sanne = await server.setup();
  const page = await sanne.open(`${server.url}/`);
  await expect(page).toHaveURL(server.at("/c/1")); // there is one

  await sanne.api("workspace.create", { name: "Other", address: "other" });
  await page.goto(`${server.url}/other`);
  await expect(name(page, "Other")).toBeVisible();
  await page.goto(`${server.url}/`);
  await expect(page).toHaveURL(`${server.url}/other/c/1`);

  const phone = await sanne.open(`${server.url}/`, { size: "phone" }), listOf = (page: Page) => page.getByRole("list", { name: "Your workspaces" }), list = listOf(phone);
  await expect(list.getByRole("link")).toHaveCount(2); // this browser has had none yet
  await expect(phone.getByRole("main")).toContainText("Signed in as Sanne de Vries.");
  await list.getByRole("link", { name: "Other" }).tap();
  await expect(name(phone, "Other")).toBeVisible();
  await expect(phone).toHaveURL(`${server.url}/other`); // on a phone that is the list of conversations

  // Who looks at the list stays there, also when another tab has opened a workspace since. And a new one can be made from it.
  await page.evaluate(() => localStorage.clear());
  await page.goto(`${server.url}/`);
  await expect(listOf(page).getByRole("link")).toHaveCount(2);
  await page.getByRole("button", { name: "New workspace" }).click();
  await page.getByRole("textbox", { name: "Name" }).fill("Third");
  await expect(name(await sanne.open(`${server.url}/other`), "Other")).toBeVisible();
  const asked = page.waitForResponse("**/account.show");
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange", { bubbles: true })));
  await asked;
  await expect(page.getByRole("textbox", { name: "Name" })).toHaveValue("Third");
  await page.getByRole("button", { name: "Create workspace" }).click();
  await expect(page).toHaveURL(`${server.url}/third/c/1`);
  await expect(name(page, "Third")).toBeVisible();
});

test("the settings of the server are there for its admins, and for nobody else", async ({ page: fresh, server, expectErrors }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  const page = await sanne.open(), his = await ben.open();

  await switchTo(page, "Test", "Server settings");
  await expect(page).toHaveURL(`${server.url}/server/workspaces`);
  await expect(page).toHaveTitle("Workspaces · moot");
  const rows = page.getByRole("list", { name: "Workspaces" }).getByRole("listitem");
  await expect(rows).toHaveText([/^Other\/other · 1 personOpen$/, /^Test\/test · 2 peopleOpen$/]);
  await page.getByRole("button", { name: "New workspace" }).click();
  await page.getByRole("textbox", { name: "Name" }).fill("Third");
  await page.getByRole("button", { name: "Create workspace" }).click();
  await expect(page).toHaveURL(`${server.url}/third/c/1`);
  await page.goBack();
  await expect(rows).toHaveCount(3);
  await page.getByRole("button", { name: "Open Other" }).click();
  await expect(name(page, "Other")).toBeVisible();
  await page.goto(`${server.url}/server`);
  await page.getByRole("button", { name: "Back to Other" }).click();
  await expect(name(page, "Other")).toBeVisible();

  // A page takes the focus along, or it would be lost with what was pressed.
  await page.goto(`${server.url}/server/workspaces`);
  await page.getByRole("navigation", { name: "Server settings" }).getByRole("link", { name: "People" }).click();
  await expect(page.getByRole("main", { name: "People" })).toBeFocused();

  const phone = await sanne.open(`${server.url}/server/workspaces`, { size: "phone" }); // there a row is the way in itself
  await phone.getByRole("link", { name: /^People/ }).tap();
  await expect(phone.getByRole("main", { name: "People" })).toBeFocused();
  await phone.getByRole("button", { name: "Back to workspaces" }).tap();
  await phone.getByRole("listitem").getByRole("link", { name: "Other" }).tap();
  await expect(name(phone, "Other")).toBeVisible();

  // The list does not come: say so, and try again.
  sanne.expectErrors(/503/);
  await page.route("**/api/v1/workspace.list", (route) => route.fulfill({ status: 503 }));
  await page.goto(`${server.url}/server/workspaces`);
  await expect(page.getByRole("main")).toContainText("Can’t load the workspaces");
  await page.unroute("**/api/v1/workspace.list");
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(rows).toHaveCount(3);

  const menu = await menuOf(his, "Test");
  await expect(menu.getByRole("menuitem", { name: "Settings", exact: true })).toBeVisible();
  for (const name of ["New workspace", "Server settings"]) await expect(menu.getByRole("menuitem", { name })).toHaveCount(0);
  await his.goto(`${server.url}/server/workspaces`);
  await expect(his.getByRole("heading", { name: "This page doesn’t exist" })).toBeVisible();

  // Who is not signed in goes to sign in first, and is then where they were going.
  expectErrors(/401/);
  await passkeys(fresh, sanne);
  await fresh.goto(`${server.url}/server/workspaces`);
  await expect(fresh).toHaveURL(`${server.url}/login`);
  await fresh.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(fresh.getByRole("heading", { name: "Workspaces" })).toBeVisible();
});

test("who closes New workspace before the answer comes stays where they are", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open(`${server.url}/server/workspaces`), field = page.getByRole("textbox", { name: "Name" });
  const rows = page.getByRole("list", { name: "Workspaces" }).getByRole("listitem");
  let answer: () => void = () => {};
  await page.route("**/api/v1/workspace.create", async (route) => { await new Promise<void>((go) => { answer = go; }); await route.continue(); });
  const leaves = async (name: string) => {
    await page.getByRole("button", { name: "New workspace" }).click();
    await field.fill(name);
    const asked = page.waitForRequest("**/api/v1/workspace.create");
    await page.keyboard.press("Enter");
    await asked;
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
  };

  await leaves("Other");
  answer();
  await expect(rows).toHaveText([/^Other/, /^Test/]);
  await expect(page).toHaveURL(`${server.url}/server/workspaces`);

  // What went wrong is said, and not in the dialog that has come since.
  sanne.expectErrors(/409/);
  await leaves("Other");
  await page.getByRole("button", { name: "New workspace" }).click();
  await field.fill("Third");
  answer();
  await expect(page.locator("[data-slot=toast]")).toContainText("There is already a workspace");
  await expect(page.getByRole("dialog")).not.toContainText("There is already");
  await expect(field).toHaveValue("Third");
  await expect(page.getByRole("button", { name: "Create workspace" })).toBeEnabled();
});

test.describe("with the demo team", () => {
  test.use({ serve: { kind: "team" } });

  test("who is in no workspace is told so, and can sign out", async ({ page, context, server, expectErrors }) => {
    await signIn(context, server, NOOR);
    await page.goto(`${server.url}/`);
    await expect(page.getByRole("heading", { name: "You’re in no workspace" })).toBeVisible();
    await expect(page.getByRole("button", { name: "New workspace" })).toHaveCount(0);
    expectErrors(/401/);
    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page).toHaveURL(`${server.url}/login`);
  });
});

test("the page Workspace says at which address it is, a long one too", async ({ server }) => {
  const sanne = await server.setup(), long = "customer-support-claims-europe-x";
  await sanne.api("workspace.create", { name: "Customer support", address: long });
  const page = await sanne.open(`${server.url}/${long}/settings/workspace`, { size: "phone" }), line = page.getByText(`Address: ${new URL(server.url).host}/${long}`);
  await expect(line).toBeVisible();
  await page.setViewportSize({ width: 320, height: 568 });
  expect(await line.evaluate((el) => [el.scrollWidth <= el.clientWidth, el.getBoundingClientRect().right <= innerWidth])).toEqual([true, true]);
});
