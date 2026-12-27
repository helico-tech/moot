import type { Page } from "@playwright/test";
import { message, send } from "./chat";
import { expect, test, type TestServer } from "./fixtures";

// Programs that take part (testing.md, E4). What the commands print, over a restart too: crates/moot/tests/cli.rs.

/** Makes a token in the settings, as a person does, and signs the command line in with it. */
async function signIn(page: Page, server: TestServer) {
  await page.goto("/settings/tokens");
  await page.getByRole("button", { name: "New token", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "New access token" });
  await page.getByRole("textbox", { name: "Name" }).fill("laptop");
  await dialog.getByRole("button", { name: "Create" }).click();
  const token = (await dialog.getByRole("group", { name: "Access token" }).locator("code").textContent())!;
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(dialog).toHaveCount(0);
  const login = await server.cli(["login"], `${token}\n`);
  expect(login.code, login.stderr).toBe(0);
  return token;
}

test("the command line and the browser talk to each other", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const hers = await mia.open("/"), his = await ben.open("/");
  const token = await signIn(his, server);
  await his.reload();
  await expect(his.getByRole("list", { name: "Access tokens" }).getByRole("listitem")).toHaveText([/^laptopLast used today/]);
  expect(await his.content(), "the token shows once").not.toContain(token);

  const watch = server.follow(["watch", "--mentions"]);
  await expect.poll(() => watch.err).toEqual(["Watching Test as @ben. Ctrl+C stops it."]);
  const sent = await server.cli(["send", "general", "The build is done."]);
  expect(sent.code, sent.stderr).toBe(0);
  await expect(message(hers, "The build is done.")).toBeVisible();

  await send(hers, "Nice work.");
  await send(hers, "@ben is it out yet?");
  await expect.poll(() => watch.out).toHaveLength(1);
  expect(JSON.parse(watch.out[0]!)).toMatchObject({ type: "message.created", data: { message: { text: "@ben is it out yet?" } } });
});

test("a token that is revoked ends what watches with it", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/");
  await signIn(page, server);
  const watch = server.follow(["watch"]);
  await expect.poll(() => watch.err).toHaveLength(1);
  await page.getByRole("button", { name: /^Revoke laptop/ }).click();
  await page.getByRole("alertdialog", { name: "Revoke “laptop”?" }).getByRole("button", { name: "Revoke" }).click();
  expect(await watch.ended).toBe(3);
  expect(watch.err[1]).toBe(`Your token does not work any more. Sign in again: moot login ${server.url}/test`);
});
