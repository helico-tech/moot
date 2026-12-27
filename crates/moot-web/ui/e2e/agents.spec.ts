import { createHmac } from "node:crypto";
import { createServer, type IncomingHttpHeaders } from "node:http";
import type { AddressInfo } from "node:net";
import type { Page } from "@playwright/test";
import type { Output } from "../src/api/client";
import { message, send } from "./chat";
import { expect, test } from "./fixtures";
import { MIA, Person, PRIYA } from "./person";

// Programs that take part (testing.md, E4). Every rule of a webhook: crates/moot-server/tests/it/hooks.rs.

const button = (page: Page, name: string | RegExp) => page.getByRole("button", { name, exact: true });
const rows = (page: Page, group: "Incoming" | "Outgoing") => page.getByRole("list", { name: group }).getByRole("listitem");
const dialog = (page: Page, kind: "incoming" | "outgoing") => page.getByRole("dialog", { name: `New ${kind} webhook` });
async function newWebhook(page: Page, kind: "Incoming" | "Outgoing") {
  await button(page, "New webhook").click();
  await page.getByRole("menuitem", { name: `${kind} webhook` }).click();
}
const shown = (page: Page, name: string) => page.getByRole("dialog").getByRole("group", { name }).locator("code");
const post = (url: string, text: string) => fetch(url, { method: "POST", body: JSON.stringify({ text }) });

test("another tool posts through an incoming webhook, until it is deleted", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/settings"), chat = await mia.open("/");
  await page.getByRole("link", { name: "Webhooks" }).click();
  await expect(page).toHaveTitle("Webhooks · Test");
  await expect(page.getByRole("heading", { name: "No webhooks yet" })).toBeVisible();

  await newWebhook(page, "Incoming");
  await expect(page.getByRole("textbox", { name: "Name" })).toBeFocused();
  await button(page, "Create").click();
  await expect(page.getByRole("textbox", { name: "Name" })).toHaveAccessibleDescription("Enter a name.");
  await expect(page.getByRole("combobox", { name: "Channel" })).toHaveAccessibleDescription("Pick a channel.");
  await page.getByRole("textbox", { name: "Name" }).fill("Build bot");
  await page.getByRole("combobox", { name: "Channel" }).fill("gen");
  await page.keyboard.press("Enter"); // picks it
  await page.keyboard.press("Enter"); // and sends the form
  await expect(shown(page, "Address")).toHaveText(new RegExp(`^${server.url}/test/hooks/[\\w-]{43}$`));
  await expect(button(page, "Copy").first()).toBeFocused();
  await expect(dialog(page, "incoming")).toContainText("Copy it now. You won’t see it again.");
  const url = (await shown(page, "Address").textContent())!;
  await expect(shown(page, "Command")).toHaveText(`curl -d '{"text": "Hello"}' ${url}`);
  await page.mouse.click(5, 5); // it does not close, because nobody has copied it yet
  await expect(shown(page, "Address")).toHaveText(url);
  await button(page, "Done").click();
  await expect(button(page, "New webhook")).toBeFocused();
  await expect(rows(page, "Incoming")).toHaveText([/Build bot#general/]);

  const answer = await post(url, "built");
  expect([answer.status, await answer.text()]).toEqual([200, "ok"]);
  await expect(message(chat, "built")).toBeVisible();
  await expect(message(chat, "built")).toContainText("Build bot");
  await page.reload();
  await expect(rows(page, "Incoming")).toHaveCount(1);
  expect(await page.content(), "it was shown only once").not.toContain(url);

  // The next one starts anew.
  await newWebhook(page, "Incoming");
  await expect(page.getByRole("textbox", { name: "Name" })).toHaveValue("");
  await button(page, "Cancel").click();
  await expect(button(page, "New webhook")).toBeFocused();

  const asks = page.getByRole("alertdialog", { name: "Delete “Build bot”?" }), remove = button(page, "Delete Build bot, #general");
  await remove.click();
  await expect(asks).toHaveAccessibleDescription("Its address stops working at once.");
  await button(page, "Cancel").click();
  await expect(remove).toBeFocused();
  await remove.click();
  await asks.getByRole("button", { name: "Delete" }).click();
  await expect(page.getByRole("heading", { name: "No webhooks yet" })).toBeVisible();
  await expect(button(page, "New webhook")).toBeFocused();
  expect((await post(url, "built again")).status).toBe(404);
  await expect(message(chat, "built")).toBeVisible(); // what it wrote stays
});

test("an outgoing webhook tells another program, and one that is down slows nobody", async ({ server }) => {
  const got: { headers: IncomingHttpHeaders; body: string }[] = [], texts = () => got.map(({ body }) => (JSON.parse(body) as { data: { message?: { text: string } } }).data.message?.text);
  let down = false, refused = 0;
  const receiver = createServer((request, response) => {
    let body = "";
    request.on("data", (part: Buffer) => { body += part.toString(); });
    request.on("end", () => {
      if (down) refused++;
      else got.push({ headers: request.headers, body });
      response.writeHead(down ? 503 : 204).end();
    });
  });
  await new Promise<void>((ready) => receiver.listen(0, "127.0.0.1", ready));
  try {
    const url = `http://127.0.0.1:${(receiver.address() as AddressInfo).port}/moot`;
    const mia = await server.setup(), page = await mia.open("/settings/webhooks"), chat = await mia.open("/");
    mia.expectErrors(/400/);
    await newWebhook(page, "Outgoing");
    const field = page.getByRole("textbox", { name: "Address" });
    await expect(field).toHaveAccessibleDescription("It gets everything that happens in public channels.");
    await page.keyboard.press("Enter");
    await expect(field).toHaveAccessibleDescription("Enter an address.");
    await field.fill("status.example");
    await page.keyboard.press("Enter");
    await expect(field).toHaveAccessibleDescription("Enter an address that starts with https:// or http://.");
    await field.fill(url);
    await page.keyboard.press("Enter");
    await expect(shown(page, "Signing secret")).toHaveText(/^[\w-]{43}$/);
    const secret = (await shown(page, "Signing secret").textContent())!;
    await button(page, "Done").click();
    await expect(rows(page, "Outgoing")).toHaveText([`${url}Made by youDelete`]);

    await send(chat, "The build is done.");
    await expect.poll(texts).toContain("The build is done.");
    const { headers, body } = got.at(-1)!, [, t, v1] = /^t=(\d+),v1=([0-9a-f]{64})$/.exec(String(headers["x-moot-signature"]))!;
    expect(headers["x-moot-event"]).toBe("message.created");
    expect(createHmac("sha256", secret).update(`${t}.${body}`).digest("hex")).toBe(v1);

    down = true;
    await send(chat, "Is anybody there?");
    await expect.poll(() => refused).toBeGreaterThan(0);
    const before = Date.now();
    await send(chat, "Chat goes on.");
    await expect(message(chat, "Chat goes on.")).toBeVisible();
    await mia.api("message.send", { channel: "general", text: "And on." });
    await expect(message(chat, "And on.")).toBeVisible();
    expect(Date.now() - before, "nobody waits for the receiver").toBeLessThan(3000); // it is tried again after 5 seconds
    down = false;
    await expect.poll(texts, { timeout: 15_000 }).toEqual(["The build is done.", "Is anybody there?", "Chat goes on.", "And on."]);
  } finally {
    receiver.closeAllConnections();
    receiver.close();
  }
});

test.describe("the webhooks of the demo", () => {
  test.use({ serve: { kind: "team" } });
  const URL = "https://status.harbour-bikes.example/moot";

  test("on a phone Delete is behind ⋯, and only an admin gets there", async ({ browser, server }) => {
    const mia = new Person(browser, server, MIA), priya = new Person(browser, server, PRIYA);
    const page = await mia.open("/settings", { size: "phone" }), hers = await priya.open("/settings/webhooks");
    await expect(hers.getByRole("heading", { name: "This page doesn’t exist" })).toBeVisible();
    await page.getByRole("link", { name: "Webhooks" }).tap();
    await expect(rows(page, "Incoming")).toHaveText([/Workshop bot#deploys/]);
    mia.expectErrors(/500/);
    await page.route("**/api/v1/webhook.delete", (route) => route.fulfill({ status: 500 }), { times: 1 });
    await rows(page, "Outgoing").getByRole("button", { name: `More about ${URL}, Made by Tom Becker` }).tap();
    await page.getByRole("menuitem", { name: "Delete" }).tap();
    const asks = page.getByRole("alertdialog", { name: "Delete “status.harbour-bikes.example”?" });
    await expect(asks).toHaveAccessibleDescription(`Events are no longer sent to ${URL}.`);
    await asks.getByRole("button", { name: "Delete" }).tap();
    await expect(page.getByRole("alert")).toHaveText("That didn’t work. Try again.");
    await asks.getByRole("button", { name: "Delete" }).tap();
    await expect(page.getByRole("list", { name: "Outgoing" })).toHaveCount(0);
    await expect(rows(page, "Incoming")).toHaveCount(1);
    for (const person of [mia, priya]) {
      expect(person.watch.take()).toEqual([]);
      await person.close();
    }
  });

  test("webhooks that do not come, one whose maker is no admin, and a private channel", async ({ browser, server }) => {
    const mia = new Person(browser, server, MIA), page = await mia.open("about:blank");
    mia.expectErrors(/500/);
    await page.route("**/api/v1/webhook.list", (route) => route.fulfill({ status: 500 }));
    await page.goto("/settings/webhooks");
    await expect(page.getByRole("heading", { name: "Can’t load the webhooks" })).toBeVisible();
    await page.unroute("**/api/v1/webhook.list");
    await page.route("**/api/v1/webhook.list", async (route) => {
      const response = await route.fetch(), list = (await response.json()) as Output<"webhook.list">;
      const priya = (await mia.api("user.list", {})).items.find(({ handle }) => handle === "priya")!;
      await route.fulfill({ response, json: { ...list, items: list.items.map((one) => (one.kind === "incoming" ? { ...one, channel_id: 99_999 } : { ...one, created_by: priya.id })) } });
    });
    await button(page, "Try again").click();
    await expect(rows(page, "Outgoing")).toContainText("Stopped, because Priya Nair is no longer an admin. Make a new one.");
    await expect(rows(page, "Incoming")).toContainText("In a private channel");
    await expect(page.getByRole("main")).toBeFocused();
    await mia.close();
  });
});
