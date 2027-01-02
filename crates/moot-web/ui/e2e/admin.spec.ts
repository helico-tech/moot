import type { Page } from "@playwright/test";
import { box, message, send } from "./chat";
import { expect, passkeys, SIGNED_OUT_ON_RESET, test } from "./fixtures";

// Who may do what, and who is in: docs/design/testing.md, section 4.3, E5.

/** Somebody's row on the page of the people, and what its ⋯ offers. */
const rowOf = (page: Page, name: string, list = "People") => page.getByRole("list", { name: list, exact: true }).getByRole("listitem").filter({ hasText: name });
const pick = async (page: Page, name: string, item: string) => {
  await page.getByRole("button", { name: `More about ${name}` }).click();
  await page.getByRole("menuitem", { name: item, exact: true }).click();
};
const nothingHere = (page: Page) => page.getByRole("heading", { name: "This page doesn’t exist" });

test("E5-02 roles @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cara = await server.join("cara", "Cara Diaz");
  const page = await sanne.open("/settings/people"), his = await ben.open("/settings/people"), hers = await cara.open("/settings/workspace");
  await expect(nothingHere(hers)).toBeVisible();
  // A member sees who is there, and can write to them. Nobody has anything to press at themselves.
  const more = his.getByRole("button", { name: /^More about/ }), link = his.getByRole("navigation", { name: "Settings" }).getByRole("link", { name: "Workspace" });
  await expect(rowOf(his, "Sanne de Vries")).toContainText("Owner");
  await expect(rowOf(his, "Sanne de Vries").getByRole("button")).toHaveText(["Message"]);
  await expect(rowOf(his, "Ben Okafor").getByRole("button")).toHaveCount(0);
  await expect(more).toHaveCount(0);
  await expect(link).toHaveCount(0);

  await pick(page, "Ben Okafor", "Make admin");
  await expect(rowOf(page, "Ben Okafor")).toContainText("Admin");
  await expect(page.getByRole("button", { name: "More about Ben Okafor" })).toBeFocused();
  // For him it comes at once. He does nothing to an owner, and makes none.
  await expect(more).toHaveCount(1);
  await more.click();
  await expect(his.getByRole("menuitem")).toHaveText(["Make admin", "Deactivate"]);
  await expect(his.getByRole("menu")).toContainText("With a new role, their Manage tokens can only write.");
  await his.keyboard.press("Escape");
  // He may not run the server, and then he cannot close it for somebody who does.
  ben.expectErrors(/400/); // what it would do is asked for first
  await pick(his, "Cara Diaz", "Deactivate");
  const out = his.getByRole("alertdialog", { name: "Deactivate Cara Diaz?" });
  await expect(out).toContainText("If they are a server admin, they can still get in with a sign-in link. A server admin can take that away first, in Server settings, People.");
  await out.getByRole("button", { name: "Cancel" }).click();
  await link.click();
  await expect(his.getByRole("textbox", { name: "Name" })).toHaveValue("Test");

  // And it goes while he looks at it. What his bots and webhooks lose does not come back, so that asks first.
  const less = page.getByRole("alertdialog", { name: "Make Ben Okafor a member?" });
  await page.getByRole("button", { name: "More about Ben Okafor" }).click();
  await expect(page.getByRole("menuitem")).toHaveText(["Make owner", "Make member", "Deactivate"]);
  await page.getByRole("menuitem", { name: "Make member" }).click();
  await expect(less).toContainText("Bots whose token they made, and webhooks they made, stop until an admin makes new ones.");
  await expect(less.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(less).toHaveCount(0);
  await expect(page.getByRole("button", { name: "More about Ben Okafor" })).toBeFocused();
  await expect(rowOf(page, "Ben Okafor")).toContainText("Admin");
  await pick(page, "Ben Okafor", "Make member");
  await less.getByRole("button", { name: "Make member" }).click();
  await expect(nothingHere(his)).toBeVisible();
  await expect(link).toHaveCount(0);
  await expect(nothingHere(hers)).toBeVisible();

  await expect(sanne.api("user.set_role", { user: "sanne", role: "member" })).rejects.toThrow("Make someone else an owner first.");
  await pick(page, "Cara Diaz", "Make owner");
  const equal = page.getByRole("alertdialog", { name: "Make Cara Diaz an owner?" });
  await expect(equal).toContainText("An owner can do everything you can, also change your role or deactivate you.");
  await equal.getByRole("button", { name: "Make owner" }).click();
  await expect(rowOf(page, "Cara Diaz")).toContainText("Owner");
  await cara.api("user.set_role", { user: "sanne", role: "member" });
  await expect(page.getByRole("button", { name: /^More about/ })).toHaveCount(0);
});

test("E5-03 a deactivated user @webkit", async ({ server, page: stranger, expectErrors }) => {
  const sanne = await server.setup();
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  // He comes in here with a link that others can use too.
  const invite = await sanne.api("invite.create", {}), ben = await server.join("ben", "Ben Okafor", "/other");
  await ben.api("invite.join", { url: invite.url });
  const page = await sanne.open("/c/general"), here = await ben.open("/c/general"), there = await ben.open(`${server.url}/other/c/general`);
  await send(here, "I was here");
  await expect(message(page, "I was here")).toBeVisible();
  await expect(page.getByRole("button", { name: "2 people" })).toBeVisible();
  await expect(box(there)).toBeVisible();

  await page.keyboard.press("ControlOrMeta+k");
  await page.keyboard.type("People");
  await page.getByRole("option", { name: "People", exact: true }).click();
  sanne.expectErrors(/400/); // what it would do is asked for first
  await pick(page, "Ben Okafor", "Deactivate");
  const ask = page.getByRole("alertdialog", { name: "Deactivate Ben Okafor?" });
  await expect(ask).toContainText("They can’t open Test until you reactivate them.");
  await expect(ask).toContainText("If they are a server admin, they can still get in with a sign-in link. A server admin can take that away first, in Server settings, People.");
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("button", { name: "More about Ben Okafor" })).toBeFocused();
  await pick(page, "Ben Okafor", "Deactivate");
  ben.expectErrors(/ 404\b.*\/api\/v1\/client\.boot\)$/);
  await ask.getByRole("button", { name: "Deactivate" }).click();
  await expect(rowOf(page, "Ben Okafor", "Deactivated")).toBeVisible();
  await expect(rowOf(page, "Ben Okafor")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Reactivate Ben Okafor" })).toBeFocused();
  await expect(page.getByText("Whoever comes back is a member.")).toBeVisible();

  // Only his page of this workspace is over, and its button leads to the one that is left.
  await expect(here.getByRole("heading", { name: "There’s no workspace here for you" })).toBeVisible();
  await expect(here.getByRole("navigation")).toHaveCount(0);
  await send(there, "Still here");
  await expect(message(there, "Still here")).toBeVisible();
  await here.getByRole("button", { name: "Go to your workspaces" }).click();
  await expect(here).toHaveURL(/\/other(\/|$)/);
  await expect(message(here, "Still here")).toBeVisible();

  // The link that he has lets nobody in any more.
  expectErrors(/401/, /410/); // nobody is signed in there, and the link is over
  await stranger.goto(invite.url);
  await expect(stranger.getByRole("heading", { name: "This invite was cancelled" })).toBeVisible();

  // What he wrote stays, and who he was. Nobody mentions him.
  await page.goto("/c/general");
  await expect(page.getByRole("button", { name: "1 person" })).toBeVisible();
  await message(page, "I was here").getByRole("button", { name: "Ben Okafor" }).first().click();
  await expect(page.getByRole("complementary")).toContainText("Deactivated");
  await box(page).pressSequentially("@");
  await expect(page.getByRole("option", { name: /channel/ })).toBeVisible();
  await expect(page.getByRole("option", { name: /Ben/ })).toHaveCount(0);

  await page.goto("/settings/people");
  await page.getByRole("button", { name: "Reactivate Ben Okafor" }).click();
  await expect(rowOf(page, "Ben Okafor")).toBeVisible();
  await expect(page.getByRole("button", { name: "More about Ben Okafor" })).toBeFocused();
  await here.goto("/c/general");
  await expect(message(here, "I was here")).toBeVisible();
  await expect(here.getByRole("button", { name: "2 people" })).toBeVisible();
});

test("E7-19 a workspace is deleted, and comes back", async ({ server, browser }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  await ben.api("invite.join", { url: (await sanne.in("/other")("invite.create", {})).url });
  const context = await browser.newContext(), page = await context.newPage(), his = await ben.open(`${server.url}/other/c/general`);
  await passkeys(page, sanne);
  await page.goto(`${server.url}/login`);
  await page.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(page.getByRole("list", { name: "Your workspaces" }).getByRole("link")).toHaveCount(2);
  await send(his, "I was here");
  await expect(message(his, "I was here")).toBeVisible();

  // The last passkey is too long ago, says the server. It says so once.
  await page.goto(`${server.url}/server/workspaces`);
  await page.route("**/api/v1/workspace.delete", (route) => route.fulfill({
    status: 403, json: { error: { code: "needs_person", message: "Use your passkey again to do this.", field: null, prove: "passkey", retry_after: null } },
  }), { times: 1 });
  const ask = page.getByRole("alertdialog", { name: "Delete Other?" }), more = page.getByRole("button", { name: "More about Other" });
  await pick(page, "Other", "Delete");
  await expect(ask).toContainText("Its 2 people can’t open it any more, and they see that you deleted it.");
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(more).toBeFocused();
  await pick(page, "Other", "Delete");
  await ask.getByRole("button", { name: "Delete" }).click();
  await page.getByRole("alertdialog", { name: "Use your passkey again" }).getByRole("button", { name: "Use passkey" }).click();
  await expect(rowOf(page, "Other", "Deleted")).toContainText(/\/other · Deleted by @sanne · Gone on \d/);
  await expect(rowOf(page, "Other", "Workspaces")).toHaveCount(0);

  // His page is over at once. At `/` he reads what happened, and until when it can come back.
  ben.expectErrors(/404/);
  await expect(his.getByRole("heading", { name: "There’s no workspace here for you" })).toBeVisible();
  await his.getByRole("button", { name: "Go to your workspaces" }).click();
  await expect(his).toHaveURL(`${server.url}/`);
  const list = his.getByRole("list", { name: "Your workspaces" });
  await expect(list).toContainText(/Other was deleted by @sanne\. A server admin can restore it until \d/);
  await expect(list.getByRole("link")).toHaveCount(1); // only the one that is open
  // The same for whoever had another one open last, and follows an old link. `/` by itself leads on.
  await list.getByRole("link").click();
  await expect(his).toHaveURL(/\/test\/c\//);
  await his.goto(`${server.url}/other/c/general`);
  await expect(his.getByText("The address may be wrong, you were taken out of it, or it was deleted.")).toBeVisible();
  await his.getByRole("button", { name: "Go to your workspaces" }).click();
  await expect(list).toContainText("Other was deleted by @sanne.");
  await his.goto("about:blank"); // else it is a reload of the list
  await his.goto(`${server.url}/`);
  await expect(his).toHaveURL(/\/test\/c\//);

  await page.getByRole("button", { name: "Restore Other" }).click();
  await expect(page.getByText("Other is back.")).toBeVisible();
  await expect(rowOf(page, "Other", "Workspaces")).toBeVisible();
  await expect(page.getByRole("list", { name: "Deleted" })).toHaveCount(0);
  await expect(more).toBeFocused();
  await his.goto(`${server.url}/other/c/general`);
  await expect(message(his, "I was here")).toBeVisible();
  await send(his, "And here I am");
  await expect(message(his, "And here I am")).toBeVisible();
  await context.close();
});

test("the last workspace can go", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  await expect(page).toHaveURL(/\/test\//);
  await page.goto(`${server.url}/server/workspaces`);
  await pick(page, "Test", "Delete");
  await expect(page.getByRole("alertdialog")).toContainText("Nobody can open it any more.");
  await page.getByRole("alertdialog").getByRole("button", { name: "Delete" }).click();
  await expect(rowOf(page, "Test", "Deleted")).toBeVisible();
  await page.goto(`${server.url}/`);
  await expect(page.getByRole("heading", { name: "You’re in no workspace" })).toBeVisible();
  await expect(page.getByRole("main")).toContainText("Test was deleted by @sanne.");

  // From there she can bring it back.
  await page.getByRole("button", { name: "Server settings" }).click();
  await page.getByRole("button", { name: "Restore Test" }).click();
  await expect(rowOf(page, "Test", "Workspaces")).toBeVisible();
  await page.getByRole("button", { name: "Back to Test" }).click();
  await expect(page).toHaveURL(/\/test\/c\//);

  // Or make another one.
  await page.goto(`${server.url}/server/workspaces`);
  await pick(page, "Test", "Delete");
  await page.getByRole("alertdialog").getByRole("button", { name: "Delete" }).click();
  await expect(rowOf(page, "Test", "Deleted")).toBeVisible();
  await page.goto(`${server.url}/`);
  await page.getByRole("button", { name: "New workspace" }).click();
  await page.getByRole("textbox", { name: "Name" }).fill("Fresh");
  await page.getByRole("button", { name: "Create workspace" }).click();
  await expect(page).toHaveURL(`${server.url}/fresh/c/1`);
});

test("the people on a phone", async ({ server }) => {
  const sanne = await server.setup();
  await server.join("ben", "Ben Okafor");
  const page = await sanne.open("/settings", { size: "phone" });
  await page.getByRole("main").getByRole("link", { name: /^People/ }).tap();
  const field = page.getByRole("textbox", { name: "Find someone" });
  await field.fill("zzz");
  await expect(page.getByText("Nobody matches “zzz”")).toBeVisible();
  await field.fill("@be");
  await expect(rowOf(page, "Ben Okafor")).toBeVisible();
  await expect(rowOf(page, "Sanne de Vries")).toHaveCount(0);
  await page.getByRole("button", { name: "More about Ben Okafor" }).tap();
  await page.getByRole("menuitem", { name: "Message" }).tap();
  await send(page, "Hello");
  await expect(message(page, "Hello")).toBeVisible();
});

test("E5-05 sessions @webkit", async ({ server }) => {
  await server.setup();
  const ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/settings/account"), phone = await ben.open("/", { size: "phone" });
  await expect(phone.getByRole("navigation")).toBeVisible();
  await page.reload();
  const rows = page.getByRole("list", { name: "Where you are signed in" }).getByRole("listitem");
  await expect(rows).toHaveCount(3); // the third is the one that he joined with, in no browser
  await expect(rows.filter({ hasText: "This device" })).toHaveCount(1);
  await expect(rows.filter({ hasText: "Active now" })).toHaveCount(3);

  // The newest is the first one.
  ben.expectErrors(SIGNED_OUT_ON_RESET);
  await rows.first().getByRole("button", { name: /^Sign out .* on .*, Active now$/ }).click();
  await expect(phone.getByRole("heading", { name: "Sign in to moot" })).toBeVisible();
  await expect(phone.getByText("You were signed out. Sign in to go on.")).toBeVisible();
  await expect(rows).toHaveCount(2);
  await expect(page.getByRole("main")).toBeFocused();
  await ben.api("message.send", { channel: 1, text: "Still in" });
});

test("a double click signs one device out, and not the next one too", async ({ server }) => {
  await server.setup();
  const ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/settings/account"), phone = await ben.open("/", { size: "phone" });
  await expect(phone.getByRole("navigation")).toBeVisible();
  await page.reload();
  const rows = page.getByRole("list", { name: "Where you are signed in" }).getByRole("listitem");
  await expect(rows).toHaveCount(3);
  const asked: string[] = [];
  page.on("request", (request) => { if (/auth\.(revoke_session|logout)$/.test(request.url())) asked.push(request.url()); });
  ben.expectErrors(SIGNED_OUT_ON_RESET);
  // The next row stands where the first one was, for the second press.
  const { x, y, width, height } = (await rows.first().getByRole("button").boundingBox())!, at = [x + width / 2, y + height / 2] as const;
  await page.mouse.click(...at);
  await expect(rows).toHaveCount(2);
  await page.mouse.click(...at);
  await expect(phone.getByRole("heading", { name: "Sign in to moot" })).toBeVisible();
  await expect(rows).toHaveCount(2);
  expect(asked).toHaveLength(1);
  // A moment later a press counts again.
  await rows.first().filter({ hasText: "This device" }).getByRole("button").click({ delay: 500 });
  await expect(page.getByRole("heading", { name: "Sign in to moot" })).toBeVisible();
});

test("on a phone, People below the workspaces comes after them, and does not move", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("about:blank", { size: "phone" }), main = page.getByRole("main");
  let go = () => {};
  const held = new Promise<void>((then) => { go = then; });
  await page.route("**/api/v1/workspace.list", async (route) => { await held; await route.continue(); });
  const asked = page.waitForRequest("**/api/v1/workspace.list");
  await page.goto("/server/workspaces");
  await asked;
  await expect(main.getByRole("status", { name: "Loading" })).toBeVisible();
  await page.evaluate(async () => { for (let frame = 0; frame < 2; frame++) await new Promise(requestAnimationFrame); });
  const people = main.getByRole("link", { name: "People" });
  await expect(people).toHaveCount(0);
  go();
  await expect(people).toBeVisible();
});
