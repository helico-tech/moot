import type { Page } from "@playwright/test";

/* Pushes in a test, which needs `test.use({ serviceWorkers: "allow" })`: docs/references/web-stack.md, "Playwright". */

/** The address that a browser gets here. While somebody has it nobody may write to them: the server would send a push to it. */
export const ENDPOINT = "https://fcm.googleapis.com/fcm/send/test";

/** In a page: the browser keeps what it subscribed to, for each worker, and asks nobody for it. The real one asks the push service of its maker, and never answers in a headless browser. */
function pushService(endpoint: string) {
  const find = async (manager: PushManager) => {
    const mine = (await navigator.serviceWorker.getRegistrations()).find(({ pushManager }) => pushManager === manager);
    if (!mine) throw new Error("a push manager without a worker");
    return `fake-push:${new URL(mine.scope).pathname}`;
  };
  const read = (key: string) => {
    const kept = localStorage.getItem(key);
    if (!kept) return null;
    return { endpoint, toJSON: () => ({ endpoint, keys: JSON.parse(kept) }), unsubscribe: async () => { localStorage.removeItem(key); return true; } } as unknown as PushSubscription;
  };
  const text = (bytes: ArrayBuffer) => btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
  PushManager.prototype.getSubscription = async function () { return read(await find(this)); };
  PushManager.prototype.subscribe = async function (options) {
    // As a browser: only with leave, for a worker that runs, and with a key that is a point on the curve.
    if (Notification.permission !== "granted") throw new DOMException("no permission", "NotAllowedError");
    const key = await find(this), worker = (await navigator.serviceWorker.getRegistrations()).find(({ pushManager }) => pushManager === this);
    if (!worker?.active) throw new DOMException("no active worker", "AbortError");
    const server = Uint8Array.from(atob((options!.applicationServerKey as string).replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
    await crypto.subtle.importKey("raw", server, { name: "ECDSA", namedCurve: "P-256" }, true, ["verify"]);
    const pair = await crypto.subtle.generateKey({ name: "ECDH", namedCurve: "P-256" }, true, ["deriveBits"]);
    const keys = { p256dh: text(await crypto.subtle.exportKey("raw", pair.publicKey)), auth: text(crypto.getRandomValues(new Uint8Array(16)).buffer) };
    localStorage.setItem(key, JSON.stringify(keys));
    return read(key)!;
  };
}

/** From the next page on this browser can subscribe. */
export const fakePushService = (page: Page) => page.context().addInitScript(pushService, ENDPOINT);

/** The workspaces for which this browser has a subscription. */
export const subscribed = (page: Page) => page.evaluate(() => Object.keys(localStorage).filter((key) => key.startsWith("fake-push:")).map((key) => key.slice("fake-push:".length)));

/** The titles of the notifications that this browser shows, of all workspaces, once the page is done with what it does to them. Asked again and again, Chromium loses some. */
export const shown = (page: Page) => page.evaluate(() => navigator.locks.request("moot.push", async () => {
  const all = await Promise.all((await navigator.serviceWorker.getRegistrations()).map((one) => one.getNotifications()));
  return all.flat().map(({ title }) => title);
}));

/** The worker of this workspace. */
export async function workerOf(page: Page, workspace: string) {
  for (const worker of page.context().serviceWorkers()) if (new URL(await worker.evaluate("registration.scope")).pathname === `${workspace}/`) return worker;
  throw new Error(`no worker for ${workspace}`);
}

/** Hands the worker of this workspace a push, as the browser does, and gives what it has shown once it has. */
export async function deliver(page: Page, workspace: string, push: Record<"title" | "body" | "tag" | "url", string>) {
  const worker = await workerOf(page, workspace), cdp = await page.context().newCDPSession(page), origin = new URL(page.url()).origin;
  const known = new Promise<string>((found) => cdp.on("ServiceWorker.workerRegistrationUpdated", ({ registrations }) => {
    const one = registrations.find(({ scopeURL }) => scopeURL === `${origin}${workspace}/`);
    if (one) found(one.registrationId);
  }));
  await cdp.send("ServiceWorker.enable");
  // Not `getNotifications()` again and again: Chromium then loses it now and then.
  await worker.evaluate(`
    const show = registration.showNotification.bind(registration);
    self.shown = new Promise((done) => { registration.showNotification = async (...all) => { await show(...all); done(); }; });
    void 0;
  `);
  await cdp.send("ServiceWorker.deliverPushMessage", { origin, registrationId: await known, data: JSON.stringify(push) });
  await worker.evaluate("self.shown");
  await cdp.detach();
  return worker.evaluate("registration.getNotifications().then((all) => (self.newest = all.at(-1), all).map(({ title, body, tag, data }) => ({ title, body, tag, url: data.url })))");
}

/** Presses the notification that came last, as `deliver` found it: asked once more, Chromium can have lost it. Gives the addresses that it opened a new window for: without a real press the browser opens none, and gives none the focus. */
export async function pressNotification(page: Page, workspace: string) {
  return (await workerOf(page, workspace)).evaluate(`(async () => {
    const opened = [], notification = self.newest;
    clients.openWindow = async (url) => { opened.push(url); return null; };
    WindowClient.prototype.focus = async function () { return this; };
    let done;
    const event = new NotificationEvent("notificationclick", { notification });
    event.waitUntil = (work) => { done = work; };
    dispatchEvent(event);
    await done;
    return { opened, left: (await registration.getNotifications()).length };
  })()`);
}
