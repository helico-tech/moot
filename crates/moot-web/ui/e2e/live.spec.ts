import { connect, createServer, type Socket } from "node:net";
import type { Locator, Page } from "@playwright/test";
import { box, message, send, tabBack, texts, toStart } from "./chat";
import { expect, passkeys, test } from "./fixtures";
import { documentLoads } from "./navigation";
import { type Person, signIn } from "./person";

// Writing and sending, and how it gets to the others (ui.md, 5.4 and section 6, "Sending").

const SEND = "**/api/v1/message.send", LIST = "**/api/v1/message.list", SAY_NO = { status: 500 };
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const composer = (page: Page) => page.getByRole("group", { name: "Message #general" });
const log = (page: Page) => page.getByRole("log", { name: "Messages in #general" });
const below = (page: Page) => log(page).evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
const drafts = (page: Page) => page.evaluate(() => Object.entries(localStorage).filter(([key]) => /draft|unsent/.test(key)));

test("E1-04 a message arrives without reloading @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/"), his = await ben.open("/");
  const said = [];
  for (const n of [1, 2, 3]) for (const [who, where] of [["Sanne", page], ["Ben", his]] as const) {
    said.push(`${who} ${n}`);
    await send(where, `${who} ${n}`);
    await expect(box(where)).toHaveValue("");
    for (const both of [page, his]) await expect(texts(both)).toHaveText(said);
  }
  await page.reload();
  await expect(texts(page)).toHaveText(said);
});

test("E1-16 on a phone @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/", { size: "phone" }), general = page.getByRole("link", { name: "general" });
  for (let n = 1; n <= 20; n++) await ben.api("message.send", { channel: 1, text: `number ${n}` });
  for (const back of [() => page.goBack(), () => button(page, "Back to your conversations").tap()]) {
    await general.tap();
    await expect(page.getByRole("navigation")).toHaveCount(0);
    await expect(composer(page)).toBeInViewport({ ratio: 1 });
    await expect(box(page)).not.toBeFocused(); // or the keyboard would lie over half of the page
    await back();
    await expect(general).toBeVisible();
    await expect(page).toHaveURL(server.at("/"));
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
  const sanne = await server.setup(), page = await sanne.open("/"), long = "a".repeat(7999);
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
  await expect.poll(async () => (await sanne.api("message.list", { channel: 1 })).items.map(({ text }) => [...text].length)).toEqual([8000]);
});

test("E1-19 fast typing", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/"), his = await ben.open("/");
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
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/"), his = await ben.open("/");
  sanne.expectErrors(/500/);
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
  await expect.poll(() => drafts(page)).toEqual([]);
});

test("a message whose answer is lost arrives once, however often one tries", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/kit/lists"), his = await ben.open("/");
  sanne.expectErrors(/message\.send.*ERR_FAILED/, /Failed to load resource/);
  // The server hears her, and she hears nothing of it: not the answer, and not the event.
  await page.routeWebSocket(/\/api\/v1\/events/, () => {});
  await page.route(SEND, async (route) => { await route.fetch(); await route.abort(); });
  await page.goto("/");
  await send(page, "Is anybody there?");
  await expect(message(page, "Is anybody there?")).toContainText("Not sent.");
  await expect(texts(his)).toHaveText(["Is anybody there?"]);
  // The old notice can still be visible while the second request is on its way.
  const lost = page.waitForEvent("requestfailed", request => request.url().endsWith("/message.send"));
  await button(page, "Try again").click();
  await lost;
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
  const sanne = await server.setup(), page = await sanne.open("/");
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

test("who has gone somewhere else is told that a message was not sent @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "plans" }), page = await sanne.open("/");
  const at = await ben.api("message.send", { channel: 1, text: "Shall we?" }), toasts = page.locator("[data-slot=toast]");
  const row = (name: string) => page.getByRole("navigation").getByRole("link", { name, exact: true });
  sanne.expectErrors(/message\.send.*(ERR_FAILED|Blocked by Web Inspector|access control)/i, /Failed to load resource/); // Chrome's words for a request that the test stops, and WebKit's
  let held = Promise.withResolvers<void>();
  await page.route(SEND, async (route) => { await held.promise; await route.abort(); });
  await expect(message(page, "Shall we?")).toBeVisible();
  // The message can appear before the list settles at the end and marks it read.
  await expect.poll(async () => (await sanne.api("channel.show", { channel: 1 })).me!.last_read_id).toBe(at.id);
  await send(page, "one");
  await send(page, "two");
  await row("plans").click();
  await expect(box(page, "plans")).toBeFocused();
  await expect(toasts).toHaveCount(0);
  held.resolve();
  await expect(toasts).toHaveText("2 messages not sent in #general.Open");
  await expect(row("general, 2 messages not sent").locator("svg")).toHaveCount(2); // the # and the mark
  await toasts.getByRole("button", { name: "Open" }).click();
  await expect(page.getByText("Not sent.")).toHaveCount(2);
  await expect(toasts).toHaveCount(0);

  // Where the message says it no toast does. The mark goes with the last one.
  await message(page, "one").getByRole("button", { name: "Delete" }).click();
  await expect(row("general, 1 message not sent")).toBeVisible();
  await message(page, "two").getByRole("button", { name: "Try again" }).click();
  await expect(message(page, "two")).toContainText("Not sent.");
  await expect(toasts).toHaveCount(0);
  await message(page, "two").getByRole("button", { name: "Delete" }).click();
  await expect(row("general")).toBeVisible();

  // Of a reply the row of its channel has the mark, and the toast leads to the thread.
  held = Promise.withResolvers<void>();
  await page.goto(`/c/1/t/${at.id}`);
  const reply = page.getByRole("textbox", { name: "Reply in thread" });
  await reply.pressSequentially("Yes");
  await reply.press("Enter");
  await page.getByRole("complementary").getByRole("button", { name: "Close" }).click();
  held.resolve();
  await expect(toasts).toHaveText("Message not sent in #general.Open");
  // It is there after a reload too, which is no news.
  await page.goto(`/c/${id}`);
  await expect(row("general, 1 message not sent")).toBeVisible();
  await expect(toasts).toHaveCount(0);
});

test("a dialog makes way for the page that a toast above it opens", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/c/1"), keys = page.keyboard;
  const at = await ben.api("message.send", { channel: 1, text: "Shall we?" }), open = page.locator("[data-slot=toast]").getByRole("button", { name: "Open" }), dialog = page.locator("[data-slot=dialog]");
  const sidebar = page.getByRole("navigation"), reply = page.getByRole("textbox", { name: "Reply in thread" });
  await sanne.api("channel.create", { name: "plans" });
  sanne.expectErrors(/403/);
  let refuse: () => void = () => {};
  await page.route(SEND, async (route) => { await new Promise<void>((go) => { refuse = go; }); await route.fulfill({ status: 403 }); });
  /** Opens the dialog, and then the message is refused that was sent before. */
  const over = async (button: Locator, name: string, typed = "") => {
    await button.click();
    await expect(page.getByRole("dialog", { name })).toBeVisible();
    await keys.type(typed);
    refuse();
    await expect(open).toBeVisible();
  };
  /** What one types now goes where one sees it. */
  const there = async (field: Locator) => {
    await expect(dialog).toHaveCount(0);
    await expect(field).toBeFocused();
    await keys.type("salary");
    await expect(field).toHaveValue("salary");
    await field.fill("");
  };

  // From another channel, with the mouse and with the keyboard.
  const press = () => open.click(), key = async () => { await keys.press("F6"); await keys.press("Enter"); };
  for (const [button, typed, go] of [["New channel", "pla", press], ["Invite people", "", key], ["New message", "", press]] as const) {
    await send(page, "lost");
    await sidebar.getByRole("link", { name: "plans" }).click();
    await expect(box(page, "plans")).toBeFocused();
    await over(sidebar.getByRole("button", { name: button }), button, typed);
    await go();
    await expect(page).toHaveURL(/\/c\/1$/);
    await there(box(page));
  }

  // From the same channel, to a thread beside it.
  await page.goto(`/c/1/t/${at.id}`);
  await reply.pressSequentially("lost");
  await reply.press("Enter");
  await page.getByRole("complementary").getByRole("button", { name: "Close" }).click();
  await page.getByRole("main").getByRole("button", { name: "More", exact: true }).first().click();
  await over(page.getByRole("menuitem", { name: "Edit channel" }), "Edit channel");
  await press();
  await there(reply);
});

test("a menu and the picker of a message leave the cursor in the thread that a toast opens", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/c/1"), keys = page.keyboard;
  const at = await ben.api("message.send", { channel: 1, text: "Shall we?" }), row = message(page, "Shall we?").first(), open = page.locator("[data-slot=toast]").getByRole("button", { name: "Open" });
  const thread = page.getByRole("complementary"), reply = page.getByRole("textbox", { name: "Reply in thread" }), layers = page.locator("[data-slot=menu], [data-slot=popover]");
  await page.emulateMedia({ reducedMotion: "no-preference" }); // they fade away, and give the focus back only when they are gone
  sanne.expectErrors(/403/);
  let refuse: () => void = () => {};
  await page.route(SEND, async (route) => { await new Promise<void>((go) => { refuse = go; }); await route.fulfill({ status: 403 }); });

  const menu = async () => { await row.hover(); await button(page, "More about Ben Okafor’s message").click(); };
  const picker = async () => { await row.hover(); await button(page, "React to Ben Okafor’s message").click(); };
  const byR = async () => { await row.focus(); await keys.press("r"); };
  const press = () => open.click(), key = async () => { await keys.press("F6"); await expect(open).toBeFocused(); await keys.press("Enter"); };
  await page.goto(`/c/1/t/${at.id}`);
  for (const [name, opens] of Object.entries({ menu, picker, byR })) for (const go of [press, key]) await test.step(`${name}, ${go === key ? "with the keyboard" : "with the mouse"}`, async () => {
    await reply.pressSequentially("lost");
    await reply.press("Enter");
    await thread.getByRole("button", { name: "Close" }).click();
    await expect(thread).toHaveCount(0);
    await opens();
    await expect(layers).toBeVisible();
    refuse();
    await expect(open).toBeVisible();
    await go();
    await expect(page).toHaveURL(/\/t\/\d+$/);
    await expect(layers).toHaveCount(0);
    await expect(reply).toBeFocused();
    await keys.type("reply");
    await expect(reply).toHaveValue("reply");
    await reply.fill("");
    await thread.getByRole("button", { name: "Delete" }).click();
    await expect(open).toHaveCount(0); // it fades away too, and the next one has the same name
  });
});

test("each conversation keeps its draft, until it is sent @webkit", async ({ server }) => {
  const sanne = await server.setup(), { id } = await sanne.api("channel.create", { name: "plans" }), page = await sanne.open("/");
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
  await expect.poll(async () => (await sanne.api("message.list", { channel: 1 })).count).toBe(1); // it shows before the server has it, and a page that is left stops its requests
  await page.goto(`/c/${id}`);
  await expect(box(page, "plans")).toHaveValue("for the plan");
  await to("general");
  await expect(box(page)).toHaveValue("");
});

test("somebody else who signs in sees no draft, and the same person has theirs", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await sanne.open("/"), device = await passkeys(page);
  sanne.expectErrors(/401/, /500/);
  const signInAs = async (person: Person) => {
    await device.forget();
    await device.has(person);
    await button(page, "Sign in with a passkey").click();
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
  await signInAs(sanne);
  await expect(box(page)).toHaveValue("Ben must not see this");
  await expect(message(page, "not for Ben")).toContainText("Not sent.");

  await ends();
  await signInAs(ben);
  await expect(button(page, "Ben Okafor")).toBeVisible();
  await expect(box(page)).toHaveValue("");
  await expect(page.getByText("This is the start of #general.")).toBeVisible();
  await expect(texts(page)).toHaveCount(0);
  expect(await drafts(page)).toEqual([]);

  // Who signs out by choice leaves nothing, also not what was typed last.
  await page.keyboard.type("Ben’s own");
  await button(page, "Ben Okafor").click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(button(page, "Sign in with a passkey")).toBeVisible();
  expect(await page.evaluate(() => Object.keys(localStorage))).toEqual([]);
});

test("the keys of the box, and its size @webkit", async ({ server, browserName }) => {
  const sanne = await server.setup(), page = await sanne.open("/"), high = async () => (await composer(page).boundingBox())!.height;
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
  // Whole lines, also in a window that has another height: at the end of the text no part of one shows above the first.
  const lines = () => box(page).evaluate((el) => {
    el.scrollTop = 1e6;
    const { paddingTop, paddingBottom, maskImage } = getComputedStyle(el);
    return [el.scrollTop > 0, el.scrollTop % 22, (el.clientHeight - 8) % 22, paddingTop, paddingBottom, maskImage.includes("4px")];
  }), whole = [true, 0, 0, "4px", "4px", true]; // the mask hides what is in the padding
  expect(await lines()).toEqual(whole);
  const { width, height } = page.viewportSize()!;
  await page.setViewportSize({ width, height: height - 50 });
  await expect.poll(high).toBe(338);
  expect(await lines()).toEqual(whole);
  await page.setViewportSize({ width, height });
  await expect(message(page, "now")).toBeInViewport({ ratio: 1 });
  await box(page).fill("small again");
  await expect.poll(high).toBe(74);

  // A press beside the text is one on the text. The buttons are the next stops after it, and Send gives the focus back.
  await message(page, "now").click();
  const { x, y } = (await composer(page).boundingBox())!;
  await page.mouse.click(x + 200, y + 60);
  await expect(box(page)).toBeFocused();
  for (const name of ["Add files", "Mention someone", "Add an emoji", "Send"]) {
    await page.keyboard.press(browserName === "webkit" ? "Alt+Tab" : "Tab");
    await expect(button(page, name)).toBeFocused();
  }
  await page.keyboard.press("Enter");
  await expect(texts(page)).toHaveText(["now", "small again"]);
  await expect(box(page)).toBeFocused();
  await tabBack(page, message(page, "small again"), browserName === "webkit" ? "Alt+Tab" : "Tab");
});

test("on a phone the box grows in whole lines too, and what it is for ends in … where it does not fit @webkit", async ({ server }) => {
  const sanne = await server.setup(), name = "customer-support-and-refund-requests-europe-2026", { id } = await sanne.api("channel.create", { name, topic: "" });
  const page = await sanne.open(`/c/${id}`, { size: "phone" }), all = page.getByRole("group", { name: `Message #${name}` }), what = all.getByText(`Message #${name}`);
  await expect(what).toBeVisible();
  expect(await what.evaluate((el) => [el.scrollWidth > el.clientWidth, getComputedStyle(el).textOverflow])).toEqual([true, "ellipsis"]);
  expect((await all.boundingBox())!.height).toBe(44);
  await box(page, name).fill(Array.from({ length: 60 }, (_, n) => `line ${n}`).join("\n"));
  await expect(what).toHaveCount(0);
  const [lines, top, bottom, masked] = await box(page, name).evaluate((el) => {
    const { paddingTop, paddingBottom, maskImage } = getComputedStyle(el);
    return [(el.clientHeight - 20) / 24, paddingTop, paddingBottom, maskImage.includes("10px")];
  });
  expect([Number.isInteger(lines), Number(lines) > 8, top, bottom, masked]).toEqual([true, true, "10px", "10px", true]);
});

test("on a phone the line that one types is whole in a box that is full, and in sight when the box gets lower", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1", { size: "phone" }), field = box(page);
  /** How far the last line is above the lower edge of what the mask shows, and the first one that shows is below the upper. */
  const cut = () => field.evaluate((el: HTMLTextAreaElement) => new Promise<number[]>((resolve) => {
    // Let the composer observe each size. Two changes in one frame can cancel each other out.
    const size = new ResizeObserver(() => {
      size.disconnect();
      resolve([el.scrollHeight - el.scrollTop - el.clientHeight, el.scrollTop % 24]);
    });
    size.observe(el);
  }));
  await field.fill(Array.from({ length: 30 }, (_, n) => `line ${n}`).join("\n"));
  await field.press("Enter");
  await page.keyboard.type("typed last");
  await expect.poll(cut).toEqual([0, 0]);
  await page.setViewportSize({ width: 390, height: 480 });
  await expect.poll(cut).toEqual([0, 0]);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(cut).toEqual([0, 0]);

  // Also when that is not the last one.
  await field.evaluate((el: HTMLTextAreaElement) => { const at = el.value.indexOf("line 15"); el.setSelectionRange(at, at); el.scrollTop = 15 * 24 - 40; });
  const top = async () => 10 + 15 * 24 - await field.evaluate((el) => el.scrollTop), inSight = async () => { const y = await top(); return y >= 10 && y + 24 + 10 <= await field.evaluate((el) => el.clientHeight); };
  expect(await inSight()).toBe(true);
  await field.evaluate((el: HTMLTextAreaElement) => { el.scrollTop = 15 * 24 - 200; });
  expect(await inSight()).toBe(true);
  await page.setViewportSize({ width: 390, height: 480 });
  await expect.poll(inSight).toBe(true);
});

test("sending goes to the newest message, wherever one was reading", async ({ server }) => {
  const sanne = await server.setup(), ids: number[] = [];
  for (let n = 1; n <= 120; n++) ids.push((await sanne.api("message.send", { channel: 1, text: `number ${n}` })).id);
  const page = await sanne.open("/c/1"), top = () => log(page).evaluate((el) => { el.scrollTop = 0; });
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

test("sending goes to the newest message, also while more of the old ones are on their way @webkit", async ({ server }) => {
  const sanne = await server.setup(), ids: number[] = [];
  for (let n = 1; n <= 200; n++) ids.push((await sanne.api("message.send", { channel: 1, text: `number ${n}` })).id);
  const page = await sanne.open("/kit/lists"), last = () => texts(page).allTextContents().then((all) => all.slice(-2));
  /** Holds back the next answer about the messages `where`, until it is let go. */
  const hold = async (where: "after" | "around") => {
    const asked = Promise.withResolvers<void>(), late = Promise.withResolvers<void>();
    let held = false;
    await page.route(LIST, async (route) => {
      if (held || !route.request().postData()!.includes(`"${where}"`)) return route.fallback();
      held = true;
      asked.resolve();
      await late.promise;
      await route.continue().catch(() => {}); // when nobody waits for it any more
    });
    return { asked: asked.promise, answer: late.resolve };
  };
  const sees = async (text: string, before: string) => {
    await expect.poll(last).toEqual([before, text]);
    await expect(message(page, text)).toBeInViewport({ ratio: 1 });
    await expect.poll(() => below(page)).toBeLessThanOrEqual(1);
  };

  await page.waitForLoadState("networkidle"); // or she leaves a page that is still loading a part of the app
  // The next page, which she has come near.
  const next = await hold("after");
  await page.goto(`/c/1?m=${ids[49]}`);
  await expect(message(page, "number 50")).toBeInViewport();
  await log(page).evaluate((el) => { el.scrollTop = el.scrollHeight; });
  await next.asked;
  await send(page, "one");
  await sees("one", "number 200"); // it does not wait for that page
  next.answer();
  await sees("one", "number 200");
  await expect.poll(() => drafts(page)).toEqual([]); // the server has it

  // The old ones themselves: the link is open, and nothing is there yet.
  const old = await hold("around");
  await page.goto(`/c/1?m=${ids[9]}`);
  await old.asked;
  await send(page, "two");
  await expect(texts(page)).toHaveText(["two"]);
  old.answer();
  await sees("two", "one");

  // And on the way to them, from the newest: as a link in the app goes there, without loading the page.
  const there = await hold("around");
  await page.evaluate((to) => { history.pushState({ key: "link" }, "", to); dispatchEvent(new PopStateEvent("popstate", { state: history.state })); }, server.at(`/c/1?m=${ids[19]}`));
  await there.asked;
  await send(page, "three");
  const came = page.waitForResponse(LIST);
  there.answer();
  await (await came).finished();
  await sees("three", "two");
  await expect(message(page, "number 20")).toHaveCount(0);
});

test("sending goes to the newest message, also when the server has it before the page has heard of it", async ({ server }) => {
  const sanne = await server.setup(), ids: number[] = [];
  for (let n = 1; n <= 120; n++) ids.push((await sanne.api("message.send", { channel: 1, text: `number ${n}` })).id);
  const page = await sanne.open("/kit/lists");
  await page.waitForLoadState("networkidle"); // or she leaves a page that is still loading a part of the app
  // The cache tells the page of a change with a timer of 0 ms, but for what I write, which shows at once. A browser that is busy can have the server's answer first: WebKit had on GitHub.
  await page.addInitScript(() => {
    const real = window.setTimeout.bind(window), late: (() => void)[] = [];
    let held = false;
    window.setTimeout = ((run: (...args: unknown[]) => void, ms = 0, ...args: unknown[]) => (held && !ms ? late.push(() => run(...args)) : real(run, ms, ...args))) as typeof window.setTimeout;
    addEventListener("hold-timers", () => { held = true; });
    addEventListener("free-timers", () => { held = false; for (const run of late.splice(0)) run(); });
  });
  const timers = (what: "hold" | "free") => page.evaluate((name) => { dispatchEvent(new Event(name)); }, `${what}-timers`);
  const sends = async (text: string, before: string, atOnce: boolean) => {
    await box(page).pressSequentially(text);
    await timers("hold");
    await box(page).press("Enter");
    await expect.poll(() => drafts(page)).toEqual([]); // the server has it
    // The newest ones can be there or still have to come. Without them it is not shown: below the old ones it would be in the wrong place.
    const shown = await texts(page).allTextContents();
    if (atOnce || shown.includes(text)) expect(shown.slice(-2)).toEqual([before, text]);
    await timers("free");
    await expect(message(page, text)).toBeInViewport({ ratio: 1 });
    await expect.poll(() => texts(page).allTextContents().then((all) => all.slice(-2))).toEqual([before, text]);
    await expect.poll(() => below(page)).toBeLessThanOrEqual(1);
  };

  // Among old ones, with others missing between them and the newest.
  await page.goto(`/c/1?m=${ids[9]}`);
  await expect(message(page, "number 10")).toBeInViewport();
  // Let the initial fetches finish before holding new timers. A pending render can otherwise show the send.
  await page.waitForLoadState("networkidle");
  await sends("from long ago", "number 120", false);

  // And above the newest, with nothing missing.
  await log(page).evaluate((el) => { el.scrollTop = 0; });
  await expect(button(page, "Jump to latest")).toBeVisible();
  await sends("from above", "from long ago", true);
});

test("while the messages cannot be loaded one can write, and then they come", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  sanne.expectErrors(/500/);
  await sanne.api("message.send", { channel: 1, text: "before" });
  await page.route(LIST, (route) => route.fulfill(SAY_NO));
  await page.goto("/c/1");
  await expect(page.getByRole("heading", { name: "Can’t load these messages" })).toBeVisible();
  await page.unroute(LIST);
  await send(page, "after");
  await expect(texts(page)).toHaveText(["before", "after"]);
});

test("without a connection one sees what one wrote, also where the messages could not be loaded @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists"), cantLoad = page.getByRole("heading", { name: "Can’t load these messages" });
  sanne.expectErrors(/message\.(send|list)/, /Failed to load resource|access control/);
  const first = (await sanne.api("message.send", { channel: 1, text: "before" })).id;
  for (const what of [LIST, SEND]) await page.route(what, (route) => route.abort());
  await page.goto(`/c/1?m=${first}`);
  await expect(cantLoad).toBeVisible();
  const state = page.locator("[data-slot=empty-state]"), middle = () => state.evaluate((el) => {
    const [first, last] = [el.firstElementChild!.getBoundingClientRect(), el.lastElementChild!.getBoundingClientRect()];
    return (first.top + last.bottom) / 2;
  });
  let was = await middle();
  for (const text of ["one", "two"]) {
    await send(page, text);
    await expect(message(page, text)).toContainText("Not sent.");
    await expect(message(page, text)).toBeInViewport({ ratio: 1 });
    await expect(cantLoad).toBeVisible();
    // In the middle of what the messages leave free.
    await expect.poll(async () => {
      const [list, lines] = [(await log(page).boundingBox())!, await page.getByRole("separator").boundingBox()];
      return Math.abs(await middle() - (list.y + lines!.y - 12) / 2);
    }).toBeLessThan(8);
    expect(await middle()).toBeLessThan(was);
    was = await middle();
    expect(await log(page).evaluate((el) => el.scrollHeight - el.clientHeight)).toBe(0);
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
  await expect.poll(() => drafts(page)).toEqual([]);
});

test("what the server has taken stays in sight until the messages are there @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists"), cantLoad = page.getByRole("heading", { name: "Can’t load these messages" });
  sanne.expectErrors(/500/);
  await sanne.api("message.send", { channel: 1, text: "before" });
  const late = Promise.withResolvers<void>();
  await page.route(LIST, async (route) => { await late.promise; await route.fulfill(SAY_NO); });
  await page.goto("/c/1");
  const taken = async (...said: string[]) => {
    const answer = page.waitForResponse(SEND);
    await send(page, said.at(-1)!);
    await answer;
    await expect.poll(() => drafts(page)).toEqual([]);
    await expect(texts(page)).toHaveText(said);
    await expect(message(page, said.at(-1)!)).toBeInViewport({ ratio: 1 });
  };
  await taken("one"); // the list is on its way
  late.resolve();
  await expect(cantLoad).toBeVisible();
  await taken("one", "two");
  await expect(cantLoad).toBeVisible();
  await expect(page.getByText("Not sent.")).toHaveCount(0);

  await page.unroute(LIST);
  await send(page, "three"); // asks for the list again
  await expect(cantLoad).toHaveCount(0);
  await expect(texts(page)).toHaveText(["before", "one", "two", "three"]);
});

test("without a connection one sees what one wrote among old messages, and the newest come when it is back @webkit", async ({ server }) => {
  const sanne = await server.setup(), ids: number[] = [];
  for (let n = 1; n <= 120; n++) ids.push((await sanne.api("message.send", { channel: 1, text: `number ${n}` })).id);
  sanne.expectErrors(/api\/v1\//, /Failed to load resource|access control/);
  const page = await sanne.open(`/c/1?m=${ids[9]}`), all = "**/api/v1/*", last = (n: number) => texts(page).allTextContents().then((all) => all.slice(-n));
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
  await expect.poll(() => drafts(page)).toEqual([]);
});

// A connection that breaks (contract.md, section 5, "What a client must do", and ui.md, 5.14).

// A connection that was being made has words of its own: Safari's are the TLS handshake.
const REFUSED = /ERR_CONNECTION_REFUSED|could not connect|connection|network|TLS handshake/i;
const bar = (page: Page) => page.getByRole("main").locator("[data-slot=page-bar]");

test("E1-13 reconnect after a restart @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/"), opened = await documentLoads(page);
  ben.expectErrors(REFUSED);
  await expect(page.getByText("This is the start of #general.")).toBeVisible();
  await page.waitForLoadState("networkidle");
  await server.stop();
  await send(page, "wait for me");
  await expect(message(page, "wait for me")).toContainText("Not sent.");
  await server.start();
  const three = ["one", "two", "three"];
  for (const text of three) await sanne.api("message.send", { channel: 1, text });
  await expect(texts(page)).toHaveText([...three, "wait for me"], { timeout: 15_000 });
  await expect(bar(page)).toHaveCount(0);
  await expect(message(page, "wait for me")).toContainText("Not sent.");
  await message(page, "wait for me").getByRole("button", { name: "Try again" }).click();
  await expect(page.getByText("Not sent.")).toHaveCount(0);
  await expect(texts(page)).toHaveText([...three, "wait for me"]);
  // The page shows it before the server has it.
  await expect.poll(async () => (await sanne.api("message.list", { channel: 1 })).items.map(({ text }) => text)).toEqual([...three, "wait for me"]);
  expect(await opened()).toBe(0);
});

test.describe(() => {
  const NOW = 1_773_325_800_000, MONTH = 31 * 86_400_000;
  test.use({ serve: { env: { MOOT_TEST_NOW: String(NOW) } } });

  test("E1-14 @clock a very old tab", async ({ server }) => {
    const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/", { live: true }), context = page.context();
    ben.expectErrors(REFUSED, /ERR_INTERNET_DISCONNECTED/);
    await page.clock.setFixedTime(NOW);
    await expect(box(page)).toBeVisible(); // what comes before the page is there is unread, and it opens at that
    for (let n = 1; n <= 80; n++) await sanne.api("message.send", { channel: 1, text: `number ${n}` });
    await expect(message(page, "number 80")).toBeInViewport();
    await page.waitForLoadState("networkidle");
    const opened = await documentLoads(page), told: string[] = [];
    page.on("websocket", (socket) => socket.on("framereceived", ({ payload }) => told.push((JSON.parse(String(payload)) as { type: string }).type)));
    await context.setOffline(true);
    const three = ["one", "two", "three"];
    for (const text of three) await sanne.api("message.send", { channel: 1, text });
    await server.stop();
    await server.start({ MOOT_TEST_NOW: String(NOW + MONTH) });
    await page.clock.setFixedTime(NOW + MONTH);
    await context.setOffline(false);
    await expect(message(page, "three")).toBeInViewport();
    expect((await texts(page).allTextContents()).slice(-4)).toEqual(["number 80", ...three]);
    expect(told[0]).toBe("reset");
    await expect(button(page, "Ben Okafor")).toBeVisible();
    await send(page, "Good morning"); // the stream goes on
    await sanne.api("message.send", { channel: 1, text: "Slept well?" });
    await expect(message(page, "Slept well?")).toBeVisible();
    expect(await opened()).toBe(0);
  });

  test("@clock who was taken out of the channel on the page meanwhile goes home, and is told", async ({ server }) => {
    const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "money", kind: "private" });
    await sanne.api("channel.add_member", { channel: id, user: "ben" });
    const page = await ben.open(`/c/${id}`, { live: true }), told: string[] = [];
    ben.expectErrors(REFUSED, /ERR_INTERNET_DISCONNECTED/, /404 .*message\.list/); // it can ask for the messages before it hears that the channel is not theirs
    await page.clock.setFixedTime(NOW);
    await expect(page.getByRole("main", { name: "#money" })).toBeVisible();
    await page.waitForLoadState("networkidle");
    page.on("websocket", (socket) => socket.on("framereceived", ({ payload }) => told.push((JSON.parse(String(payload)) as { type: string }).type)));
    await page.context().setOffline(true);
    await sanne.api("channel.remove_member", { channel: id, user: "ben" });
    await sanne.api("message.send", { channel: 1, text: "meanwhile" }); // the newest event is always kept
    await server.stop();
    await server.start({ MOOT_TEST_NOW: String(NOW + MONTH) });
    await page.clock.setFixedTime(NOW + MONTH);
    await page.context().setOffline(false);
    await expect(page.getByText("You’re no longer in #money.")).toBeVisible();
    await expect(page.getByRole("main", { name: "#general" })).toBeVisible();
    expect(told[0]).toBe("reset");
  });

  test("@clock what a page has missed is not read before it is there", async ({ server }) => {
    const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/", { live: true }), context = page.context();
    ben.expectErrors(REFUSED, /ERR_INTERNET_DISCONNECTED/, /500/);
    await page.clock.setFixedTime(NOW);
    const unread = async () => (await ben.api("channel.show", { channel: 1 })).me!.unread_count;
    await sanne.api("message.send", { channel: 1, text: "before" });
    await expect(message(page, "before")).toBeInViewport();
    await expect.poll(unread).toBe(0);
    await page.waitForLoadState("networkidle");
    await context.setOffline(true);
    const three = ["one", "two", "three"];
    for (const text of three) await sanne.api("message.send", { channel: 1, text });
    await server.stop();
    await server.start({ MOOT_TEST_NOW: String(NOW + MONTH) });
    let marks = 0, asked = 0;
    page.on("request", (request) => { if (request.url().endsWith("/channel.mark_read")) marks++; });
    await page.route(LIST, (route) => { asked++; return route.fulfill(SAY_NO); });
    await context.setOffline(false);
    await expect.poll(() => asked).toBeGreaterThan(1);
    // One that the stream brings stands right after the old ones, and is no reason to think that all is there.
    await sanne.api("message.send", { channel: 1, text: "four" });
    await expect(message(page, "four")).toBeInViewport();
    const before = asked;
    await expect.poll(() => asked, { timeout: 10_000 }).toBeGreaterThan(before + 1);
    expect([marks, await unread()]).toEqual([0, 4]);

    await page.unroute(LIST);
    await expect(texts(page)).toHaveText(["before", ...three, "four"], { timeout: 10_000 });
    await expect.poll(unread).toBe(0);
  });

  test("@clock who reads old messages keeps their place when the stream starts over", async ({ server }) => {
    const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/", { live: true }), context = page.context();
    ben.expectErrors(REFUSED, /ERR_INTERNET_DISCONNECTED/);
    await page.clock.setFixedTime(NOW);
    await expect(box(page)).toBeVisible(); // what comes before the page is there is unread, and it opens at that
    for (let n = 1; n <= 80; n++) await sanne.api("message.send", { channel: 1, text: `number ${n}` });
    await expect(message(page, "number 80")).toBeInViewport();
    const old = message(page, "number 10"); // not among the newest 50
    await expect(async () => { // up until it is on the screen
      if (!(await old.count())) await log(page).evaluate((el) => { el.scrollTop -= el.clientHeight / 2; });
      else await old.evaluate((el) => el.scrollIntoView({ block: "nearest" })); // it can be there just above the edge
      await expect(old).toBeInViewport({ ratio: 1, timeout: 100 });
    }).toPass({ intervals: [0] });
    await expect(message(page, "number 11")).toBeInViewport();
    await page.waitForLoadState("networkidle");
    const top = async () => (await old.boundingBox())!.y, before = await top();
    await context.setOffline(true);
    const { id } = (await sanne.api("message.list", { channel: 1, limit: 200 })).items.find(({ text }) => text === "number 10")!;
    await sanne.api("message.delete", { message_id: id + 1 });
    await sanne.api("message.send", { channel: 1, text: "meanwhile" });
    await server.stop();
    await server.start({ MOOT_TEST_NOW: String(NOW + MONTH) });
    await context.setOffline(false);
    await expect(message(page, "number 11")).toHaveCount(0);
    await expect(button(page, "1 new message")).toBeVisible();
    expect(Math.abs(await top() - before)).toBeLessThanOrEqual(1);
  });
});

test("E1-15 silent connection", async ({ server }) => {
  // Between Ben and the server. While it is `deaf` it holds on to every byte, and closes nothing.
  const ends = new Set<Socket>(), { port } = new URL(server.url);
  let deaf = false;
  const relay = createServer((near) => {
    const far = connect(Number(port), "127.0.0.1");
    for (const [from, to] of [[near, far], [far, near]] as const) {
      ends.add(from);
      from.pipe(to);
      from.on("error", () => to.destroy());
      from.on("close", () => { ends.delete(from); to.destroy(); });
      if (deaf) from.unpipe(to).pause();
      from.on("again", () => from.pipe(to));
    }
  });
  if (!server.worker) await new Promise<void>((done) => relay.listen(0, "127.0.0.1", done));
  try {
    const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await ben.open("/kit/lists");
    await page.clock.install();
    if (server.worker) {
      // Its HTTPS listener already relays the bytes, with the original Host, Origin and cookie.
      await page.goto("/");
    } else {
      const address = relay.address() as { port: number };
      // The port is in the name of the cookie, so that two moots on one machine stay apart.
      const [cookie] = await page.context().cookies(server.url);
      await page.context().addCookies([{ ...cookie!, name: `moot_session_${address.port}` }]);
      await page.goto(`http://localhost:${address.port}/test`);
    }
    await sanne.api("message.send", { channel: 1, text: "before" });
    await expect(message(page, "before")).toBeVisible();
    await page.waitForLoadState("networkidle");

    server.worker?.pause();
    deaf = true;
    for (const end of ends) end.unpipe().pause();
    await sanne.api("message.send", { channel: 1, text: "into the silence" });
    await page.clock.runFor(30_000);
    await expect(bar(page)).toHaveCount(0);
    await page.clock.runFor(5_000); // 35 s since the last sign of life: it is lost
    await expect(bar(page)).toHaveCount(0);
    await page.clock.runFor(3_000);
    await expect(bar(page)).toHaveText("Reconnecting…");
    await expect(message(page, "into the silence")).toHaveCount(0);

    server.worker?.resume();
    deaf = false;
    for (const end of ends) end.emit("again");
    await expect(async () => {
      await page.clock.runFor(1_000);
      await expect(message(page, "into the silence")).toBeVisible({ timeout: 100 });
    }).toPass();
    await expect(bar(page)).toHaveCount(0);
    await expect(texts(page)).toHaveText(["before", "into the silence"]);
    await page.close(); // before the relay, or what it asks just then is refused
  } finally {
    for (const end of ends) end.destroy();
    relay.close();
  }
});

test("a bar moves no message, and none is out of reach below it @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  for (let n = 1; n <= 48; n++) await sanne.api("message.send", { channel: 1, text: `number ${n}` });
  sanne.expectErrors(REFUSED);
  await page.goto("/c/1");
  const log = page.getByRole("log"), top = async (text: string) => (await message(page, text).boundingBox())!.y;
  await expect(message(page, "number 48")).toBeInViewport();
  const last = await top("number 48");
  await log.evaluate((el) => { el.scrollTop -= 450; });
  await expect(button(page, "Jump to latest")).toBeVisible();
  const middle = await top("number 20");
  await server.stop();
  await expect(bar(page)).toBeVisible();
  await expect.poll(async () => Math.abs(await top("number 20") - middle)).toBeLessThanOrEqual(1);
  await button(page, "Jump to latest").click();
  await expect.poll(async () => Math.abs(await top("number 48") - last)).toBeLessThanOrEqual(1);
  await toStart(page);
  const { y, height } = (await bar(page).boundingBox())!;
  expect(await log.evaluate((el) => el.getBoundingClientRect().top + el.clientTop)).toBe(y + height);
  await log.evaluate((el) => { el.scrollTop = 200; });
  await expect(button(page, "Jump to latest")).toBeVisible();
  const reading = page.getByRole("article").nth(12), text = (await reading.locator("[data-slot=message-text]").textContent())!, before = await top(text);
  await server.start();
  await page.evaluate(() => dispatchEvent(new Event("online"))); // it tries at once: by itself that can be 8 s away
  await expect(bar(page)).toHaveCount(0);
  await expect.poll(async () => Math.abs(await top(text) - before)).toBeLessThanOrEqual(1);
});

test("after 30 seconds the bar says when it tries again, and one can do it at once @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  sanne.expectErrors(REFUSED);
  await page.clock.install();
  await page.goto("/c/1/people");
  const pane = page.getByRole("complementary"), now = button(page, "Try now");
  await expect(pane.getByRole("list", { name: "People" }).getByRole("listitem")).toHaveCount(1);
  await page.waitForLoadState("networkidle");
  await server.stop();
  await expect(bar(page)).toHaveText("Reconnecting…");
  await expect(async () => {
    await page.clock.runFor(5_000);
    await expect(bar(page)).toHaveText(/^Can’t reach moot. Trying again in \d+ s.Try now$/, { timeout: 200 });
  }).toPass();
  // In a wide window it says so once. In a narrow one the pane lies over the conversation, and so it is in there.
  await expect(now).toHaveCount(1);
  await page.setViewportSize({ width: 900, height: 900 });
  await expect(pane.getByText("Can’t reach moot.")).toBeVisible();
  await page.setViewportSize({ width: 1440, height: 900 });

  await now.focus();
  await page.keyboard.press("Enter"); // in vain: the button stays, with the focus
  await expect(bar(page)).toHaveText(/^Can’t reach moot. Trying again in 1 s.Try now$/);
  await expect(now).toBeFocused();
  await server.start();
  await page.keyboard.press("Enter");
  await expect(bar(page)).toHaveCount(0);
  await expect(page.getByRole("main")).toBeFocused();
});

test("the bar is there when moot was updated, and Reload brings the new app", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/kit/lists");
  await page.route("**/api/v1/client.boot", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()) as object, version: "0.0.1" } });
  }, { times: 1 });
  await page.goto("/");
  await expect(bar(page)).toHaveText("moot was updated.Reload");
  await expect(bar(page)).toHaveRole("status");
  const opened = await documentLoads(page);
  await button(page, "Reload").click();
  await expect.poll(opened).toBe(1);
  await expect(page.getByText("This is the start of #general.")).toBeVisible();
  await expect(bar(page)).toHaveCount(0);
});

// Sanne's tab is open while her session ends, and Ben signs in to the same browser. With `asleep` the tab is not told of it.
for (const asleep of [false, true]) test(`a tab goes to whoever has signed in since, ${asleep ? "also when it slept through that" : "at once"}`, async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const channel = await sanne.api("channel.create", { kind: "private", name: "hers-alone" });
  const page = await sanne.open("/kit/lists"), context = page.context();
  sanne.expectErrors(/401/);
  let gone = false, cut = () => {};
  await page.routeWebSocket("**/api/v1/events*", (ws) => {
    if (gone) return void ws.close({ code: 1001 });
    ws.connectToServer();
    cut = () => void ws.close({ code: 1001 });
  });
  if (asleep) await page.addInitScript(() => window.addEventListener("storage", (event) => event.stopImmediatePropagation(), true));
  await page.goto(`/c/${channel.id}`);
  const box = page.getByRole("textbox", { name: "Message #hers-alone" });
  await box.fill("Only for Sanne’s eyes");
  await page.waitForLoadState("networkidle");
  gone = true;
  cut();
  await context.clearCookies();
  await signIn(context, server, ben);
  let asked = 0;
  page.on("request", (request) => { if (request.isNavigationRequest()) asked++; });
  // Playwright cannot look at a page that is on its way out, so it writes down itself whether there was still something to see.
  await page.evaluate(() => window.addEventListener("beforeunload", () => localStorage.setItem("test.seen", String(document.body.checkVisibility()))));
  const opened = await documentLoads(page), second = await context.newPage();
  await second.goto("/");
  await expect(button(second, "Ben Okafor")).toBeVisible();

  gone = false;
  await expect.poll(opened, { timeout: 10_000 }).toBe(1);
  await expect(button(page, "Ben Okafor")).toBeVisible();
  await expect(button(page, "Sanne de Vries")).toHaveCount(0);
  await expect(page.getByText("hers-alone")).toHaveCount(0);
  await expect(page.getByText("Only for Sanne’s eyes")).toHaveCount(0);
  expect(await drafts(page)).toEqual([]);
  expect(await page.evaluate(() => localStorage.getItem("test.seen"))).toBe("false"); // the new page can take a while to come
  expect(asked).toBe(1); // a second reload breaks off the first
});
