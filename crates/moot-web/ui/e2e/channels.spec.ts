import type { Page } from "@playwright/test";
import { box, send, texts } from "./chat";
import { expect, test } from "./fixtures";
import { MIA, Person, PRIYA } from "./person";

// Public channels: make, find, join, leave and archive one (ui.md, 5.3, 5.9 and 5.10).

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const dialog = (page: Page) => page.getByRole("dialog");
const field = (page: Page, name: string) => dialog(page).getByRole("textbox", { name });
const chat = (page: Page, name: string) => page.getByRole("main", { name: `#${name}` });
const nothing = (page: Page) => page.getByRole("heading", { name: "There’s nothing here for you", level: 1 });
/** Your channels, and what stands below them. */
const mine = (page: Page) => page.getByRole("group", { name: "Channels", exact: true }).getByRole("listitem").locator("[aria-hidden] > .truncate");
/** The rows on the page of all channels. */
const row = (page: Page, name: string) => page.getByRole("main").getByRole("listitem").filter({ has: page.getByTitle(name, { exact: true }) });
const names = (page: Page) => page.getByRole("main").getByRole("list", { name: "Channels" }).getByRole("listitem").getByRole("link").locator("span[title].font-medium");
const header = (page: Page) => page.getByRole("main").locator("[data-slot=page-header]");
const newChannel = (page: Page) => page.getByRole("navigation").getByRole("button", { name: "New channel" }).click();
const inMenu = async (page: Page, item: string) => {
  await page.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menuitem", { name: item }).click();
};
const items = (page: Page) => page.getByRole("menu").getByRole("menuitem");

test("E1-07 a channel that somebody makes, and somebody else finds @webkit", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await mia.open("/"), his = await ben.open("/");
  await expect(mine(his)).toHaveText(["general", "Browse channels", "Invite people"]);
  await newChannel(page);
  await expect(field(page, "Name")).toBeFocused();
  await page.keyboard.type("# Plans 2027");
  await expect(field(page, "Name")).toHaveValue("plans-2027");
  await field(page, "Name").fill("plans");
  await field(page, "Topic (optional)").fill("What we do next");
  await page.keyboard.press("Enter");
  await expect(box(page, "plans")).toBeFocused();
  await expect(page).toHaveURL(/\/c\/\d+$/);
  await expect(page).toHaveTitle("#plans · Test");
  await expect(header(page)).toContainText("What we do next");
  await expect(mine(page)).toHaveText(["general", "plans", "Browse channels", "Invite people"]);
  await button(page, "1 person").click();
  const members = page.getByRole("complementary", { name: "People in #plans" }).getByRole("list", { name: "People" }).getByRole("listitem");
  await expect(members).toHaveText([/Mia Larsen/]);

  // Ben has the page of all channels open before he looks for it, and in another tab only the list beside a conversation.
  const tab = await ben.open("/");
  await his.getByRole("navigation").getByRole("link", { name: "Browse channels" }).click();
  await expect(his).toHaveURL("/channels");
  await expect(row(his, "general")).toContainText("Joined");
  await expect(row(his, "plans")).toContainText("1 person · What we do next");
  await row(his, "plans").getByRole("button", { name: "Join" }).click();
  await expect(row(his, "plans")).toContainText("Joined");
  await expect(row(his, "plans")).toContainText("2 people");
  await expect(row(his, "plans").getByRole("link")).toBeFocused(); // what was pressed is gone
  for (const where of [his, tab]) await expect(mine(where)).toHaveText(["general", "plans", "Browse channels", "Invite people"]);
  await expect(members).toHaveText([/Ben Okafor/, /Mia Larsen/]);
  await expect(button(page, "2 people")).toBeVisible();
  await page.keyboard.press("Escape");

  // Another name and another topic, seen by everyone at once.
  await his.keyboard.press("Enter");
  await expect(chat(his, "plans")).toBeVisible();
  await inMenu(page, "Edit channel");
  await expect(field(page, "Name")).toHaveValue("plans");
  await field(page, "Name").fill("Big plans");
  await field(page, "Topic (optional)").fill("");
  await button(page, "Save").click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(chat(his, "big-plans")).toBeVisible();
  await expect(his.getByText("What we do next")).toHaveCount(0);
  await expect(mine(tab)).toHaveText(["big-plans", "general", "Browse channels", "Invite people"]);
});

test("a channel that one joins from the page of all channels has every message, and so have its threads", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await mia.api("channel.create", { name: "plans" });
  const say = (text: string, thread?: number) => mia.api("message.send", { channel: id, text, thread });
  const root = (await say("one")).id;
  await say("first reply", root);
  const page = await ben.open(`/c/${id}/t/${root}`), pane = page.getByRole("complementary", { name: "Thread in #plans" });
  const inList = chat(page, "plans").locator("[data-slot=message-text]"), inPane = pane.locator("[data-slot=message-text]");
  await expect(inList).toHaveText(["one"]);
  await expect(inPane).toHaveText(["one", "first reply"]);
  await pane.getByRole("button", { name: "Close" }).click();
  await page.getByRole("navigation").getByRole("link", { name: "Browse channels" }).click();
  await expect(row(page, "plans")).toBeVisible();
  // No event tells him of these.
  await say("two");
  await say("second reply", root);
  await row(page, "plans").getByRole("button", { name: "Join" }).click();
  await expect(row(page, "plans")).toContainText("Joined");
  // And of these one does, while he is still here.
  await say("third reply", root);
  await say("three");
  const link = page.getByRole("navigation").getByRole("link", { name: /^plans/ });
  await expect(link).toHaveAccessibleName(/unread/);
  await link.click();
  await expect(inList).toHaveText(["one", "two", "three"]);
  await chat(page, "plans").getByRole("button", { name: /^3 replies/ }).click();
  await expect(inPane).toHaveText(["one", "first reply", "second reply", "third reply"]);
});

test("a channel that one joins and leaves at once has every message", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await mia.api("channel.create", { name: "plans" });
  const say = (text: string, thread?: number) => mia.api("message.send", { channel: id, text, thread });
  const root = (await say("one")).id;
  await say("first reply", root);
  const page = await ben.open(`/c/${id}/t/${root}`), pane = page.getByRole("complementary", { name: "Thread in #plans" });
  const inList = chat(page, "plans").locator("[data-slot=message-text]"), inPane = pane.locator("[data-slot=message-text]");
  await expect(inList).toHaveText(["one"]);
  await expect(inPane).toHaveText(["one", "first reply"]);
  // No event tells him of these.
  await say("two");
  await say("second reply", root);
  const late = Promise.withResolvers<void>();
  let asked = 0;
  await page.route("**/api/v1/message.list", async (route) => {
    if ((route.request().postDataJSON() as { channel: number }).channel === id) { asked++; await late.promise; }
    await route.continue().catch(() => {}); // when nobody waits for it any more
  });
  await button(page, "Join channel").click();
  await expect.poll(() => asked).toBe(2);
  const nav = page.getByRole("navigation"), link = nav.getByRole("link", { name: /^plans/ });
  await say("three"); // before he leaves
  await expect(inList.last()).toHaveText("three");
  await nav.getByRole("link", { name: /^general/ }).click();
  await expect(chat(page, "general")).toBeVisible();
  await say("third reply", root); // and after it
  await say("four");
  await expect(link).toHaveAccessibleName(/unread/);
  late.resolve();
  await link.click();
  await expect(inList).toHaveText(["one", "two", "three", "four"]);
  await chat(page, "plans").getByRole("button", { name: /^3 replies/ }).click();
  await expect(inPane).toHaveText(["one", "first reply", "second reply", "third reply"]);
});

test("E1-09 rename, topic, archive", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await mia.api("channel.create", { name: "plans" });
  await ben.api("channel.join", { channel: id });
  const page = await mia.open(`/c/${id}`), his = await ben.open(`/c/${id}`), archived = his.getByText("This channel is archived. Nobody can write here.");
  await expect(box(his, "plans")).toBeFocused();
  await his.keyboard.type("Before I forget");
  await inMenu(page, "Edit channel");
  await field(page, "Name").fill("ideas");
  await field(page, "Topic (optional)").fill("What we could do");
  await button(page, "Save").click();
  await expect(chat(his, "ideas")).toBeVisible();
  await expect(header(his)).toContainText("What we could do");
  await expect(box(his, "ideas")).toBeFocused();

  await inMenu(page, "Archive channel");
  await page.getByRole("alertdialog").getByRole("button", { name: "Archive" }).click();
  for (const where of [page, his]) await expect(chat(where, "ideas")).toContainText("This channel is archived. Nobody can write here.");
  for (const where of [page, his]) await expect(where.getByRole("textbox")).toHaveCount(0);

  // The box returns, with what he was writing.
  await button(page, "Bring it back").click();
  await expect(box(page, "ideas")).toBeFocused();
  await expect(archived).toHaveCount(0);
  await expect(box(his, "ideas")).toHaveValue("Before I forget");
  await box(his, "ideas").focus();
  await send(his, ": the summer fair");
  for (const where of [page, his]) await expect(texts(where)).toHaveText(["Before I forget: the summer fair"]);
});

test("the page of all channels is live, also of those one is not in", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cleo = await server.join("cleo", "Cleo Marsh"), page = await ben.open("/channels");
  await expect(names(page)).toHaveText(["general"]);
  const { id } = await mia.api("channel.create", { name: "plans" });
  await expect(row(page, "plans")).toContainText("1 person");
  await cleo.api("channel.join", { channel: id }); // only its own people hear that: here it shows with the next change
  await cleo.api("channel.update", { channel: id, name: "ideas", topic: "Say it here" });
  await expect(row(page, "ideas")).toContainText("2 people · Say it here");
  await mia.api("channel.archive", { channel: id });
  await expect(names(page)).toHaveText(["general"]);
  await mia.api("channel.unarchive", { channel: id });
  await expect(names(page)).toHaveText(["general", "ideas"]);
});

test("a channel that one has left says who is in it now", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cleo = await server.join("cleo", "Cleo Marsh");
  const { id } = await mia.api("channel.create", { name: "plans" });
  for (const { api } of [ben, cleo]) await api("channel.join", { channel: id });
  const page = await ben.open(`/c/${id}`);
  await expect(button(page, "3 people")).toBeVisible();
  await inMenu(page, "Leave channel");
  await expect(chat(page, "general")).toBeVisible();
  await cleo.api("channel.leave", { channel: id }); // he hears nothing of that any more
  await page.getByRole("link", { name: "Browse channels" }).click();
  await expect(row(page, "plans")).toContainText("1 person");
  await row(page, "plans").getByRole("link").click();
  await expect(button(page, "1 person")).toBeVisible();
  await button(page, "Join channel").click();
  await expect(button(page, "2 people")).toBeVisible();
});

test("an Undo that comes too late changes nothing", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const { id } = await mia.api("channel.create", { name: "plans" });
  await ben.api("channel.join", { channel: id });
  const page = await ben.open(`/c/${id}`);
  await inMenu(page, "Leave channel");
  await expect(chat(page, "general")).toBeVisible();
  await mia.api("channel.archive", { channel: id });
  ben.expectErrors(/409/);
  await button(page, "Undo").click();
  await expect(page.getByText("#plans is archived.")).toBeVisible();
  await button(page, "Close").click(); // it lies over the check box
  await expect(mine(page)).toHaveText(["general", "Browse channels", "Invite people"]);
  await page.getByRole("link", { name: "Browse channels" }).click();
  await page.getByRole("checkbox", { name: "Show archived" }).click();
  await row(page, "plans").getByRole("link").click();
  await expect(chat(page, "plans")).toContainText("This channel is archived. Nobody can write here.");
  await expect(button(page, "Join channel")).toHaveCount(0);
  await expect(button(page, "1 person")).toBeVisible();
});

test("an address with nothing stays that while others make channels, until one has its name", async ({ server }) => {
  const mia = await server.setup(), page = await mia.open("/c/plans"), go = button(page, "Go to your messages");
  await expect(nothing(page)).toBeVisible();
  await go.focus();
  const again = page.waitForEvent("requestfinished", (request) => request.url().endsWith("/channel.list")); // a second event can stop one that is on its way
  await mia.api("channel.create", { name: "ideas" });
  await again;
  await expect(mine(page)).toHaveText(["general", "ideas", "Browse channels", "Invite people"]);
  await expect(go).toBeFocused();
  await mia.api("channel.create", { name: "plans" });
  await expect(chat(page, "plans")).toBeVisible();
});

test("a private channel does not exist for who is not in it", async ({ server }) => {
  const mia = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await mia.open("/channels"), his = await ben.open("/");
  const secret = await ben.api("channel.create", { name: "secret", kind: "private" });
  await expect(mine(his)).toHaveText(["general", "secret", "Browse channels", "Invite people"]);
  await his.goto("/c/secret");
  await expect(chat(his, "secret")).toBeVisible();
  await expect(his).toHaveURL(`/c/${secret.id}`);
  // Leaving it has no way back, and so it asks first. That comes with adding people to it (M2-02).
  await his.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
  await expect(items(his)).toHaveText(["Edit channel", "Copy link", "Archive channel"]);

  // Mia owns the workspace, and learns nothing: not here, not from the address, and not by another text than for no channel at all.
  await expect(names(page)).toHaveText(["general"]);
  for (const at of ["secret", secret.id, 99999, "no-such-channel"]) {
    await page.goto(`/c/${at}`);
    await expect(nothing(page), `${at}`).toBeVisible();
    await expect(page.getByRole("main")).toHaveText("TestThere’s nothing here for youThis conversation doesn’t exist, or you’re not in it.Go to your messages");
    await expect(page).toHaveURL(`/c/${at}`);
  }
  await button(page, "Go to your messages").click();
  await expect(chat(page, "general")).toBeVisible();
});

test.describe("with the demo team", () => {
  test.use({ serve: { kind: "team" } });
  let mia: Person, priya: Person;
  test.beforeEach(({ browser, server }) => { [mia, priya] = [new Person(browser, server, MIA), new Person(browser, server, PRIYA)]; });
  test.afterEach(async () => {
    for (const { handle, watch } of [mia, priya]) expect(watch.take(), `what went wrong in the browser of ${handle}`).toEqual([]);
    for (const person of [mia, priya]) await person.close();
  });

  test("a name is put right while one types it, and the server says what is wrong with it @webkit", async () => {
    const page = await mia.open("/"), name = field(page, "Name"), create = button(page, "Create channel");
    await expect(chat(page, "general")).toBeVisible();
    await newChannel(page);
    await create.click();
    await expect(name).toHaveAccessibleDescription("Enter a name.");
    await expect(name).toBeFocused();
    await page.keyboard.type("Spring Fair");
    await expect(name).toHaveValue("spring-fair");
    await expect(name).toHaveAccessibleDescription("");
    // The caret stays where one types.
    await name.evaluate((el: HTMLInputElement) => el.setSelectionRange(0, 0));
    await page.keyboard.type("Our ");
    await expect(name).toHaveValue("our-spring-fair");
    await page.keyboard.type("Big ");
    await expect(name).toHaveValue("our-big-spring-fair");

    mia.expectErrors(/400/, /409/);
    for (const [typed, wrong] of [
      ["WEBSITE", "There is already a channel called #website."],
      ["summer-fair-2025", "There is already a channel called #summer-fair-2025."],
      ["a/b", "Use letters, numbers, dashes and underscores."],
      ["-a", "Start with a letter or a number."],
      ["2026", "Use at least one letter."],
      ["a".repeat(81), "Use at most 80 characters."],
    ] as const) {
      await name.fill(typed);
      await create.click();
      await expect(name, typed).toHaveAccessibleDescription(wrong);
      await expect(name, typed).toBeFocused();
    }
    await name.fill("straße_1");
    await field(page, "Topic (optional)").fill("a".repeat(301));
    await create.click();
    await expect(field(page, "Topic (optional)")).toHaveAccessibleDescription(/^Use at most 300 characters\./);
    await field(page, "Topic (optional)").fill("");
    await create.click();
    await expect(box(page, "straße_1")).toBeFocused();

    // A dash that was a space goes when nobody types on, and one that was typed stays.
    await newChannel(page);
    for (const [typed, left] of [["bike-", "bike-"], [" tours  ", "bike--tours"]] as const) {
      await name.press("End");
      await page.keyboard.type(typed);
      await expect(name).toHaveValue(/-$/);
      await page.keyboard.press("Tab");
      await expect(name).toHaveValue(left);
      await name.focus();
    }
    await name.fill("");
    await page.keyboard.type("Bike tours ");
    await expect(name).toHaveValue("bike-tours-");
    await page.keyboard.press("Enter");
    await expect(box(page, "bike-tours")).toBeFocused();

    // The next one starts over, and Cancel leads back to what was pressed.
    await newChannel(page);
    await expect(name).toHaveValue("");
    await button(page, "Cancel").click();
    await expect(page.getByRole("navigation").getByRole("button", { name: "New channel" })).toBeFocused();
  });

  test("two people edit a channel, and each changes only what they typed in", async () => {
    const page = await mia.open("/c/website");
    await inMenu(page, "Edit channel");
    await expect(field(page, "Topic (optional)")).toHaveValue("The shop’s pages, prices and texts");
    await field(page, "Name").fill("shop");
    await priya.api("channel.update", { channel: Number(new URL(page.url()).pathname.slice(3)), topic: "All of the web shop" });
    await button(page, "Save").click();
    await expect(chat(page, "shop")).toBeVisible();
    await expect(header(page)).toContainText("All of the web shop");
  });

  test("channels are found by name and topic, with the archived ones on request", async () => {
    const page = await mia.open("/channels"), find = page.getByRole("textbox", { name: "Find a channel" });
    const open = ["customer-support-and-warranty-claims-europe-2026", "deploys", "general", "ideas", "photography", "random", "website", "workshop"];
    await expect(names(page)).toHaveText(open);
    await expect(page).toHaveTitle("(1) Channels · Harbour Bikes");
    await expect(page.getByRole("link", { name: "Browse channels" })).toHaveAttribute("aria-current", "page");
    for (const [typed, found] of [["WEB", ["website"]], ["#work", ["workshop"]], ["bikes", ["general", "photography", "random"]], ["fair", []]] as const) {
      await find.fill(typed);
      await expect(names(page), typed).toHaveText([...found]);
    }
    await expect(page.getByRole("heading", { name: "No channel matches “fair”" })).toBeVisible();
    await page.getByRole("checkbox", { name: "Show archived" }).click();
    await expect(names(page)).toHaveText(["summer-fair-2025"]);
    await expect(row(page, "summer-fair-2025")).toContainText("Archived");
    await expect(row(page, "summer-fair-2025").getByRole("button")).toHaveCount(0);
    await find.fill("");
    await expect(names(page)).toHaveCount(open.length + 1);

    // One that she looks at, and joins there.
    await row(page, "photography").getByRole("link").click();
    await expect(chat(page, "photography")).toBeVisible();
    await expect(mine(page).filter({ hasText: "photography" })).toHaveCount(0);
    await expect(button(page, "Edit channel")).toHaveCount(0);
    await button(page, "Join channel").click();
    await expect(box(page, "photography")).toBeFocused();
    await expect(mine(page).filter({ hasText: "photography" })).toHaveCount(1);
    await expect(button(page, "Join channel")).toHaveCount(0);
    await expect(button(page, "4 people")).toBeVisible();
    // It is still hers after a reload, and it is the one that was open last.
    await page.goto("/");
    await expect(chat(page, "photography")).toBeVisible();
  });

  test("a list that does not come says so and tries again, and a join that fails is undone", async () => {
    const page = await mia.open("/"), list = "**/api/v1/channel.list", joining = "**/api/v1/channel.join";
    mia.expectErrors(/500/);
    await page.route(list, (route) => route.fulfill({ status: 500 }));
    await page.goto("/c/photography");
    await expect(page.getByRole("heading", { name: "Can’t load these messages" })).toBeVisible();
    await page.goto("/channels");
    await expect(page.getByRole("heading", { name: "Can’t load the channels" })).toBeVisible();
    await page.unroute(list);
    await button(page, "Try again").click();
    await expect(names(page)).toHaveCount(8);
    await expect(page.getByRole("main")).toBeFocused();

    const answer = Promise.withResolvers<void>();
    await page.route(joining, async (route) => { await answer.promise; await route.fulfill({ status: 500 }); });
    await row(page, "photography").getByRole("button", { name: "Join" }).click();
    await expect(row(page, "photography")).toContainText("Joined"); // before the server has said anything
    await expect(row(page, "photography")).toContainText("4 people");
    await expect(mine(page).filter({ hasText: "photography" })).toHaveCount(1);
    answer.resolve();
    await expect(page.getByText("That didn’t work. Try again.")).toBeVisible();
    await expect(row(page, "photography").getByRole("button", { name: "Join" })).toBeVisible();
    await expect(row(page, "photography")).toContainText("3 people");
    await expect(mine(page).filter({ hasText: "photography" })).toHaveCount(0);
  });

  test("leaving happens at once, and Undo brings one back @webkit", async () => {
    const page = await mia.open("/c/random"), tab = await mia.open("/"), hers = await priya.open("/c/random");
    await expect(button(hers, "11 people")).toBeVisible();
    await expect(mine(tab).filter({ hasText: "random" })).toHaveCount(1);
    await inMenu(page, "Leave channel");
    await expect(page.getByText("You left #random.")).toBeVisible();
    await expect(chat(page, "general")).toBeVisible();
    for (const where of [page, tab]) await expect(mine(where).filter({ hasText: "random" })).toHaveCount(0);
    await expect(button(hers, "10 people")).toBeVisible();
    await button(page, "Undo").click();
    for (const where of [page, tab]) await expect(mine(where).filter({ hasText: "random" })).toHaveCount(1);
    await expect(button(hers, "11 people")).toBeVisible();

    // Nobody leaves #general, and it is not archived: everyone is in it.
    await page.goto("/c/general");
    await page.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
    await expect(items(page)).toHaveText(["Invite people", "Edit channel", "Copy link"]);
  });

  test("archiving asks first, and an admin brings it back", async () => {
    const page = await mia.open("/c/website"), hers = await priya.open("/c/website"), more = page.getByRole("main").getByRole("button", { name: "More", exact: true });
    await expect(chat(hers, "website")).toBeVisible();
    // Priya neither made it nor is an admin.
    await hers.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
    await expect(items(hers)).toHaveText(["Edit channel", "Copy link", "Leave channel"]);
    await hers.keyboard.press("Escape");

    const sure = page.getByRole("alertdialog", { name: "Archive #website?" });
    await inMenu(page, "Archive channel");
    await expect(sure).toContainText("Nobody can write in it any more. Everyone can still read and search it.");
    await expect(button(page, "Cancel")).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(sure).toHaveCount(0);
    await expect(more).toBeFocused();
    await expect(mine(page).filter({ hasText: "website" })).toHaveCount(1);

    await inMenu(page, "Archive channel");
    await sure.getByRole("button", { name: "Archive" }).click();
    for (const where of [page, hers]) {
      await expect(chat(where, "website")).toContainText("This channel is archived. Nobody can write here.");
      await expect(mine(where).filter({ hasText: "website" })).toHaveCount(0);
    }
    await hers.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
    await expect(items(hers)).toHaveText(["Copy link", "Leave channel"]);
    await inMenu(page, "Bring it back");
    for (const where of [page, hers]) await expect(mine(where).filter({ hasText: "website" })).toHaveCount(1);
    await expect(chat(page, "website")).not.toContainText("is archived");
  });

  test("the link of a channel is copied, also where the browser has no clipboard for it", async ({ page: lan, context, server, watch }) => {
    // shortcut: plain HTTP on a name of the network is only in Chromium here
    watch.allow(/401/);
    await lan.goto(`${server.lanUrl}/`);
    await lan.getByRole("textbox", { name: "Handle" }).fill(MIA.handle);
    await lan.getByRole("textbox", { name: "Password" }).fill(MIA.password);
    await button(lan, "Sign in").click();
    await expect(chat(lan, "general")).toBeVisible();
    expect(await lan.evaluate(() => navigator.clipboard)).toBeUndefined();
    await lan.goto(`${server.lanUrl}/c/random`);
    await inMenu(lan, "Copy link");
    await expect(lan.getByText("Link copied.")).toBeVisible();
    // What was copied, as a paste shows it.
    const channel = lan.url();
    expect(channel).toMatch(new RegExp(`^${server.lanUrl}/c/\\d+$`));
    const paper = await context.newPage();
    await paper.goto(`${server.lanUrl}/channels`);
    const line = paper.getByRole("textbox", { name: "Find a channel" });
    await line.press("ControlOrMeta+v");
    await expect(line).toHaveValue(channel);

    // From a dialog too, where the page behind it takes neither a press nor a selection.
    await lan.bringToFront();
    await lan.getByRole("navigation").getByRole("button", { name: "Invite people" }).click();
    await button(lan, "Create link").click();
    await button(lan, "Copy").click();
    await expect(button(lan, "Copied")).toBeFocused();
    await paper.bringToFront();
    await line.fill("");
    await line.press("ControlOrMeta+v");
    await expect(line).toHaveValue(/\/invite#[\w-]{43}$/);
  });

  test("on a phone all of it is in the sheet of ⋯, and leaving leads to the list @webkit", async () => {
    const page = await mia.open("/", { size: "phone" }), sheet = page.getByRole("menu");
    await page.getByRole("link", { name: "website" }).click();
    await page.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
    await expect(sheet).toContainText("#websiteThe shop’s pages, prices and texts");
    await expect(items(page)).toHaveText(["5 people", "Edit channel", "Copy link", "Leave channel", "Archive channel"]);
    await items(page).filter({ hasText: "5 people" }).click();
    await expect(page.getByRole("complementary", { name: "People in #website" })).toBeVisible();
    await button(page, "Back to #website").click();
    await inMenu(page, "Leave channel");
    await expect(page.getByText("You left #website.")).toBeVisible();
    await expect(page).toHaveURL("/");
    await expect(page.getByRole("main", { name: "Harbour Bikes" })).toBeVisible();
    await expect(page.getByRole("link", { name: "website" })).toHaveCount(0);

    await page.getByRole("link", { name: "Browse channels" }).click();
    await row(page, "website").getByRole("button", { name: "Join" }).click();
    await expect(row(page, "website")).toContainText("Joined");
    await button(page, "Back to chat").click();
    await expect(page.getByRole("link", { name: "website" })).toBeVisible();
  });
});
