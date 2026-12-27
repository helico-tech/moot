import { expect, test } from "./fixtures";

// Who may do what, and who is in: docs/design/testing.md, section 4.3, E5.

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
  await rows.first().getByRole("button", { name: /^Sign out .* on .*, Active now$/ }).click();
  await expect(phone.getByRole("heading", { name: "Sign in to moot" })).toBeVisible();
  await expect(phone.getByText("You were signed out. Sign in to go on.")).toBeVisible();
  await expect(rows).toHaveCount(2);
  await expect(page.getByRole("main")).toBeFocused();
  await ben.api("message.send", { channel: 1, text: "Still in" });
});

test("what stands below rows that are still on their way comes after them, and does not move", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("about:blank", { size: "phone" }), main = page.getByRole("main");
  for (const { op, there, path, below } of [
    { op: "passkey.list", there: "auth.sessions", path: "/settings/account", below: main.getByRole("heading", { name: "Where you are signed in" }) },
    { op: "workspace.list", there: "account.show", path: "/server/workspaces", below: main.getByRole("link", { name: "People" }) },
  ]) {
    let go = () => {};
    const held = new Promise<void>((then) => { go = then; });
    await page.route(`**/api/v1/${op}`, async (route) => { await held; await route.continue(); });
    const asked = page.waitForRequest(`**/api/v1/${op}`), rest = page.waitForResponse(`**/api/v1/${there}`).then((answer) => answer.finished());
    await page.goto(path);
    await Promise.all([asked, rest]);
    await page.evaluate(async () => { for (let frame = 0; frame < 2; frame++) await new Promise(requestAnimationFrame); });
    await expect(below, path).toHaveCount(0);
    go();
    await expect(below, path).toBeVisible();
  }
});
