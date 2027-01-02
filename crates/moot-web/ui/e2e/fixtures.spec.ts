import { existsSync } from "node:fs";
import { expect, test } from "./fixtures";
import { passkeysAsInSafari } from "./person";

// What every other test leans on: a server of its own, and a page that cannot hide a fault.

test("the app opens @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  await expect(page.getByRole("main", { name: "#general" })).toBeVisible();
  expect(await page.evaluate(() => navigator.language)).toBe("en-US"); // what playwright.config.ts says holds here too
});

test("a person has tabs of one browser, and a phone is another one", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/"), tab = await sanne.open("/settings"), phone = await sanne.open("/", { size: "phone" });
  await expect(tab.getByRole("heading", { name: "Profile" })).toBeVisible();
  expect(tab.context()).toBe(page.context());
  expect(phone.context()).not.toBe(page.context());
  await expect(phone.getByRole("link", { name: "general" })).toBeVisible();
  expect((await sanne.api("client.boot", {})).me.user.name).toBe("Sanne de Vries");
});

test("a server stops and comes back on the same folder and port", async ({ page, server, expectErrors }) => {
  const { url } = server;
  const owner = server.worker ? await server.setup() : undefined;
  await page.goto("/kit/lists", { waitUntil: "networkidle" }); // a request that is cut off in the middle is a fault
  await server.stop();
  await expect(page.request.get("/healthz")).rejects.toThrow("ECONNREFUSED");
  expectErrors(/ERR_CONNECTION_REFUSED/);
  await expect(page.reload()).rejects.toThrow("ERR_CONNECTION_REFUSED");
  // Chromium loads its page for errors again by itself once the server is back. That would break off the visit below.
  await page.waitForURL(/^chrome-error:/);
  await page.goto("about:blank");

  await server.start();
  await server.restart();
  expect(server.url).toBe(url);
  if (owner) expect((await owner.api("client.boot", {})).me.user.name).toBe("Sanne de Vries");
  else expect(existsSync(`${server.dir}/server.db`)).toBe(true);
  await page.goto("/kit/lists");
  await expect(page.getByRole("heading", { name: "Lists" })).toBeVisible();
  if (!server.worker) expect(server.log().match(/Listening on/g)).toHaveLength(3);
});

test("the same binary is a client of the server", async ({ server }) => {
  const info = await server.cli(["server", "info", "--json"]);
  expect(info).toEqual({ code: 0, stdout: expect.stringMatching(/^\{.*"needs_setup":true.*\}\n$/), stderr: "" });
  await server.stop();
  expect((await server.cli(["server", "info"])).code).toBe(6);
});

test("a server that does not start says why", async ({ server }) => {
  test.skip(!!server.worker, "Only moot serve parses native startup flags.");
  await server.stop();
  await expect(server.start({ MOOT_ADDR: "", MOOT_URL: "nonsense" })).rejects.toThrow(/did not start: it ended with exit 2[^]*https:\/\/chat\.example\.com/);
});

// Playwright's WebKit on Linux is the second one (`likeSafari`), and only GitHub runs it: here Chromium stands in for it.
const WITHOUT: Record<string, () => unknown> = {
  "is not there": () => Reflect.deleteProperty(window, "PublicKeyCredential"),
  "is there and cannot do what moot needs": () => Reflect.deleteProperty(PublicKeyCredential, "parseCreationOptionsFromJSON"),
  "is empty and cannot be written": () => Object.defineProperty(window, "PublicKeyCredential", { get: () => undefined, configurable: true }),
  "can do nothing and cannot be changed": () => Object.defineProperty(window, "PublicKeyCredential", { value: Object.freeze(() => {}), configurable: true }),
};
for (const [how, takeAway] of Object.entries(WITHOUT)) test(`a browser whose PublicKeyCredential ${how} is made like Safari`, async ({ page, server }) => {
  await page.addInitScript(takeAway);
  await page.goto("/setup");
  await expect(page.getByRole("heading", { name: "This browser can’t use passkeys" })).toBeVisible();
  await page.addInitScript(passkeysAsInSafari);
  await page.reload();
  await expect(page.getByRole("heading", { name: server.worker ? "Set up moot" : "Open the setup link" })).toBeVisible();
});

const FAULTS: Record<string, { does: () => unknown; heard: RegExp }> = {
  "an error on the console": { does: () => console.error("a fault"), heard: /^error: a fault/ },
  "an uncaught error": { does: () => setTimeout(() => { throw new Error("a fault"); }), heard: /^uncaught: Error: a fault/ },
  "a promise that nobody catches": { does: () => { Promise.reject(new Error("a fault")); }, heard: /^uncaught: .*Error: a fault/ },
  "an inline style, which the policy forbids": {
    does: () => document.body.append(Object.assign(document.createElement("style"), { textContent: "p{}" })),
    heard: /^error: .*Content Security Policy/,
  },
  "a script from elsewhere": {
    does: () => document.body.append(Object.assign(document.createElement("script"), { src: "https://attacker.example/x.js" })),
    heard: /^error: .*Content Security Policy/,
  },
  "a 5xx": { does: () => { fetch("/broken"); }, heard: /^503: .*\/broken$/ },
  "a request that fails": { does: () => { fetch("/gone").catch(() => {}); }, heard: /^failed: .*\/gone/ },
};

for (const [name, { does, heard }] of Object.entries(FAULTS)) {
  test(`a page cannot hide ${name} @webkit`, async ({ page, server, watch }) => {
    await page.route("/broken", (route) => route.fulfill({ status: 503 }));
    await page.route("/gone", (route) => route.abort("connectionreset"));
    await page.goto("/setup");
    await expect(page.getByRole("heading", { name: server.worker ? "Set up moot" : "Open the setup link" })).toBeVisible();
    expect(watch.take()).toEqual([]);
    await page.evaluate(does);
    const all: string[] = [];
    await expect.poll(() => all.push(...watch.take()) && all).toContainEqual(expect.stringMatching(heard));
    watch.allow(/./); // the rest of it, such as the browser's own line about a failed request
  });
}

// Playwright draws a ✘ beside it, and counts it as passed.
test("a fault fails its test: this one has to fail", async ({ page }) => {
  test.fail();
  await page.goto("/setup");
  await page.evaluate(() => console.error("nobody looks for this one"));
});
