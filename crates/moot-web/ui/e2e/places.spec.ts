import type { Page } from "@playwright/test";
import { send, message } from "./chat";
import { expect, test } from "./fixtures";
import { SANNE, Person } from "./person";
import { missing, together, unknown } from "./places";
import { reason } from "./worker-report";

// What only the command line could do before 0.7.0, and each thing that no other test does from its place in the app: testing.md, section 4.1, "Everything is in the web app".

const button = (page: Page, name: string | RegExp) => page.getByRole("button", { name, exact: true });
const bell = (page: Page) => page.getByRole("main").getByRole("button", { name: "Notifications" });
const level = (page: Page, name: string) => page.getByRole("menuitemradio", { name, exact: true });
/** What the next call of this operation has in it. */
const sent = async (page: Page, op: string, act: () => Promise<unknown>) => {
  const [request] = await Promise.all([page.waitForRequest(`**/api/v1/${op}`), act()]);
  return request.postDataJSON() as Record<string, unknown>;
};

test("E7-20 the bell goes back to what the settings say", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/general"), second = await sanne.open("/c/general");
  await bell(page).click();
  await expect(level(page, "As in my settings Mentions")).toBeChecked();
  await level(page, "Nothing").click();
  await bell(second).click();
  await expect(level(second, "Nothing")).toBeChecked();
  await second.keyboard.press("Escape");
  await bell(page).click();
  expect(await sent(page, "channel.set_notify", () => level(page, "As in my settings Mentions").click())).toEqual({ channel: 1, notify: "default" });
  await bell(page).click();
  await expect(level(page, "As in my settings Mentions")).toBeChecked();
  await page.reload();
  await bell(page).click();
  await expect(level(page, "As in my settings Mentions")).toBeChecked();
  await expect.poll(async () => (await sanne.api("client.boot", {})).channels[0]!.me!.notify).toBe("default");
  await sanne.api("user.update", { notify: "none" }); // it says what those settings are, also when they change
  await expect(level(page, "As in my settings Nothing")).toBeChecked();
});

test.describe("in the demo team", () => {
  test.use({ serve: { kind: "team", env: { MOOT_TEST_NOW: "1773325800000" } } });

  test("E7-20 a search between two days", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), page = await sanne.open("/c/general"), day = (name: string) => page.getByRole("group", { name: "Between two days" }).getByLabel(name, { exact: true });
    await page.clock.setFixedTime(1_773_325_800_000); // 12 March 2026
    await page.goto("/search?q=export");
    const results = page.getByRole("list", { name: "Results" }).getByRole("link");
    await expect(results.first()).toBeVisible();
    const all = await results.count();
    await button(page, "When: any time").click();
    await page.getByRole("menuitemradio", { name: "Between two days" }).click();
    await expect(page).toHaveURL(/\/search\?q=export&since=2026-03-06&until=2026-03-12$/);
    await expect(button(page, "When: between two days")).toBeVisible();
    await expect(day("From")).toHaveValue("2026-03-06");
    await expect(day("To")).toHaveValue("2026-03-12");

    const from = Date.UTC(2026, 1, 1), to = Date.UTC(2026, 2, 2);
    await day("From").fill("2026-02-01");
    await expect(page).toHaveURL(/since=2026-02-01/);
    expect(await sent(page, "message.search", () => day("To").fill("2026-03-01"))).toMatchObject({ query: "export", from, to }); // both days count
    await expect(page).toHaveURL(/until=2026-03-01$/);
    const found = await sanne.api("message.search", { query: "export", from, to });
    await expect(results).toHaveCount(found.items.length);
    await button(page, "When: between two days").click(); // what holds already, once more: the days stay
    await page.getByRole("menuitemradio", { name: "Between two days" }).click();
    await expect(page.getByRole("menu")).toHaveCount(0);
    await expect(day("From")).toHaveValue("2026-02-01");
    await expect(page).toHaveURL(/since=2026-02-01&until=2026-03-01$/);
    expect(found.items.length).toBeLessThan(all);
    expect(found.items.length).toBeGreaterThan(0);

    // The address holds it, the wrong way round is the right way round, and an empty side is open.
    await page.reload();
    await expect(day("To")).toHaveValue("2026-03-01");
    await expect(results).toHaveCount(found.items.length);
    await page.goto("/search?q=export&since=2026-03-01&until=2026-02-01");
    await expect(results).toHaveCount(found.items.length);
    expect(await sent(page, "message.search", () => day("To").fill(""))).toMatchObject({ from: Date.UTC(2026, 2, 1), to: null });
    await day("From").fill("");
    await expect(day("From")).toBeVisible(); // both are empty, and it is still between two days
    await expect(results).toHaveCount(all);
    await day("From").fill("2026-03-12");
    await button(page, "When: between two days").click();
    await page.getByRole("menuitemradio", { name: "Any time" }).click();
    await expect(day("From")).toHaveCount(0);
    await expect(page).toHaveURL(/\/search\?q=export$/);
    await expect(results).toHaveCount(all);
    await sanne.close();
    expect(sanne.watch.take()).toEqual([]);
  });
});

test("E7-20 an outgoing webhook with a name", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/settings/webhooks");
  sanne.expectErrors(/400/);
  await button(page, "New webhook").click();
  await page.getByRole("menuitem", { name: "Outgoing webhook" }).click();
  const url = server.worker ? "https://hooks.example/receive" : "http://127.0.0.1:9/a";
  await page.getByRole("textbox", { name: "Address" }).fill(url);
  const name = page.getByRole("textbox", { name: "Name (optional)" });
  await name.fill("x".repeat(100));
  await button(page, "Create").click();
  await expect(name).toHaveAccessibleDescription(/\w/);
  await name.fill(" Build board ");
  await button(page, "Create").click();
  await expect(page.getByRole("group", { name: "Signing secret" })).toBeVisible();
  await button(page, "Done").click();
  await expect(page.getByRole("list", { name: "Outgoing" }).getByRole("listitem")).toHaveText([new RegExp(`^Build board${new URL(url).hostname.replaceAll(".", "\\.")} · Made by you`)]);
});

test("E7-20 notes to oneself, from the own profile and from New message", async ({ server }) => {
  const sanne = await server.setup();
  await server.join("ben", "Ben Okafor");
  const page = await sanne.open("/c/1/u/1"), profile = page.getByRole("complementary", { name: "Profile" }), rows = page.getByRole("navigation").getByRole("group", { name: "Direct messages" }).getByRole("link");
  await expect(profile.getByRole("button", { name: "Edit profile" })).toBeVisible();
  await profile.getByRole("button", { name: "Message" }).click();
  await expect(page).toHaveURL(/\/c\/\d+$/);
  await send(page, "Order brake pads");
  const notes = page.url();

  // The same ones from New message, where one is the last to pick, and only alone.
  await page.goto("/c/1");
  await button(page, "New message").click();
  const dialog = page.getByRole("dialog", { name: "New message" }), to = dialog.getByRole("combobox", { name: "To" });
  await to.click();
  await expect(page.getByRole("option")).toHaveText([/Ben Okafor/, /Sanne de Vries \(you\)/]);
  await page.getByRole("option", { name: /Ben Okafor/ }).click();
  await expect(page.getByRole("option", { name: /\(you\)/ })).toHaveCount(0);
  await dialog.getByRole("button", { name: /Ben Okafor/ }).click(); // takes him off
  await to.fill("sanne");
  await page.getByRole("option", { name: /Sanne de Vries \(you\)/ }).click();
  await dialog.getByRole("button", { name: "Open" }).click();
  await expect(page).toHaveURL(notes);
  await expect(message(page, "Order brake pads")).toBeVisible();
  await expect(rows).toHaveText([/Sanne de Vries \(you\)$/]);
  await expect(page.getByRole("main").getByRole("heading", { level: 1, name: "Sanne de Vries (you)" })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Message Sanne de Vries (you)" })).toBeVisible();
});

test("E7-20 an invite for 3 days and 2 people", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/settings/invites");
  await button(page, "New invite").click();
  const dialog = page.getByRole("dialog", { name: "Invite people" });
  const days = dialog.getByRole("textbox", { name: "How many days it works" });
  await expect(days).toBeFocused();
  await page.keyboard.type("3"); // in place of the 7, and not behind it
  await expect(days).toHaveValue("3");
  await dialog.getByRole("textbox", { name: "How many people can use it" }).fill("2");
  expect(await sent(page, "invite.create", () => dialog.getByRole("button", { name: "Create link" }).click())).toMatchObject({ days: 3, max_uses: 2 });
  await expect(dialog).toContainText(", 2 people at most.");
  const [invite] = (await sanne.api("invite.list", {})).items;
  expect(invite).toMatchObject({ max_uses: 2 });
  expect(invite!.expires_at - invite!.created_at).toBe(3 * 86_400_000);
});

test("a token of the server that manages for 3 days", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open(`${server.url}/account/tokens`);
  await button(page, "New token").click();
  await page.getByRole("textbox", { name: "Name" }).fill("laptop");
  await page.getByRole("radio", { name: "Manage", exact: true }).click();
  await page.getByRole("textbox", { name: "Manage for how many days" }).fill("3");
  expect(await sent(page, "account.create_token", () => button(page, "Create").click())).toMatchObject({ name: "laptop", may: "manage", manage_days: 3 });
  await expect(page.getByRole("group", { name: "Access token" })).toBeVisible();
  await button(page, "Done").click();
  await expect(page.getByRole("list", { name: "Access tokens" }).getByRole("listitem")).toHaveText([/^laptopManage/]);
});

test("a channel from the list of them", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/channels");
  await page.getByRole("main").getByRole("button", { name: "New channel" }).click();
  await page.getByRole("dialog", { name: "New channel" }).getByRole("textbox", { name: "Name" }).fill("platform");
  await page.keyboard.press("Enter");
  await expect(page).toHaveTitle("#platform · Test");
});

test("what the end of a full run says of a row, a field and a call that do not fit", () => {
  const known = new Map<string, Record<string, object>>([["thing.delete", { thing: {}, question: {} }], ["thing.show", { thing: {} }]]);
  const places = { "thing.delete": { at: "/c/:channel", press: "Delete", without: ["question" as const] }, "thing.show": { at: "/", press: "", by: "GET /files" as const } };
  const calls = [{ what: "thing.delete", on: "/c/7", fields: ["thing"] }, { what: "GET /files", on: "/", fields: [] }];
  expect(missing(calls, places, known)).toEqual([]);
  expect(missing([{ what: "thing.delete", on: "/c/7/people", fields: [] }], places, known)).toEqual([
    "thing.delete was never called on /c/:channel. One presses “Delete” there.",
    "thing.delete was never called with thing.",
    "thing.show was never called on /. It comes with GET /files.",
  ]);
  expect(together([{ name: "native-1-of-2.json", calls }], ["native", "worker"])).toEqual(["native: 1 of 2 shards told what they called.", "worker: 0 of 1 shards told what they called."]);
  expect(together([{ name: "native-1-of-2.json", calls: [] }, { name: "native-2-of-2.json", calls: [] }], ["native"])).toContain("native: workspace.delete was never called on /server/workspaces. One presses “Delete” there.");
  expect(unknown(calls, known)).toEqual([]);
  expect(unknown([{ what: "thing.read", on: "/c/7", fields: [] }, { what: "thing.show", on: "/", fields: ["thing", "colour"] }], known)).toEqual([
    "thing.read was called on /c/7, and moot has no such operation.",
    "thing.show was called on / with colour, which it does not have.",
  ]);
});

test("the report of the Worker says why a test failed, without a key, a link that lets in, or the log", () => {
  const key = "not-a-real-token-".repeat(3), said = reason([
    "\x1b[31mexpect\x1b[39m(received).toBe(expected)", "", "Expected: 0", "Received: 1", `cookie moot=${key}`, `https://moot.test/setup#${key}`, "https://moot.test/a?code=short&b=2", "net::ERR_INTERNET_DISCONNECTED",
    "Call log:", "  - waiting for <input value=hers>",
  ].join("\n"));
  expect(said).toBe(["expect(received).toBe(expected)", "Expected: 0", "Received: 1", "cookie moot=…", "https://moot.test/setup#…", "https://moot.test/a?code=…&b=…", "net::ERR_INTERNET_DISCONNECTED"].map((line) => `    ${line}`).join("\n"));
  expect(reason()).toBe("");
});
