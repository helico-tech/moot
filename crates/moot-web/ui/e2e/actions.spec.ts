import { expect, test } from "./fixtures";

test("Who did what: both lists, by page and by person, and links in your own account", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await sanne.open("/settings/profile"), member = await ben.open("/settings/profile");
  await expect(member.getByRole("link", { name: "Who did what" })).toHaveCount(0);
  for (let i = 0; i < 20; i++) {
    await sanne.api("invite.create", {});
    await sanne.api("account.set_admin", { account: "ben", server_admin: i % 2 === 0 });
  }
  await sanne.api("account.sign_in_link", { account: "ben" });
  if (!server.worker) await server.link("ben");
  await ben.api("account.sign_in_link", {});
  await ben.api("invite.create", {});
  for (const scope of ["workspace", "server"]) {
    if (scope === "server") await page.goto("/server/workspaces");
    await page.getByRole("link", { name: "Who did what" }).click();
    await expect(page.getByText(/kept for one year/)).toBeVisible();
    const rows = page.getByRole("list", { name: "Actions" }).getByRole("listitem");
    await expect(rows).toHaveCount(20);
    await expect(rows.first()).toContainText(scope === "server" ? (server.worker ? "made a sign-in link for" : "command line") : "Ben Okafor");
    await page.getByRole("button", { name: "Show older actions" }).click();
    await expect(rows.last()).toContainText(scope === "server" ? (server.worker ? "set up this server" : "made a setup link") : "created invite 1.");
    const filter = page.getByRole("textbox", { name: "Handle or ID" });
    await filter.fill("ben");
    await filter.press("Enter");
    if (scope === "server") await expect(page.getByText("No actions by this person")).toBeVisible();
    else await expect(rows).toHaveCount(1);
    await filter.fill("");
    await expect(rows).toHaveCount(20);
  }
  await member.goto("/settings/account");
  await expect(member.getByText("Made by Sanne de Vries")).toBeVisible();
  const command = member.getByText("Made on the server’s command line");
  if (server.worker) await expect(command).toHaveCount(0);
  else await expect(command).toBeVisible();
  await expect(member.getByText("Made by Ben Okafor")).toHaveCount(0);
});
