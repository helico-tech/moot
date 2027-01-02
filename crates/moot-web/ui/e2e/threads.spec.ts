import type { Page } from "@playwright/test";
import { box, message } from "./chat";
import { expect, test } from "./fixtures";
import type { Person } from "./person";

// Answers beside their question: docs/design/ui.md, 5.7 and section 6, "Threads".

const pane = (page: Page) => page.getByRole("complementary", { name: "Thread in #general" });
const field = (page: Page) => pane(page).getByRole("textbox", { name: "Reply in thread" });
const inPane = (page: Page) => pane(page).locator("[data-slot=message-text]");
/** What stands below a message of the channel: "2 replies". */
const line = (page: Page, text: string) => page.getByRole("main").getByRole("article").filter({ hasText: text }).getByRole("button", { name: /\d repl(y|ies)/ });
const say = async (who: Person, text: string, thread?: number) => (await who.api("message.send", { channel: 1, text, thread_id: thread })).id;
const row = (page: Page, name: string) => page.getByRole("navigation").getByRole("link", { name, exact: true });

test("E2-01 thread @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await say(ben, "Where is the van?");
  const hers = await sanne.open("/c/1"), his = await ben.open("/c/1");
  await message(hers, "Where is the van?").hover();
  await hers.getByRole("button", { name: "Reply in thread to Ben Okafor’s message" }).click();
  await expect(field(hers)).toBeFocused();
  await expect(pane(hers).getByRole("separator", { name: "No replies yet" })).toBeVisible();
  await field(hers).pressSequentially("At the back door.");
  await field(hers).press("Enter");
  await expect(inPane(hers)).toHaveText(["Where is the van?", "At the back door."]);

  await expect(line(his, "Where is the van?")).toHaveAccessibleName(/^1 reply/);
  await expect(his.getByRole("main").getByText("At the back door.")).toHaveCount(0);
  await line(his, "Where is the van?").click();
  await expect(his).toHaveURL(server.at("/c/1/t/1"));
  await expect(inPane(his)).toHaveText(["Where is the van?", "At the back door."]);

  await field(hers).pressSequentially("The keys are inside.");
  await field(hers).press("Enter");
  await expect(inPane(his)).toHaveText(["Where is the van?", "At the back door.", "The keys are inside."]);
  await expect(line(his, "Where is the van?")).toHaveAccessibleName(/^2 replies/);
  await expect(pane(his).getByRole("separator", { name: "2 replies" })).toBeVisible();

  await his.reload();
  await expect(inPane(his)).toHaveText(["Where is the van?", "At the back door.", "The keys are inside."]);
  await expect(field(his)).toBeFocused();
  await pane(his).getByRole("button", { name: "Close" }).click();
  await expect(his).toHaveURL(server.at("/c/1"));
});

test("E2-08 deleted root", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  ben.expectErrors(/404/);
  await say(sanne, "Lunch at one?");
  const [first, second] = [await say(ben, "Yes!", 1), await say(ben, "Where?", 1)];
  const his = await ben.open("/c/1/t/1"), hers = await sanne.open("/c/1");
  await expect(inPane(his)).toHaveText(["Lunch at one?", "Yes!", "Where?"]);
  await message(hers, "Lunch at one?").hover();
  await hers.getByRole("button", { name: "More about your message" }).click();
  await hers.getByRole("menuitem", { name: "Delete" }).click();
  await hers.getByRole("button", { name: "Delete" }).click();

  await expect(pane(his).getByText("This message was deleted.")).toBeVisible();
  await expect(inPane(his)).toHaveText(["Yes!", "Where?"]);
  for (const page of [his, hers]) await expect(line(page, "This message was deleted.")).toHaveAccessibleName(/^2 replies/);
  // It goes on without it.
  await field(his).fill("At the soup place.");
  await field(his).press("Enter");
  await expect(line(hers, "This message was deleted.")).toHaveAccessibleName(/^3 replies/);
  await line(hers, "This message was deleted.").click();
  await expect(inPane(hers)).toHaveText(["Yes!", "Where?", "At the soup place."]);

  // And goes with its last reply, for who reads it too.
  for (const message_id of [first, second, second + 1]) await ben.api("message.delete", { message_id });
  for (const page of [his, hers]) {
    await expect(pane(page)).toHaveCount(0);
    await expect(page.getByText("That message is gone.")).toBeVisible();
    await expect(page.getByText("This message was deleted.")).toHaveCount(0);
  }
  await his.goto("/c/1/t/1");
  await expect(his.getByText("That message is gone.")).toBeVisible();
  await expect(his).toHaveURL(server.at("/c/1"));
});

test("a thread that closes with its message leaves what was written in it in the channel’s box", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/login");
  const id = await say(ben, "Is it true?");
  await page.goto(`/c/1/t/${id}`);
  // One that did not get through, and one that is half written.
  await page.route("**/message.send", (route) => route.abort());
  sanne.expectErrors(/message\.send/);
  await field(page).fill("I think so.");
  await field(page).press("Enter");
  await expect(pane(page).getByText("Not sent.")).toBeVisible();
  await box(page).fill("a draft");
  await field(page).fill("But ask Daa");
  await ben.api("message.delete", { message_id: id });
  await expect(page.getByText("That message is gone.")).toBeVisible();
  await expect(pane(page)).toHaveCount(0);
  await expect(box(page)).toHaveValue("a draft\n\nI think so.\n\nBut ask Daa");
  await expect(box(page)).toBeFocused();
  await page.keyboard.type("n");
  await page.reload();
  await expect(box(page)).toHaveValue("a draft\n\nI think so.\n\nBut ask Daan");
  expect(await page.evaluate(() => Object.keys(localStorage).filter((key) => /draft|unsent/.test(key)))).toEqual(["moot.1.draft.1"]);

  // An edit of the message itself goes the same way, through the box of the thread.
  await page.unroute("**/message.send");
  await box(page).fill("");
  const hers = await say(sanne, "Lunch at one?");
  await page.goto(`/c/1/t/${hers}`);
  await pane(page).getByRole("article").first().focus();
  await page.keyboard.press("e");
  await page.getByRole("textbox", { name: "Edit message" }).fill("Lunch at two?");
  await sanne.api("message.delete", { message_id: hers });
  await expect(pane(page)).toHaveCount(0);
  await expect(box(page)).toHaveValue("Lunch at two?");
});

test("a reply that comes while one is asked whether to delete the message keeps its thread", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  for (const text of ["Lunch at one?", "Dinner at eight?"]) await say(sanne, text);
  const hers = await sanne.open("/c/1");
  const ask = async (within: Page | ReturnType<typeof pane>, text: string) => {
    await within.getByRole("article").filter({ hasText: text }).hover();
    await within.getByRole("button", { name: "More about your message" }).click();
    await hers.getByRole("menuitem", { name: "Delete" }).click();
  };
  await ask(hers, "Lunch at one?");
  await say(ben, "Yes!", 1);
  await expect(hers.locator("main").getByText("1 reply")).toBeVisible(); // behind the question, where it has no role
  await hers.getByRole("button", { name: "Delete" }).click();
  await expect(hers.getByRole("dialog")).toHaveCount(0);
  await expect(line(hers, "This message was deleted.")).toHaveAccessibleName(/^1 reply/);

  // And in the pane, which stays open.
  await hers.goto("/c/1/t/2");
  await ask(pane(hers), "Dinner at eight?");
  await say(ben, "Gladly", 2);
  await expect(hers.locator("aside [data-slot=message-text]").last()).toHaveText("Gladly");
  await hers.getByRole("button", { name: "Delete" }).click();
  await expect(pane(hers).getByText("This message was deleted.")).toBeVisible();
  await expect(line(hers, "This message was deleted.")).toHaveCount(2);
  await expect(inPane(hers)).toHaveText(["Gladly"]);
});

test("a thread that does not load says so, and Try again shows it", async ({ server }) => {
  const sanne = await server.setup();
  sanne.expectErrors(/500/);
  await say(sanne, "A question");
  await say(sanne, "An answer", 1);
  const page = await sanne.open("/c/1");
  await page.route("**/api/v1/message.list", (route) => (route.request().postDataJSON().thread_id === 1 ? route.fulfill({ status: 500 }) : route.continue()));
  await line(page, "A question").click();
  await expect(pane(page).getByRole("heading", { name: "Can’t load this thread" })).toBeVisible();
  await page.unrouteAll();
  await pane(page).getByRole("button", { name: "Try again" }).click();
  await expect(inPane(page)).toHaveText(["A question", "An answer"]);
});

test("E2-09 phone thread @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  for (let n = 1; n <= 60; n++) await say(sanne, `number ${n}`);
  await say(sanne, "a reply", 30);
  await ben.api("channel.mark_read", { channel: 1 });
  const his = await ben.open("/c/1", { size: "phone" }), log = his.getByRole("main").getByRole("log");
  await expect(message(his, "number 60")).toBeInViewport();
  await expect(async () => {
    await log.evaluate((el) => { el.scrollTop -= el.clientHeight / 2; });
    await expect(line(his, "number 30")).toBeInViewport({ timeout: 100 });
  }).toPass({ intervals: [100] });
  const at = async () => (await message(his, "number 30").boundingBox())!.y;
  // Half of it is above the edge: the way back must not pull it into view.
  await log.evaluate((el) => { const row = [...el.querySelectorAll("article")].find((one) => one.textContent!.includes("number 30"))!; el.scrollTop += row.getBoundingClientRect().top - el.getBoundingClientRect().top + 20; });
  await expect(line(his, "number 30")).toBeInViewport();
  const before = await at();
  await line(his, "number 30").tap();

  await expect(inPane(his)).toHaveText(["number 30", "a reply"]);
  const { width, height } = (await pane(his).boundingBox())!;
  expect([width, height]).toEqual([his.viewportSize()!.width, his.viewportSize()!.height]);
  await field(his).fill("on the phone");
  await pane(his).getByRole("button", { name: "Send to thread" }).tap();
  await expect(inPane(his)).toHaveText(["number 30", "a reply", "on the phone"]);
  await expect.poll(async () => (await sanne.api("message.list", { channel: 1, thread_id: 30 })).count).toBe(2);
  await pane(his).getByRole("button", { name: "Back to #general" }).tap();
  await expect(pane(his)).toHaveCount(0);
  await expect(line(his, "number 30")).toHaveAccessibleName(/^2 replies/);
  expect(Math.abs(await at() - before)).toBeLessThanOrEqual(2);
});

test("with the keyboard: T opens it, Esc closes it, and the message has the focus again", async ({ server }) => {
  const sanne = await server.setup();
  for (const text of ["one", "two", "three"]) await say(sanne, text);
  const page = await sanne.open("/c/1");
  await expect(message(page, "three")).toBeInViewport(); // the box is there before them
  await expect(box(page)).toBeFocused();
  await page.keyboard.press("Shift+F6");
  await page.keyboard.press("ArrowUp");
  await expect(message(page, "two")).toBeFocused();
  await page.keyboard.press("t");
  await expect(field(page)).toBeFocused();
  // What is typed stays with its thread, and is not that of the channel.
  await page.keyboard.type("half a reply");
  await page.keyboard.press("Escape");
  await expect(pane(page)).toHaveCount(0);
  await expect(page.getByRole("main").getByRole("article").filter({ hasText: "two" })).toBeFocused();
  await expect(box(page)).toHaveValue("");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("t");
  await expect(inPane(page)).toHaveText(["one"]);
  await expect(field(page)).toHaveValue("");
  await page.goto("/c/1/t/2");
  await expect(field(page)).toHaveValue("half a reply");
  await page.keyboard.press("Enter");
  await expect(inPane(page)).toHaveText(["two", "half a reply"]);
  // The list is one stop: Tab goes from a message to its own thread, and not through those of the others.
  await say(sanne, "a reply", 3);
  await expect(line(page, "two")).toHaveAttribute("tabindex", "-1");
  await page.getByRole("main").getByRole("article").filter({ hasText: "two" }).focus();
  await expect(line(page, "two")).toHaveAttribute("tabindex", "0");
  await expect(line(page, "three")).toHaveAttribute("tabindex", "-1");
  await field(page).focus();
  // In the thread there is no way into itself.
  await page.keyboard.press("ArrowUp"); // edits the last one
  await expect(pane(page).getByRole("textbox", { name: "Edit message" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(pane(page)).toBeVisible();
  await pane(page).getByRole("article").last().hover();
  await expect(pane(page).getByRole("button", { name: "More about your message" })).toBeVisible();
  await expect(pane(page).getByRole("button", { name: /^Reply in thread/ })).toHaveCount(0);
});

test("new replies: who is in the thread is told, and led to them", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cara = await server.join("cara", "Cara Lind");
  await sanne.api("channel.create", { name: "random" });
  const roots = [await say(sanne, "The first question"), await say(sanne, "The second question")];
  await say(ben, "Not a question");
  for (const who of [sanne, cara]) await who.api("channel.mark_read", { channel: 1 });
  const hers = await sanne.open("/c/random"), caras = await cara.open("/channels");
  for (const root of roots) await say(ben, `About ${root}`, root);
  await expect(row(hers, "general, 2 new for you")).toBeVisible();
  // For Cara there is nothing: a reply makes no channel unread.
  await expect.poll(async () => (await cara.api("channel.show", { channel: 1 })).me).toMatchObject({ unread_count: 0, mention_count: 0, unread_thread_ids: [] });
  await expect(row(caras, "general")).toBeVisible();

  await row(hers, "general, 2 new for you").click();
  await expect(row(hers, "general")).toBeVisible(); // read, and the threads are still named
  const news = hers.getByRole("main").getByRole("button", { name: /^New replies/ });
  await expect(news).toHaveText("New replies in 2 threads");
  await expect(line(hers, "The first question")).toHaveAccessibleName(/^1 reply ?, new/);
  await news.click();
  await expect(inPane(hers)).toHaveText(["The first question", "About 1"]);
  await expect(news).toHaveText("New replies in a thread");
  await expect(line(hers, "The first question")).toHaveAccessibleName(/^1 reply ?Last/);
  await news.click();
  await expect(inPane(hers)).toHaveText(["The second question", "About 2"]);
  await expect(news).toHaveCount(0);

  // What comes into the open thread is seen at once, and one that is closed is named.
  await say(ben, "More about 2", roots[1]);
  await expect(inPane(hers).last()).toHaveText("More about 2");
  await expect(news).toHaveCount(0);
  await say(ben, "More about 1", roots[0]);
  await expect(news).toHaveText("New replies in a thread");
  await expect.poll(async () => (await sanne.api("channel.show", { channel: 1 })).me!.mention_count).toBe(0);
  // One step back is the channel, however many threads were opened.
  await hers.goBack();
  await expect(hers).toHaveURL(server.at("/c/1"));
});

test("a reply that is read in its thread is read, also where the thread lies over the channel", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await say(sanne, "A question");
  const hers = await sanne.open("/c/1/t/1");
  await hers.setViewportSize({ width: 900, height: 900 });
  await expect(field(hers)).toBeVisible();
  await say(ben, "An answer", 1);
  await expect(inPane(hers)).toHaveText(["A question", "An answer"]);
  await expect.poll(async () => (await sanne.api("channel.show", { channel: 1 })).me!.mention_count).toBe(0);
  // With something else new in the channel it is not all read.
  await say(ben, "Another matter");
  await say(ben, "And an answer", 1);
  await expect(inPane(hers)).toHaveText(["A question", "An answer", "And an answer"]);
  await expect(row(hers, "general, 1 new for you")).toBeVisible();
  await pane(hers).getByRole("button", { name: "Back to #general" }).click();
  await expect(row(hers, "general")).toBeVisible();
});

test("a long thread opens at its newest reply, and an address at the one it names", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await say(sanne, "The question");
  for (let n = 1; n <= 120; n++) await say(ben, `reply ${n}`, 1);
  const hers = await sanne.open("/c/1"), log = pane(hers).getByRole("log");
  await line(hers, "The question").click();
  await expect(inPane(hers).last()).toHaveText("reply 120");
  await expect(inPane(hers).last()).toBeInViewport();
  await expect(async () => {
    await log.evaluate((el) => { el.scrollTop = 0; });
    await expect(pane(hers).getByRole("separator", { name: "120 replies" })).toBeInViewport({ timeout: 100 });
  }).toPass({ intervals: [0] });
  await expect(inPane(hers).first()).toHaveText("The question");
  await say(ben, "reply 121", 1);
  await pane(hers).getByRole("button", { name: "1 new message" }).click();
  await expect(inPane(hers).last()).toHaveText("reply 121");
  await expect(inPane(hers).last()).toBeInViewport();

  // The id of a reply leads to its thread. The channel shows the message that the thread hangs on.
  await hers.goto("/c/1/t/40?m=40");
  await expect(hers).toHaveURL(server.at("/c/1/t/1?m=40"));
  await expect(pane(hers).getByText("reply 39", { exact: true })).toBeInViewport();
  await expect(hers.getByRole("main").getByText("The question")).toBeInViewport();
  await expect(hers.getByText("That message is gone.")).toHaveCount(0);
  await pane(hers).getByRole("link", { name: "#general" }).click();
  await expect(pane(hers)).toHaveCount(0);
  await expect(hers).toHaveURL(server.at("/c/1?m=1"));
});

test("a reply that does not get through waits in its thread", async ({ server }) => {
  const sanne = await server.setup();
  sanne.expectErrors(/500/);
  await say(sanne, "A question");
  const page = await sanne.open("/c/1/t/1");
  await page.route("**/api/v1/message.send", (route) => route.fulfill({ status: 500 }));
  await field(page).fill("An answer");
  await field(page).press("Enter");
  await expect(pane(page).getByText("Not sent.")).toBeVisible();
  await expect(page.getByRole("main").getByText("An answer")).toHaveCount(0);
  await page.unrouteAll();
  await page.reload();
  await pane(page).getByRole("button", { name: "Try again" }).click();
  await expect(pane(page).getByText("Not sent.")).toHaveCount(0);
  await expect(line(page, "A question")).toHaveAccessibleName(/^1 reply/);
});

test("who is not in the channel can read a thread, and join to answer", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const { id: channel } = await sanne.api("channel.create", { name: "plans" });
  const { id } = await sanne.api("message.send", { channel, text: "A plan" });
  await sanne.api("message.send", { channel, text: "A better one", thread_id: id });
  const his = await ben.open(`/c/${channel}`), aside = his.getByRole("complementary", { name: "Thread in #plans" });
  await line(his, "A plan").click();
  await expect(aside.getByText("A better one")).toBeVisible();
  // No event tells him of this one, and joining does.
  await sanne.api("message.send", { channel, text: "The best one", thread_id: id });
  await expect(aside.getByRole("textbox")).toHaveCount(0);
  // Beside the button of the channel it says what it is for, and is not a second primary one. Where it is alone it is that.
  const joins = aside.getByRole("button", { name: "Join channel to reply" }), look = () => joins.evaluate((el) => getComputedStyle(el).backgroundColor);
  await expect(joins).toHaveText("Join channel to reply");
  const primary = await his.getByRole("main").getByRole("button", { name: "Join channel", exact: true }).evaluate((el) => getComputedStyle(el).backgroundColor);
  expect(await look()).not.toBe(primary);
  await his.setViewportSize({ width: 900, height: 900 });
  await expect.poll(look).toBe(primary);
  await his.setViewportSize({ width: 1440, height: 900 });
  await joins.click();
  await expect(aside.getByText("The best one")).toBeVisible();
  await expect(line(his, "A plan")).toHaveAccessibleName(/^2 replies/);
  await aside.getByRole("textbox", { name: "Reply in thread" }).fill("I am in");
  await his.keyboard.press("Enter");
  await expect(line(his, "A plan")).toHaveAccessibleName(/^3 replies/);
});

test("a thread in a direct message, with reactions and the profile of who answered", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const { id: channel } = await sanne.api("dm.open", { users: ["ben"] });
  const { id } = await sanne.api("message.send", { channel, text: "Coffee?" });
  const hers = await sanne.open(`/c/${channel}`), aside = hers.getByRole("complementary", { name: "Thread in Ben Okafor" });
  // Each reply is for the other one, as everything here is.
  await ben.api("message.send", { channel, text: "Gladly", thread_id: id });
  await line(hers, "Coffee?").click();
  await expect(aside.locator("[data-slot=message-text]")).toHaveText(["Coffee?", "Gladly"]);

  // A reaction to the message that it hangs on is in both places, and one to a reply in the thread.
  const pressed = (on: Page | ReturnType<typeof pane>) => on.getByRole("button", { name: /^👍 1/ });
  await aside.getByRole("article").first().focus();
  await hers.keyboard.press("r");
  await hers.getByRole("group", { name: "Recent" }).getByRole("option", { name: "thumbs up" }).click();
  await expect(pressed(hers.getByRole("main"))).toHaveCount(1);
  await expect(pressed(aside)).toHaveCount(1);
  await ben.api("message.react", { message_id: id + 1, emoji: "👍" });
  await expect(pressed(aside)).toHaveCount(2);
  await expect(pressed(hers.getByRole("main"))).toHaveCount(1);

  // Who answered: in place of the thread, and it closes to the conversation.
  await aside.getByRole("button", { name: "Ben Okafor", exact: true }).click();
  const profile = hers.getByRole("complementary", { name: "Profile" });
  await expect(profile.getByText("@ben")).toBeVisible();
  await profile.getByRole("button", { name: "Close" }).click();
  await expect(hers).toHaveURL(server.at(`/c/${channel}`));
});

test("an edit in the channel and one in its thread: Esc closes the one with the focus, and what is typed in the other stays", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const root = await say(sanne, "one"), reply = await say(sanne, "two", root);
  const page = await sanne.open("/c/1/t/1"), main = page.getByRole("main"), editor = (on: ReturnType<typeof pane>) => on.getByRole("textbox", { name: "Edit message" });
  const change = async (on: ReturnType<typeof pane>, text: string) => {
    const one = on.getByRole("article").filter({ hasText: text }).last();
    await one.focus();
    await page.keyboard.press("e");
    await editor(on).pressSequentially(" more");
  };
  await expect(inPane(page)).toHaveText(["one", "two"]);
  await change(main, "one");
  await change(pane(page), "two");
  await page.keyboard.press("Escape");
  await expect(editor(pane(page))).toHaveCount(0);
  await expect(editor(main)).toHaveValue("one more");
  await page.keyboard.press("Escape");
  await expect(editor(main)).toHaveCount(0);
  await expect(pane(page)).toBeVisible();

  // The message that the thread hangs on can be changed there too. And what somebody was changing when it went is in the box below.
  await pane(page).getByRole("article").first().focus();
  await page.keyboard.press("e");
  await editor(pane(page)).fill("one!");
  await page.keyboard.press("Enter");
  for (const on of [main, pane(page)]) await expect(on.getByRole("article").first()).toContainText("one! (edited)");
  await change(pane(page), "two");
  await sanne.api("message.delete", { message_id: reply });
  await expect(field(page)).toHaveValue("two more");
  await expect(box(page)).toHaveValue("");
  await say(ben, "three", root);
  await expect(inPane(page)).toHaveText(["one! (edited)", "three"]);
});
