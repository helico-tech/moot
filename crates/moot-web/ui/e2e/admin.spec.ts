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
