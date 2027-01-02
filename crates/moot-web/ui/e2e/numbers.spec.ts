import { readdirSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { Locator, Page, Route } from "@playwright/test";
import { box, message, send } from "./chat";
import { expect, test, type TestServer } from "./fixtures";

/* The number of a request that went wrong: docs/design/ui.md, section 5.14. */

/** Takes a column from the messages of the running server, so that it really fails, or gives it back. */
function column(server: TestServer, from: string, to: string) {
  const all = path.join(server.dir, "workspaces"), [workspace] = readdirSync(all);
  const db = new DatabaseSync(path.join(all, workspace!, "moot.db"));
  db.exec(`ALTER TABLE messages RENAME COLUMN ${from} TO ${to}`);
  db.close();
}

const number = (where: Page | Locator) => where.getByRole("button", { name: /^Number [0-9a-hjkmnp-tv-z]{8}/ });
const mayCopy = (page: Page) => page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
const clipboard = (page: Page) => page.evaluate(() => navigator.clipboard.readText());

test("an operation that fails shows its number, a press copies it, and the log has it", async ({ server, browserName }) => {
  test.skip(!!server.worker, "This fault renames a column in the native workspace file.");
  test.skip(browserName !== "chromium", "only Chromium lets a test read the clipboard");
  const sanne = await server.setup();
  sanne.expectErrors(/500/);
  await sanne.api("message.send", { channel: 1, text: "before" });
  const page = await sanne.open("/kit/lists");
  await mayCopy(page);
  column(server, "text", "words");

  // A page. The server did answer, so it says nothing of the connection.
  await page.goto("/c/1");
  const cannot = page.locator("[data-slot=empty-state]");
  await expect(cannot).toContainText("Can’t load these messages");
  await expect(cannot).toContainText("That didn’t work. Try again.");
  await expect(cannot).not.toContainText("connection");
  await number(page).click();
  await expect(number(page)).toHaveText(/ · Copied$/);
  const copied = await clipboard(page);
  await expect(cannot).toContainText(`Number ${copied}`);
  await expect.poll(() => server.log().split("\n").filter((line) => line.includes(copied))).toHaveLength(1);
  expect(server.log().split("\n").find((line) => line.includes(copied))).toMatch(/ http\.failed .*message\.list/);
  await expect(number(page)).toHaveText(`Number ${copied}`); // after 2 seconds it is as it was

  // A message, and it goes with the message when that is sent after all.
  await send(page, "hello");
  const row = message(page, "hello");
  await expect(row).toContainText("Not sent.");
  await expect(number(row)).toBeVisible();
  column(server, "words", "text");
  await row.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByText("Not sent.")).toHaveCount(0);
  await expect(number(page)).toHaveCount(0);

  // The number just copied finds that failure in Server settings, not only in the log.
  await page.goto("/server/health");
  const filter = page.getByRole("textbox", { name: "Request number" }), problems = page.getByRole("list", { name: "Problems" });
  await filter.fill("invalid");
  await filter.press("Enter");
  await expect(filter).toHaveAttribute("aria-invalid", "true");
  await filter.fill("00000000");
  await filter.press("Enter");
  await expect(page.getByText("No problem with this number.")).toBeVisible();
  await filter.fill(copied);
  await filter.press("Enter");
  await expect(problems).toContainText("http.failed");
  await expect(problems).toContainText("message.list");
  await expect(problems).toContainText(copied);
});

test("a toast shows the number and stays longer for it @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/dialogs"), toast = page.locator("[data-slot=toast]");
  await page.clock.install({ time: 0 });
  await page.goto("/kit/dialogs");
  await page.clock.pauseAt(60_000);
  await page.getByRole("button", { name: "Say a number" }).click();
  await expect(toast).toContainText("That didn’t work. Try again.");
  await expect(number(page)).toHaveText("Number 7k2m9xqd");
  await page.mouse.move(700, 700); // the mouse on a toast holds it
  await page.clock.runFor(19_900);
  await expect(toast).toHaveCount(1);
  await page.clock.runFor(400);
  await expect(toast).toHaveCount(0);
});

test("a refusal, a full disk and no answer show no number @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/"), toast = page.locator("[data-slot=toast]");
  sanne.expectErrors(/40\d|50\d|Failed to load resource|access control|channel\.create/);
  const says = (status: number, code: string, message: string) => (route: Route) => route.fulfill({ status, json: { error: { code, message, field: null, retry_after: null, request: "7k2m9xqd" } } });
  const full = "The server’s disk is full. Ask the person who runs it to make room.", CREATE = "**/api/v1/channel.create", dialog = page.getByRole("dialog");
  await box(page).press("ControlOrMeta+k");
  await page.getByRole("combobox").fill("new channel");
  await page.getByRole("option", { name: "New channel", exact: true }).click();
  await dialog.getByRole("textbox", { name: "Name" }).fill("plans");
  const make = dialog.getByRole("button", { name: "Create channel" });
  const tries: [(route: Route) => Promise<void>, string, number][] = [
    [says(403, "forbidden", "Only an admin can do that."), "Only an admin can do that.", 0],
    [says(507, "unavailable", full), full, 0],
    [(route) => route.abort(), "That didn’t work. Try again.", 0],
    [says(500, "internal", "That didn’t work. Try again."), "That didn’t work. Try again.", 1],
  ];
  for (const [answer, words, numbers] of tries) {
    await page.unroute(CREATE);
    await page.route(CREATE, answer);
    await make.click();
    await expect(dialog.getByRole("alert").or(dialog.locator("[data-slot=field]")).filter({ hasText: words }).first()).toBeVisible();
    await expect(number(page)).toHaveCount(numbers);
  }
  await expect(toast).toHaveCount(0);
});

test("where the browser does not copy, the number is selected and one is told what to do @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  await page.addInitScript(() => { navigator.clipboard.writeText = () => Promise.reject(new DOMException("No.", "NotAllowedError")); });
  await page.goto("/kit/dialogs");
  await page.getByRole("button", { name: "Say a number" }).click();
  await number(page).click();
  await expect(number(page)).toHaveText(/^Number 7k2m9xqd · Press (⌘|Ctrl )C$/);
  expect(await page.evaluate(() => getSelection()!.toString())).toBe("7k2m9xqd");
});

const FAILS = { status: 500, json: { error: { code: "internal", message: "That didn’t work. Try again.", field: null, retry_after: null, request: "7k2m9xqd" } } };

test("the number of a message has a line of its own, and nothing moves when it is pressed @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1");
  sanne.expectErrors(/500/);
  await page.route("**/api/v1/message.send", (route) => route.fulfill(FAILS));
  for (const width of [320, 360, 390, 1440]) {
    await page.setViewportSize({ width, height: 800 });
    await page.goto("/c/1");
    await send(page, `at ${width}`);
    const row = message(page, `at ${width}`), again = row.getByRole("button", { name: "Try again" });
    await number(row).click({ trial: true }); // once it stands still
    const before = (await again.boundingBox())!, line = (await number(row).boundingBox())!;
    expect(line.height, `one line at ${width}`).toBeLessThan(24);
    expect(line.y, `below the buttons at ${width}`).toBeGreaterThanOrEqual(before.y + before.height);
    await number(row).click();
    await expect(number(row)).toHaveText(/ · (Copied|Press )/);
    expect(await again.boundingBox(), `at ${width}`).toEqual(before);
    expect((await number(row).boundingBox())!.height, `pressed, at ${width}`).toBe(line.height);
  }
});

test("a page that asks once more still says why, with the number @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  sanne.expectErrors(/500/);
  let answer = Promise.resolve(), asked = 0;
  await page.route("**/api/v1/message.send", (route) => route.fulfill(FAILS));
  await page.route("**/api/v1/message.list", async (route) => { asked++; await answer; await route.fulfill(FAILS); });
  await page.goto("/c/1");
  const cannot = page.locator("[data-slot=empty-state]"), again = cannot.getByRole("button", { name: "Try again" });
  await expect(number(cannot)).toBeVisible();
  await send(page, "hello");
  await expect(message(page, "hello")).toContainText("Not sent.");
  // What is not sent makes the page read the list again by itself, twice like the first time. A button that is busy takes no click.
  await expect.poll(() => asked).toBe(4);
  await expect(again).not.toHaveAttribute("aria-busy");
  let go = () => {};
  answer = new Promise((done) => { go = done; });
  await again.click();
  await expect(again).toHaveAttribute("aria-busy", "true");
  await expect(number(cannot)).toBeVisible();
  await expect(cannot).not.toContainText("connection");
  go();
  await expect(again).not.toHaveAttribute("aria-busy");
});

test("F6 goes to what a toast is for, and not to its number @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1"), toast = page.locator("[data-slot=toast]");
  await sanne.api("channel.create", { name: "plans", kind: "public" });
  sanne.expectErrors(/500/);
  let fail = () => {};
  const left = new Promise<void>((done) => { fail = done; });
  await page.route("**/api/v1/message.send", async (route) => { await left; await route.fulfill(FAILS); });
  await send(page, "hello");
  await page.getByRole("link", { name: "plans" }).first().click();
  await expect(box(page, "plans")).toBeFocused();
  fail();
  await expect(number(toast)).toBeVisible();
  await page.keyboard.press("F6");
  await expect(toast.getByRole("button", { name: "Open" })).toBeFocused();
});
