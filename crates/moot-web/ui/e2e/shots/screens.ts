import { expect, type Locator, type Page, type Route } from "@playwright/test";
import type { Output } from "../../src/api/client";
import { box, message, send, toStart } from "../chat";
import type { TestServer } from "../fixtures";
import { bytes, give, picture } from "../given";
import { type Passkey, passkeys, stranger, under } from "../passkey";
import { pathOf, type Program, programOf, type Question } from "../program";
import { callerOf, SANNE, NOOR, PRIYA, signIn, DAAN, VERA, type Who } from "../person";
import { fakePushService, subscribed } from "../push";
import type { Serve } from "../server";
import { forgetShifts } from "./scan";

/**
 * The last milestone whose rows of the catalogue are all in `screens`. The story that builds the last screen of a milestone
 * raises it, not the first one (docs/design/testing.md, section 3).
 */
export const MILESTONE: `M${number}` = "M5.3";

export type Screen = {
  /** The row in the screen catalogue of docs/design/ui.md, section 10. */
  id: string;
  path: string | ((server: TestServer) => Promise<string>);
  /** The path is one of the server, and not of the workspace. */
  at?: "server";
  /** Which server: the demo team, signed in as Sanne, unless this and `as` say otherwise. */
  server?: Serve["kind"];
  as?: "nobody" | Who;
  env?: Serve["env"];
  /** Before the page opens: `page.route`, for an answer that is slow, wrong, or has a random link in it. */
  before?: (page: Page, server: TestServer) => Promise<unknown>;
  /** From the open page to the state: clicks and types as a person would. Never sets state inside the app. */
  reach?: (page: Page, server: TestServer) => Promise<unknown>;
  /** The mouse stays on this, and does not go out of the way. */
  rest?: (page: Page) => Locator;
  /** The only size that has it. */
  only?: "desktop" | "phone";
  /** Something on it stays busy: a loading state, or a spinner in the kit. */
  busy?: true;
  /** It needs a service worker, for the notifications. Without this the browser of the camera has none. */
  workers?: true;
  /** What the browser may complain about, because this state needs a fault. */
  allow?: RegExp[];
};

const press = (page: Page, name: string) => page.getByRole("button", { name }).click();
/** Opens a picture in the viewer. */
const viewing = (name: string) => async (page: Page) => {
  await press(page, `Open ${name}`);
  await page.getByRole("dialog", { name }).getByRole("img").evaluate((img: HTMLImageElement) => img.decode());
};
const make = (page: Page) => press(page, "Make a passkey");
const fill = async (page: Page, fields: Record<string, string>) => {
  for (const [name, text] of Object.entries(fields)) await page.getByRole("textbox", { name, exact: true }).fill(text);
};
/** Signs in with an authenticator that has this passkey, or that refuses. */
const signInWith = (whose?: { passkey?: Passkey }) => async (page: Page) => {
  const device = await passkeys(page, whose);
  if (!whose) await device.refuse();
  await press(page, "Sign in with a passkey");
  await page.getByRole("alert").waitFor();
};

/** What the server answers when something goes wrong in it, with the number of the request. */
const FAILED = { status: 500, json: { error: { code: "internal", message: "That didn’t work. Try again.", field: null, retry_after: null, request: "7k2m9xqd" } } };
const fails = (operation: string) => (page: Page) => page.route(`**/api/v1/${operation}`, (route) => route.fulfill(FAILED));

/** The file with the dialogs and the list of all channels never comes (`app/later.tsx`). */
const noDialogs = (page: Page) => page.route("**/assets/later-parts*", () => {});

/** An invite link, for somebody who is signed out. `ended`: Sanne has cancelled it since. */
const inviteLink = (ended = false) => async (server: TestServer) => {
  const api = callerOf(server, SANNE), { url, invite } = await api("invite.create", {});
  if (ended) await api("invite.revoke", { invite_id: invite.id });
  return url;
};
/** Two runs give the same picture: the link has a token that is not random, and for this computer a port that is not either. */
const sameLink = (page: Page) => page.route("**/api/v1/invite.create", async (route) => {
  const response = await route.fetch(), made = (await response.json()) as Output<"invite.create">, { protocol, origin, pathname } = new URL(made.url);
  await route.fulfill({ response, json: { ...made, url: `${protocol === "https:" ? origin : "http://localhost:8484"}${pathname}#demo-link-not-real` } });
});
/** The same for a sign-in link. */
const sameSignInLink = (page: Page) => page.route("**/api/v1/account.sign_in_link", async (route) => {
  const response = await route.fetch(), made = (await response.json()) as Output<"account.sign_in_link">;
  await route.fulfill({ response, json: { ...made, url: "https://chat.example.com/link#demo-link-not-real" } });
});
/** The same for an access token, and for the address that stands below it. */
const sameToken = (page: Page) => page.route("**/api/v1/token.create", async (route) => {
  const response = await route.fetch(), made = (await response.json()) as Output<"token.create">;
  await route.fulfill({ response, json: { ...made, secret: "moot_demo-token-not-real-0000000000000000000000000" } });
});
/** Those of the server: one of each kind, of which one was used. The day that Manage ends is that of the pictures. */
const serverTokens = async (page: Page, server: TestServer) => {
  const api = callerOf(server, SANNE);
  for (const one of [{ name: "status page", may: "read" }, { name: "laptop", may: "write" }, { name: "clean-up of June", may: "manage", manage_days: 7 }] as const) await api("account.create_token", one);
  await page.route("**/api/v1/account.list_tokens", async (route) => {
    const response = await route.fetch(), list = (await response.json()) as Output<"account.list_tokens">;
    await route.fulfill({ response, json: { ...list, items: list.items.map((one) => ({ ...one, last_used_at: one.name === "laptop" ? 1_773_325_800_000 : null })) } });
  });
};
const sameServerToken = (page: Page) => page.route("**/api/v1/account.create_token", async (route) => {
  const response = await route.fetch(), made = (await response.json()) as Output<"account.create_token">;
  await route.fulfill({ response, json: { ...made, secret: "moot_server_demo-token-not-real-00000000000000000000" } });
});
/** The same for the address of a webhook. */
const sameWebhook = (page: Page) => page.route("**/api/v1/webhook.create", async (route) => {
  const response = await route.fetch(), made = (await response.json()) as Output<"webhook.create">;
  await route.fulfill({ response, json: { ...made, post_url: "https://chat.example.com/stroopwafel/hooks/demo-webhook-not-real-000000000000000000000" } });
});
const newWebhook = (kind: "Incoming" | "Outgoing") => async (page: Page) => {
  await press(page, "New webhook");
  await page.getByRole("menuitem", { name: `${kind} webhook` }).click();
  await page.getByRole("dialog", { name: `New ${kind.toLowerCase()} webhook` }).waitFor();
};
/** An item of the ⋯ of a passkey of Sanne, or of somebody on the server. */
const about = (name: string, item?: string) => async (page: Page) => {
  await page.getByRole("button", { name: `More about ${name}`, exact: true }).click();
  await page.getByRole("menuitem").first().waitFor();
  if (item) await page.getByRole("menuitem", { name: item }).click();
};
/** Revoke on a token. On a phone it is behind ⋯. */
const revokeLaptop = async (page: Page) => {
  const one = page.getByRole("listitem").filter({ hasText: "laptop" });
  await one.getByRole("button").click();
  if (await one.getByRole("button", { name: /^More/ }).count()) await page.getByRole("menuitem", { name: "Revoke" }).click();
  await page.getByRole("alertdialog").waitFor();
};
/** A bot that signs in with tokens, of which one was used. */
const reportBot = async (page: Page, server: TestServer) => {
  const api = callerOf(server, SANNE), { id: user } = await api("user.create_bot", { handle: "report-bot", name: "Report bot" });
  for (const name of ["deploy script", "daily report"]) await api("token.create", { name, user });
  await page.route("**/api/v1/token.list", async (route) => {
    const response = await route.fetch(), list = (await response.json()) as Output<"token.list">;
    await route.fulfill({ response, json: { ...list, items: list.items.map((one) => ({ ...one, last_used_at: one.name === "deploy script" ? 1_773_325_800_000 : null })) } });
  });
};
/** The page where Sanne says yes to what a program asked for, with a token of hers that may manage. */
const allowLink = (asks: (program: Program) => Promise<Question>) => async (server: TestServer) => pathOf(await asks(await programOf(server, callerOf(server, SANNE))));
const asksForAWebhook = (program: Program) => program.asks("webhook.create", { kind: "incoming", name: "Deploys", channel: "deploys" });
/** What a program asks for that has a token of the server, and is in no workspace. */
const allowOnServer = (asks: (program: Program) => Promise<Question>) => async (server: TestServer) => pathOf(await asks(await programOf(server, callerOf(server, SANNE), "laptop", "account.create_token")));
const ROWING = { name: "Canal Rowing Club", address: "canal-rowing" };
const deleteRowing = (server: TestServer) => callerOf(server, SANNE)("workspace.delete", { address: ROWING.address });
/** A sign-in link for Sanne. */
const signInLink = async (server: TestServer) => (await callerOf(server, SANNE)("account.sign_in_link", {})).url;
/** The same for the address of a workspace, which begins with that of the server. */
const samePort = (page: Page) => page.getByText(/localhost:\d+/).evaluateAll((all) => { for (const { childNodes } of all) for (const text of childNodes) if (text.nodeValue) text.nodeValue = text.nodeValue.replace(/localhost:\d+/, "localhost:8484"); });
/** A server that Sanne has just set up, on which she is alone. */
const ownServer = async (page: Page, server: TestServer) => { await signIn(page.context(), server, await server.setup()); };
/** One that is set up, and nobody is signed in. */
const setUp = (_: Page, server: TestServer) => server.setup();
/** With a login provider. It is never asked: what comes from there is in the address, or in an answer of moot. */
const STROOPWAFEL_ID = { MOOT_OIDC_ISSUER: "http://localhost:1", MOOT_OIDC_CLIENT_ID: "moot", MOOT_OIDC_CLIENT_SECRET: "not-a-real-secret", MOOT_OIDC_NAME: "Stroopwafel ID" };
/** Account on such a server, for Sanne, whose account is connected. `only`: and who has no passkey. */
const connected = (only = false) => async (page: Page, server: TestServer) => {
  await ownServer(page, server);
  await page.route("**/api/v1/account.show", async (route) => { const response = await route.fetch(); await route.fulfill({ response, json: { ...(await response.json()) as object, connected: true } }); });
  if (only) await page.route("**/api/v1/passkey.list", (route) => route.fulfill({ json: { items: [], count: 0, truncated: false, next: null } }));
};
/** While the server needs attention, the way to it carries a warning too. */
const serverWarning = (page: Page) => page.route("**/api/v1/account.show", async (route) => {
  const response = await route.fetch();
  await route.fulfill({ response, json: { ...await response.json() as Output<"account.show">, server_wrong: true } });
});

/** Fixed disk space and times, not those of the machine that takes the picture. */
const health = (state: "well" | "wrong" | "empty" | "log") => async (page: Page, server: TestServer) => {
  const wrong = state === "wrong", empty = state === "empty", at = 1_773_324_000_000;
  if (wrong) await serverWarning(page);
  if (state === "log") await callerOf(server, SANNE)("server.set_log", { log: "http=debug", slow: "200ms" });
  await page.route("**/api/v1/server.check", async (route) => {
    const response = await route.fetch(), check = await response.json() as Output<"server.check">;
    await route.fulfill({ response, json: {
      ...check, started_at: at - 3_600_000, connected: empty ? 0 : 7,
      wrong: wrong ? [{ what: "disk_low", message: "The disk is nearly full. Make room before writes fail." }] : [],
      disk: { free: wrong ? 320_000_000 : 58_000_000_000, server: 136_000, log: 0, copies: 480_000, before: 0, backups: 0 },
      workspaces: empty ? [] : [{ id: 1, database: 26_000_000, wal: 340_000, files: 108_000_000, slowest_op: "message.search", slowest_ms: 226, longest_wait_ms: 18 }],
      pushes: empty ? [] : [{ service: "Apple", browsers: 3, sent: 14, failed: 0, skipped: [{ reason: "looking", count: 8 }], last_sent_at: at }],
      webhooks: empty ? [] : [{ id: 2, workspace_id: 1, sent: 11, failed: 0, waiting: 0 }],
      settings: { file: "config.toml", settings: [{ name: "url", source: "file" }, { name: "log", source: "option" }] },
    } satisfies Output<"server.check"> });
  });
  const items: Output<"server.list_problems">["items"] = empty ? [] : [{
    event: "http.slow", level: "warn", count: 2, first_at: at - 90_000, last_at: at,
    line: "Answered, but slowly. op=message.search workspace=1 ms=226", requests: ["7k2m9xqd", "8kng2t0x"],
  }];
  await page.route("**/api/v1/server.list_problems", (route) => route.fulfill({ json: { items, count: items.length, limit: 5, truncated: false, next_cursor: null } }));
};

/** An item of the menu behind the name of the workspace. */
const workspaceMenu = async (page: Page) => {
  await page.getByRole("button", { name: /^Stroopwafel Software/ }).click();
  await page.getByRole("menuitem").first().waitFor();
};
const newWorkspace = async (page: Page) => {
  await workspaceMenu(page);
  await page.getByRole("menuitem", { name: "New workspace" }).click();
  await page.getByRole("dialog", { name: "New workspace" }).waitFor();
  await samePort(page);
};
const invitePeople = async (page: Page) => {
  await page.getByRole("button", { name: "Invite people" }).first().click();
  await page.getByRole("dialog", { name: "Invite people" }).waitFor();
};
const createLink = async (page: Page) => {
  await invitePeople(page);
  await page.getByRole("button", { name: "Create link" }).click();
  await page.getByRole("group", { name: "Invite link" }).waitFor();
};

/** The palette with this in its field. A phone has no keys, but the box at the top of the list. */
const jump = (text = "") => async (page: Page) => {
  await page.getByRole("button", { name: "Jump to or search" }).click();
  await page.getByRole("option").first().waitFor();
  await page.waitForLoadState("networkidle"); // the channels that one is not in
  if (text) await page.getByRole("combobox", { name: "Jump to or search" }).fill(text);
};
/** What the search found. */
const found = (page: Page) => page.getByRole("list", { name: "Results" }).getByRole("link");
/** Does what asks for other results, and waits until those are there: the old ones stay until then. */
const asks = async (page: Page, act: () => Promise<unknown>) => {
  const answer = page.waitForResponse("**/api/v1/message.search");
  await act();
  await answer;
  await found(page).or(page.getByRole("heading", { name: /^Nothing found/ })).first().waitFor();
  await page.locator("[aria-label=Results][aria-busy=true]").waitFor({ state: "detached" });
};
/** Looks for messages with this, and waits for the answer. */
const search = (text: string) => (page: Page) => asks(page, () => page.getByRole("textbox", { name: "Search messages" }).fill(text));
/** The list of who wrote it, with this in its field. */
const from = async (page: Page, text = "") => {
  await press(page, "From: anyone");
  await page.getByRole("combobox", { name: "Find someone" }).fill(text);
  await page.getByRole("option").first().waitFor();
};
const byDaan = async (page: Page) => { await from(page, "Daan"); await asks(page, () => page.getByRole("option", { name: "Daan Visser" }).click()); };
const newChannel = async (page: Page) => {
  await page.getByRole("button", { name: "New channel" }).click();
  await page.getByRole("dialog", { name: "New channel" }).waitFor();
};
/** The direct message with this name in the sidebar. */
const direct = (name: string) => (page: Page) => page.getByRole("group", { name: "Direct messages" }).getByRole("link", { name }).click();
const newMessage = (...people: string[]) => async (page: Page) => {
  await page.getByRole("button", { name: "New message" }).click();
  await page.getByRole("dialog", { name: "New message" }).waitFor();
  for (const name of people) {
    await page.getByRole("combobox", { name: "To" }).fill(name);
    await page.getByRole("option", { name }).click();
  }
};
/** Who somebody is, from the list of people. */
const who = (name: string) => (page: Page) => page.getByRole("complementary").getByRole("link", { name }).click();
/** The same from a message: its author, or on a phone the face. */
const author = (name: string) => (page: Page) => page.getByRole("article").getByRole("button", { name, exact: true }).last().click();
/** Everything has come, and then the server stops. */
const gone = async (page: Page, server: TestServer) => { await page.waitForLoadState("networkidle"); await server.stop(); };
/** An item of the menu ⋯ in the header of a channel. */
const inMenu = (item: string) => async (page: Page) => {
  await page.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menuitem", { name: item }).click();
};

/** What one can do with a message: More, or on a phone a finger that stays on it. */
const actions = async (page: Page, text: string) => {
  const row = message(page, text), menu = page.getByRole("menu");
  if (await page.evaluate(() => matchMedia("(pointer: coarse)").matches)) {
    const { x, y, width, height } = (await row.locator("[data-slot=message-text]").boundingBox())!, touch = await page.context().newCDPSession(page);
    await touch.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: x + width / 2, y: y + height / 2 }] });
    await menu.waitFor();
    await touch.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  } else {
    await row.hover();
    await row.getByRole("button", { name: /^More about / }).click();
    await menu.waitFor();
  }
};
const act = (text: string, item: string) => async (page: Page) => { await actions(page, text); await page.getByRole("menuitem", { name: item }).click(); };
/** The message with 12 reactions, in the middle. Only what is near is on the page. */
const reacted = async (page: Page) => {
  const row = page.getByRole("article").filter({ hasText: "Thank you all for three wonderful years" });
  while (!(await row.count())) {
    await page.getByRole("log").evaluate((el) => { el.scrollTop -= el.clientHeight / 2; });
    await page.evaluate(() => new Promise(requestAnimationFrame));
  }
  await row.evaluate((el) => el.scrollIntoView({ block: "center" }));
};
/** The picker for one of Daan's messages, with this in its field. */
const pick = (text = "") => async (page: Page) => {
  if (await page.evaluate(() => matchMedia("(pointer: coarse)").matches)) {
    await actions(page, DAANS);
    await page.getByRole("menuitem", { name: "Another emoji" }).click();
  } else {
    await message(page, DAANS).hover();
    await page.getByRole("button", { name: "React to Daan Visser’s message" }).click();
  }
  await page.getByRole("group", { name: "Flags" }).waitFor({ state: "attached" });
  if (text) await page.getByRole("combobox", { name: "Search emoji" }).fill(text);
};
/** In `#general`. The one of Sanne follows close on another one of hers. */
const MINE = "Next is the new dashboard for invoices. Lee has a first version on staging. Please try it, and put what you find in this thread.", DAANS = "Then I’ll take out the retry, so we notice if it ever comes back.", EDITED = "No new errors, and memory use is the same. (edited)";
const SENT = "I’ll look at it after lunch.";

/** The thread in `#general` with so many replies. */
const threadOf = (count: number) => async (server: TestServer) => {
  const api = callerOf(server, SANNE), { id } = await api("channel.show", { channel: "general" }), { items } = await api("message.list", { channel: id, limit: 60 });
  return `/c/${id}/t/${items.find(({ reply_count }) => reply_count === count)!.id}`;
};
const pane = (page: Page) => page.getByRole("complementary", { name: "Thread in #general" });
const inThread = (page: Page) => pane(page).locator("[data-slot=message-text]").last().waitFor();
/** Answers for a thread with this, and for the channel as always. */
const forThread = (answer: (route: Route) => unknown) => (page: Page) =>
  page.route("**/api/v1/message.list", (route) => ((route.request().postDataJSON() as { thread_id?: number }).thread_id === undefined ? route.continue() : answer(route)));
/** Priya has answered in a channel that Sanne is not in. */
const threadElsewhere = async (server: TestServer) => {
  const api = callerOf(server, PRIYA), { id } = await api("channel.show", { channel: "design" }), { items } = await api("message.list", { channel: id });
  await api("message.send", { channel: id, thread_id: items.at(-1)!.id, text: "I can send you a picture of one on Friday." });
  return `/c/${id}/t/${items.at(-1)!.id}`;
};
/** The mouse goes to the toolbar of a message, and a finger to its sheet. */
const replyTo = (text: string) => async (page: Page) => {
  if (await page.evaluate(() => matchMedia("(pointer: coarse)").matches)) await act(text, "Reply in thread")(page);
  else { await message(page, text).hover(); await message(page, text).getByRole("button", { name: /^Reply in thread/ }).click(); }
  await pane(page).getByRole("separator", { name: "No replies yet" }).waitFor();
};
/** Daan answers in a thread of Sanne while she is somewhere else, and then she goes there. */
const threadNews = async (page: Page, server: TestServer) => {
  const api = callerOf(server, DAAN), { id: channel } = await api("channel.show", { channel: "general" }), { items } = await api("message.list", { channel, limit: 60 });
  const back = page.getByRole("button", { name: /^Back to your conversations/ }), phone = await back.isVisible();
  // When she leaves before she has read `#website`, that one still counts.
  await (phone ? page.getByRole("button", { name: "Back to your conversations, 1 new for you" }) : page.getByRole("link", { name: "website", exact: true })).waitFor();
  await api("message.send", { channel, thread_id: items.find(({ text }) => text === MINE)!.id, text: "482 is merged. Lee, you can use the index now." });
  if (phone) await back.click();
  await page.getByRole("link", { name: "general, 1 new for you" }).click();
  await page.getByRole("button", { name: "New replies in a thread" }).waitFor();
};

/** Priya writes in `#general`, for as long as the page is open. */
const priyaTypes = async (page: Page, server: TestServer) => {
  const types = () => callerOf(server, PRIYA)("typing.start", { channel: "general" }).catch(() => {}); // the server can be gone first
  const again = setInterval(types, 2_000);
  page.on("close", () => clearInterval(again));
  await types();
  await page.getByText("Priya Nair is typing…").waitFor();
};
/** One page up in `#general`, and then Daan writes. */
const scrolledUp = async (page: Page, server: TestServer) => {
  await page.getByRole("log").evaluate((el) => { el.scrollTop -= el.clientHeight; });
  await page.getByRole("button", { name: "Jump to latest" }).waitFor();
  const api = callerOf(server, DAAN), { channels } = await api("client.boot", {}), channel = channels.find(({ name }) => name === "general")!.id;
  for (const text of ["The retry is out.", "All tests passed.", "Does anybody need something else from me today?"]) await api("message.send", { channel, text });
  await page.getByRole("button", { name: "3 new messages" }).waitFor();
};

const cloudflare = (page: Page) => page.route("**/api/v1/server.info", async (route) => {
  const response = await route.fetch();
  await route.fulfill({ response, headers: { ...response.headers(), "Moot-Deployment": "00000000-0000-0000-0000-000000000001" } });
});

export const screens: Screen[] = [
  { id: "setup/empty", path: (server) => server.setupLink, server: "empty", reach: samePort },
  { id: "setup/errors", path: (server) => server.setupLink, server: "empty", reach: async (page) => { await make(page); await samePort(page); } },
  { id: "setup/no-token", path: "/setup", server: "empty" },
  { id: "setup/cloudflare", path: "/setup", server: "empty", before: cloudflare, reach: (page) => page.getByText("MOOT_SETUP_KEY").waitFor() },
  { id: "setup/key", path: "/setup", server: "empty", before: cloudflare, reach: (page) => press(page, "Use a setup key") },
  { id: "setup/key-error", path: "/setup", server: "empty", before: cloudflare, reach: async (page) => { await press(page, "Use a setup key"); await press(page, "Continue"); } },
  {
    id: "setup/key-retry",
    path: "/setup",
    server: "empty",
    before: cloudflare,
    reach: async (page) => {
      await press(page, "Use a setup key");
      await page.getByLabel("Setup key").fill("not-a-real-operator-key".padEnd(43, "_"));
      await press(page, "Continue");
      await fill(page, { "Workspace name": "Stroopwafel Software", "Your name": "Sanne de Vries" });
      await make(page);
      await page.getByText(/That setup key didn’t work/).waitFor();
      await expect(page.getByLabel("Setup key")).toHaveValue("");
      await samePort(page);
    },
    allow: [/404/],
  },
  {
    id: "setup/bad-token",
    path: "/setup#wrong",
    server: "empty",
    reach: async (page) => {
      await fill(page, { "Workspace name": "Stroopwafel Software", "Your name": "Sanne de Vries" });
      await make(page);
      await page.getByRole("heading", { name: "This setup link doesn’t work" }).waitFor();
    },
    allow: [/404/],
  },
  {
    id: "setup/passkey-failed",
    path: (server) => server.setupLink,
    server: "empty",
    reach: async (page) => {
      await (await passkeys(page)).refuse();
      await fill(page, { "Workspace name": "Stroopwafel Software", "Your name": "Sanne de Vries" });
      await make(page);
      await page.getByRole("alert").waitFor();
      await samePort(page);
    },
  },
  { id: "signin/empty", path: "/login", server: "empty", before: setUp },
  { id: "signin/not-set-up", path: "/login", server: "empty" },
  { id: "signin/cloudflare", path: "/login", server: "empty", before: cloudflare, reach: (page) => page.getByText("Set up moot to create the first account.").waitFor() },
  { id: "signin/failed", path: "/login", server: "empty", before: setUp, reach: signInWith() },
  { id: "signin/unknown", path: "/login", server: "empty", before: setUp, reach: signInWith(stranger()), allow: [/401/] },
  { id: "signin/named", path: "https://chat.example.com/login", server: "empty", before: async (page, server) => { await server.setup(); await under(page, server, "https://chat.example.com"); } },
  {
    id: "signin/limited",
    path: "/login",
    server: "empty",
    before: async (page, server) => {
      await server.setup();
      const error = { code: "rate_limited", message: "Too many tries. Wait 2 minutes and try again.", field: null, retry_after: 90 };
      await page.route("**/api/v1/auth.start", (route) => route.fulfill({ status: 429, json: { error } }));
    },
    reach: signInWith(stranger()),
    allow: [/429/],
  },
  { id: "signin/demo", path: "/login", as: "nobody" },
  {
    id: "signin/demo-failed",
    path: "/login",
    as: "nobody",
    before: (page) => page.route("**/api/v1/auth.demo", (route) => route.fulfill({ status: 500 })),
    reach: async (page) => { await press(page, "Daan Visser"); await page.getByRole("alert").waitFor(); },
    allow: [/500/],
  },
  { id: "signin/needs-https", path: (server) => Promise.resolve(`${server.lanUrl}/login`), server: "empty", before: setUp, reach: samePort },
  { id: "signin/other-address", path: (server) => Promise.resolve(`${server.url.replace("//", "//moot.")}/login`), server: "empty", env: { MOOT_URL: "https://chat.example.com" }, before: setUp },
  { id: "signin/old-browser", path: "/login", server: "empty", before: async (page, server) => { await server.setup(); await page.addInitScript(() => { Reflect.deleteProperty(window, "PublicKeyCredential"); }); } },
  { id: "signin/provider", path: "/login", server: "empty", env: STROOPWAFEL_ID, before: setUp },
  { id: "signin/provider-unknown", path: "/login?provider=unknown", server: "empty", env: STROOPWAFEL_ID, before: setUp, reach: (page) => page.getByRole("alert").waitFor() },
  {
    id: "link/rescue",
    path: "/link",
    as: "nobody",
    before: cloudflare,
    reach: (page) => page.getByText("Running version. It changes after you deploy.").waitFor(),
  },
  { id: "link/rescue-error", path: "/link", as: "nobody", before: cloudflare, reach: (page) => press(page, "Sign in on this device") },
  { id: "link/ready", path: signInLink, as: "nobody" },
  { id: "link/passkey", path: signInLink, as: "nobody", reach: async (page) => { await press(page, "Sign in on this device"); await page.getByRole("button", { name: "Make a passkey" }).waitFor(); } },
  {
    id: "link/asking",
    path: signInLink,
    as: "nobody",
    busy: true,
    before: (page) => page.addInitScript(() => { navigator.credentials.create = () => new Promise(() => {}); }),
    reach: async (page) => { await press(page, "Sign in on this device"); await make(page); await page.getByRole("button", { name: "Look at your browser…" }).waitFor(); },
  },
  {
    id: "link/ended",
    path: async (server) => {
      const url = await signInLink(server);
      await callerOf(server, SANNE)("auth.use_link", { token: new URL(url).hash.slice(1) });
      return url;
    },
    as: "nobody",
    reach: (page) => press(page, "Sign in on this device"),
    allow: [/404/],
  },
  {
    id: "signin/signed-out",
    path: "/",
    server: "empty",
    before: ownServer,
    reach: async (page) => {
      const tab = await page.context().newPage();
      await tab.goto("/");
      await tab.getByRole("navigation").getByRole("button", { name: "Sanne de Vries" }).click();
      await tab.getByRole("menuitem", { name: "Sign out" }).click();
      await page.getByText("You were signed out.").waitFor();
      await tab.close();
    },
  },
  { id: "start/choose", path: "/", at: "server" },
  {
    id: "start/deleted",
    path: "/",
    at: "server",
    before: async (page, server) => {
      const { account } = await callerOf(server, SANNE)("account.show", {});
      await page.addInitScript(([user, workspace]) => { localStorage.setItem("moot.user", user!); localStorage.setItem("moot.workspace", workspace!); }, [String(account.id), ROWING.address]);
      await deleteRowing(server);
    },
  },
  { id: "start/none", path: "/", at: "server", as: NOOR },
  {
    id: "start/none-admin",
    path: "/",
    at: "server",
    before: (page) => page.route("**/api/v1/account.show", async (route) => {
      const response = await route.fetch(), mine = (await response.json()) as Output<"account.show">;
      await route.fulfill({ response, json: { ...mine, workspaces: [] } satisfies Output<"account.show"> });
    }),
  },
  { id: "invite/empty", path: inviteLink(), as: "nobody", allow: [/401/] },
  {
    id: "invite/handle-taken",
    path: inviteLink(),
    as: "nobody",
    reach: async (page) => {
      await fill(page, { "Your name": "Daan Berger", Handle: "daan" });
      await make(page);
      await page.getByText("That handle is taken.").waitFor();
    },
    allow: [/401/, /409/],
  },
  { id: "invite/provider", path: async (server) => (await (await server.setup()).api("invite.create", {})).url, server: "empty", env: STROOPWAFEL_ID, allow: [/401/] },
  { id: "invite/ended", path: inviteLink(true), as: "nobody", allow: [/401/, /410/] },
  { id: "invite/signed-in", path: inviteLink() },
  { id: "invite/join", path: inviteLink(), as: VERA },
  { id: "invite/taken-out", path: inviteLink(), as: NOOR },
  { id: "home/default", path: "/" },
  { id: "home/loading", path: "/", busy: true, before: (page) => page.route("**/api/v1/client.boot", () => {}) },
  {
    id: "home/failed",
    path: "/",
    before: (page) => page.route("**/api/v1/client.boot", (route) => route.fulfill({ status: 500 })),
    reach: (page) => page.getByRole("button", { name: "Try again" }).waitFor(), // it asks twice, a second apart
    allow: [/500/],
  },
  {
    id: "home/first-day",
    path: "/",
    server: "empty",
    before: ownServer,
  },
  { id: "home/workspace-menu", path: "/", reach: workspaceMenu },
  { id: "home/server-warning", path: "/", before: serverWarning, reach: workspaceMenu },
  { id: "home/workspace-menu-member", path: "/", as: PRIYA, reach: workspaceMenu },
  { id: "workspace-new/empty", path: "/", reach: newWorkspace },
  {
    id: "workspace-new/taken",
    path: "/",
    reach: async (page) => {
      await newWorkspace(page);
      await page.getByRole("textbox", { name: "Name" }).fill("Stroopwafel");
      await page.getByRole("button", { name: "Create workspace" }).click();
      await page.getByText("There is already a workspace at this address.").waitFor();
      await samePort(page);
    },
    allow: [/409/],
  },
  { id: "home/user-menu", path: "/", reach: (page) => page.getByRole("navigation").getByRole("button", { name: "Sanne de Vries" }).click() },
  { id: "home/member", path: "/", as: PRIYA },
  { id: "conversation/long", path: "/c/general" },
  { id: "conversation/typing", path: "/c/general", reach: priyaTypes },
  { id: "conversation/unread", path: "/c/deploys" },
  { id: "conversation/mentioned", path: "/c/website", reach: (page) => page.getByRole("article").filter({ hasText: "@sanne" }).waitFor() },
  { id: "conversation/reactions", path: "/c/general", reach: reacted },
  { id: "conversation/private", path: "/c/money" },
  { id: "conversation/first-message", path: "/c/general", reach: toStart },
  { id: "conversation/scrolled-up", path: "/c/general", reach: scrolledUp },
  { id: "conversation/empty", path: "/c/ideas" },
  { id: "conversation/long-name", path: "/c/customer-support-and-refund-requests-europe-2026" },
  { id: "conversation/not-joined", path: "/c/design" },
  { id: "conversation/archived", path: "/c/hackathon-2025" },
  { id: "conversation/archived-member", path: "/c/hackathon-2025", as: PRIYA },
  { id: "conversation/loading", path: "/c/general", busy: true, before: (page) => page.route("**/api/v1/message.list", () => {}) },
  {
    id: "conversation/failed",
    path: "/c/general",
    before: (page) => page.route("**/api/v1/message.list", (route) => route.fulfill({ status: 500 })),
    reach: (page) => page.getByRole("button", { name: "Try again" }).waitFor(), // it asks twice, a second apart
    allow: [/500/],
  },
  { id: "conversation/failed-number", path: "/c/general", before: fails("message.list"), reach: (page) => page.getByText("Number 7k2m9xqd").waitFor(), allow: [/500/] },
  {
    id: "conversation/failed-unsent",
    path: "/c/general",
    before: async (page) => { for (const op of ["list", "send"]) await page.route(`**/api/v1/message.${op}`, (route) => route.fulfill({ status: 500 })); },
    reach: async (page) => {
      await page.getByRole("button", { name: "Try again" }).waitFor(); // it asks twice, a second apart
      const again = page.waitForResponse("**/api/v1/message.list"); // and so it does once more for the message
      await send(page, SENT);
      await again;
      await message(page, SENT).getByText("Not sent.").waitFor();
    },
    allow: [/500/],
  },
  {
    id: "conversation/odd-texts",
    path: "/c/general",
    reach: async (page) => {
      const long = page.getByRole("article").filter({ hasText: "our route to the trade fair" });
      while (!(await long.count())) { // only what is near is on the page
        await page.getByRole("log").evaluate((el) => { el.scrollTop -= el.clientHeight / 2; });
        await page.evaluate(() => new Promise(requestAnimationFrame));
      }
      await long.evaluate((el) => el.scrollIntoView({ block: "center" }));
    },
  },
  {
    id: "conversation/code",
    path: "/c/website",
    // On a phone its first line, with the button, is above what shows.
    reach: async (page) => {
      const code = page.getByRole("group", { name: "Code" });
      await code.waitFor();
      await code.evaluate((el) => { if (el.getBoundingClientRect().top < el.closest("[role=log]")!.getBoundingClientRect().top) el.closest("article")!.scrollIntoView({ block: "start" }); });
    },
  },
  { id: "conversation/hover", path: "/c/general", only: "desktop", rest: (page) => message(page, DAANS) },
  { id: "conversation/hover-joined", path: "/c/general", only: "desktop", rest: (page) => message(page, MINE) },
  { id: "conversation/message-menu", path: "/c/general", reach: (page) => actions(page, MINE) },
  { id: "conversation/message-menu-other", path: "/c/general", as: PRIYA, reach: (page) => actions(page, EDITED) },
  { id: "conversation/editing", path: "/c/general", reach: act(MINE, "Edit") },
  { id: "conversation/delete", path: "/c/general", reach: act(MINE, "Delete") },
  {
    id: "conversation/people",
    path: "/c/general",
    // On a phone the name is that button, and has the count in its own name.
    reach: async (page) => {
      await page.getByRole("main").getByRole("button", { name: "11 people" }).click();
      await page.getByRole("complementary", { name: "People in #general" }).getByRole("listitem").first().waitFor();
    },
  },
  { id: "conversation/thread-open", path: threadOf(14), reach: inThread },
  { id: "conversation/pictures", path: "/c/platform", reach: (page) => page.getByRole("button", { name: "Open Choose a year.webp" }).waitFor() },
  { id: "conversation/viewer", path: "/c/platform", reach: viewing("List of invoices.webp") },
  { id: "conversation/viewer-one", path: "/c/platform", reach: viewing("How 2.4 fits together.webp") },
  {
    id: "conversation/viewer-delete",
    path: "/c/platform",
    reach: async (page) => {
      await viewing("List of invoices.webp")(page);
      await press(page, "Delete file");
      await page.getByRole("alertdialog", { name: "Delete List of invoices.webp?" }).waitFor();
    },
  },
  { id: "conversation/files-failed", path: "/c/platform", before: (page) => page.route("**/files/**", (route) => route.fulfill({ status: 404 })), reach: (page) => page.getByText("Can’t show this file").last().waitFor(), allow: [/404/] },
  { id: "conversation/thread-one", path: threadOf(1), reach: inThread },
  { id: "conversation/thread-empty", path: "/c/general", reach: replyTo(DAANS) },
  {
    id: "conversation/thread-scrolled-up",
    path: threadOf(14),
    reach: async (page) => {
      await inThread(page);
      await pane(page).getByRole("log").evaluate((el) => { el.scrollTop = 0; });
      await pane(page).getByRole("separator", { name: "14 replies" }).waitFor();
    },
  },
  { id: "conversation/thread-deleted", path: threadOf(2), reach: inThread },
  {
    id: "conversation/thread-loading",
    path: threadOf(14),
    busy: true,
    before: forThread(() => undefined),
  },
  {
    id: "conversation/thread-failed",
    path: threadOf(14),
    before: forThread((route) => route.fulfill({ status: 500 })),
    reach: (page) => pane(page).getByRole("button", { name: "Try again" }).waitFor(), // it asks twice, a second apart
    allow: [/500/],
  },
  {
    id: "conversation/thread-not-joined",
    path: threadElsewhere,
    reach: (page) => page.getByRole("complementary", { name: "Thread in #design" }).locator("[data-slot=message-text]").last().waitFor(),
  },
  { id: "conversation/thread-news", path: "/c/website", reach: threadNews },
  {
    id: "conversation/people-bot",
    path: "/c/general/people",
    before: reportBot,
    reach: async (page) => { for (const name of ["Deploys", "Add a bot"]) await page.getByRole("complementary", { name: "People in #general" }).getByText(name, { exact: true }).waitFor(); },
  },
  {
    id: "conversation/people-menu",
    path: "/c/website",
    reach: async (page) => {
      await page.getByRole("main").getByRole("button", { name: "5 people" }).click();
      await page.getByRole("button", { name: "More about Priya Nair" }).click();
      await page.getByRole("menu").waitFor();
    },
  },
  { id: "conversation/people-remove-bot", path: "/c/deploys/people", reach: async (page) => { await about("Deploys", "Remove from channel")(page); await page.getByRole("alertdialog").waitFor(); }, allow: [/400/] },
  {
    id: "conversation/sending",
    path: "/c/general",
    before: (page) => page.route("**/api/v1/message.send", () => {}),
    // Dim after 400 ms, which the clock of the page does not know of.
    reach: async (page) => { await send(page, SENT); await message(page, SENT).waitFor(); await page.evaluate(() => Promise.all(document.getAnimations().map(({ finished }) => finished))); },
  },
  {
    id: "conversation/not-sent",
    path: "/c/general",
    before: (page) => page.route("**/api/v1/message.send", (route) => route.fulfill({ status: 500 })),
    reach: async (page) => { await send(page, SENT); await message(page, SENT).getByText("Not sent.").waitFor(); },
    allow: [/500/],
  },
  {
    id: "conversation/not-sent-number",
    path: "/c/general",
    before: fails("message.send"),
    reach: async (page) => { await send(page, SENT); await message(page, SENT).getByText("Number 7k2m9xqd").waitFor(); },
    allow: [/500/],
  },
  {
    id: "conversation/reconnecting",
    path: "/c/general",
    busy: true,
    reach: async (page, server) => { await gone(page, server); await page.getByText("Reconnecting…").waitFor(); },
    allow: [/ERR_CONNECTION_REFUSED/],
  },
  {
    id: "conversation/unreachable",
    path: "/c/general",
    before: (page) => page.addInitScript(() => { Math.random = () => 0.6; }), // the time between two tries
    reach: async (page, server) => {
      await gone(page, server);
      const next = page.getByText("Trying again in 24 s."); // the longest: the text stays the same for the pictures
      while (!(await next.count())) await page.clock.runFor(1_000);
    },
    allow: [/ERR_CONNECTION_REFUSED/],
  },
  {
    id: "conversation/updated",
    path: "/c/general",
    before: (page) => page.route("**/api/v1/client.boot", async (route) => {
      const response = await route.fetch();
      await route.fulfill({ response, json: { ...(await response.json()) as Output<"client.boot">, version: "0.0.1" } });
    }),
    reach: (page) => page.getByText("moot was updated.").waitFor(),
  },
  {
    id: "conversation/crash",
    path: "/c/general",
    before: (page) => page.route("**/api/v1/message.list", (route) => route.fulfill({ json: { messages: "none" } })),
    reach: (page) => page.getByRole("heading", { name: "Something broke here" }).waitFor(),
    allow: [/TypeError/],
  },
  { id: "conversation/back-count", path: "/c/website", only: "phone", reach: (page) => page.getByRole("button", { name: "Back to your conversations, 1 new for you" }).waitFor() },
  { id: "conversation/notify-menu", path: "/c/random", reach: (page) => page.getByRole("main").getByRole("button", { name: "Notifications" }).click() },
  { id: "conversation/channel-menu", path: "/c/website", reach: (page) => page.getByRole("main").getByRole("button", { name: "More", exact: true }).click() },
  // A draft: put there all at once it would make the box grow without a key, and that counts as a jump when the empty box was drawn already.
  { id: "composer/text", path: "/c/general", reach: async (page) => { await box(page).fill("The training for new customers starts at eight.\nFirst we show the app, then we answer questions.\nWho comes along?\nI need two people for the questions."); await page.reload(); await box(page).waitFor(); } },
  { id: "composer/too-long", path: "/c/general", reach: async (page) => { await box(page).fill(`${"The call starts at nine. ".repeat(320)}!`); await page.reload(); await page.getByText("1 character too long").waitFor(); } }, // it is a draft
  {
    id: "composer/files",
    path: "/c/platform",
    // One of them breaks, and the browser says that 40 % of the next one is on its way, and then nothing more.
    before: async (page) => {
      await page.route("**/api/v1/files?name=export-plan*", (route) => route.abort());
      await page.addInitScript(() => {
        const { send } = XMLHttpRequest.prototype;
        XMLHttpRequest.prototype.send = function (body) {
          if (body instanceof File && body.name.startsWith("first")) this.upload.dispatchEvent(new ProgressEvent("progress", { lengthComputable: true, loaded: 40, total: 100 }));
          else send.call(this, body);
        };
      });
    },
    reach: async (page) => {
      await box(page, "platform").fill("The new page, and the plan of the export.");
      await page.locator("input[type=file]").setInputFiles([picture("dashboard-on-staging.png", 640, 480), bytes("export-plan-with-all-details-version-7.pdf", 1_240_000, "application/pdf"), bytes("first demo.mp4", 18_400_000, "video/mp4")]);
      await page.locator("[role=progressbar][aria-valuenow='40']").waitFor();
      await forgetShifts(page); // the box has grown because somebody added files, and `setInputFiles` is no input to the browser
    },
    allow: [/ERR_FAILED/],
  },
  { id: "composer/drop", path: "/c/general", reach: async (page) => { await give(page.getByRole("main"), ["dragenter"], [bytes("plan.pdf", 10)]); await page.getByText("Drop files to add them to #general").waitFor(); } },
  ...([["at", "@d"], ["at-channel", "@ch"], ["hash", "#d"], ["emoji", ":ta"]] as const).map(([state, text]): Screen => ({
    id: `composer/${state}`,
    path: "/c/general",
    reach: async (page) => { await box(page).pressSequentially(text); await page.getByRole("listbox").waitFor(); },
  })),
  { id: "emoji/open", path: "/c/general", reach: pick() },
  { id: "emoji/found", path: "/c/general", reach: pick("heart") },
  { id: "emoji/none", path: "/c/general", reach: pick("zzzz") },
  { id: "direct/one", path: "/", reach: direct("Daan Visser") },
  {
    id: "direct/files", path: "/",
    reach: async (page) => {
      // Once it is read it stands at its end, and moves no more by itself.
      await Promise.all([page.waitForResponse(/channel\.mark_read$/), direct("Daan Visser")(page)]);
      await page.getByRole("group", { name: "Files", exact: true }).evaluate((el) => el.scrollIntoView({ block: "center" }));
    },
  },
  { id: "direct/several", path: "/", reach: direct("Priya Nair, Bram Jansen") },
  { id: "direct/long-name", path: "/", reach: direct("Jeroen van Oldenbarnevelt-Hoogendoorn") },
  { id: "direct/bot", path: async (server) => `/c/${(await callerOf(server, SANNE)("dm.open", { users: ["deploys-bot"] })).id}` },
  { id: "direct/notes", path: async (server) => `/c/${(await callerOf(server, SANNE)("dm.open", { users: ["sanne"] })).id}` },
  { id: "direct/deactivated", path: "/", reach: direct("Noor el Amrani") },
  { id: "direct/right-to-left", path: "/", reach: async (page) => { await newMessage("عمر حداد")(page); await page.getByRole("button", { name: "Open" }).click(); await page.getByText("This is the start of your messages with").waitFor(); } },
  { id: "message-new/empty", path: "/", reach: newMessage() },
  { id: "message-new/picked", path: "/", reach: newMessage("Priya Nair", "Deploys") },
  { id: "profile/other", path: "/c/general", reach: author("Priya Nair") },
  { id: "profile/me", path: "/c/general", reach: author("Sanne de Vries") },
  { id: "profile/long-name", path: "/c/general/people", reach: who("Jeroen van Oldenbarnevelt-Hoogendoorn") },
  { id: "profile/bot", path: "/c/general/people", reach: who("Deploys") },
  { id: "profile/deactivated", path: "/", reach: async (page) => { await direct("Noor el Amrani")(page); await page.getByRole("main").getByRole("button", { name: "Noor el Amrani", exact: true }).first().click(); await page.getByRole("complementary", { name: "Profile" }).waitFor(); } },
  { id: "channel-new/empty", path: "/", reach: newChannel },
  { id: "channel-new/coming", path: "/", busy: true, before: noDialogs, reach: async (page) => { await press(page, "New channel"); await page.locator("nav [data-slot=icon-button][aria-busy=true]").waitFor(); } },
  {
    id: "channel-new/taken",
    path: "/",
    reach: async (page) => {
      await newChannel(page);
      await page.getByRole("textbox", { name: "Name" }).fill("website");
      await page.getByRole("button", { name: "Create channel" }).click();
      await page.getByText("There is already a channel called #website.").waitFor();
    },
    allow: [/409/],
  },
  { id: "channel-new/private", path: "/", reach: async (page) => { await newChannel(page); await page.getByRole("switch", { name: "Private" }).click(); } },
  { id: "channel-edit/default", path: "/c/general", reach: inMenu("Edit channel") },
  {
    id: "channel-add-people/picked",
    path: "/c/money",
    // One of them a bot, which has a line of its own.
    reach: async (page) => {
      await inMenu("Add people")(page);
      for (const name of ["Priya Nair", "Deploys"]) {
        await page.getByRole("combobox", { name: "People" }).fill(name);
        await page.getByRole("option", { name }).click();
      }
    },
  },
  { id: "channel-add-people/bot", path: "/c/general", before: reportBot, reach: inMenu("Add a bot") },
  { id: "channel-add-people/everyone", path: "/c/random", reach: inMenu("Add people") },
  { id: "channel-leave/confirm", path: "/c/money", reach: inMenu("Leave channel") },
  { id: "channel-leave/undo", path: "/c/random", reach: async (page) => { await inMenu("Leave channel")(page); await page.getByText("You left #random.").waitFor(); } },
  { id: "channel-archive/confirm", path: "/c/website", reach: inMenu("Archive channel") },
  { id: "invite-people/empty", path: "/", reach: invitePeople },
  { id: "invite-people/coming", path: "/", busy: true, before: noDialogs, reach: async (page) => { await page.getByRole("navigation").getByRole("button", { name: "Invite people" }).click(); await page.locator("nav [data-slot=nav-item][aria-busy=true]").waitFor(); } },
  { id: "invite-people/created", path: "/", env: { MOOT_URL: "https://chat.example.com" }, before: sameLink, reach: createLink },
  { id: "invite-people/local", path: "/", before: sameLink, reach: createLink },
  { id: "channels/default", path: "/channels" },
  { id: "channels/archived", path: "/channels", reach: (page) => page.getByRole("checkbox", { name: "Show archived" }).click() },
  { id: "channels/none", path: "/channels", reach: (page) => page.getByRole("textbox", { name: "Find a channel" }).fill("zzz") },
  { id: "channels/loading", path: "/channels", busy: true, before: (page) => page.route("**/api/v1/channel.list", () => {}) },
  { id: "channels/coming", path: "/channels", busy: true, before: noDialogs },
  { id: "search/empty", path: "/search" },
  { id: "search/results", path: "/search", reach: search("export") },
  { id: "search/filtered", path: "/search", reach: async (page) => { await search("export")(page); await byDaan(page); await press(page, "When: any time"); await asks(page, () => page.getByRole("menuitemradio", { name: "Last 30 days" }).click()); } },
  { id: "search/filter-open", path: "/search", reach: async (page) => { await search("export")(page); await from(page); } },
  {
    id: "search/dates", path: "/search",
    reach: async (page) => { await search("export")(page); await press(page, "When: any time"); await asks(page, () => page.getByRole("menuitemradio", { name: "Between two days" }).click()); },
  },
  {
    id: "search/none",
    path: async (server) => `/search?q=zzz&from=${(await callerOf(server, SANNE)("user.show", { user: DAAN.handle })).id}`,
    reach: (page) => page.getByRole("button", { name: "Search everywhere" }).waitFor(),
  },
  { id: "search/loading", path: "/search", busy: true, before: (page) => page.route("**/api/v1/message.search", () => {}), reach: async (page) => { await page.getByRole("textbox", { name: "Search messages" }).fill("export"); await page.getByRole("status", { name: "Loading" }).waitFor(); } },
  {
    id: "search/failed",
    path: "/search?q=export",
    before: (page) => page.route("**/api/v1/message.search", (route) => route.fulfill({ status: 500 })),
    reach: (page) => page.getByRole("button", { name: "Try again" }).waitFor(), // it asks twice, a second apart
    allow: [/500/],
  },
  { id: "palette/empty", path: "/", reach: jump() },
  { id: "palette/typed", path: "/", reach: jump("ma") },
  { id: "palette/none", path: "/", reach: jump("zzz") },
  {
    id: "palette/opening",
    path: "/",
    busy: true,
    before: (page) => page.route("**/api/v1/dm.open", () => {}),
    reach: async (page) => { await jump("aiko")(page); await page.getByRole("option").first().click(); await page.locator("[role=option][aria-busy=true]").waitFor(); },
  },
  {
    id: "palette/failed",
    path: "/",
    before: (page) => page.route("**/api/v1/dm.open", (route) => route.fulfill({ status: 500 })),
    reach: async (page) => { await jump("aiko")(page); await page.getByRole("option").first().click(); await page.getByRole("alert").waitFor(); },
    allow: [/500/],
  },
  {
    id: "palette/failed-number",
    path: "/",
    before: fails("dm.open"),
    reach: async (page) => { await jump("aiko")(page); await page.getByRole("option").first().click(); await page.getByRole("alert").getByText("Number 7k2m9xqd").waitFor(); },
    allow: [/500/],
  },
  { id: "shortcuts/default", path: "/", reach: (page) => page.keyboard.press("ControlOrMeta+/") },
  { id: "settings/list", path: "/settings" },
  { id: "settings/profile", path: "/settings/profile" },
  {
    id: "settings/profile-saved",
    path: "/settings/profile",
    reach: async (page) => { await fill(page, { Name: "Sanne L" }); await press(page, "Save changes"); await page.getByText("Saved.").waitFor(); },
  },
  {
    id: "settings/profile-leave",
    path: "/settings/profile",
    reach: async (page) => { await fill(page, { Name: "Sanne L" }); await page.getByRole("button", { name: "Back to settings" }).or(page.getByRole("link", { name: "Back to chat" })).click(); await page.getByRole("alertdialog").waitFor(); },
  },
  {
    id: "settings/profile-refused",
    path: "/settings/profile",
    as: { handle: "aiko" }, // she has no picture yet
    reach: async (page) => {
      const chooser = page.waitForEvent("filechooser");
      await press(page, "Change picture");
      await (await chooser).setFiles(bytes("me.png", 100, "image/png"));
      await page.getByRole("alert").waitFor();
    },
  },
  { id: "settings/notifications", path: "/settings/notifications", workers: true },
  {
    id: "settings/notifications-on",
    path: "/settings/notifications",
    workers: true,
    before: async (page) => { await fakePushService(page); await page.context().grantPermissions(["notifications"]); },
    reach: async (page) => { await page.getByRole("switch").click(); await expect.poll(() => subscribed(page)).toEqual(["/stroopwafel/"]); },
  },
  // A headless browser refuses for whoever is asked.
  { id: "settings/notifications-blocked", path: "/settings/notifications", workers: true, reach: async (page) => { await page.getByRole("switch").click(); await page.getByText("Your browser blocks notifications").waitFor(); } },
  {
    id: "settings/notifications-iphone",
    path: "/settings/notifications",
    only: "phone",
    before: (page) => page.addInitScript(() => {
      Object.defineProperty(navigator, "userAgent", { value: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile/15E148 Safari/604.1" });
      delete (window as Partial<Window & { PushManager: unknown }>).PushManager;
    }),
    reach: (page) => page.getByText("add moot to your Home Screen").waitFor(),
  },
  { id: "settings/people", path: "/settings/people" },
  { id: "settings/people-member", path: "/settings/people", as: PRIYA },
  { id: "settings/people-menu", path: "/settings/people", reach: about("Daan Visser") },
  { id: "settings/people-make-member", path: "/settings/people", reach: about("Daan Visser", "Make member") },
  { id: "settings/people-make-owner", path: "/settings/people", reach: about("Daan Visser", "Make owner") },
  { id: "settings/people-deactivate", path: "/settings/people", reach: about("Daan Visser", "Deactivate"), allow: [/400/] }, // what it would do is asked for first
  {
    id: "settings/people-deactivated",
    path: "/settings/people",
    reach: async (page) => {
      await about("Daan Visser", "Deactivate")(page);
      await page.getByRole("alertdialog").getByRole("button", { name: "Deactivate" }).click();
      const group = page.getByRole("list", { name: "Deactivated" });
      await group.getByText("Daan Visser").waitFor();
      await group.evaluate((el) => el.scrollIntoView({ block: "end" }));
    },
    allow: [/400/],
  },
  { id: "settings/invites", path: "/settings/invites" },
  { id: "settings/invites-member", path: "/settings/invites", as: PRIYA },
  { id: "settings/invites-empty", path: "/settings/invites", server: "empty", before: ownServer },
  { id: "settings/actions-empty", path: "/settings/actions", server: "empty", before: ownServer },
  {
    id: "settings/actions", path: "/settings/actions", server: "empty",
    before: async (page, server) => {
      const sanne = await server.setup();
      await signIn(page.context(), server, sanne);
      for (let i = 0; i < 21; i++) await sanne.api("invite.create", {});
      await sanne.api("user.create_bot", { handle: "report", name: "Report Bot" });
      await sanne.api("token.create", { user: "report", name: "Daily report" });
    },
  },
  { id: "settings/account-links", path: "/settings/account", server: "empty", before: async (page, server) => {
    const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
    await sanne.api("account.sign_in_link", { account: "ben" });
    await server.link("ben");
    await signIn(page.context(), server, ben);
  }, reach: (page) => page.getByText("Made by Sanne de Vries").scrollIntoViewIfNeeded() },
  { id: "settings/workspace", path: "/settings/workspace", reach: samePort },
  { id: "settings/account", path: "/settings/account" },
  {
    id: "settings/account-taken",
    path: "/settings/account",
    reach: async (page) => { await fill(page, { Handle: "daan" }); await page.getByRole("button", { name: "Save" }).click(); await page.getByText("That handle is taken.").waitFor(); },
    allow: [/409/],
  },
  // On a computer it is all in one picture.
  { id: "settings/account-end", path: "/settings/account", only: "phone", reach: (page) => page.getByRole("list", { name: "Where you are signed in" }).getByRole("listitem").last().evaluate((el) => el.scrollIntoView({ block: "center" })) },
  { id: "settings/account-link", path: "/settings/account", as: PRIYA }, // in the demo nobody but Sanne has a passkey
  {
    id: "settings/add-device",
    path: "/settings/account",
    before: sameSignInLink,
    reach: async (page) => { await press(page, "Add a device"); await page.getByRole("group", { name: "Sign-in link" }).waitFor(); },
  },
  { id: "settings/passkey-rename", path: "/settings/account", reach: about("Safari on iPhone", "Rename") },
  { id: "settings/passkey-remove", path: "/settings/account", reach: about("Safari on iPhone", "Remove") },
  {
    id: "settings/passkey-again",
    path: "/settings/account",
    before: (page) => page.route("**/api/v1/account.sign_in_link", (route) => route.fulfill({
      status: 403, json: { error: { code: "needs_person", message: "Use your passkey again to do this.", field: null, prove: "passkey", retry_after: null } } satisfies { error: object },
    })),
    reach: async (page) => { await press(page, "Add a device"); await page.getByRole("alertdialog").waitFor(); },
    allow: [/403/],
  },
  { id: "settings/provider", path: "/settings/account", server: "empty", env: STROOPWAFEL_ID, before: ownServer },
  { id: "settings/provider-connected", path: "/settings/account", server: "empty", env: STROOPWAFEL_ID, before: connected() },
  { id: "settings/provider-only", path: "/settings/account", server: "empty", env: STROOPWAFEL_ID, before: connected(true) },
  { id: "settings/provider-disconnect", path: "/settings/account", server: "empty", env: STROOPWAFEL_ID, before: connected(), reach: async (page) => { await press(page, "Disconnect"); await page.getByRole("alertdialog").waitFor(); } },
  {
    id: "settings/provider-again",
    path: "/settings/account",
    server: "empty",
    env: STROOPWAFEL_ID,
    before: async (page, server) => {
      await connected(true)(page, server);
      await page.route("**/api/v1/account.sign_in_link", (route) => route.fulfill({
        status: 403, json: { error: { code: "needs_person", message: "Sign in with Stroopwafel ID again to do this.", field: null, prove: "provider", retry_after: null } } satisfies { error: object },
      }));
    },
    reach: async (page) => { await press(page, "Add a device"); await page.getByRole("alertdialog").waitFor(); },
    allow: [/403/],
  },
  { id: "settings/tokens", path: "/settings/tokens" },
  {
    id: "settings/tokens-busy",
    path: "/settings/tokens",
    before: (page) => page.route("**/api/v1/token.list", async (route) => {
      const response = await route.fetch(), list = (await response.json()) as Output<"token.list">;
      await route.fulfill({ response, json: { ...list, items: list.items.map((one, n) => (n === 0 ? { ...one, last_hour: 1240 } : one)) } });
    }),
    reach: (page) => page.getByText("1,240 calls in the last hour").waitFor(),
  },
  { id: "settings/tokens-empty", path: "/settings/tokens", as: PRIYA },
  { id: "settings/token-new", path: "/settings/tokens", reach: async (page) => { await press(page, "New token"); await page.getByRole("dialog").waitFor(); } },
  {
    id: "settings/token-new-manage",
    path: "/settings/tokens",
    reach: async (page) => {
      await press(page, "New token");
      await fill(page, { Name: "clean-up of June" });
      await page.getByRole("radio", { name: "Manage", exact: true }).click();
      await page.getByRole("textbox", { name: "Manage for how many days" }).waitFor();
    },
  },
  {
    id: "settings/token-created",
    path: "/settings/tokens",
    before: sameToken,
    reach: async (page) => {
      await press(page, "New token");
      await fill(page, { Name: "backup script" });
      await press(page, "Create");
      await page.getByRole("group", { name: "Access token" }).waitFor();
      await samePort(page);
    },
  },
  {
    id: "settings/token-revoke",
    path: "/settings/tokens",
    reach: revokeLaptop,
  },
  // Beside the one of the webhook. The time is that of the pictures.
  { id: "settings/bots", path: "/settings/bots", before: reportBot },
  { id: "settings/bot-menu", path: "/settings/bots", before: reportBot, reach: about("Report bot") },
  { id: "settings/bot-edit", path: "/settings/bots", before: reportBot, reach: about("Report bot", "Edit") },
  { id: "settings/bot-deactivate", path: "/settings/bots", before: reportBot, reach: about("Report bot", "Deactivate"), allow: [/400/] },
  {
    id: "settings/bots-deactivated",
    path: "/settings/bots",
    before: reportBot,
    reach: async (page) => {
      await about("Report bot", "Deactivate")(page);
      await page.getByRole("alertdialog").getByRole("button", { name: "Deactivate" }).click();
      const group = page.getByRole("list", { name: "Deactivated" });
      await group.getByText("Report bot").waitFor();
      await group.evaluate((el) => el.scrollIntoView({ block: "end" }));
    },
    allow: [/400/],
  },
  { id: "settings/bots-empty", path: "/settings/bots", server: "empty", before: ownServer },
  {
    id: "settings/bot-new",
    path: "/settings/bots",
    reach: async (page) => {
      await press(page, "New bot");
      await fill(page, { Name: "Report bot" });
    },
  },
  {
    id: "settings/bot-created",
    path: "/settings/bots",
    before: sameToken,
    reach: async (page) => {
      await press(page, "New bot");
      await fill(page, { Name: "Report bot" });
      await press(page, "Create");
      await page.getByRole("group", { name: "Access token" }).waitFor();
      await samePort(page);
    },
  },
  {
    id: "settings/webhooks",
    path: "/settings/webhooks",
    before: (page) => page.route("**/api/v1/webhook.list", async (route) => {
      const response = await route.fetch(), list = (await response.json()) as Output<"webhook.list">;
      const [incoming, outgoing] = list.items, now = 1_773_325_800_000;
      const items = [
        { ...incoming, arrived_at: now - 60_000, last_hour: 1_240 },
        { ...incoming, id: 3, name: "Build bot", user_id: null },
        { ...outgoing, arrived_at: now - 240_000, last_hour: 12 },
        { ...outgoing, id: 4, name: "Bookkeeping", host: "books.example.com", arrived_at: now - 7_200_000, failed_at: now - 120_000, reason: "timeout", waiting: 34 },
      ];
      await route.fulfill({ response, json: { ...list, items, count: items.length } });
    }),
  },
  {
    id: "settings/webhooks-stopped",
    path: "/settings/webhooks",
    // Made by Priya, as if she had been an admin.
    before: (page) => page.route("**/api/v1/webhook.list", async (route) => {
      const response = await route.fetch(), list = (await response.json()) as Output<"webhook.list">;
      await route.fulfill({ response, json: { ...list, items: list.items.map((one) => ({ ...one, created_by: 3 })) } });
    }),
  },
  { id: "settings/webhooks-empty", path: "/settings/webhooks", server: "empty", before: ownServer },
  { id: "settings/webhook-incoming", path: "/settings/webhooks", reach: newWebhook("Incoming") },
  { id: "settings/webhook-outgoing", path: "/settings/webhooks", reach: newWebhook("Outgoing") },
  {
    id: "settings/webhook-created",
    path: "/settings/webhooks",
    before: sameWebhook,
    reach: async (page) => {
      await newWebhook("Incoming")(page);
      await fill(page, { Name: "Build bot" });
      await page.getByRole("combobox", { name: "Channel" }).fill("deploys");
      await page.getByRole("option", { name: "deploys" }).click();
      await press(page, "Create");
      await page.getByRole("group", { name: "Address" }).waitFor();
    },
  },
  {
    id: "settings/webhook-secret",
    path: "/settings/webhooks",
    before: (page) => page.route("**/api/v1/webhook.create", async (route) => {
      const response = await route.fetch(), made = (await response.json()) as Output<"webhook.create">;
      await route.fulfill({ response, json: { ...made, secret: "whsec_demo/secret/not/real/0000000000000000000000=" } });
    }),
    reach: async (page) => {
      await newWebhook("Outgoing")(page);
      await fill(page, { Address: "https://books.example.com/moot" });
      await press(page, "Create");
      await page.getByRole("group", { name: "Signing secret" }).waitFor();
    },
  },
  { id: "account/allow", path: allowLink(asksForAWebhook), at: "server" },
  { id: "account/allow-agent", path: allowLink((agent) => agent.tool("token.create", { name: "nightly report", may: "write" })), at: "server" },
  { id: "account/allow-workspace", path: allowOnServer((program) => program.asks("workspace.delete", { address: ROWING.address })), at: "server" },
  { id: "account/allow-browser", path: allowLink((program) => program.asks("push.subscribe", {})), at: "server" },
  {
    id: "account/allow-passkey-first",
    path: allowLink(asksForAWebhook),
    at: "server",
    // As for whoever came in with a sign-in link. The demo asks nobody for a passkey.
    before: (page) => page.route("**/api/v1/allow.show", async (route) => {
      const response = await route.fetch(), shown = (await response.json()) as Output<"allow.show">;
      await route.fulfill({ response, json: { ...shown, needs_passkey: true } });
    }),
  },
  { id: "account/allow-browser-yes", path: allowLink((program) => program.asks("push.subscribe", {})), at: "server", reach: (page) => press(page, "Allow") },
  {
    id: "account/allow-changed",
    path: allowLink(asksForAWebhook),
    at: "server",
    allow: [/409/],
    // Meanwhile the channel got another name.
    reach: async (page, server) => {
      await callerOf(server, SANNE)("channel.update", { channel: "deploys", name: "releases" });
      await press(page, "Allow");
      await page.getByRole("alert").waitFor();
    },
  },
  { id: "account/allow-done", path: allowLink(asksForAWebhook), at: "server", reach: (page) => press(page, "Allow") },
  {
    id: "account/allow-refused",
    path: allowLink(asksForAWebhook),
    at: "server",
    // Meanwhile somebody has put the channel away.
    reach: async (page, server) => { await callerOf(server, SANNE)("channel.archive", { channel: "deploys" }); await press(page, "Allow"); },
  },
  { id: "account/allow-no", path: allowLink(asksForAWebhook), at: "server", reach: (page) => press(page, "No") },
  { id: "account/allow-over", path: "/account/allow#wrong", at: "server", allow: [/410/] },
  { id: "account/tokens", path: "/account/tokens", at: "server", before: serverTokens },
  { id: "account/tokens-empty", path: "/account/tokens", at: "server", as: PRIYA },
  { id: "account/token-new", path: "/account/tokens", at: "server", reach: async (page) => { await press(page, "New token"); await page.getByRole("dialog").waitFor(); } },
  {
    id: "account/token-created",
    path: "/account/tokens",
    at: "server",
    before: sameServerToken,
    reach: async (page) => {
      await press(page, "New token");
      await fill(page, { Name: "laptop" });
      await press(page, "Create");
      await page.getByRole("group", { name: "Access token" }).waitFor();
      await samePort(page);
    },
  },
  { id: "account/token-revoke", path: "/account/tokens", at: "server", before: serverTokens, reach: revokeLaptop },
  { id: "not-found/conversation", path: "/c/99999" },
  {
    id: "server/workspaces",
    path: "/server/workspaces",
    at: "server",
    // One that Sanne is not in, so without a way in. In the demo she is in both.
    before: (page) => page.route("**/api/v1/workspace.list", async (route) => {
      const response = await route.fetch(), { items, ...rest } = (await response.json()) as Output<"workspace.list">;
      const other = { ...items[0]!, id: 99, name: "Lock Keepers", address: "lock-keepers", people_count: 5 };
      await route.fulfill({ response, json: { ...rest, items: [...items, other] } });
    }),
  },
  { id: "server/workspace-menu", path: "/server/workspaces", at: "server", reach: about(ROWING.name) },
  { id: "server/workspace-delete", path: "/server/workspaces", at: "server", reach: async (page) => { await about(ROWING.name, "Delete")(page); await page.getByRole("alertdialog").waitFor(); } },
  { id: "server/workspaces-deleted", path: "/server/workspaces", at: "server", before: (_, server) => deleteRowing(server) },
  {
    id: "server/actions", path: "/server/actions", at: "server", server: "empty",
    before: async (page, server) => {
      const sanne = await server.setup();
      await signIn(page.context(), server, sanne);
      await server.join("ben", "Ben Okafor");
      for (let i = 0; i < 21; i++) await sanne.api("account.set_admin", { account: "ben", server_admin: i % 2 === 0 });
      await sanne.api("account.sign_in_link", { account: "ben" });
      await sanne.api("workspace.create", { name: "Canal Rowing Club", address: "canal-rowing" });
    },
  },
  { id: "server/actions-empty", path: "/server/actions", at: "server", server: "empty", before: async (page, server) => {
    await ownServer(page, server);
    // As on a server that was set up more than a year ago.
    await page.route("**/api/v1/server.list_actions", (route) => route.fulfill({ json: { items: [], count: 0, limit: 20, truncated: false, next_cursor: null } }));
  } },
  { id: "server/health", path: "/server/health", at: "server", before: health("well") },
  { id: "server/health-wrong", path: "/server/health", at: "server", before: health("wrong") },
  { id: "server/health-empty", path: "/server/health", at: "server", before: health("empty") },
  { id: "server/health-log", path: "/server/health", at: "server", before: health("log"), reach: (page) => page.getByRole("button", { name: "Log more" }).scrollIntoViewIfNeeded() },
  { id: "server/people", path: "/server/people", at: "server" },
  { id: "server/people-menu", path: "/server/people", at: "server", reach: about("Daan Visser") },
  {
    id: "server/sign-in-link",
    path: "/server/people",
    at: "server",
    before: sameSignInLink,
    reach: async (page) => { await about("Noor el Amrani", "Make a sign-in link")(page); await press(page, "Create link"); await page.getByRole("group", { name: "Sign-in link" }).waitFor(); },
  },
  { id: "not-found/workspace", path: "/nothing-here/", at: "server", allow: [/404/] },
  { id: "not-found/page", path: "/nothing/here" },
  { id: "no-ui/page", path: "/", server: "no-ui" },
  { id: "kit/foundations", path: "/kit/foundations" },
  {
    id: "kit/controls",
    path: "/kit/controls",
    busy: true,
    reach: async (page) => {
      await page.getByRole("listitem").filter({ hasText: "Copying failed" }).locator("code").click({ clickCount: 3 }); // selects it, as the field does
      await page.getByRole("combobox", { name: "Role for new people" }).click();
    },
  },
  { id: "kit/lists", path: "/kit/lists", busy: true },
  {
    id: "kit/overlays",
    path: "/kit/overlays",
    busy: true,
    reach: async (page) => {
      const people = page.getByRole("combobox", { name: "People to add" });
      await people.evaluate((field) => field.scrollIntoView({ block: "center" })); // so that there is room for the list below it
      await people.fill("m");
    },
  },
  {
    id: "kit/dialog",
    path: "/kit/dialogs",
    reach: async (page) => {
      await page.getByRole("button", { name: "New channel" }).click();
      await page.getByRole("button", { name: "Create channel" }).click();
    },
  },
  { id: "kit/messages", path: "/kit/messages", busy: true },
  { id: "kit/confirm", path: "/kit/dialogs", reach: (page) => page.getByRole("button", { name: "Delete message" }).click() },
];

/** Also scanned, without a picture, at every width where the layout changes. Counts from the day the screen is in the list. */
export const SWEPT = ["signin/empty", "conversation/long", "conversation/thread-open", "search/results", "settings/profile"];
/** Also photographed at 900 × 900, where the right pane lies over the conversation. */
export const IN_BETWEEN = ["conversation/long", "conversation/thread-open", "conversation/people"];
