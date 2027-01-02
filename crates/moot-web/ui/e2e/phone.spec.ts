import type { Locator, Page } from "@playwright/test";
import { box, message, send, texts } from "./chat";
import { expect, test } from "./fixtures";
import { picture } from "./given";
import type { Person } from "./person";

// moot on a phone, and on its home screen (ui.md, section 3, "Phone", and section 9).

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const composer = (page: Page) => page.getByRole("group", { name: "Message #general" });
const bottom = async (of: Locator) => { const { y, height } = (await of.boundingBox())!; return y + height; };

test("E5-09 install as an app", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/", { size: "phone" }), cdp = await page.context().newCDPSession(page);
  const { url, errors, data } = await cdp.send("Page.getAppManifest");
  expect([url, errors]).toEqual([`${server.url}/manifest.webmanifest`, []]);
  const manifest = JSON.parse(data!) as { name: string; display: string; id: string; start_url: string; scope: string; icons: { src: string; sizes: string; purpose?: string }[] };
  expect(manifest).toMatchObject({ name: "moot", display: "standalone", id: "/", start_url: "/", scope: "/" });
  const answer = await page.request.get(url);
  expect(answer.headers()["content-type"]).toBe("application/manifest+json");

  // Those of the manifest, and that of a notification.
  const icons = [...manifest.icons, { src: "/badge-96.png", sizes: "96x96" }];
  expect(manifest.icons.map(({ sizes, purpose = "any" }) => `${sizes} ${purpose}`)).toEqual(["192x192 any", "512x512 any", "512x512 maskable"]);
  for (const { src, sizes } of icons) {
    const size = await page.evaluate(async (src) => { const img = new Image(); img.src = src; await img.decode(); return `${img.naturalWidth}x${img.naturalHeight}`; }, src);
    expect(size, src).toBe(sizes);
  }
  // A window of a test is like a private one, and that is all that Chrome has against it.
  const { installabilityErrors } = await cdp.send("Page.getInstallabilityErrors");
  expect(installabilityErrors.map(({ errorId }) => errorId).filter((id) => id !== "in-incognito")).toEqual([]);

  // It opens at `/`, in the workspace that one had last, and switching stays inside what is installed.
  await sanne.api("workspace.create", { name: "Other", address: "other" });
  for (const [address, name] of [["other", "Other"], ["test", "Test"]] as const) {
    await page.goto(`${server.url}/${address}`);
    await expect(button(page, name)).toBeVisible();
    await page.goto(server.url + manifest.start_url);
    await expect(page).toHaveURL(`${server.url}/${address}`);
    await expect(button(page, name)).toBeVisible();
  }
});

/** As in Safari on a phone: the keyboard lies over so much of the page, which stays as high as it was and is pushed up. `scale`: two fingers have made it larger. */
const keyboard = (page: Page, covers: number, pushed = 0, scale = 1) => page.evaluate(([covers, pushed, scale]) => {
  const is = { height: (document.documentElement.clientHeight - covers) / scale, offsetTop: pushed, scale };
  for (const [name, value] of Object.entries(is)) Object.defineProperty(visualViewport!, name, { configurable: true, value });
  visualViewport!.dispatchEvent(new Event("resize"));
}, [covers, pushed, scale] as const);

async function talk(sanne: Person) {
  for (let n = 1; n <= 20; n++) await sanne.api("message.send", { channel: 1, text: `number ${n}` });
}

for (const [height, width, covers] of [[844, 390, 336], [568, 320, 253]] as const) {
  test(`with the keyboard open the composer sits on it, and the newest message is in view: ${width} × ${height} @webkit`, async ({ server }) => {
    const sanne = await server.setup();
    await talk(sanne);
    const page = await sanne.open("/c/1", { size: "phone" }), list = page.getByRole("log");
    await page.setViewportSize({ width, height });
    const sits = async (at: number) => {
      // No keyboard closes and opens again between two pictures of the screen. The list would then hear of neither.
      await page.evaluate(async () => { for (let frame = 0; frame < 2; frame++) await new Promise(requestAnimationFrame); });
      await expect(message(page, "number 20")).toBeInViewport({ ratio: 1 }); // it can be out of the page for one of them
      await expect.poll(() => bottom(composer(page))).toBeLessThanOrEqual(at);
      expect(await bottom(composer(page))).toBeGreaterThan(at - 20);
      await expect.poll(() => bottom(message(page, "number 20"))).toBeLessThanOrEqual((await composer(page).boundingBox())!.y);
      await expect.poll(() => list.evaluate((el) => Math.round(el.scrollHeight - el.scrollTop - el.clientHeight))).toBeLessThanOrEqual(1);
    };
    await expect(message(page, "number 20")).toBeInViewport({ ratio: 1 });
    await box(page).tap();

    // On Android the page itself gets smaller.
    await page.setViewportSize({ width, height: height - covers });
    await sits(height - covers);
    await page.setViewportSize({ width, height });
    await sits(height);

    // On an iPhone it does not. The browser can leave it pushed up.
    for (const pushed of [0, 60]) {
      await keyboard(page, covers, pushed);
      await sits(height - covers + pushed);
      expect((await page.locator("[data-slot=page-header]").boundingBox())!.y).toBe(pushed);
      await keyboard(page, 0);
      await sits(height);
    }

    // Whoever makes a part of the page larger sees less of it, and nothing lies over it.
    await keyboard(page, 0, 100, 2);
    expect(await page.evaluate(() => document.documentElement.dataset.keyboard)).toBeUndefined();
    await sits(height);
    await keyboard(page, 0);

    // The same in a thread, and a sheet stands on the keyboard with its field in view.
    await sanne.api("message.send", { channel: 1, text: "a reply", thread_id: 20 });
    await page.goto("/c/1/t/20");
    const pane = page.getByRole("complementary"), write = pane.getByRole("group", { name: "Reply" });
    await expect(texts(page).last()).toHaveText("a reply");
    await keyboard(page, covers);
    await expect.poll(() => bottom(write)).toBeLessThanOrEqual(height - covers);
    await expect(pane.getByText("a reply", { exact: true })).toBeInViewport({ ratio: 1 });
    await keyboard(page, 0);

    await page.goto("/");
    await button(page, "New channel").tap();
    const sheet = page.getByRole("dialog", { name: "New channel" }), field = sheet.getByRole("textbox", { name: "Name" });
    await field.tap();
    await keyboard(page, covers);
    await expect.poll(() => bottom(sheet)).toBe(height - covers);
    expect((await sheet.boundingBox())!.y).toBeGreaterThanOrEqual(0);
    expect(await bottom(field)).toBeLessThan(height - covers);
    expect((await field.boundingBox())!.y).toBeGreaterThan(0);
    await keyboard(page, 0);

    // What one jumps with fills what is left, also on a page that is pushed up.
    await page.goto("/");
    await button(page, "Jump to or search").tap();
    const jump = page.getByRole("dialog"), wanted = jump.getByRole("combobox");
    for (const pushed of [0, 60]) {
      await keyboard(page, covers, pushed);
      await expect.poll(() => bottom(jump)).toBe(height - covers + pushed);
      expect((await jump.boundingBox())!.y).toBe(pushed);
      expect((await wanted.boundingBox())!.y).toBeGreaterThanOrEqual(pushed);
    }
  });

  test(`open, write, thread, picture, search and settings on a phone: ${width} × ${height} @webkit`, async ({ server }) => {
    const sanne = await server.setup(), page = await sanne.open("/", { size: "phone" });
    await page.setViewportSize({ width, height });
    const fits = async () => expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await page.getByRole("link", { name: "general" }).tap();
    await expect(composer(page)).toBeInViewport({ ratio: 1 });
    await send(page, "Hello from a phone");
    await expect(texts(page)).toHaveText("Hello from a phone");
    await fits();

    // It is on the page before the server has it.
    await expect.poll(async () => (await sanne.api("message.list", { channel: 1 })).items.map(({ id }) => id)).toContain(1);
    await sanne.api("message.send", { channel: 1, text: "An answer", thread_id: 1 });
    await page.getByRole("button", { name: /^1 reply/ }).tap();
    const pane = page.getByRole("complementary");
    await pane.getByRole("textbox").fill("In a thread");
    await button(page, "Send to thread").tap();
    await expect(pane.locator("[data-slot=message-text]")).toHaveText(["Hello from a phone", "An answer", "In a thread"]);
    await fits();
    await button(page, "Back to #general").tap();
    await expect(pane).toHaveCount(0);

    const lake = picture("lake.png", 1200, 900), { id } = await sanne.upload(lake.name, lake.mimeType, new Uint8Array(lake.buffer), "width=1200&height=900");
    await sanne.api("message.send", { channel: 1, text: "The lake", file_ids: [id] });
    const small = button(page, "Open lake.png");
    await expect(small).toBeInViewport({ ratio: 1 });
    await fits();
    await small.tap();
    const large = page.getByRole("dialog", { name: "lake.png" });
    await expect(large.locator("img")).toBeInViewport({ ratio: 1 });
    await fits();
    await button(page, "Close").tap();
    await expect(large).toHaveCount(0);
    await button(page, "Back to your conversations").tap();

    await button(page, "Jump to or search").tap();
    await page.getByRole("combobox", { name: "Jump to or search" }).fill("lake");
    await page.getByRole("option", { name: "Search messages" }).tap();
    const found = page.getByRole("list", { name: "Results" }).getByRole("link");
    await expect(found).toHaveCount(1);
    await fits();
    await found.tap();
    await expect(message(page, "The lake")).toBeInViewport();
    await button(page, "Back to the search").tap();
    await button(page, "Back to chat").tap();

    await button(page, "Test").tap();
    await page.getByRole("menuitem", { name: "Settings", exact: true }).tap();
    await fits();
    for (const name of ["Profile", "Account", "Notifications", "Invites", "Workspace"]) {
      await page.getByRole("link", { name: new RegExp(`^${name}`) }).tap();
      await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
      await expect(page.locator("[aria-busy=true]")).toHaveCount(0);
      await fits();
      await button(page, "Back to settings").tap();
    }
    await button(page, "Back to chat").tap();
    await expect(page.getByRole("link", { name: "general" })).toBeVisible();
  });
}

test("on its side, beside the keyboard, a dialog scrolls as a whole and shows the field that has the focus @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1", { size: "phone" });
  await page.setViewportSize({ width: 844, height: 390 });
  await button(page, "New channel").tap();
  const dialog = page.getByRole("dialog", { name: "New channel" }), create = dialog.getByRole("button", { name: "Create channel" });
  /** All of it: what the dialog itself cuts off counts too, and so does what lies under the keyboard. */
  const inSight = async (what: Locator) => {
    await expect(what).toBeInViewport({ ratio: 1 });
    expect(await bottom(what)).toBeLessThanOrEqual(190);
  };
  await expect(create).toBeInViewport({ ratio: 1 });
  for (const name of ["Name", "Topic"]) {
    const field = dialog.getByRole("textbox", { name: new RegExp(`^${name}`) });
    await field.tap();
    // An iPhone lays the keyboard over the page.
    await keyboard(page, 200);
    await inSight(field);
    await create.scrollIntoViewIfNeeded();
    await inSight(create);
    await keyboard(page, 0);
    // On Android the page gets lower, and the browser brings the field into view.
    await page.setViewportSize({ width: 844, height: 190 });
    await field.scrollIntoViewIfNeeded();
    await inSight(field);
    await page.setViewportSize({ width: 844, height: 390 });
  }
});

test("text fields are 16 px on a phone on its side too, so that iOS does not zoom", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1", { size: "phone" }), size = (field: Locator) => field.evaluate((el) => getComputedStyle(el).fontSize);
  await page.setViewportSize({ width: 844, height: 390 });
  expect(await size(box(page))).toBe("16px");
  await page.goto("/settings/profile");
  for (const field of await page.getByRole("textbox").all()) expect(await size(field)).toBe("16px");
  await expect(page.getByRole("textbox")).toHaveCount(2);
});

test("the arrow of Profile leads back to where one came from", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/", { size: "phone" });
  await button(page, "Sanne de Vries").tap();
  await page.getByRole("menuitem", { name: "Set a status" }).tap();
  await page.getByRole("textbox", { name: "Status" }).fill("At the oven");
  await button(page, "Save changes").tap();
  await expect(page.getByText("Saved.")).toBeVisible();
  await button(page, "Back to chat").tap();
  await expect(page).toHaveURL(server.at("/"));
  await expect(page.getByRole("link", { name: "general" })).toBeVisible();
  // From her own profile, in the pane.
  await page.goto("/c/1/u/1");
  await button(page, "Edit profile").tap();
  await button(page, "Back").tap();
  await expect(page).toHaveURL(server.at("/c/1/u/1"));
  // And from the list of settings there.
  await page.goto("/settings");
  await page.getByRole("link", { name: "Profile" }).tap();
  await button(page, "Back to settings").tap();
  await expect(page).toHaveURL(server.at("/settings"));
});

test("on a phone a status shows where one looks who is there", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await ben.api("user.update", { status: "At the market until noon" });
  const { id } = await sanne.api("dm.open", { users: ["ben"] }), page = await sanne.open(`/c/${id}`, { size: "phone" });
  await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toContainText("At the market until noon");
  await page.goto("/c/1/people");
  await expect(page.getByRole("complementary").getByRole("listitem").filter({ hasText: "Ben Okafor" })).toContainText("@ben · At the market until noon");
});

test("on a phone what opens slides in from the right, and Back slides it out", async ({ server }) => {
  const sanne = await server.setup();
  await sanne.api("message.send", { channel: 1, text: "A question" });
  await sanne.api("message.send", { channel: 1, text: "An answer", thread_id: 1 });
  const page = await sanne.open("/", { size: "phone" });
  await page.addInitScript(() => {
    const slides: string[] = (window as unknown as { slides: string[] }).slides = [], start = document.startViewTransition.bind(document);
    document.startViewTransition = (change) => {
      const one = start(change);
      void one.ready.then(() => {
        for (const move of document.getAnimations() as CSSAnimation[]) {
          const { pseudoElement } = move.effect as KeyframeEffect, frame = (move.effect as KeyframeEffect).getKeyframes().find(({ translate, opacity }) => translate === "100%" || opacity === "0")!;
          if (move.animationName.startsWith("page-")) slides.push(`${/-(old|new)\(/.exec(pseudoElement!)![1]} ${frame.translate ? "moves" : "fades"} ${frame.offset ? "away" : "in"} in ${move.effect!.getTiming().duration}`);
        }
      }, () => {}); // another one came in its place before it began
      return one;
    };
  });
  /** What moved since the last time. */
  const moved = () => page.evaluate(async () => { await new Promise(requestAnimationFrame); return (window as unknown as { slides: string[] }).slides.splice(0); });
  const general = page.getByRole("link", { name: "general" }), thread = page.getByRole("complementary"), IN = ["new moves in in 220"], OUT = ["old moves away in 100"];
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  await expect(general).toBeVisible();
  expect(await moved()).toEqual([]);

  await general.tap();
  await expect(message(page, "A question")).toBeVisible();
  await expect.poll(moved).toEqual(IN);
  await page.getByRole("button", { name: /^1 reply/ }).tap();
  await expect(thread).toBeVisible();
  await expect.poll(moved).toEqual(IN);
  await button(page, "Back to #general").tap();
  await expect(thread).toHaveCount(0);
  await expect.poll(moved).toEqual(OUT);
  await page.goForward();
  await expect(thread).toBeVisible();
  await expect.poll(moved).toEqual(IN);
  await page.goBack();
  await expect.poll(moved).toEqual(OUT);
  await page.goBack();
  await expect(general).toBeVisible();
  await expect.poll(moved).toEqual(OUT);

  // On an iPhone the browser has shown that Back under the finger already.
  await general.tap();
  await expect.poll(moved).toEqual(IN);
  await page.evaluate(() => {
    const own = Object.getOwnPropertyDescriptor(PopStateEvent.prototype, "hasUAVisualTransition")!;
    Object.defineProperty(PopStateEvent.prototype, "hasUAVisualTransition", { configurable: true, get: () => true });
    addEventListener("popstate", () => { Object.defineProperty(PopStateEvent.prototype, "hasUAVisualTransition", own); }, { once: true });
  });
  await page.goBack();
  await expect(general).toBeVisible();
  expect(await moved()).toEqual([]);

  // Two quick ones: the last one counts, and nothing stays halfway.
  await page.evaluate(() => { history.forward(); setTimeout(() => history.back(), 40); });
  await expect(page).toHaveURL(server.at("/"));
  await expect(general).toBeVisible();
  await expect.poll(() => page.evaluate(() => document.documentElement.dataset.slide)).toBeUndefined();

  // Whoever wants less movement gets a short fade, and a wide window nothing at all.
  await page.emulateMedia({ reducedMotion: "reduce" });
  await moved();
  await general.tap();
  await expect.poll(moved).toEqual(["new fades in in 100"]);
  await button(page, "Back to your conversations").tap();
  await expect.poll(moved).toEqual(["old fades away in 100"]);
  await page.setViewportSize({ width: 1100, height: 844 });
  await page.getByRole("link", { name: "Browse channels" }).tap();
  await expect(page.getByRole("main", { name: "Channels" })).toBeVisible();
  expect(await moved()).toEqual([]);
});

for (const open of ["Forward", "a tap"]) test(`Back before ${open} has drawn the conversation stops at the list`, async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/", { size: "phone" });
  const general = page.getByRole("link", { name: "general" }), html = page.locator("html");
  await expect(general).toBeVisible();
  if (open === "Forward") {
    await general.tap();
    await expect(composer(page)).toBeVisible();
    await page.goBack();
    await expect(general).toBeVisible();
    await expect(html).not.toHaveAttribute("data-slide");
  }

  // Let both changes of address reach the router before it can draw either page.
  const draw = await page.evaluateHandle(() => {
    const slow = Promise.withResolvers<void>();
    document.startViewTransition = (change) => {
      const done = slow.promise.then(typeof change === "function" ? change : change?.update);
      return { ready: done, finished: done } as ViewTransition;
    };
    return slow.resolve;
  });
  if (open === "Forward") await page.goForward();
  else await general.tap();
  await expect(page).toHaveURL(server.at("/c/1"));
  await expect(html).toHaveAttribute("data-slide", "in");
  await page.goBack();
  await expect(html).toHaveAttribute("data-slide", "out");
  await draw.evaluate((go) => go());
  await expect(html).not.toHaveAttribute("data-slide");
  await expect(page).toHaveURL(server.at("/"));
  await expect(general).toBeVisible();
});

test("a browser that cannot slide a page shows the next one at once", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/", { size: "phone" });
  await page.addInitScript(() => { delete (Document.prototype as Partial<Document>).startViewTransition; });
  await page.goto("/");
  await page.getByRole("link", { name: "general" }).tap();
  await expect(composer(page)).toBeVisible();
  await button(page, "Back to your conversations").tap();
  await expect(composer(page)).toHaveCount(0);
  await expect(page.getByRole("link", { name: "general" })).toBeVisible();
});

test("what comes in after somebody has left the page is not read, however long the browser takes to draw the next one", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  await ben.api("message.send", { channel: 1, text: "one" });
  const page = await sanne.open("/c/1", { size: "phone" }), unread = async () => (await sanne.api("channel.show", { channel: 1 })).me?.unread_count;
  await expect(message(page, "one")).toBeVisible();
  await expect.poll(unread).toBe(0);
  await page.evaluate(() => {
    const start = document.startViewTransition.bind(document), slow = Promise.withResolvers<void>();
    document.startViewTransition = (change) => { void slow.promise.then(() => start(change)); return { ready: slow.promise, finished: slow.promise } as unknown as ViewTransition; };
    Object.assign(window, { draw: slow.resolve });
  });
  await button(page, "Back to your conversations").tap();
  await expect(page).toHaveURL(server.at("/"));
  await ben.api("message.send", { channel: 1, text: "two" });
  await expect(message(page, "two")).toBeVisible(); // on the page that is still there
  const marked = page.waitForRequest("**/channel.mark_read", { timeout: 1500 }).then(() => true, () => false);
  expect(await marked).toBe(false);
  await page.evaluate(() => (window as unknown as { draw: () => void }).draw());
  await expect(page.getByRole("link", { name: /^general/ })).toBeVisible();
  expect(await unread()).toBe(1);
});
