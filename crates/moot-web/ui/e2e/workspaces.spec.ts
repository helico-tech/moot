import { box } from "./chat";
import { expect, test } from "./fixtures";
import { OWNER } from "./person";

// Several workspaces on one server: docs/design/ui.md, section 3, "Routes". Going from one to another comes with M2.5-04.

test("`/` leads to the workspace that was open last, and each keeps what was typed there @webkit", async ({ server }) => {
  const mia = await server.setup();
  await mia.api("workspace.create", { name: "Yacht Club", address: "yacht-club" });
  const page = await mia.open(`${server.url}/`), name = (name: string) => page.getByRole("button", { name, exact: true });
  await expect(name("Test")).toBeVisible(); // the first by name: this browser has had none yet
  await expect(page).toHaveURL(`${server.url}/test/c/1`);
  await box(page).fill("only for Test");

  await page.goto(`${server.url}/yacht-club/c/general`);
  await expect(name("Yacht Club")).toBeVisible();
  await expect(box(page)).toHaveValue("");
  await box(page).fill("only for the club");
  await page.goto(`${server.url}/`);
  await expect(page).toHaveURL(`${server.url}/yacht-club/c/1`);
  await expect(box(page)).toHaveValue("only for the club");
  await page.goto("/");
  await expect(box(page)).toHaveValue("only for Test");
});

test("a workspace that is not there for you says so, and leads to one that is", async ({ page, server, expectErrors }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await mia.api("workspace.create", { name: "Yacht Club", address: "yacht-club" });
  const his = await ben.open(), said: string[] = [];
  ben.expectErrors(/404/);
  for (const at of ["yacht-club", "nobody-has-this", "c/7"]) { // one he is not in, one that is not there, and an address from before there were workspaces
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
  await page.goto(`${server.url}/yacht-club/channels`);
  await expect(page).toHaveURL("/login");
  await page.getByRole("textbox", { name: "Handle" }).fill("mia");
  await page.getByRole("textbox", { name: "Password" }).fill(OWNER.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page).toHaveURL(`${server.url}/yacht-club/channels`);
  await expect(page.getByRole("button", { name: "Yacht Club" })).toBeVisible();
});
