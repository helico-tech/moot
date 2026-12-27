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

test("a double click signs one device out, and not the next one too", async ({ server }) => {
  await server.setup();
  const ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/settings/account"), phone = await ben.open("/", { size: "phone" });
  await expect(phone.getByRole("navigation")).toBeVisible();
  await page.reload();
  const rows = page.getByRole("list", { name: "Where you are signed in" }).getByRole("listitem");
  await expect(rows).toHaveCount(3);
  const asked: string[] = [];
  page.on("request", (request) => { if (/auth\.(revoke_session|logout)$/.test(request.url())) asked.push(request.url()); });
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
  const mia = await server.setup(), page = await mia.open("about:blank", { size: "phone" }), main = page.getByRole("main");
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
