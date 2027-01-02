import type { Page } from "@playwright/test";
import { message } from "./chat";
import { expect, SIGNED_OUT_ON_RESET, test, type TestServer } from "./fixtures";
import { Person, signIn } from "./person";
import { deliver, ENDPOINT, fakePushService, pressNotification, shown, subscribed } from "./push";

// Notifications on this device: ui.md, 5.13, "Notifications", and contract.md, section 6, "Who is notified".
// Nobody writes to Ben once he has them on, or the server would send a push to a browser maker.

test.use({ serviceWorkers: "allow" });

const PAGE = "/settings/notifications";
const toggle = (page: Page) => page.getByRole("switch", { name: "Show notifications on this device, even when moot is closed." });
const about = (page: Page, name: string) => page.getByRole("radiogroup", { name: "Notify me about" }).getByRole("radio", { name, exact: true });
const bell = (page: Page) => page.getByRole("main").getByRole("button", { name: "Notifications" });
const choose = async (page: Page, name: string) => { await bell(page).click(); await page.getByRole("menuitemradio", { name, exact: true }).click(); };
const BLOCKED = "Your browser blocks notifications from moot. Allow them in the browser’s site settings.";

/** Their browser with a push service, and with leave to show notifications unless they still have to be `asked`. */
async function device(person: Person, path = PAGE, asked = false) {
  const page = await person.open("about:blank");
  await fakePushService(page);
  if (!asked) await page.context().grantPermissions(["notifications"]);
  await page.goto(path);
  return page;
}
/** Turns them on, and waits for the server too: the switch does not. */
async function turnOn(page: Page, workspace = "/test") {
  const told = page.waitForResponse(/\/api\/v1\/push\.keep$/);
  await toggle(page).click();
  await (await told).finished();
  await expect(toggle(page)).toBeChecked();
  expect(await subscribed(page)).toContain(`${workspace}/`);
}
const subscribes = (page: Page) => page.waitForRequest(/\/api\/v1\/push\.keep$/);

/** Ben, who is in a second workspace too: `/other`. */
async function inTwo(server: TestServer) {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  const { url } = await sanne.in("/other")("invite.create", {});
  await ben.api("invite.join", { url });
  return { sanne, ben };
}

test("E5-07 push", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const { id } = await sanne.api("message.send", { channel: 1, text: "Version 2.4 is live." });
  const page = await device(ben), asked = subscribes(page);
  await expect(toggle(page)).not.toBeChecked();
  await toggle(page).click();
  expect((await asked).postDataJSON()).toMatchObject({ endpoint: ENDPOINT, p256dh: expect.stringMatching(/^B[\w-]{86}$/), auth: expect.stringMatching(/^[\w-]{22}$/) });
  await expect(toggle(page)).toBeChecked();
  await expect.poll(() => subscribed(page)).toEqual(["/test/"]);

  const push = { title: "Sanne de Vries in #general", body: "Version 2.4 is live.", tag: `1-message-${id}`, url: `/test/c/1?m=${id}` };
  expect(await deliver(page, "/test", push)).toEqual([push]);

  // Pressing it brings the page to the message, without loading it again.
  await page.evaluate(() => Object.assign(window, { same: true }));
  expect(await pressNotification(page, "/test")).toEqual({ opened: [], left: 0 });
  await expect(page).toHaveURL(server.at(`/c/1?m=${id}`));
  await expect(message(page, "Version 2.4 is live.")).toBeInViewport();
  expect(await page.evaluate(() => "same" in window)).toBe(true);

  // On after a reload too, and this session says it again: the server forgets a push together with its session.
  const again = subscribes(page);
  await page.goto(PAGE);
  await again;
  await expect(toggle(page)).toBeChecked();
  const ends = page.waitForRequest(/\/api\/v1\/push\.unsubscribe$/);
  await toggle(page).click();
  expect((await ends).postDataJSON()).toEqual({ endpoint: ENDPOINT });
  await expect(toggle(page)).not.toBeChecked();
  await expect.poll(() => subscribed(page)).toEqual([]);
});

test("a notification opens a window when only another workspace is open, and the page there stays", async ({ server }) => {
  const { ben } = await inTwo(server), page = await device(ben);
  await turnOn(page);
  await deliver(page, "/test", { title: "Sanne de Vries · Test", body: "Hi", tag: "1-message-9", url: "/test/c/1?m=9" });
  await page.goto(`${server.url}/other${PAGE}`);
  await expect(toggle(page)).not.toBeChecked();
  expect(await pressNotification(page, "/test")).toEqual({ opened: ["/test/c/1?m=9"], left: 0 });
  await expect(page).toHaveURL(`${server.url}/other${PAGE}`);
});

test("E5-08 push for one workspace", async ({ server }) => {
  const { ben } = await inTwo(server), page = await device(ben);
  await expect(page.getByText("For Test only.")).toBeVisible();
  await turnOn(page);
  const other = await ben.open(`${server.url}/other${PAGE}`);
  await expect(other.getByText("For Other only.")).toBeVisible();
  await expect(toggle(other)).not.toBeChecked();
  expect(await subscribed(other)).toEqual(["/test/"]);
  await deliver(page, "/test", { title: "Sanne de Vries in #secret", body: "The salary list", tag: "1-message-9", url: "/test/c/2?m=9" });
  expect(await shown(page)).toEqual(["Sanne de Vries in #secret"]);

  ben.expectErrors(SIGNED_OUT_ON_RESET);
  await page.keyboard.press("ControlOrMeta+k");
  await page.getByRole("combobox").fill("Sign out");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "Sign in to moot" })).toBeVisible();
  await expect.poll(() => subscribed(page)).toEqual([]);
  expect(await shown(page)).toEqual([]); // the text of a private channel

  // Whoever signs in here next has turned nothing on, he himself neither.
  await signIn(page.context(), server, ben);
  await page.goto(PAGE);
  await expect(toggle(page)).not.toBeChecked();
});

for (const open of [true, false]) test(`a session that is ended from another device leaves no notification on this one, and what he chose here stays: moot is ${open ? "open" : "opened again"}`, async ({ server }) => {
  const { ben } = await inTwo(server), page = await device(ben);
  await turnOn(page);
  await deliver(page, "/test", { title: "Sanne de Vries in #secret", body: "The salary list", tag: "1-message-9", url: "/test/c/2?m=9" });
  const { items } = await ben.api("auth.list_sessions", {});
  if (!open) await page.goto("about:blank");
  for (const { id, current } of items) if (!current) await ben.api("auth.revoke_session", { session_id: id });
  ben.expectErrors(/401/);
  if (!open) await page.goto(`${server.url}/`); // where the app on a Home Screen starts
  await expect(page.getByText("You were signed out.")).toBeVisible();
  expect(await shown(page)).toEqual([]); // the text of a private channel. Asked once: Chromium loses some by itself
  // Back again: with the switch on, as he left it.
  await signIn(page.context(), server, ben);
  const again = subscribes(page);
  await page.goto(PAGE);
  await again;
  await expect(toggle(page)).toBeChecked();
});

test("what somebody else had on in this browser goes", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await device(ben);
  await turnOn(page);
  await deliver(page, "/test", { title: "Sanne de Vries in #secret", body: "The salary list", tag: "1-message-9", url: "/test/c/2?m=9" });
  // The browser has taken the subscription back: what it shows is still there.
  await page.evaluate(() => localStorage.removeItem("fake-push:/test/"));
  // His session ends without a word to this page: it keeps what is his for when he is back. Then she comes.
  await page.goto("about:blank");
  await signIn(page.context(), server, sanne);
  const calls: string[] = [];
  page.on("request", (request) => { if (request.url().includes("/push.")) calls.push(request.url()); });
  await page.goto(PAGE);
  await expect(toggle(page)).not.toBeChecked();
  expect(await shown(page)).toEqual([]);
  expect(calls).toEqual([]);
});

/** Ben turns them on in both of his workspaces, and leaves without signing out. */
async function leftOn(server: TestServer) {
  const { sanne, ben } = await inTwo(server), page = await device(ben);
  await turnOn(page);
  await page.goto(`${server.url}/other${PAGE}`);
  await turnOn(page, "/other");
  // The page of one workspace leaves alone what he has on in the other.
  const again = subscribes(page);
  await page.goto(PAGE);
  await again;
  expect((await subscribed(page)).sort()).toEqual(["/other/", "/test/"]);
  return { sanne, page };
}

test("somebody else signs in with a link: what was on goes in every workspace, also where they are not", async ({ server }) => {
  const { page } = await leftOn(server);
  await server.join("zoe", "Zoe Lind");
  await page.goto(await server.link("zoe"));
  await page.getByRole("button", { name: "Sign in on this device" }).click();
  await expect(page.getByRole("heading", { name: "You’re signed in, Zoe" })).toBeVisible();
  await expect.poll(() => subscribed(page)).toEqual([]);
  await page.getByRole("button", { name: "Not on this device" }).click();
  await expect(page).toHaveURL(server.at("/c/1"));
  await page.goto(PAGE);
  await expect(toggle(page)).not.toBeChecked();
});

test("what somebody else had on goes on a page of the server too", async ({ server }) => {
  const { sanne, page } = await leftOn(server);
  await page.goto("about:blank");
  await signIn(page.context(), server, sanne);
  await page.goto("/server/people");
  await expect.poll(() => subscribed(page)).toEqual([]);
});

test("what somebody else had on goes on the next page when the first one was left before it was done", async ({ server }) => {
  const { sanne, page } = await leftOn(server), holds = await page.context().newPage();
  await holds.goto(server.worker ? `${server.url}/api/v1/openapi.json` : `${server.url}/healthz`);
  await holds.evaluate(() => new Promise<void>((held) => { void navigator.locks.request("moot.push", () => { held(); return new Promise(() => {}); }); }));
  await page.goto("about:blank");
  await signIn(page.context(), server, sanne);
  await page.goto(PAGE);
  await expect(toggle(page)).not.toBeChecked(); // what was his is forgotten here, and his subscriptions are still there
  expect(await subscribed(page)).toHaveLength(2);
  await page.goto("about:blank");
  await holds.close();
  await page.goto(PAGE);
  await expect.poll(() => subscribed(page)).toEqual([]);
});

test("blocked: the page says why, and takes the switch away", async ({ server }) => {
  const sanne = await server.setup(), page = await device(sanne, PAGE, true);
  await toggle(page).focus();
  await page.keyboard.press("Space"); // a headless browser refuses for whoever is asked
  await expect(page.getByText(BLOCKED)).toBeVisible();
  await expect(toggle(page)).toHaveCount(0);
  await expect(page.getByRole("main")).toBeFocused();
  // Allowed since, in the settings of the browser: the switch is back, without a reload.
  await page.context().grantPermissions(["notifications"]);
  await expect(toggle(page)).not.toBeChecked();
});

test("a server that does not answer turns nothing on, and nothing off", async ({ server }) => {
  const sanne = await server.setup(), page = await device(sanne);
  sanne.expectErrors(/500/);
  const fails = (op: string) => page.route(`**/api/v1/${op}`, (route) => route.fulfill({ status: 500, json: { error: { code: "internal", message: "It broke." } } }));
  await fails("push.keep");
  await toggle(page).click();
  await expect(page.getByText("It broke.")).toBeVisible();
  await expect(toggle(page)).not.toBeChecked();
  expect(await subscribed(page)).toEqual([]);
  await page.unroute("**/api/v1/push.keep");
  await turnOn(page);
  await fails("push.unsubscribe");
  await toggle(page).click();
  await expect(page.getByText("It broke.")).toHaveCount(1);
  await expect(toggle(page)).toBeChecked();
  expect(await subscribed(page)).toEqual(["/test/"]);
});

test("who leaves the page while it is on its way finds it done on the next one", async ({ server }) => {
  const sanne = await server.setup(), page = await device(sanne);
  /** Presses the switch, and leaves before the server has answered. */
  const leave = async (op: string) => {
    const asked = page.waitForRequest(`**/api/v1/${op}`);
    await page.route(`**/api/v1/${op}`, () => {});
    await toggle(page).click();
    await asked;
    await page.goto("/c/1");
    await page.unroute(`**/api/v1/${op}`);
    await page.goto(PAGE);
  };
  await leave("push.keep");
  await expect(toggle(page)).toBeChecked();
  expect(await subscribed(page)).toEqual(["/test/"]);
  await leave("push.unsubscribe");
  await expect(toggle(page)).not.toBeChecked();
  await expect.poll(() => subscribed(page)).toEqual([]);
});

/** An iPhone, as far as the page can see. In Safari it has no pushes; an app on its Home Screen has them. */
const iPhone = (page: Page, onHomeScreen: boolean) => page.context().addInitScript((onHomeScreen) => {
  if (!onHomeScreen) Reflect.deleteProperty(window, "PushManager");
  Object.defineProperty(navigator, "userAgent", { value: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile/15E148 Safari/604.1" });
}, onHomeScreen);

test("an iPhone has to have moot on its Home Screen first", async ({ server }) => {
  const INSTALL = "To get notifications on this device, add moot to your Home Screen: Share, then Add to Home Screen. Then open it there and turn them on.";
  const sanne = await server.setup(), page = await sanne.open("about:blank", { size: "phone" });
  await iPhone(page, false);
  await page.goto(PAGE);
  await expect(page.getByText(INSTALL)).toBeVisible();
  await expect(toggle(page)).toHaveCount(0);
  // The bell says the same, before one has chosen anything and after it.
  await page.goto("/c/1");
  await bell(page).click();
  await expect(page.getByRole("menu").getByText(INSTALL)).toBeVisible();
  await page.getByRole("menuitemradio", { name: "Every message" }).click();
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(page.getByText(INSTALL)).toBeVisible();
});

test("blocked on an iPhone: an app on the Home Screen has no site settings, so it is sent to the Settings app", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("about:blank", { size: "phone" });
  await iPhone(page, true);
  await page.goto(PAGE);
  await toggle(page).click(); // a headless browser refuses for whoever is asked
  await expect(page.getByText("Notifications from moot are turned off on this device. Turn them on in the Settings app, under Notifications, moot.")).toBeVisible();
  await expect(page.getByText(BLOCKED)).toHaveCount(0);
});

test("your own level holds for every channel without one of its own, live", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await sanne.api("channel.create", { name: "random" });
  await ben.api("channel.join", { channel: "random" });
  await ben.api("channel.set_notify", { channel: "random", notify: "all" });
  const page = await ben.open(PAGE), second = await ben.open(PAGE);
  await expect(about(page, "Mentions, direct messages and my threads")).toBeChecked();
  await about(page, "Nothing").click();
  for (const one of [page, second]) await expect(about(one, "Nothing")).toBeChecked();
  await expect.poll(async () => (await ben.api("client.boot", {})).me.notify).toBe("none");
  await page.goto("/c/1");
  await bell(page).click();
  await expect(page.getByRole("menuitemradio", { name: "As in my settings Nothing", exact: true })).toBeChecked();
  await page.goto("/c/random");
  await bell(page).click();
  await expect(page.getByRole("menu")).toContainText("Notify me about");
  await expect(page.getByRole("menuitemradio", { name: "Every message" })).toBeChecked();
});

test("E7-20 notifications off on all devices stay off on each of them, until somebody turns them on there", async ({ browser, server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), phone = new Person(browser, server, ben);
  await sanne.api("message.send", { channel: 1, text: "Hi" });
  const page = await device(ben), other = await device(phone), ends = page.waitForRequest(/\/api\/v1\/push\.unsubscribe$/), all = (one: Page) => one.getByRole("button", { name: "Turn off on all my devices" });
  await turnOn(page);
  await turnOn(other);
  await other.goto("about:blank"); // it is in his pocket
  await all(page).click();
  expect((await ends).postDataJSON()).toEqual({});
  await expect(page.getByText("You get no more notifications from Test.")).toBeVisible();
  await expect(toggle(page)).not.toBeChecked();
  await expect.poll(() => subscribed(page)).toEqual([]);

  // The other one hears of it when he opens moot there, and does not ask again.
  phone.expectErrors(/410/);
  await other.goto(PAGE);
  await expect(toggle(other)).not.toBeChecked();
  await expect.poll(() => subscribed(other)).toEqual([]);
  let asks = 0;
  other.on("request", (request) => { if (/\/push\.(keep|key)$/.test(request.url())) asks++; });
  await other.reload();
  await expect(toggle(other)).not.toBeChecked();
  expect(asks).toBe(0);
  await turnOn(other); // by himself, here
  await other.reload();
  await expect(toggle(other)).toBeChecked();
  await expect(toggle(page)).not.toBeChecked();

  // It works too where a browser has none, and one that fails leaves all as it was.
  await other.route("**/api/v1/push.unsubscribe", (route) => route.fulfill({ status: 500 }));
  phone.expectErrors(/500/);
  await all(other).click();
  await expect(other.getByText("You get no more notifications from Test.")).toHaveCount(0);
  await expect(toggle(other)).toBeChecked();
  expect(await subscribed(other)).toEqual(["/test/"]);
  await phone.close();
});

test("the bell says when this device shows no notifications, and turns them on", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), his = await device(ben, "/c/1"), menu = his.getByRole("menu");
  const OFF = "Notifications are off on this device.", on = menu.getByRole("menuitem", { name: "Turn on notifications" });
  await bell(his).click();
  await expect(menu.getByText(OFF)).toBeVisible();
  const asked = subscribes(his);
  await on.click();
  await asked;
  await expect.poll(() => subscribed(his)).toEqual(["/test/"]);
  await bell(his).click();
  await expect(menu.getByRole("menuitemradio")).toHaveText(["As in my settings Mentions", "Every message", "Mentions", "Nothing"]);
  await expect(menu.getByText(OFF)).toHaveCount(0);
  await expect(on).toHaveCount(0);

  // Also for who has turned them off here: this is a press for this device, and not for the channel.
  await his.goto(PAGE);
  await toggle(his).click();
  await expect.poll(() => subscribed(his)).toEqual([]);
  await his.goto("/c/1");
  await bell(his).click();
  await on.click();
  await expect.poll(() => subscribed(his)).toEqual(["/test/"]);

  // Who cannot have them reads why.
  const hers = await device(sanne, "/c/1", true);
  await choose(hers, "Mentions");
  await bell(hers).click();
  await expect(hers.getByRole("menu").getByText(BLOCKED)).toBeVisible();
});

test("the bell turns pushes on for who wants to hear something, and says why when it cannot", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), his = await device(ben, "/c/1");
  await choose(his, "Nothing");
  const asked = subscribes(his);
  await choose(his, "Every message");
  await asked;
  await expect.poll(() => subscribed(his)).toEqual(["/test/"]);

  // Who has turned them off on this device has chosen that: the level is for the others.
  await his.goto(PAGE);
  await toggle(his).click();
  await expect(toggle(his)).not.toBeChecked();
  await expect.poll(() => subscribed(his)).toEqual([]);
  await his.goto("/c/1");
  let calls = 0;
  his.on("request", (request) => { if (request.url().endsWith("/push.key")) calls++; });
  await choose(his, "Mentions");
  await expect.poll(async () => (await ben.api("channel.show", { channel: 1 })).me?.notify).toBe("mentions");
  expect(calls).toBe(0);

  const hers = await device(sanne, "/c/1", true);
  await choose(hers, "Mentions"); // it has that already, and she has not been asked yet
  await expect(hers.getByText(BLOCKED)).toBeVisible();
});
