import type { Page } from "@playwright/test";
import { box, send, texts } from "./chat";
import { expect, test } from "./fixtures";
import { SANNE, Person, PRIYA, DAAN } from "./person";

// Channels: make, find, join, leave and archive one, and who is in a private one (ui.md, 5.3, 5.8, 5.9 and 5.10).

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
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await sanne.open("/"), his = await ben.open("/");
  await expect(mine(his)).toHaveText(["general", "Browse channels"]);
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
  await expect(mine(page)).toHaveText(["general", "plans", "Browse channels"]);
  await button(page, "1 person").click();
  const members = page.getByRole("complementary", { name: "People in #plans" }).getByRole("list", { name: "People" }).getByRole("listitem");
  await expect(members).toHaveText([/Sanne de Vries/]);

  // Ben has the page of all channels open before he looks for it, and in another tab only the list beside a conversation.
  const tab = await ben.open("/");
  await his.getByRole("navigation").getByRole("link", { name: "Browse channels" }).click();
  await expect(his).toHaveURL(server.at("/channels"));
  await expect(row(his, "general")).toContainText("Joined");
  await expect(row(his, "plans")).toContainText("1 person · What we do next");
  await row(his, "plans").getByRole("button", { name: "Join" }).click();
  await expect(row(his, "plans")).toContainText("Joined");
  await expect(row(his, "plans")).toContainText("2 people");
  await expect(row(his, "plans").getByRole("link")).toBeFocused(); // what was pressed is gone
  for (const where of [his, tab]) await expect(mine(where)).toHaveText(["general", "plans", "Browse channels"]);
  await expect(members).toHaveText([/Ben Okafor/, /Sanne de Vries/]);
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
  await expect(mine(tab)).toHaveText(["big-plans", "general", "Browse channels"]);
});

test("who closes New channel before the answer comes stays where they are", async ({ server }) => {
  const sanne = await server.setup(), { id } = await sanne.api("channel.create", { name: "random" }), page = await sanne.open(`/c/${id}`), keys = page.keyboard;
  let answer: () => void = () => {};
  await page.route("**/api/v1/channel.create", async (route) => { await new Promise<void>((go) => { answer = go; }); await route.continue(); });
  /** Closes it while it waits, and writes on in the conversation. */
  const leaves = async (name: string) => {
    await newChannel(page);
    await field(page, "Name").fill(name);
    const asked = page.waitForRequest("**/api/v1/channel.create");
    await keys.press("Enter");
    await asked;
    await keys.press("Escape");
    await expect(dialog(page)).toHaveCount(0);
    await box(page, "random").click();
    await keys.type("who has the key ");
  };

  await leaves("plans");
  answer();
  await expect(mine(page)).toHaveText(["general", "plans", "random", "Browse channels"]);
  await keys.type("of the van");
  await expect(box(page, "random")).toHaveValue("who has the key of the van");
  await expect(page).toHaveURL(server.at(`/c/${id}`));
  await box(page, "random").fill("");

  // What went wrong is said, and not in the dialog that has come since.
  sanne.expectErrors(/409/);
  await leaves("general");
  await newChannel(page);
  await field(page, "Name").fill("money");
  answer();
  await expect(page.locator("[data-slot=toast]")).toContainText("There is already a channel called #general.");
  await expect(dialog(page)).not.toContainText("There is already");
  await expect(field(page, "Name")).toHaveValue("money");
  await expect(button(page, "Create channel")).toBeEnabled();
});

test("who closes Add people before the answer comes finds nothing of it in the next one", async ({ server }) => {
  const sanne = await server.setup(), { id } = await sanne.api("channel.create", { name: "random" });
  await server.join("ben", "Ben Okafor");
  await server.join("cara", "Cara Lind");
  const page = await sanne.open(`/c/${id}`), who = dialog(page).getByRole("combobox", { name: "People" });
  const answers: (() => void)[] = [];
  await page.route("**/api/v1/channel.add_member", async (route) => { const works = await new Promise<boolean>((go) => { answers.push(() => go(answers.length === 1)); }); await (works ? route.continue() : route.fulfill({ status: 500 })); });
  const leaves = async (name: string, asked: number) => {
    await inMenu(page, "Add people");
    await who.fill(name);
    await who.press("Enter");
    await button(page, "Add").click();
    await expect.poll(() => answers.length).toBe(asked);
    await page.keyboard.press("Escape");
    await expect(dialog(page)).toHaveCount(0);
    await inMenu(page, "Add people");
    await expect(button(page, "Add")).toBeEnabled();
  };
  await leaves("ben", 1);
  answers[0]!();
  await expect(page.getByRole("button", { name: "2 people", includeHidden: true })).toBeAttached();
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0);

  sanne.expectErrors(/500/);
  await leaves("cara", 2);
  answers[1]!();
  await expect(page.locator("[data-slot=toast]")).toContainText("That didn’t work. Try again.");
  await expect(dialog(page).getByRole("alert")).toHaveCount(0);
  await expect(button(page, "Remove Cara Lind")).toHaveCount(0);
});

test("a channel that one joins from the page of all channels has every message, and so have its threads", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "plans" });
  const say = (text: string, thread?: number) => sanne.api("message.send", { channel: id, text, thread_id: thread });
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
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "plans" });
  const say = (text: string, thread?: number) => sanne.api("message.send", { channel: id, text, thread_id: thread });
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
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "plans" });
  await ben.api("channel.join", { channel: id });
  const page = await sanne.open(`/c/${id}`), his = await ben.open(`/c/${id}`), archived = his.getByText("This channel is archived. Nobody can write here.");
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
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cleo = await server.join("cleo", "Cleo Marsh"), page = await ben.open("/channels");
  await expect(names(page)).toHaveText(["general"]);
  const { id } = await sanne.api("channel.create", { name: "plans" });
  await expect(row(page, "plans")).toContainText("1 person");
  await cleo.api("channel.join", { channel: id }); // only its own people hear that: here it shows with the next change
  await cleo.api("channel.update", { channel: id, name: "ideas", topic: "Say it here" });
  await expect(row(page, "ideas")).toContainText("2 people · Say it here");
  await sanne.api("channel.archive", { channel: id });
  await expect(names(page)).toHaveText(["general"]);
  await sanne.api("channel.unarchive", { channel: id });
  await expect(names(page)).toHaveText(["general", "ideas"]);
});

test("a channel that one has left says who is in it now", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cleo = await server.join("cleo", "Cleo Marsh");
  const { id } = await sanne.api("channel.create", { name: "plans" });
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
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const { id } = await sanne.api("channel.create", { name: "plans" });
  await ben.api("channel.join", { channel: id });
  const page = await ben.open(`/c/${id}`);
  await inMenu(page, "Leave channel");
  await expect(chat(page, "general")).toBeVisible();
  await sanne.api("channel.archive", { channel: id });
  ben.expectErrors(/409/);
  await button(page, "Undo").click();
  await expect(page.getByText("#plans is archived.")).toBeVisible();
  await button(page, "Close notice").click(); // it lies over the check box
  await expect(mine(page)).toHaveText(["general", "Browse channels"]);
  await page.getByRole("link", { name: "Browse channels" }).click();
  await page.getByRole("checkbox", { name: "Show archived" }).click();
  await row(page, "plans").getByRole("link").click();
  await expect(chat(page, "plans")).toContainText("This channel is archived. Nobody can write here.");
  await expect(button(page, "Join channel")).toHaveCount(0);
  await expect(button(page, "1 person")).toBeVisible();
});

test("an address with nothing stays that while others make channels, until one has its name", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/plans"), go = button(page, "Go to your messages");
  await expect(nothing(page)).toBeVisible();
  await go.focus();
  const again = page.waitForEvent("requestfinished", (request) => request.url().endsWith("/channel.list")); // a second event can stop one that is on its way
  await sanne.api("channel.create", { name: "ideas" });
  await again;
  await expect(mine(page)).toHaveText(["general", "ideas", "Browse channels"]);
  await expect(go).toBeFocused();
  await sanne.api("channel.create", { name: "plans" });
  await expect(chat(page, "plans")).toBeVisible();
});

test("the link of a channel is its whole address", async ({ server }) => {
  const sanne = await server.setup(), { id } = await sanne.api("channel.create", { name: "plans" }), page = await sanne.open(`/c/${id}`);
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await inMenu(page, "Copy link");
  await expect(page.getByText("Link copied.")).toBeVisible();
  await box(page, "plans").click();
  await page.keyboard.press("ControlOrMeta+V");
  await expect(box(page, "plans")).toHaveText(server.at(`/c/${id}`));
});

test("a private channel does not exist for who is not in it", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const page = await sanne.open("/channels"), his = await ben.open("/");
  const secret = await ben.api("channel.create", { name: "secret", kind: "private" });
  await expect(mine(his)).toHaveText(["general", "secret", "Browse channels"]);
  await his.goto("/c/secret");
  await expect(chat(his, "secret")).toBeVisible();
  await expect(his).toHaveURL(server.at(`/c/${secret.id}`));
  await his.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
  await expect(items(his)).toHaveText(["Add people", "Edit channel", "Copy link", "Leave channel", "Archive channel"]);

  // Sanne owns the workspace, and learns nothing: not here, not from the address, and not by another text than for no channel at all.
  await expect(names(page)).toHaveText(["general"]);
  for (const at of ["secret", secret.id, 99999, "no-such-channel"]) {
    await page.goto(`/c/${at}`);
    await expect(nothing(page), `${at}`).toBeVisible();
    await expect(page.getByRole("main")).toHaveText("TestThere’s nothing here for youThis conversation doesn’t exist, or you’re not in it.Go to your messages");
    await expect(page).toHaveURL(server.at(`/c/${at}`));
  }
  await button(page, "Go to your messages").click();
  await expect(chat(page, "general")).toBeVisible();
});

test("E1-08 a channel for a few, and one of them who is taken out while reading @webkit", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cara = await server.join("cara", "Cara Lind");
  const page = await sanne.open("/"), his = await ben.open("/"), hers = await cara.open("/channels");
  await expect(chat(his, "general")).toBeVisible();
  await newChannel(page);
  await field(page, "Name").fill("money");
  const secret = dialog(page).getByRole("switch", { name: "Private" });
  await expect(secret).not.toBeChecked();
  await expect(secret).toHaveAccessibleDescription("Only people you add can find and read it.");
  await secret.click();
  await button(page, "Create channel").click();
  await expect(box(page, "money")).toBeFocused();
  await send(page, "The van is ours on Friday");
  const { pathname } = new URL(page.url());

  // By a key only: his name, Enter, and Enter once more.
  await inMenu(page, "Add people");
  const to = dialog(page).getByRole("combobox", { name: "People" });
  await expect(to).toBeFocused();
  await expect(dialog(page)).toContainText("They can then read the one message in #money.");
  await page.keyboard.type("ben");
  await page.keyboard.press("Enter");
  await expect(button(page, "Remove Ben Okafor")).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toHaveCount(0);
  await expect(button(page, "2 people")).toBeVisible();

  // It is there for him at once, with its past, and none of that is new.
  await expect(mine(his)).toHaveText(["general", "money", "Browse channels"]);
  await his.getByRole("link", { name: "money", exact: true }).click();
  await expect(texts(his)).toHaveText(["The van is ours on Friday"]);
  await box(his, "money").pressSequentially("What does it c");

  // Cara learns nothing.
  await expect(names(hers)).toHaveText(["general"]);
  await expect(mine(hers)).toHaveText(["general", "Browse channels"]);
  for (const at of [pathname, "/c/money"]) {
    await hers.goto(at);
    await expect(nothing(hers)).toBeVisible();
    await expect(hers.locator("body")).not.toContainText("money");
  }

  await button(page, "2 people").click();
  await button(page, "More about Ben Okafor").click();
  await page.getByRole("menuitem", { name: "Remove from channel" }).click();
  const sure = page.getByRole("alertdialog", { name: "Remove Ben Okafor from #money?" });
  await expect(sure).toContainText("They can come back only when someone adds them.");
  await sure.getByRole("button", { name: "Remove" }).click();
  await expect(sure).toHaveCount(0);
  const pane = page.getByRole("complementary", { name: "People in #money" });
  await expect(pane.getByRole("list", { name: "People" }).getByRole("listitem")).toHaveText([/Sanne de Vries/]);
  await expect(pane).toBeFocused(); // his row is gone

  await expect(his.getByText("You’re no longer in #money.")).toBeVisible();
  await expect(chat(his, "general")).toBeVisible();
  await expect(box(his)).toBeFocused();
  await expect(mine(his)).toHaveText(["general", "Browse channels"]);
  expect(await his.evaluate(() => JSON.stringify(localStorage))).not.toContain("What does it c");
  await his.keyboard.press("ControlOrMeta+k");
  await his.keyboard.type("money");
  await expect(his.getByRole("dialog").getByRole("option")).toHaveText(["Search messages for “money”"]);
  await his.keyboard.press("Escape");
  await his.goto(pathname);
  await expect(nothing(his)).toBeVisible();
  await expect(his.locator("body")).not.toContainText("money");
});

test("who is taken out of a public channel leaves it too, and can come back", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "plans" });
  const { items: people } = await sanne.api("user.list", {}), user = people.find(({ handle }) => handle === "ben")!.id;
  await sanne.api("channel.add_member", { channel: id, user });
  const page = await ben.open(`/c/${id}/people`), tab = await ben.open("/c/general");
  await expect(page.getByRole("complementary", { name: "People in #plans" }).getByRole("listitem")).toHaveCount(3); // the first one adds people
  await expect(mine(tab)).toHaveText(["general", "plans", "Browse channels"]);
  await sanne.api("channel.remove_member", { channel: id, user });
  await expect(page.getByText("You’re no longer in #plans.")).toBeVisible();
  await expect(chat(page, "general")).toBeVisible();
  await expect(mine(tab)).toHaveText(["general", "Browse channels"]);
  await expect(tab.locator("[data-slot=toast]")).toHaveCount(0); // he was not looking at it there
  await page.goto(`/c/${id}`);
  await button(page, "Join channel").click();
  await expect(box(page, "plans")).toBeFocused();
});

test("leaving a private channel asks first, and tells the last one that it ends there", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { id } = await sanne.api("channel.create", { name: "money", kind: "private" });
  await sanne.api("channel.add_member", { channel: id, user: "ben" });
  const page = await ben.open(`/c/${id}`), hers = await sanne.open(`/c/${id}`), sure = (page: Page) => page.getByRole("alertdialog", { name: "Leave #money?" });
  await inMenu(page, "Leave channel");
  await expect(sure(page)).toContainText("You can come back only when someone adds you.");
  await page.keyboard.press("Escape");
  await expect(sure(page)).toHaveCount(0);
  await expect(page.getByRole("main").getByRole("button", { name: "More", exact: true })).toBeFocused();
  await inMenu(page, "Leave channel");
  await sure(page).getByRole("button", { name: "Leave" }).click();
  await expect(page.getByText("You left #money.")).toBeVisible();
  await expect(button(page, "Undo")).toHaveCount(0);
  await expect(chat(page, "general")).toBeVisible();
  await expect(mine(page)).toHaveText(["general", "Browse channels"]);

  await expect(button(hers, "1 person")).toBeVisible();
  await inMenu(hers, "Leave channel");
  await expect(sure(hers)).toContainText("Nobody else is in it. Once you leave, nobody can read it any more.");
});

test("who leaves a private channel is out of it in every tab, also before the answer comes", async ({ server }) => {
  await server.setup();
  const ben = await server.join("ben", "Ben Okafor"), { id } = await ben.api("channel.create", { name: "money", kind: "private" });
  const page = await ben.open(`/c/${id}`), tab = await ben.open(`/c/${id}`), answer = Promise.withResolvers<void>(), left = page.getByText("You left #money.");
  await expect(box(tab, "money")).toBeVisible();
  await page.route("**/api/v1/channel.leave", async (route) => { const response = await route.fetch(); await answer.promise; await route.fulfill({ response }); });
  await inMenu(page, "Leave channel");
  await page.getByRole("alertdialog").getByRole("button", { name: "Leave" }).click();
  for (const where of [page, tab]) await expect(chat(where, "general")).toBeVisible();
  await expect(box(page)).toBeFocused();
  await expect(left).toHaveCount(0);
  // The answer takes nobody away from where they went meanwhile.
  await page.getByRole("link", { name: "Browse channels" }).click();
  await expect(page).toHaveURL(server.at("/channels"));
  answer.resolve();
  await expect(left).toBeVisible();
  await expect(page).toHaveURL(server.at("/channels"));
  await expect(tab.locator("[data-slot=toast]")).toHaveCount(0);
});

test("who is taken out while no page is open finds nothing left of what they wrote there", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), ids: Record<string, number> = {}, roots: Record<string, number> = {};
  ben.expectErrors(/404/, /500/);
  for (const [name, kind] of [["money", "private"], ["plans", "public"]] as const) {
    const { id } = await sanne.api("channel.create", { name, kind });
    await sanne.api("channel.add_member", { channel: id, user: "ben" });
    roots[name] = (await ben.api("message.send", { channel: id, text: "sent" })).id;
    ids[name] = id;
  }
  const page = await ben.open("/"), kept = (page: Page) => page.evaluate(() => JSON.stringify(localStorage));
  await page.route("**/api/v1/message.send", (route) => route.fulfill({ status: 500 }));
  for (const name of ["money", "plans"]) {
    await page.goto(`/c/${ids[name]}`);
    await expect(texts(page)).toHaveText("sent"); // the box is there before it
    await box(page, name).press("ArrowUp");
    await page.getByRole("textbox", { name: "Edit message" }).fill(`edit in ${name}`);
    await send(page, `unsent in ${name}`);
    await expect(page.getByText("Not sent.")).toBeVisible();
    await box(page, name).pressSequentially(`draft in ${name}`);
    await page.goto(`/c/${ids[name]}/t/${roots[name]}`);
    await page.getByRole("textbox", { name: "Reply in thread" }).pressSequentially(`reply in ${name}`);
  }
  for (const what of ["unsent in money", "draft in money", "reply in money", "edit in money", "unsent in plans", "draft in plans", "reply in plans", "edit in plans"]) expect(await kept(page)).toContain(what);
  await page.close();
  for (const id of Object.values(ids)) await sanne.api("channel.remove_member", { channel: id, user: "ben" });

  const next = await ben.open("/");
  await expect.poll(() => kept(next)).not.toContain("in money");
  // He can join that one again, and go on.
  await next.waitForLoadState("networkidle");
  for (const what of ["unsent in plans", "draft in plans", "reply in plans", "edit in plans"]) expect(await kept(next)).toContain(what);
});

test.describe("with the demo team", () => {
  test.use({ serve: { kind: "team" } });
  let sanne: Person, priya: Person;
  test.beforeEach(({ browser, server }) => { [sanne, priya] = [new Person(browser, server, SANNE), new Person(browser, server, PRIYA)]; });
  test.afterEach(async () => {
    for (const { handle, watch } of [sanne, priya]) expect(watch.take(), `what went wrong in the browser of ${handle}`).toEqual([]);
    for (const person of [sanne, priya]) await person.close();
  });

  test("a name is put right while one types it, and the server says what is wrong with it @webkit", async () => {
    const page = await sanne.open("/"), name = field(page, "Name"), create = button(page, "Create channel");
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

    sanne.expectErrors(/400/, /409/);
    for (const [typed, wrong] of [
      ["WEBSITE", "There is already a channel called #website."],
      ["hackathon-2025", "There is already a channel called #hackathon-2025."],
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
    const page = await sanne.open("/c/website");
    await inMenu(page, "Edit channel");
    await expect(field(page, "Topic (optional)")).toHaveValue("Our pages, prices and texts");
    await field(page, "Name").fill("pages");
    await priya.api("channel.update", { channel: Number(page.url().split("/").at(-1)), topic: "All of our website" });
    await button(page, "Save").click();
    await expect(chat(page, "pages")).toBeVisible();
    await expect(header(page)).toContainText("All of our website");
  });

  test("channels are found by name and topic, with the archived ones on request", async () => {
    const page = await sanne.open("/channels"), find = page.getByRole("textbox", { name: "Find a channel" });
    const open = ["customer-support-and-refund-requests-europe-2026", "deploys", "design", "general", "ideas", "money", "platform", "random", "website"];
    await expect(names(page)).toHaveText(open);
    await expect(page).toHaveTitle("(2) Channels · Stroopwafel Software");
    await expect(page.getByRole("link", { name: "Browse channels" })).toHaveAttribute("aria-current", "page");
    for (const [typed, found] of [["WEB", ["website"]], ["#plat", ["platform"]], ["the app", ["design", "platform"]], ["hack", []]] as const) {
      await find.fill(typed);
      await expect(names(page), typed).toHaveText([...found]);
    }
    await expect(page.getByRole("heading", { name: "No channel matches “hack”" })).toBeVisible();
    await page.getByRole("checkbox", { name: "Show archived" }).click();
    await expect(names(page)).toHaveText(["hackathon-2025"]);
    await expect(row(page, "hackathon-2025")).toContainText("Archived");
    await expect(row(page, "hackathon-2025").getByRole("button")).toHaveCount(0);
    await find.fill("");
    await expect(names(page)).toHaveCount(open.length + 1);

    // One that she looks at, and joins there.
    await row(page, "design").getByRole("link").click();
    await expect(chat(page, "design")).toBeVisible();
    await expect(mine(page).filter({ hasText: "design" })).toHaveCount(0);
    await expect(button(page, "Edit channel")).toHaveCount(0);
    await button(page, "Join channel").click();
    await expect(box(page, "design")).toBeFocused();
    await expect(mine(page).filter({ hasText: "design" })).toHaveCount(1);
    await expect(button(page, "Join channel")).toHaveCount(0);
    await expect(button(page, "4 people")).toBeVisible();
    // It is still hers after a reload, and it is the one that was open last.
    await page.goto("/");
    await expect(chat(page, "design")).toBeVisible();
  });

  test("a list that does not come says so and tries again, and a join that fails is undone", async () => {
    const page = await sanne.open("/"), list = "**/api/v1/channel.list", joining = "**/api/v1/channel.join";
    sanne.expectErrors(/500/);
    await page.route(list, (route) => route.fulfill({ status: 500 }));
    await page.goto("/c/design");
    await expect(page.getByRole("heading", { name: "Can’t load these messages" })).toBeVisible();
    await page.goto("/channels");
    await expect(page.getByRole("heading", { name: "Can’t load the channels" })).toBeVisible();
    await page.unroute(list);
    await button(page, "Try again").click();
    await expect(names(page)).toHaveCount(9);
    await expect(page.getByRole("main")).toBeFocused();

    const answer = Promise.withResolvers<void>();
    await page.route(joining, async (route) => { await answer.promise; await route.fulfill({ status: 500 }); });
    await row(page, "design").getByRole("button", { name: "Join design", exact: true }).click();
    await expect(row(page, "design")).toContainText("Joined"); // before the server has said anything
    await expect(row(page, "design")).toContainText("4 people");
    await expect(mine(page).filter({ hasText: "design" })).toHaveCount(1);
    answer.resolve();
    await expect(page.getByText("That didn’t work. Try again.")).toBeVisible();
    await expect(row(page, "design").getByRole("button", { name: "Join" })).toBeVisible();
    await expect(row(page, "design")).toContainText("3 people");
    await expect(mine(page).filter({ hasText: "design" })).toHaveCount(0);
  });

  test("leaving happens at once, and Undo brings one back @webkit", async () => {
    const page = await sanne.open("/c/random"), tab = await sanne.open("/"), hers = await priya.open("/c/random");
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
    const page = await sanne.open("/c/website"), hers = await priya.open("/c/website"), more = page.getByRole("main").getByRole("button", { name: "More", exact: true });
    await expect(chat(hers, "website")).toBeVisible();
    // Priya neither made it nor is an admin.
    await hers.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
    await expect(items(hers)).toHaveText(["Add people", "Edit channel", "Copy link", "Leave channel"]);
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

  test("on a phone with the keyboard open one still sees what they can then read", async () => {
    const page = await sanne.open("/c/money", { size: "phone" });
    await page.setViewportSize({ width: 390, height: 508 }); // what a keyboard leaves
    await inMenu(page, "Add people");
    const add = dialog(page).getByRole("combobox", { name: "People" }), says = dialog(page).getByText(/They can then read all \d+ messages in #money\./);
    await add.fill("priya");
    await page.getByRole("option", { name: "Priya Nair" }).click();
    await expect(button(page, "Remove Priya Nair")).toBeVisible();
    await expect(add).toHaveAccessibleDescription(/They can then read all \d+ messages in #money\./);
    // Without scrolling, and with nothing over it.
    await expect.poll(() => says.evaluate((line) => {
      const { left, right, top, bottom } = line.getBoundingClientRect(), middle = (left + right) / 2;
      return [top + 2, bottom - 2].every((y) => line.contains(document.elementFromPoint(middle, y)));
    })).toBe(true);
  });

  test("people are added by name or handle, and the dialog says who cannot be @webkit", async () => {
    const page = await sanne.open("/c/money"), add = dialog(page).getByRole("combobox", { name: "People" }), option = page.getByRole("option");
    for (const name of ["Add people", "Edit channel"]) await expect(page.getByRole("group", { name: "#money" }).getByRole("button", { name })).toBeVisible();
    await inMenu(page, "Add people");
    await expect(dialog(page)).toContainText(/They can then read all \d+ messages in #money\./);
    await button(page, "Add").click();
    await expect(add).toHaveAccessibleDescription("Pick at least one person.");
    // Neither who is in it nor Noor, who is deactivated.
    for (const [typed, said] of [["daan", "Daan Visser is already in #money."], ["noor", "Nobody matches “noor”"]] as const) {
      await add.fill(typed);
      await expect(page.getByText(said)).toBeVisible();
      await expect(option).toHaveCount(0);
    }
    await add.fill("@aik");
    await add.press("Enter");
    await add.fill("aiko");
    await expect(page.getByText("Aiko Tanaka 田中愛子 is already picked.")).toBeVisible();
    await expect(dialog(page).getByText("Admins can read what a bot can read.")).toHaveCount(0);
    await add.fill("bot");
    await expect(option).toContainText(["Bot"]);
    await add.press("Enter");
    await expect(add).toHaveAccessibleDescription(/^They can then read all \d+ messages in #money\. Admins can read what a bot can read\.$/);
    // What does not get through stays, and what did does not go again.
    sanne.expectErrors(/500/);
    await page.route("**/api/v1/channel.add_member", (route) => (route.request().postDataJSON() as { user: number }).user === 12 ? route.fulfill({ status: 500 }) : route.continue());
    await button(page, "Add").click();
    await expect(dialog(page).getByRole("alert")).toHaveText("That didn’t work. Try again.");
    await expect(button(page, "Remove Deploys")).toBeVisible();
    await expect(button(page, "Remove Aiko Tanaka 田中愛子")).toHaveCount(0);
    await page.unroute("**/api/v1/channel.add_member");
    await button(page, "Add").click();
    await expect(dialog(page)).toHaveCount(0);
    await expect(button(page, "5 people")).toBeVisible();

    // In #random is everyone: what is left is to invite somebody.
    await page.goto("/c/random");
    await inMenu(page, "Add people");
    await expect(dialog(page)).toContainText("Everyone is already in #random.");
    await dialog(page).getByRole("button", { name: "Invite people" }).click();
    const invite = page.getByRole("dialog", { name: "Invite people" });
    await expect(invite).toBeVisible();
    await expect(invite.getByRole("textbox", { name: "How many days it works" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(dialog(page)).toHaveCount(0);
    await expect(page.getByRole("main").getByRole("button", { name: "More", exact: true })).toBeFocused();
  });

  test("an admin and who made a channel take people out of it, and nobody else @webkit", async ({ browser, server }) => {
    const page = await sanne.open("/c/website/people"), hers = await priya.open("/c/website/people");
    const people = (page: Page) => page.getByRole("complementary", { name: "People in #website" }), more = (page: Page) => people(page).getByRole("button", { name: /^More about / });
    await expect(people(page).getByRole("button", { name: "Add people" })).toBeVisible();
    await expect(more(page)).toHaveCount(4); // not about herself
    await expect(people(hers).getByRole("listitem")).toHaveCount(6);
    await expect(more(hers)).toHaveCount(0);

    // Out of a public one at once: they can join again.
    await people(page).getByRole("listitem").filter({ hasText: "Bram Jansen" }).hover();
    await button(page, "More about Bram Jansen").click();
    await page.getByRole("menuitem", { name: "Remove from channel" }).click();
    for (const where of [page, hers]) await expect(people(where).getByRole("listitem")).toHaveCount(5);
    await expect(people(page)).toBeFocused(); // his row is gone
    await expect(button(page, "4 people")).toBeVisible();

    // An admin who only looks at a channel, where no event tells of it.
    const daan = new Person(browser, server, DAAN), his = await daan.open("/c/design/people"), pane = his.getByRole("complementary", { name: "People in #design" });
    await expect(pane.getByRole("listitem")).toHaveCount(3);
    await expect(button(his, "Add people")).toHaveCount(0);
    await button(his, "More about Sam O'Neill").click();
    await his.getByRole("menuitem", { name: "Remove from channel" }).click();
    await expect(pane.getByRole("listitem")).toHaveCount(2);
    await expect(button(his, "2 people")).toBeVisible();
    expect(daan.watch.take()).toEqual([]);
    await daan.close();

    // No person goes out of #general, where everyone is. A bot did not start there.
    await page.goto("/c/general/people");
    await expect(page.getByRole("complementary").getByRole("listitem")).toHaveCount(12);
    await expect(page.getByRole("button", { name: /^More about / }).and(page.getByRole("complementary").getByRole("button"))).toHaveAccessibleName("More about Deploys");
  });

  test("on a phone all of it is in the sheet of ⋯, and leaving leads to the list @webkit", async ({ server }) => {
    const page = await sanne.open("/", { size: "phone" }), sheet = page.getByRole("menu");
    await page.getByRole("link", { name: "website" }).click();
    await page.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
    await expect(sheet).toContainText("#websiteOur pages, prices and texts");
    await expect(items(page)).toHaveText(["5 people", "Add people", "Edit channel", "Copy link", "Leave channel", "Archive channel"]);
    await items(page).filter({ hasText: "5 people" }).click();
    await expect(page.getByRole("complementary", { name: "People in #website" })).toBeVisible();
    await button(page, "More about Priya Nair").click();
    await expect(sheet).toHaveText("Priya Nair@priyaRemove from channel");
    await page.keyboard.press("Escape");
    await expect(sheet).toHaveCount(0);
    await button(page, "Back to #website").click();
    await inMenu(page, "Leave channel");
    await expect(page.getByText("You left #website.")).toBeVisible();
    await expect(page).toHaveURL(server.at("/"));
    await expect(page.getByRole("main", { name: "Stroopwafel Software" })).toBeVisible();
    await expect(page.getByRole("link", { name: "website" })).toHaveCount(0);

    await page.getByRole("link", { name: "Browse channels" }).click();
    await row(page, "website").getByRole("button", { name: "Join" }).click();
    await expect(row(page, "website")).toContainText("Joined");
    await button(page, "Back to chat").click();
    await expect(page.getByRole("link", { name: "website" })).toBeVisible();
  });
});

for (const size of ["desktop", "phone"] as const) test(`the list of channels does not move when its page comes, on a ${size}`, async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("about:blank", { size });
  const skeletons = page.getByRole("main").locator("[data-slot=skeleton]"), last = async () => (await skeletons.last().boundingBox())!.y;
  let code = () => {};
  const held = new Promise<void>((then) => { code = then; });
  await page.route("**/assets/later-parts*", async (route) => { await held; await route.continue(); });
  await page.route("**/api/v1/channel.list", () => {});
  await page.goto("/channels");
  // The initial workspace skeleton can still be on screen until client.boot answers.
  await expect(page.getByRole("main").getByRole("button", { name: "New channel" })).toBeVisible();
  await expect(skeletons.last()).toBeVisible();
  const before = await last();
  code();
  await expect(page.getByRole("textbox", { name: "Find a channel" })).toBeVisible();
  expect(await last()).toBe(before);
});
