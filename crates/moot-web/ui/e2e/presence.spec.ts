import type { Page } from "@playwright/test";
import { box, message } from "./chat";
import { expect, test } from "./fixtures";

// Who is there and who is writing (docs/design/contract.md, sections 4 and 6; docs/design/ui.md, 5.4 and 5.8).

const typing = (page: Page, text: string) => page.getByRole("main").getByText(text, { exact: true });
const row = (page: Page) => page.getByRole("navigation").getByRole("group", { name: "Direct messages" }).getByRole("link");
const people = (page: Page) => page.getByRole("complementary", { name: "People in #general" }).getByRole("list", { name: "People" }).getByRole("listitem");

test("E2-05 typing", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cara = await server.join("cara", "Cara Lind");
  const hers = await sanne.open("/c/1"), his = await ben.open("/c/1"), phone = await cara.open("/c/1", { size: "phone" });
  await sanne.api("message.send", { channel: 1, text: "Hello" });
  await expect(message(phone, "Hello")).toBeVisible();
  // Nothing on the page may move for it.
  const places = (page: Page) => Promise.all([message(page, "Hello"), box(page)].map((one) => one.boundingBox()));
  const before = [await places(his), await places(phone)];

  let told = 0;
  hers.on("request", (request) => { if (request.url().endsWith("/typing.start")) told++; });
  await box(hers).pressSequentially("I am");
  await expect(typing(his, "Sanne de Vries is typing…")).toBeVisible();
  await expect(typing(phone, "Sanne de Vries is typing…")).toBeInViewport();
  expect([await places(his), await places(phone)]).toEqual(before);
  await expect(typing(hers, "Sanne de Vries is typing…")).toHaveCount(0);
  expect(told).toBe(1); // of four letters
  // It goes away by itself.
  await expect(typing(his, "Sanne de Vries is typing…")).toHaveCount(0, { timeout: 7_000 });
  await expect(typing(phone, "Sanne de Vries is typing…")).toHaveCount(0);

  // More than one.
  await cara.api("typing.start", { channel: 1 });
  await box(hers).pressSequentially(" here");
  await expect(typing(his, "Cara Lind and Sanne de Vries are typing…")).toBeVisible();
  await expect(typing(phone, "Sanne de Vries is typing…")).toBeVisible();
  // And at once when the message is there.
  await box(hers).press("Enter");
  await expect(message(phone, "I am here")).toBeVisible();
  expect(await typing(phone, "Sanne de Vries is typing…").count()).toBe(0);

  // A long name is cut by itself: the short one beside it stays, and so does the rest of the line.
  const jeroen = await server.join("jeroen", "Jeroen van Oldenbarnevelt-Hoogendoorn"), daan = await server.join("daan", "Daan Visser");
  for (const one of [jeroen, daan]) await one.api("typing.start", { channel: 1 });
  await expect(typing(phone, "Jeroen van Oldenbarnevelt-Hoogendoorn and Daan Visser are typing…")).toBeInViewport();
  const parts = await phone.getByRole("main").getByRole("paragraph").filter({ hasText: /are typing…$/ }).locator("span").evaluateAll((all) => all.map((el) => [el.textContent, el.scrollWidth > el.clientWidth]));
  expect(parts).toEqual([["Jeroen van Oldenbarnevelt-Hoogendoorn", true], [" and ", false], ["Daan Visser", false], [" are typing…", false]]);

  // Of a thread nobody hears.
  await expect(typing(his, "Cara Lind is typing…")).toHaveCount(0, { timeout: 7_000 });
  told = 0;
  await message(hers, "Hello").hover();
  await message(hers, "Hello").getByRole("button", { name: /^Reply in thread/ }).click();
  await hers.getByRole("complementary").getByRole("textbox").pressSequentially("Hi");
  await hers.getByRole("complementary").getByRole("textbox").press("Enter");
  await expect(message(his, "Hello").getByText("1 reply")).toBeVisible();
  expect(told).toBe(0);
});

test("E2-06 presence", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const ada = await server.join("ada", "Ada Berg");
  const { id } = await sanne.api("dm.open", { users: ["ben"] });
  const hers = await sanne.open("/c/1/people");
  // Ada has no page open. Whoever is there comes first.
  await expect(people(hers)).toHaveText([/Sanne de Vriesactive/, /Ada Bergaway/, /Ben Okaforaway/]);
  // Nothing moves under a mouse, or away from the keys. It does as soon as they have gone.
  await people(hers).nth(1).hover();
  const his = await ben.open("/c/1"), later = [/Ben Okaforactive/, /Sanne de Vriesactive/, /Ada Bergaway/];
  await expect(people(hers)).toHaveText([/Sanne de Vriesactive/, /Ada Bergaway/, /Ben Okaforactive/]);
  await hers.mouse.move(0, 0);
  await expect(people(hers)).toHaveText(later);
  await people(hers).nth(2).getByRole("link").focus();
  const page = await ada.open("/c/1");
  await expect(people(hers)).toHaveText([/Ben Okaforactive/, /Sanne de Vriesactive/, /Ada Bergactive/]);
  await box(hers).focus();
  await expect(people(hers)).toHaveText([/Ada Bergactive/, /Ben Okaforactive/, /Sanne de Vriesactive/]);
  await page.close();
  await expect(row(hers)).toHaveAccessibleName("Ben Okafor, active");

  await hers.goto(`/c/${id}`);
  const head = hers.getByRole("main").getByRole("group", { name: "Ben Okafor" }).filter({ has: hers.getByRole("heading", { level: 1 }) });
  await expect(head).toContainText("active");
  await head.getByRole("button", { name: "Ben Okafor" }).click();
  const profile = hers.getByRole("complementary", { name: "Profile" });
  await expect(profile).toContainText("@ben·Active");
  // His only page closes. The server waits 10 seconds when a page had no time to say so.
  await his.close();
  await expect(row(hers)).toHaveAccessibleName("Ben Okafor, away", { timeout: 15_000 });
  await expect(head).toContainText("away");
  await expect(profile).toContainText("@ben·Away");

  await ben.open("/c/1");
  await expect(row(hers)).toHaveAccessibleName("Ben Okafor, active");
});

test("on a phone nobody in the list of people changes places under the finger", async ({ server }) => {
  const sanne = await server.setup(), ada = await server.join("ada", "Ada Berg"), ben = await server.join("ben", "Ben Okafor");
  const phone = await sanne.open("/c/1/people", { size: "phone" });
  await expect(people(phone)).toHaveText([/Sanne de Vriesactive/, /Ada Bergaway/, /Ben Okaforaway/]);
  await ben.open("/c/1");
  await expect(people(phone)).toHaveText([/Sanne de Vriesactive/, /Ada Bergaway/, /Ben Okaforactive/]);
  await (await ada.open("/c/1")).close();
  // The next time it opens it starts with who is there.
  await phone.getByRole("button", { name: "Back to #general" }).tap();
  await phone.getByRole("main").getByRole("button", { name: /general/ }).first().tap();
  await expect(people(phone).first()).toHaveText(/Ben Okaforactive/);
});
