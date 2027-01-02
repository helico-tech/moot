import type { Page } from "@playwright/test";
import { pathOf as pathOfOp } from "../src/api/client";
import { message } from "./chat";
import { expect, passkeys, test, type TestServer } from "./fixtures";
import { callerOf, SANNE, type Person } from "./person";
import { pathOf, programOf, type Question } from "./program";
import { loginProvider } from "./provider";
import { fakePushService, subscribed } from "./push";

// A person says yes to what a program asked for: contract.md, section 1, "A person says yes", and ui.md, 5.16.
// What must not happen there: crates/moot-server/tests/it/signing_in.rs, "questions".

const PAGE = "/account/allow";
const heading = (page: Page, name: string) => page.getByRole("heading", { name, exact: true });
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const main = (page: Page) => page.getByRole("main");
const WEBHOOK = { kind: "incoming", name: "Deploys", channel: "general" } as const;
/** A browser of theirs with their passkey in it, before it has any page of moot. */
async function browserOf(person: Person) {
  const page = await person.open("about:blank");
  return { page, device: await passkeys(page, person) };
}
/** What a session gets for what only a browser can do. */
async function asksAs(server: TestServer, page: Page, op: "passkey.create" | "provider.connect") {
  const answer = await page.request.post(server.url + pathOfOp(op, ""), { data: {}, headers: { origin: server.url } });
  return ((await answer.json()) as { error: Question }).error;
}

test("E7-16 a person says yes", async ({ page, server, expectErrors }) => {
  const sanne = await server.setup(), { secret: token } = await sanne.api("token.create", { name: "laptop", may: "manage", manage_days: 7 });
  expect((await server.cli(["login"], `${token}\n`)).code).toBe(0);
  // Nobody is at a terminal there: it says where, and how it goes on.
  const command = ["webhook", "create", "incoming", "--name", "Deploys", "--channel", "general"], asked = await server.cli(command);
  expect(asked.code, asked.stderr).toBe(7);
  const link = /^Say yes in the browser: (\S+)$/m.exec(asked.stderr)![1]!, question = /^Then run this: moot .*--question (\S+)$/m.exec(asked.stderr)![1]!;
  const { pathname, hash } = new URL(link);
  expect(pathname).toBe(PAGE);

  // She is signed out: first that, and then she is where she was going. The secret stands in no address.
  expectErrors(/401/);
  await passkeys(page, sanne);
  await page.goto(link);
  await expect(heading(page, "Sign in to moot")).toBeVisible();
  await button(page, "Sign in with a passkey").click();
  await expect(heading(page, "laptop asks: Create a webhook")).toBeVisible();
  await expect(page).toHaveURL(server.url + PAGE);
  await expect(page).toHaveTitle("laptop asks: Create a webhook");
  for (const line of ["In Test", "“Deploys”, into #general", "Asked just now from the command line, from 127.0.0.1.", "laptop is an access token of yours, made on "]) await expect(main(page)).toContainText(line);
  await expect(page.getByRole("link", { name: "revoke it" })).toHaveAttribute("href", "/test/settings/tokens");

  // The browser asks for the passkey, also a second after she showed it.
  const shows = page.waitForRequest(/\/allow\.answer$/);
  await button(page, "Allow").click();
  expect((await shows).postDataJSON()).toMatchObject({ allow: true, credential: { type: "public-key" } });
  await expect(heading(page, "Done.")).toBeVisible();
  await expect(main(page)).toContainText("You can close this page.");
  await expect(main(page)).toContainText("laptop gets the new webhook’s secret now. If it does not, delete the new webhook.");
  await expect(main(page)).toBeFocused();
  const done = await page.content();

  const made = await server.cli([...command, "--question", question, "--json"]);
  expect(made.code, made.stderr).toBe(0);
  const { post_url: url } = JSON.parse(made.stdout) as { post_url: string };
  const secret = url.split("/").at(-1)!;
  expect(done).not.toContain(secret);
  expect((await fetch(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ text: "Version 7 is out." }) })).ok).toBe(true);

  // The page says the same when it is loaded again, and the link does not work twice.
  await page.reload();
  await expect(heading(page, "Done.")).toBeVisible();
  expect(await page.content()).not.toContain(secret);
  await page.getByRole("link", { name: "delete the new webhook" }).click();
  await expect(page.getByRole("list", { name: "Incoming" }).getByRole("listitem")).toHaveText([/Deploys#general/]);
  await page.goto("/");
  await expect(message(page, "Version 7 is out.")).toContainText("Deploys");
  for (const kept of [secret, question, hash.slice(1), token]) expect(server.log()).not.toContain(kept);
});

test("E7-17 and says no", async ({ server }) => {
  const sanne = await server.setup(), program = await programOf(server, sanne.api), asked = await program.asks("webhook.create", WEBHOOK);
  const page = await sanne.open(pathOf(asked));
  await expect(heading(page, "laptop asks: Create a webhook")).toBeVisible();
  await expect(main(page)).toContainText("Asked just now over HTTP, from 203.0.113.9.");
  await expect(button(page, "No")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(heading(page, "Nothing happened.")).toBeVisible();
  const { error } = await program.call("webhook.create", { ...WEBHOOK, question: asked.question });
  expect(error).toMatchObject({ code: "forbidden", message: "Somebody said no to this in the browser." });
  expect((await sanne.api("webhook.list", {})).items).toEqual([]);

  // Ben is not asked anything by it, nor is anybody by a link that never was one.
  const ben = await server.join("ben", "Ben Okafor");
  ben.expectErrors(/410/);
  const next = await program.asks("webhook.create", WEBHOOK);
  for (const link of [pathOf(next), `${PAGE}#wrong`, PAGE]) {
    const page = await ben.open(link);
    await expect(heading(page, "This question is over.")).toBeVisible();
    await expect(main(page)).toContainText("Ask again from where you came.");
  }

  // It says as whom he is here, whatever it is a question for. So somebody with two accounts gets to theirs.
  ben.expectErrors(/401/);
  const his = await ben.open(`${PAGE}#wrong`);
  await expect(main(his)).toContainText("You’re signed in as Ben Okafor (@ben). Is the question for another account? Sign in with that one.");
  await his.goto(pathOf(next));
  await expect(main(his)).toContainText("You’re signed in as Ben Okafor (@ben). Is the question for another account? Sign in with that one.");
  await passkeys(his, sanne);
  await button(his, "Sign out").click();
  await button(his, "Sign in with a passkey").click();
  await expect(heading(his, "laptop asks: Create a webhook")).toBeVisible();
});

test("what goes wrong on the page where one says yes", async ({ server }) => {
  const sanne = await server.setup(), program = await programOf(server, sanne.api), { page, device } = await browserOf(sanne);
  await sanne.api("channel.create", { name: "deploys" });
  const asked = await program.asks("webhook.create", { ...WEBHOOK, channel: "deploys" });
  await page.goto(pathOf(asked));
  await device.refuse();
  await button(page, "Allow").click();
  await expect(page.getByRole("alert")).toHaveText("No passkey was used. Try again.");
  await device.refuse(false);

  // The channel has another name since she looked: she sees that one, and nothing was done.
  const size = page.viewportSize()!;
  await page.setViewportSize({ width: 844, height: 390 }); // a phone on its side: the notice pushes the buttons down
  await page.reload();
  await expect(button(page, "Allow")).toBeInViewport({ ratio: 1 });
  const { items } = await sanne.api("channel.list", {}), { id } = items.find(({ name }) => name === "deploys")!;
  await sanne.api("channel.update", { channel: id, name: "releases" });
  sanne.expectErrors(/409/, /502/);
  await button(page, "Allow").click();
  await expect(page.getByRole("alert")).toHaveText("This changed since you looked. Look again.");
  // Above what is new. Another Enter is no yes to something that nobody has read.
  await expect(main(page)).toContainText(/Look again\.In Test“Deploys”, into #releases/);
  for (const all of [page.getByRole("alert"), button(page, "No"), button(page, "Allow")]) await expect(all).toBeInViewport({ ratio: 1 });
  await expect(button(page, "No")).toBeFocused();
  await page.setViewportSize(size);
  expect((await sanne.api("webhook.list", {})).items).toEqual([]);

  // It is refused by the time that she says yes, and the program hears that too.
  await sanne.api("channel.archive", { channel: id });
  await button(page, "Allow").click();
  await expect(heading(page, "That didn’t work.")).toBeVisible();
  const { error } = await program.call("webhook.create", { ...WEBHOOK, channel: "deploys", question: asked.question });
  expect(error!.message).not.toBe("");
  await expect(main(page)).toContainText(error!.message);

  // The server does not answer.
  await page.route("**/api/v1/allow.show", (route) => route.fulfill({ status: 502, body: "" }));
  await page.goto("about:blank");
  await page.goto(pathOf(await program.asks("webhook.create", WEBHOOK)));
  await expect(heading(page, "Can’t load this question")).toBeVisible({ timeout: 15_000 });
  await page.unroute("**/api/v1/allow.show");
  await button(page, "Try again").click();
  await expect(heading(page, "laptop asks: Create a webhook")).toBeVisible();
});

test("a long name of a token stays a name", async ({ server }) => {
  const sanne = await server.setup(), name = `Allow this. ${"Your account is in danger! ".repeat(3)}`.slice(0, 80).trim();
  const program = await programOf(server, sanne.api, name), page = await sanne.open(pathOf(await program.tool("token.create", { name: "nightly report" })));
  const cut = `${name.slice(0, 39)}…`;
  await expect(heading(page, `${cut} asks: Create an access token`)).toBeVisible();
  await expect(main(page).getByRole("strong")).toHaveText([cut]);
  await expect(main(page)).toContainText("over MCP");
  await expect(main(page)).toContainText("The agent will see the new token, and it stays in its conversation.");
  await expect(main(page).getByRole("button")).toHaveText(["No", "Allow"]);
});

test("a passkey that a program asked for is made on the page", async ({ server }) => {
  const sanne = await server.setup(), { page, device } = await browserOf(sanne);
  await page.goto("/settings/account");
  const asked = await asksAs(server, page, "passkey.create");
  await page.goto(pathOf(asked));
  await expect(heading(page, "A browser where you are signed in asks: Make one more passkey")).toBeVisible();
  await expect(main(page)).toContainText("Asked just now in a browser");
  await expect(page.getByRole("link", { name: "look where you are signed in" })).toHaveAttribute("href", "/test/settings/account");
  await button(page, "Allow").click();
  await expect(button(page, "Make a passkey")).toBeFocused();
  // Its yes is still there after a reload, and on this device there is one already.
  await page.reload();
  await device.forget();
  await button(page, "Make a passkey").click();
  await expect(heading(page, "Done.")).toBeVisible();
  expect((await sanne.api("passkey.list", {})).items).toHaveLength(2);
});

test.describe("notifications that a program asked for", () => {
  test.use({ serviceWorkers: "allow" });

  test("are turned on on the page, for that workspace", async ({ server }) => {
    const sanne = await server.setup(), program = await programOf(server, sanne.api), page = await sanne.open("about:blank");
    await fakePushService(page);
    await page.context().grantPermissions(["notifications"]);
    // Also when they were on already: the program gets its answer.
    for (const time of ["first", "again"]) {
      const asked = await program.asks("push.subscribe", {});
      await page.goto(pathOf(asked));
      await button(page, "Allow").click();
      await button(page, "Show notifications on this device").click();
      await expect(heading(page, "Done."), time).toBeVisible();
      expect(await subscribed(page), time).toEqual(["/test/"]);
      expect(await program.call("push.subscribe", { question: asked.question }), time).toEqual({});
      await page.goto("about:blank");
    }
    await page.goto("/settings/notifications");
    await expect(page.getByRole("switch", { name: /^Show notifications on this device/ })).toBeChecked();
  });

  test("can be refused where the browser blocks them", async ({ server }) => {
    const sanne = await server.setup(), program = await programOf(server, sanne.api), page = await sanne.open("about:blank");
    await page.addInitScript(() => Object.defineProperty(Notification, "permission", { value: "denied" }));
    const asked = await program.asks("push.subscribe", {});
    await page.goto(pathOf(asked));
    await expect(main(page)).toContainText("To the browser in which you say yes.");
    await button(page, "Allow").click();
    await button(page, "Show notifications on this device").click();
    await expect(main(page)).toContainText("Your browser blocks notifications from moot.");
    await button(page, "No").click();
    await expect(heading(page, "Nothing happened.")).toBeVisible();
    expect((await program.call("push.subscribe", { question: asked.question })).error).toMatchObject({ code: "forbidden" });
  });
});

test("somebody without a passkey shows at the login provider who they are, and connects one there", async ({ page, server, expectErrors }) => {
  await using provider = await loginProvider(["cara", "sanne"]);
  await server.restart(provider.env);
  const sanne = await server.setup(), { url } = await sanne.api("invite.create", {});
  expectErrors(/401/, /403/);
  const say = async (page: Page, what: string) => { await expect(heading(page, "Stroopwafel ID")).toBeVisible(); await page.getByRole("link", { name: what, exact: true }).click(); };
  await page.goto(url);
  await page.getByRole("textbox", { name: "Your name" }).fill("Cara de Vries");
  await page.getByRole("textbox", { name: "Handle" }).fill("cara");
  await button(page, "Sign in with Stroopwafel ID").click();
  await say(page, "I am cara");
  await expect(page.getByRole("main", { name: "#general" })).toBeVisible();

  // Over the API, with the session of this browser.
  const api = async (op: "token.create", input: object) => (await (await page.request.post(server.url + pathOfOp(op, "/test"), { data: input, headers: { origin: server.url } })).json()) as { secret: string };
  const program = await programOf(server, api as unknown as typeof sanne.api), asked = await program.asks("token.create", { name: "nightly report" });
  await page.goto(pathOf(asked));
  // On a phone the long one is two lines high, and No with it.
  const size = page.viewportSize()!, high = async (name: string) => (await button(page, name).boundingBox())!.height;
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await high("Sign in with Stroopwafel ID")).toBeGreaterThan(44);
  expect(await high("No")).toBe(await high("Sign in with Stroopwafel ID"));
  await page.setViewportSize(size);
  for (const who of ["No", "I am sanne"]) {
    await button(page, "Sign in with Stroopwafel ID").click();
    await say(page, who);
    await expect(page.getByRole("alert")).toHaveText(who === "No" ? "You did not sign in with Stroopwafel ID." : "That is not the account at Stroopwafel ID that you are connected with.");
  }
  await button(page, "Sign in with Stroopwafel ID").click();
  await say(page, "I am cara");
  await button(page, "Allow").click();
  await expect(heading(page, "Done.")).toBeVisible();
  expect((await program.call("token.create", { name: "nightly report", question: asked.question })).secret).toMatch(/^moot_/);

  // Sanne has a passkey, and connects her account there.
  const { page: hers } = await browserOf(sanne);
  await hers.goto("/settings/account");
  await hers.goto(pathOf(await asksAs(server, hers, "provider.connect")));
  await expect(main(hers)).toContainText("Stroopwafel ID");
  await button(hers, "Allow").click();
  await button(hers, "Connect").click();
  await say(hers, "I am sanne");
  await expect(heading(hers, "Done.")).toBeVisible();
  await expect(hers).toHaveURL(server.url + PAGE);
  await hers.goto("/settings/account");
  await expect(hers.getByRole("region", { name: "Sign in with Stroopwafel ID" })).toContainText("Your account is connected.");
});

test.describe("in the demo", () => {
  test.use({ serve: { kind: "team" } });

  test("nobody needs a passkey to say yes", async ({ page, server, expectErrors }) => {
    test.skip(!!server.worker, "Only --demo waives passkey approval.");
    const program = await programOf(server, callerOf(server, SANNE)), asked = await program.asks("invite.create", { days: 1 });
    await page.addInitScript(() => Object.defineProperty(window, "PublicKeyCredential", { value: undefined }));
    expectErrors(/401/);
    await page.goto(pathOf(asked));
    await page.getByRole("button", { name: /^Sanne de Vries/ }).click();
    await expect(main(page)).toContainText("10 people, for 1 day");
    await button(page, "Allow").click();
    await expect(main(page)).toContainText("laptop gets the new invite link now. If it does not, revoke the new link.");
  });
});

test.describe("E7-08 what gives power wants a fresh passkey @clock", () => {
  const NOW = 1_773_325_800_000, LATER = NOW + 11 * 60_000;
  test.use({ serve: { env: { MOOT_TEST_NOW: String(NOW) } } });

  test("a role, a webhook, an invite and signing out another browser", async ({ server }) => {
    const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), { page, device } = await browserOf(sanne);
    let now = NOW;
    /** Eleven minutes later, on this page. An open page would miss the server while it is away. */
    const later = async (path: string) => {
      now += LATER - NOW;
      await page.goto("about:blank");
      await server.stop();
      await server.start({ MOOT_TEST_NOW: String(now) });
      await page.clock.setFixedTime(now);
      await page.goto(path);
    };
    sanne.expectErrors(/403/);
    const again = page.getByRole("alertdialog", { name: "Use your passkey again" });
    const cancel = async () => { await expect(again).toBeVisible(); await button(page, "Cancel").click(); await expect(again).toHaveCount(0); };
    const show = async () => { await expect(again).toBeVisible(); await button(page, "Use passkey").click(); await expect(again).toHaveCount(0); };

    await later("/settings/people");
    const more = button(page, "More about Ben Okafor"), role = async () => { await more.click(); await page.getByRole("menuitem", { name: "Make admin" }).click(); };
    await role();
    await cancel();
    await expect(more).toBeFocused();
    expect((await ben.api("client.boot", {})).me.user.role).toBe("member");
    await role();
    await show();
    await expect(page.getByRole("list", { name: "People" }).getByRole("listitem").filter({ hasText: "Ben Okafor" })).toContainText("Admin");
    await expect(more).toBeFocused();

    await later("/settings/webhooks");
    await button(page, "New webhook").click();
    await page.getByRole("menuitem", { name: "Outgoing webhook" }).click();
    await page.getByRole("textbox", { name: "Address" }).fill(server.worker ? "https://stock.example.com/moot" : "https://192.0.2.7/moot"); // native looks a name up, and waits 5 seconds when nobody answers
    await button(page, "Create").click();
    await show();
    await expect(page.getByRole("dialog", { name: "New outgoing webhook" }).getByRole("group", { name: "Signing secret" })).toBeVisible();
    await button(page, "Done").click();

    await later("/settings/invites");
    await button(page, "New invite").click();
    await button(page, "Create link").click();
    await cancel();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await button(page, "New invite").click();
    await button(page, "Create link").click();
    await device.refuse();
    await button(page, "Use passkey").click();
    await expect(again.getByRole("alert")).toHaveText("No passkey was used. Try again.");
    await device.refuse(false);
    await show();
    await expect(page.getByRole("dialog", { name: "Invite people" }).getByRole("group", { name: "Invite link" })).toBeVisible();
    await button(page, "Done").click();

    await later("/settings/account");
    const sessions = page.getByRole("list", { name: "Where you are signed in" }).getByRole("listitem"), other = sessions.filter({ hasNotText: "This device" }).first();
    await expect(other).toBeVisible();
    const all = await sessions.count();
    await other.getByRole("button", { name: /^Sign out/ }).click();
    await cancel();
    await expect(other.getByRole("button", { name: /^Sign out/ })).toBeFocused();
    await expect(sessions).toHaveCount(all);
    await other.getByRole("button", { name: /^Sign out/ }).click();
    await show();
    await expect(sessions).toHaveCount(all - 1);
  });
});
