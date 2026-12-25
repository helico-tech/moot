import type { Page } from "@playwright/test";
import { box, message, send, tabBack, texts } from "./chat";
import { expect, test } from "./fixtures";
import { OWNER } from "./person";

// Writing and sending, and how it gets to the others (ui.md, 5.4 and section 6, "Sending").

const SEND = "**/api/v1/message.send", LIST = "**/api/v1/message.list", SAY_NO = { status: 500 };
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const composer = (page: Page) => page.getByRole("group", { name: "Message #general" });
const log = (page: Page) => page.getByRole("log", { name: "Messages in #general" });
const below = (page: Page) => log(page).evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
const drafts = (page: Page) => page.evaluate(() => Object.entries(localStorage).filter(([key]) => /draft|unsent/.test(key)));

test("E1-04 a message arrives without reloading @webkit", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await mia.open("/"), his = await ben.open("/");
  const said = [];
  for (const n of [1, 2, 3]) for (const [who, where] of [["Mia", page], ["Ben", his]] as const) {
    said.push(`${who} ${n}`);
    await send(where, `${who} ${n}`);
    await expect(box(where)).toHaveValue("");
    for (const both of [page, his]) await expect(texts(both)).toHaveText(said);
  }
  await page.reload();
  await expect(texts(page)).toHaveText(said);
});

test("E1-16 on a phone @webkit", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await mia.open("/", { size: "phone" }), general = page.getByRole("link", { name: "general" });
  for (let n = 1; n <= 20; n++) await ben.api("message.send", { channel: 1, text: `number ${n}` });
  for (const back of [() => page.goBack(), () => button(page, "Back to your conversations").tap()]) {
    await general.tap();
    await expect(page.getByRole("navigation")).toHaveCount(0);
    await expect(composer(page)).toBeInViewport({ ratio: 1 });
    await expect(box(page)).not.toBeFocused(); // or the keyboard would lie over half of the page
    await back();
    await expect(general).toBeVisible();
    await expect(page).toHaveURL("/");
    await expect(page.getByRole("log")).toHaveCount(0);
  }

  // Enter is a new line, and the button sends. The keyboard stays open.
  await general.tap();
  await box(page).tap();
  await page.keyboard.type("one");
  await page.keyboard.press("Enter");
  await page.keyboard.type("two");
  await expect(box(page)).toHaveValue("one\ntwo");
  await expect(composer(page)).toBeInViewport({ ratio: 1 });
  await button(page, "Send").tap();
  await expect(texts(page).last()).toHaveText("one\ntwo");
  await expect(texts(page).last()).toBeInViewport({ ratio: 1 });
  await expect(box(page)).toHaveValue("");
  await expect(box(page)).toBeFocused();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
});

test("E1-18 too long, empty", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/"), long = "a".repeat(7999);
  let sent = 0;
  page.on("request", (request) => { if (request.url().endsWith("message.send")) sent++; });
  await box(page).fill("a".repeat(7499));
  await expect(composer(page)).toBeVisible();
  await expect(page.getByText("characters left")).toHaveCount(0);
  await box(page).pressSequentially("a");
  await expect(box(page)).toHaveAccessibleDescription("500 characters left");
  await box(page).fill(`${long}🎉🎉`); // a face is one character
  await expect(box(page)).toHaveAccessibleDescription("1 character too long");
  await box(page).press("Enter");
  await expect(button(page, "Send")).toBeDisabled();
  await button(page, "Send").click({ force: true });
  await expect(box(page)).toHaveValue(`${long}🎉🎉`);
  await page.reload();
  await expect(box(page)).toHaveValue(`${long}🎉🎉`);

  for (const nothing of ["   ", "\n\n", "\t \n"]) {
    await box(page).fill(nothing);
    await box(page).press("Enter");
    await expect(button(page, "Send")).toBeDisabled();
    await expect(box(page)).toHaveValue(nothing);
  }
  expect(sent).toBe(0);

  // Spaces after it do not count, and as many as there may be get through.
  await box(page).fill(`${long}🎉   \n`);
  await expect(box(page)).toHaveAccessibleDescription("0 characters left");
  await box(page).press("Enter");
  await expect(texts(page)).toHaveText([`${long}🎉`]);
  await expect(page.getByText("Not sent.")).toHaveCount(0);
  await expect.poll(async () => (await mia.api("message.list", { channel: 1 })).items.map(({ text }) => [...text].length)).toEqual([8000]);
});

test("E1-19 fast typing", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await mia.open("/"), his = await ben.open("/");
  await expect(box(page)).toBeFocused();
  await expect(box(his)).toBeFocused();
  const said = Array.from({ length: 20 }, (_, n) => `message ${n + 1}`);
  for (const text of said) {
    await page.keyboard.type(text);
    await page.keyboard.press("Enter");
  }
  for (const where of [page, his]) await expect(texts(where)).toHaveText(said);
  await page.reload();
  await expect(texts(page)).toHaveText(said);
});

test("what does not get through says so, and is back after a reload @webkit", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await mia.open("/"), his = await ben.open("/");
  mia.expectErrors(/500/);
  await page.route(SEND, (route) => route.fulfill(SAY_NO));
  await send(page, "first");
  await send(page, "second");
  for (const text of ["first", "second"]) await expect(message(page, text)).toContainText("Not sent.");
  await send(his, "from Ben");
  await expect(texts(page)).toHaveText(["from Ben", "first", "second"]); // those that wait are the last ones

  await page.reload();
  await expect(texts(page)).toHaveText(["from Ben", "first", "second"]);
  await expect(page.getByText("Not sent.")).toHaveCount(2);
  await page.unroute(SEND);
  await message(page, "second").getByRole("button", { name: "Delete" }).click();
  await expect(texts(page)).toHaveText(["from Ben", "first"]);
  await expect(box(page)).toBeFocused(); // what was pressed is gone
  await message(page, "first").getByRole("button", { name: "Try again" }).click();
  await expect(page.getByText("Not sent.")).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  for (const where of [page, his]) await expect(texts(where)).toHaveText(["from Ben", "first"]);
  await page.reload();
  await expect(texts(page)).toHaveText(["from Ben", "first"]);
  expect(await drafts(page)).toEqual([]);
});

test("a message whose answer is lost arrives once, however often one tries", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await mia.open("/kit/lists"), his = await ben.open("/");
  mia.expectErrors(/message\.send.*ERR_FAILED/, /Failed to load resource/);
  // The server hears her, and she hears nothing of it: not the answer, and not the event.
  await page.routeWebSocket(/\/api\/v1\/events/, () => {});
  await page.route(SEND, async (route) => { await route.fetch(); await route.abort(); });
  await page.goto("/");
  await send(page, "Is anybody there?");
  await expect(message(page, "Is anybody there?")).toContainText("Not sent.");
  await expect(texts(his)).toHaveText(["Is anybody there?"]);
  await button(page, "Try again").click();
  await expect(message(page, "Is anybody there?")).toContainText("Not sent.");
  await page.unroute(SEND);
  await button(page, "Try again").click();
  await expect(page.getByText("Not sent.")).toHaveCount(0);
  await send(his, "Yes.");
  await expect(texts(his)).toHaveText(["Is anybody there?", "Yes."]);
  await page.reload();
  await expect(texts(page)).toHaveText(["Is anybody there?", "Yes."]);

  // When it comes to nothing more than a reload, the list has it, and it does not say that it was not sent.
  await page.route(SEND, async (route) => { await route.fetch(); await route.abort(); });
  await send(page, "Good.");
  await expect(message(page, "Good.")).toContainText("Not sent.");
  await page.reload();
  await expect(texts(page)).toHaveText(["Is anybody there?", "Yes.", "Good."]);
  await expect(page.getByText("Not sent.")).toHaveCount(0);
  await expect.poll(() => drafts(page)).toEqual([]);
});

test("a message that takes its time is dim, and after fifteen seconds not sent", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/");
  const held = Promise.withResolvers<void>();
  await page.route(SEND, async (route) => { await held.promise; await route.continue().catch(() => {}); });
  await expect(box(page)).toBeFocused();
  await page.clock.install();
  await send(page, "On its way");
  const text = message(page, "On its way").locator("[data-slot=message-text]"), colour = (name: string) => page.evaluate((name) => {
    const probe = document.body.appendChild(document.createElement("i"));
    probe.style.color = `var(${name})`;
    const { color } = getComputedStyle(probe);
    probe.remove();
    return color;
  }, name);
  await expect(text).toHaveCSS("color", await colour("--text-dim"));
  await expect(page.getByText("Not sent.")).toHaveCount(0);
  await page.clock.runFor(15_000);
  await expect(message(page, "On its way")).toContainText("Not sent.");
  await expect(text).toHaveCSS("color", await colour("--text"));
  held.resolve();
});

test("each conversation keeps its draft, until it is sent @webkit", async ({ server }) => {
  const mia = await server.setup(), { id } = await mia.api("channel.create", { name: "plans" }), page = await mia.open("/");
  const to = (name: string) => page.getByRole("navigation").getByRole("link", { name }).click();
  await expect(box(page)).toBeFocused();
  await page.keyboard.type("for everyone");
  await to("plans");
  await expect(box(page, "plans")).toBeFocused();
  await expect(box(page, "plans")).toHaveValue("");
  await page.keyboard.type("for the plan");
  await to("general");
  await expect(box(page)).toHaveValue("for everyone");
  await page.keyboard.type(" and more"); // goes on after it
  await page.reload();
  await expect(box(page)).toHaveValue("for everyone and more");
  await box(page).press("Enter");
  await expect(texts(page)).toHaveText(["for everyone and more"]);
  await page.goto(`/c/${id}`);
  await expect(box(page, "plans")).toHaveValue("for the plan");
  await to("general");
  await expect(box(page)).toHaveValue("");
});

test("somebody else who signs in sees no draft, and the same person has theirs", async ({ server }) => {
  const mia = await server.setup();
  await server.join("ben", "Ben Okafor");
  const page = await mia.open("/");
  mia.expectErrors(/401/, /500/);
  const signInAs = async (handle: string) => {
    await page.getByRole("textbox", { name: "Handle" }).fill(handle);
    await page.getByRole("textbox", { name: "Password" }).fill(OWNER.password);
    await button(page, "Sign in").click();
  };
  /** Her session ends, and she did not choose that. */
  const ends = async () => {
    await page.context().clearCookies();
    await page.goto("/c/general");
    await expect(page.getByText("You were signed out. Sign in to go on.")).toBeVisible();
  };
  await page.route(SEND, (route) => route.fulfill(SAY_NO));
  await send(page, "not for Ben");
  await expect(page.getByText("Not sent.")).toBeVisible();
  await page.keyboard.type("Ben must not see this");
  await ends();
  await signInAs("mia");
  await expect(box(page)).toHaveValue("Ben must not see this");
  await expect(message(page, "not for Ben")).toContainText("Not sent.");

  await ends();
  await signInAs("ben");
  await expect(button(page, "Ben Okafor")).toBeVisible();
  await expect(box(page)).toHaveValue("");
  await expect(page.getByText("This is the start of #general.")).toBeVisible();
  await expect(texts(page)).toHaveCount(0);
  expect(await drafts(page)).toEqual([]);

  // Who signs out by choice leaves nothing, also not what was typed last.
  await page.keyboard.type("Ben’s own");
  await button(page, "Ben Okafor").click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(button(page, "Sign in")).toBeVisible();
  expect(await page.evaluate(() => Object.keys(localStorage))).toEqual([]);
});

test("the keys of the box, and its size @webkit", async ({ server, browserName }) => {
  const mia = await server.setup(), page = await mia.open("/"), high = async () => (await composer(page).boundingBox())!.height;
  await expect(box(page)).toBeFocused();
  expect(await high()).toBe(74);
  await page.keyboard.type("one");
  await expect(page.getByText("Shift+Enter for a new line")).toBeVisible();
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.type("two");
  await expect(box(page)).toHaveValue("one\ntwo");
  expect(await high()).toBe(96);

  // An input method that is composing takes the Enter for itself.
  await box(page).dispatchEvent("keydown", { key: "Enter", isComposing: true });
  await box(page).dispatchEvent("keydown", { key: "Enter", keyCode: 229 });
  await expect(box(page)).toHaveValue("one\ntwo");

  // Around what is selected, or around the caret.
  await box(page).fill("very good");
  await page.keyboard.press("Shift+Home");
  await page.keyboard.press("ControlOrMeta+b");
  await expect(box(page)).toHaveValue("**very good**");
  await page.keyboard.press("ControlOrMeta+i");
  await expect(box(page)).toHaveValue("**_very good_**");
  if (browserName === "chromium") { // Safari's undo takes the typing along
    await page.keyboard.press("ControlOrMeta+z");
    await expect(box(page)).toHaveValue("**very good**");
  }
  await box(page).fill("");
  await page.keyboard.press("ControlOrMeta+b");
  await page.keyboard.type("now");
  await expect(box(page)).toHaveValue("**now**");

  // Up to 40 % of the window, and then it scrolls. The newest message stays in sight above it.
  await box(page).press("Enter");
  await box(page).fill(Array.from({ length: 60 }, (_, n) => `line ${n}`).join("\n"));
  expect(await high()).toBe(360);
  expect(await box(page).evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true);
  await expect(message(page, "**now**")).toBeInViewport({ ratio: 1 });
  await box(page).fill("small again");
  await expect.poll(high).toBe(74);

  // A press beside the text is one on the text. Send is the next stop after it, and gives the focus back.
  await message(page, "**now**").click();
  const { x, y } = (await composer(page).boundingBox())!;
  await page.mouse.click(x + 200, y + 60);
  await expect(box(page)).toBeFocused();
  await page.keyboard.press(browserName === "webkit" ? "Alt+Tab" : "Tab");
  await expect(button(page, "Send")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(texts(page)).toHaveText(["**now**", "small again"]);
  await expect(box(page)).toBeFocused();
  await tabBack(page, message(page, "small again"), browserName === "webkit" ? "Alt+Tab" : "Tab");
});

test("sending goes to the newest message, wherever one was reading", async ({ server }) => {
  const mia = await server.setup(), ids: number[] = [];
  for (let n = 1; n <= 120; n++) ids.push((await mia.api("message.send", { channel: 1, text: `number ${n}` })).id);
  const page = await mia.open("/c/1"), top = () => log(page).evaluate((el) => { el.scrollTop = 0; });
  await expect(message(page, "number 120")).toBeInViewport();
  await top();
  await expect(button(page, "Jump to latest")).toBeVisible();
  await send(page, "from above");
  await expect(message(page, "from above")).toBeInViewport({ ratio: 1 });
  await expect.poll(() => below(page)).toBeLessThanOrEqual(1);

  // Among old ones, with others missing between them and the newest.
  await page.goto(`/c/1?m=${ids[9]}`);
  await expect(message(page, "number 10")).toBeInViewport();
  await send(page, "from long ago");
  await expect(message(page, "from long ago")).toBeInViewport({ ratio: 1 });
  await expect(texts(page).nth(-2)).toHaveText("from above");
  await expect(message(page, "from long ago")).toHaveCount(1);
  await expect.poll(() => below(page)).toBeLessThanOrEqual(1);
});

test("while the messages cannot be loaded one can write, and then they come", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/kit/lists");
  mia.expectErrors(/500/);
  await mia.api("message.send", { channel: 1, text: "before" });
  await page.route(LIST, (route) => route.fulfill(SAY_NO));
  await page.goto("/c/1");
  await expect(page.getByRole("heading", { name: "Can’t load these messages" })).toBeVisible();
  await page.unroute(LIST);
  await send(page, "after");
  await expect(texts(page)).toHaveText(["before", "after"]);
});

test("without a connection one sees what one wrote, also where the messages could not be loaded @webkit", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/kit/lists"), cantLoad = page.getByRole("heading", { name: "Can’t load these messages" });
  mia.expectErrors(/message\.(send|list)/, /Failed to load resource|access control/);
  const first = (await mia.api("message.send", { channel: 1, text: "before" })).id;
  for (const what of [LIST, SEND]) await page.route(what, (route) => route.abort());
  await page.goto(`/c/1?m=${first}`);
  await expect(cantLoad).toBeVisible();
  for (const text of ["one", "two"]) {
    await send(page, text);
    await expect(message(page, text)).toContainText("Not sent.");
    await expect(message(page, text)).toBeInViewport({ ratio: 1 });
    await expect(cantLoad).toBeVisible();
  }
  await expect(texts(page)).toHaveText(["one", "two"]);
  await page.reload();
  await expect(cantLoad).toBeVisible();
  await expect(texts(page)).toHaveText(["one", "two"]);
  await message(page, "two").getByRole("button", { name: "Delete" }).click();
  await expect(texts(page)).toHaveText(["one"]);
  await expect(message(page, "one")).toContainText("Not sent.");

  for (const what of [LIST, SEND]) await page.unroute(what);
  await message(page, "one").getByRole("button", { name: "Try again" }).click();
  await expect(texts(page)).toHaveText(["before", "one"]);
  await expect(page.getByText("Not sent.")).toHaveCount(0);
  await expect(cantLoad).toHaveCount(0);
  expect(await drafts(page)).toEqual([]);
});

test("without a connection one sees what one wrote among old messages, and the newest come when it is back @webkit", async ({ server }) => {
  const mia = await server.setup(), ids: number[] = [];
  for (let n = 1; n <= 120; n++) ids.push((await mia.api("message.send", { channel: 1, text: `number ${n}` })).id);
  mia.expectErrors(/api\/v1\//, /Failed to load resource|access control/);
  const page = await mia.open(`/c/1?m=${ids[9]}`), all = "**/api/v1/*", last = (n: number) => texts(page).allTextContents().then((all) => all.slice(-n));
  await expect(message(page, "number 10")).toBeInViewport();
  await page.route(all, (route) => route.abort());
  for (const text of ["one", "two"]) {
    await send(page, text);
    await expect(message(page, text)).toContainText("Not sent.");
    await expect(message(page, text)).toBeInViewport({ ratio: 1 });
  }
  expect((await last(3)).slice(1)).toEqual(["one", "two"]);
  await expect(message(page, "number 120")).toHaveCount(0);
  await expect(button(page, "Jump to latest")).toHaveCount(0); // it would lie on them
  await expect(page.getByText("That didn’t work.")).toHaveCount(0);

  // It gets through before the newest messages come: it stays where it is.
  await page.route(SEND, (route) => route.continue());
  await message(page, "one").getByRole("button", { name: "Try again" }).click();
  await expect(message(page, "one")).not.toContainText("Not sent.");
  expect((await last(3)).slice(1)).toEqual(["one", "two"]);
  await page.unroute(all);
  await expect.poll(() => last(4)).toEqual(["number 119", "number 120", "one", "two"]);
  await expect(message(page, "two")).toContainText("Not sent.");
  await expect(message(page, "two")).toBeInViewport({ ratio: 1 });
  await message(page, "two").getByRole("button", { name: "Try again" }).click();
  await expect(page.getByText("Not sent.")).toHaveCount(0);
  expect(await last(4)).toEqual(["number 119", "number 120", "one", "two"]);
  await expect.poll(() => below(page)).toBeLessThanOrEqual(1);
  expect(await drafts(page)).toEqual([]);
});
