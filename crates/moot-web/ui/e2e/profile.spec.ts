import type { Page } from "@playwright/test";
import { box, message, send } from "./chat";
import { expect, SIGNED_OUT_ON_RESET, test } from "./fixtures";
import { SANNE, Person, PRIYA } from "./person";

// Who you are in a workspace: ui.md, 5.13, "Profile", and section 8, "Leaving with changes".

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const field = (page: Page, name: string) => page.getByRole("textbox", { name, exact: true });
const ask = (page: Page) => page.getByRole("alertdialog", { name: "Leave without saving?" });
const picture = (page: Page) => page.getByRole("group", { name: "Picture" }).locator("img");
const saved = (page: Page) => page.getByText("Saved.");
const PROFILE = "/settings/profile";

/** Twice as wide as it is high: red, and blue in the middle. */
const drawn = async (page: Page, type = "image/png") => {
  const url = await page.evaluate((type) => {
    const canvas = Object.assign(document.createElement("canvas"), { width: 1200, height: 600 }), pen = canvas.getContext("2d")!;
    for (const [colour, from, wide] of [["red", 0, 1200], ["blue", 300, 600]] as const) { pen.fillStyle = colour; pen.fillRect(from, 0, wide, 600); }
    return canvas.toDataURL(type);
  }, type);
  return { name: "me at the lake.png", mimeType: type, buffer: Buffer.from(url.split(",")[1]!, "base64") };
};
async function pick(page: Page, file: Awaited<ReturnType<typeof drawn>>) {
  const chooser = page.waitForEvent("filechooser");
  await button(page, "Change picture").click();
  await (await chooser).setFiles(file);
}
/**
 * How large a picture is, and whether its corners are blue: the middle of the one above. Not through an `Image`: WebKit now and then draws
 * nothing for one whose address another `img` is still loading, also after `decode()` (53 of 6,000 times; never this way).
 */
const look = (page: Page, src: string) => page.evaluate(async (src) => {
  const img = await createImageBitmap(await (await fetch(src)).blob());
  const { width, height } = img, canvas = Object.assign(document.createElement("canvas"), { width, height }), pen = canvas.getContext("2d")!;
  pen.drawImage(img, 0, 0);
  const corners = ([[2, 2], [width - 3, 2], [2, height - 3], [width - 3, height - 3]] as const).map(([x, y]) => Array.from(pen.getImageData(x, y, 1, 1).data));
  return { width, height, corners, blue: corners.every(([r, g, b]) => r! < 40 && g! < 40 && b! > 200) };
}, src);

test("E5-01 Ben changes name, picture and status @webkit", async ({ server }, info) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/"), his = await ben.open("/");
  await send(his, "I was here before");
  const old = message(page, "I was here before"), face = old.locator("[data-slot=avatar] img");
  await expect(old.getByRole("button", { name: "Ben Okafor" }).first()).toBeVisible();
  await expect(face).toHaveCount(0);

  await his.goto(PROFILE);
  await expect(field(his, "Name")).toHaveValue("Ben Okafor");
  await expect(his.getByText(/ only\.$/)).toHaveCount(0); // he is in one workspace
  await expect(button(his, "Remove")).toHaveCount(0);
  await field(his, "Name").fill("Ben O");
  await field(his, "Status").fill("In the office");
  const original = await drawn(his);
  await pick(his, original);
  await expect(picture(his)).toHaveAttribute("src", /^blob:/);
  // WebKit's network inspector need not expose the bytes of a Blob sent by XHR.
  const upload = await his.evaluateHandle(() => {
    const sent: { picture?: File } = {}, send = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.send = function (body) {
      if (body instanceof File) sent.picture = body;
      return send.call(this, body);
    };
    return sent;
  });
  await expect(face, "only looked at, so far").toHaveCount(0);
  await button(his, "Save changes").click();
  await expect(saved(his)).toBeVisible();

  // Sanne has not touched her page.
  await expect(old.getByRole("button", { name: "Ben O", exact: true }).first()).toBeVisible();
  await expect(face).toHaveAttribute("src", /^\/test\/files\/\d+\/picture\.(webp|png)$/);
  const src = (await face.getAttribute("src"))!, { corners, ...seen } = await look(page, src);
  const sent = await upload.evaluate(async ({ picture }) => picture && { bytes: Array.from(new Uint8Array(await picture.arrayBuffer())), type: picture.type });
  await upload.dispose();
  const response = await page.request.get(server.at(src));
  expect(response.ok()).toBe(true);
  const received = await response.body(), same = sent !== undefined && received.equals(Buffer.from(sent.bytes));
  let again: number[][] | undefined; // blue the second time: then the picture is good, and reading it was not
  if (!same || !seen.blue || seen.width !== 512 || seen.height !== 512) {
    again = (await look(page, src)).corners;
    await info.attach("chosen picture", { body: original.buffer, contentType: original.mimeType });
    if (sent) await info.attach("uploaded picture", { body: Buffer.from(sent.bytes), contentType: sent.type });
    await info.attach("downloaded picture", { body: received, contentType: response.headers()["content-type"] });
  }
  expect({ ...seen, same }, `Corner RGBA (top left, top right, bottom left, bottom right): ${JSON.stringify(corners)}, read again: ${JSON.stringify(again)}; picture bytes sent: ${sent?.bytes.length}, received: ${received.length}, match: ${same}`).toEqual({ width: 512, height: 512, blue: true, same: true });
  await old.getByRole("button", { name: "Ben O", exact: true }).first().click();
  await expect(page.getByText("In the office")).toBeVisible(); // in his profile, beside the conversation

  // Nothing is left to save, so nothing asks. And it is all there again.
  await expect(picture(his)).toHaveAttribute("src", /^\/test\/files\//);
  await his.getByRole("link", { name: "Back to chat" }).click();
  await expect(box(his)).toBeVisible();
  await his.goto(PROFILE);
  await expect(field(his, "Name")).toHaveValue("Ben O");
  await expect(field(his, "Status")).toHaveValue("In the office");
  await button(his, "Remove").click();
  await expect(button(his, "Change picture")).toBeFocused();
  await button(his, "Save changes").click();
  await expect(saved(his)).toBeVisible();
  await expect(face).toHaveCount(0);
});

test("the old picture does not come back for a moment when it is saved that it is gone", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  // The answer comes before the event does.
  await page.routeWebSocket("**/api/v1/events*", (ours) => { const theirs = ours.connectToServer(); theirs.onMessage((said) => { if (!String(said).includes("user.updated")) ours.send(said); }); });
  await page.goto(PROFILE);
  await pick(page, await drawn(page));
  await expect(picture(page)).toHaveAttribute("src", /^blob:/); // before that there is nothing to save
  await button(page, "Save changes").click();
  await expect(picture(page)).toHaveAttribute("src", /^\/test\/files\//);
  await button(page, "Remove").click();
  await expect(picture(page)).toHaveCount(0);
  const back = await page.getByRole("group", { name: "Picture" }).evaluateHandle((group) => {
    const seen: string[] = [];
    new MutationObserver(() => { for (const { src } of group.querySelectorAll("img")) seen.push(src); }).observe(group, { subtree: true, childList: true });
    return seen;
  });
  const answer = page.waitForResponse("**/api/v1/user.update");
  await button(page, "Save changes").click();
  await answer;
  await expect(button(page, "Save changes")).not.toHaveAttribute("aria-busy", "true");
  await page.getByRole("link", { name: "Account" }).click(); // nothing is left to save, so nothing asks
  await expect(page).toHaveURL(server.at("/settings/account"));
  expect(await back.jsonValue()).toEqual([]);
});

test("what is wrong with it stands at the field, and what is not a picture is none", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open(PROFILE);
  sanne.expectErrors(/400/);
  await field(page, "Name").fill(" ");
  await button(page, "Save changes").click();
  await expect(field(page, "Name")).toHaveAccessibleDescription("Enter a name.");
  await expect(field(page, "Name")).toBeFocused();
  await field(page, "Name").fill("Sanne");
  await field(page, "Status").fill("a".repeat(81));
  await field(page, "Status").press("Enter");
  await expect(field(page, "Status")).toHaveAccessibleDescription("Use at most 80 characters.");
  await pick(page, { name: "me.png", mimeType: "image/png", buffer: Buffer.from("not a picture") });
  await expect(page.getByRole("alert")).toHaveText("That picture can’t be opened. Use a PNG, JPEG, GIF or WebP picture.");
  await expect(picture(page)).toHaveCount(0);
  await pick(page, await drawn(page, "image/jpeg"));
  await expect(picture(page)).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);

  // What is typed while another tab saves stays, and the rest changes along.
  await field(page, "Status").fill("Mine");
  await sanne.api("user.update", { name: "Sanne L", status: "Theirs" });
  await page.getByRole("link", { name: "Account" }).click(); // the question says that the event has had its time
  await button(page, "Stay").click();
  await expect(field(page, "Name")).toHaveValue("Sanne");
  await expect(field(page, "Status")).toHaveValue("Mine");
  await field(page, "Name").fill("Sanne L"); // what is saved: from here on it changes along
  await sanne.api("user.update", { name: "Sanne de Vries" });
  await expect(field(page, "Name")).toHaveValue("Sanne de Vries");
});

test("leaving with changes asks, whatever way one leaves @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/");
  await expect(box(page)).toBeVisible();
  await button(page, "Settings").click();
  const name = field(page, "Name"), ways: Record<string, () => Promise<unknown>> = {
    "a link": () => page.getByRole("link", { name: "Account" }).click(),
    "the way out": () => page.getByRole("link", { name: "Back to chat" }).click(),
    "the browser's Back": () => page.goBack(),
    "the palette": async () => { await page.keyboard.press("ControlOrMeta+k"); await page.getByRole("combobox").fill("Browse"); await page.keyboard.press("Enter"); },
    "signing out": async () => { await page.keyboard.press("ControlOrMeta+k"); await page.getByRole("combobox").fill("Sign out"); await page.keyboard.press("Enter"); },
  };
  await name.fill("Half a na");
  for (const [way, go] of Object.entries(ways)) {
    await go();
    await expect(ask(page), way).toBeVisible();
    await button(page, "Stay").click();
    await expect(ask(page), way).toHaveCount(0);
    await expect(page, way).toHaveURL(server.at(PROFILE));
    await expect(name, way).toHaveValue("Half a na");
  }
  // Back closes the question, as any dialog.
  await page.goBack();
  await expect(ask(page)).toBeVisible();
  await page.goBack();
  await expect(ask(page)).toHaveCount(0);
  await expect(name).toHaveValue("Half a na");

  // The browser asks by itself before it loads another page.
  const asked = page.waitForEvent("dialog");
  void page.close({ runBeforeUnload: true });
  const dialog = await asked;
  expect(dialog.type()).toBe("beforeunload");
  await dialog.dismiss();

  // A yes leads where one was going.
  await page.goBack();
  await button(page, "Leave").click();
  await expect(box(page)).toBeFocused();
  await expect(page).toHaveURL(/\/c\/\d+$/);
  await page.goForward();
  await expect(name).toHaveValue("Sanne de Vries");
  await name.fill("Half a na");
  await page.getByRole("link", { name: "Account" }).click();
  await button(page, "Leave").click();
  await expect(page).toHaveURL(server.at("/settings/account"));
  await expect(ask(page)).toHaveCount(0);

  // What is as it was before is no change.
  await page.goBack();
  await name.fill("Sanne");
  await name.fill("Sanne de Vries");
  await page.getByRole("link", { name: "Account" }).click();
  await expect(page).toHaveURL(server.at("/settings/account"));

  // Signing out fails: one is still here with what one typed, and is asked again.
  await page.goBack();
  await name.fill("Sanne");
  sanne.expectErrors(/503/);
  await page.route("**/api/v1/auth.logout", (route) => route.fulfill({ status: 503 }));
  await ways["signing out"]!();
  await button(page, "Leave").click();
  await expect(page.getByRole("alert")).toHaveText("That didn’t work. Try again.");
  await page.unroute("**/api/v1/auth.logout");
  await page.getByRole("link", { name: "Account" }).click();
  await expect(ask(page)).toBeVisible();
  await button(page, "Stay").click();
  await expect(ask(page)).toHaveCount(0);
  await expect(name).toHaveValue("Sanne");
  sanne.expectErrors(SIGNED_OUT_ON_RESET);
  await ways["signing out"]!();
  await button(page, "Leave").click();
  await expect(page.getByRole("heading", { name: "Sign in to moot" })).toBeVisible();
});

test("on a phone: the arrow asks too, and it works again after one has stayed @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/settings", { size: "phone" });
  await expect(page.getByRole("heading", { name: "Settings", level: 1 })).toBeVisible();
  await expect(page.getByRole("link")).toHaveText([/Profile/, /Account/, /Notifications/, /Access tokens/, /People/, /Invites/, /Bots/, /Webhooks/, /Who did what/, /Workspace/]);
  await page.getByRole("link", { name: "Profile" }).tap();
  await field(page, "Status").fill("Away");
  const back = button(page, "Back to settings");
  for (const answer of ["Stay", "Leave"]) {
    await back.tap();
    await expect(ask(page)).toBeVisible();
    await button(page, answer).tap();
    await expect(ask(page)).toHaveCount(0);
    if (answer === "Stay") await expect(field(page, "Status")).toHaveValue("Away");
  }
  await expect(page.getByRole("link", { name: "Profile" })).toBeVisible();
  await expect(page).toHaveURL(server.at("/settings"));

  // Turned to a wide window it is the first page, and what one types there stays when it is narrow again.
  await page.setViewportSize({ width: 1100, height: 900 });
  await expect(page).toHaveURL(server.at(PROFILE));
  await field(page, "Status").fill("Typed");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(back).toBeVisible();
  await expect(field(page, "Status")).toHaveValue("Typed");
});

test.describe("in the demo", () => {
  test.use({ serve: { kind: "team" } });

  test("a change is that of one workspace, and the page says so to who is in two", async ({ browser, server }) => {
    const sanne = new Person(browser, server, SANNE), page = await sanne.open(PROFILE);
    await expect(page.getByText("For Stroopwafel Software only.")).toBeVisible();
    await expect(picture(page)).toBeVisible();
    await field(page, "Name").fill("Sanne of the office");
    await button(page, "Save changes").click();
    await expect(saved(page)).toBeVisible();
    const names = async (workspace: string) => (await sanne.in(workspace)("user.list", {})).items.filter(({ handle }) => handle === "sanne").map(({ name }) => name);
    expect(await names("/stroopwafel")).toEqual(["Sanne of the office"]);
    expect(await names("/canal-rowing")).toEqual(["Sanne (cox)"]);
    expect(sanne.watch.take()).toEqual([]);
    await sanne.close();
  });

  test("your menu leads to your status, and your own profile to the page that changes it", async ({ browser, server }) => {
    const priya = new Person(browser, server, PRIYA), sanne = new Person(browser, server, SANNE), page = await priya.open("/c/general"), hers = await sanne.open("/c/general");
    await button(hers, "Sanne de Vries").click();
    await hers.getByRole("menuitem", { name: "Set a status" }).click();
    await expect(field(hers, "Status")).toBeFocused();

    // She has one: the item is it.
    await page.getByRole("group", { name: "You" }).getByRole("button", { name: /Priya Nair/ }).click();
    await page.getByRole("menuitem", { name: "In the office" }).click();
    await expect(field(page, "Status")).toBeFocused();
    await expect(field(page, "Status")).toHaveValue("In the office");

    const { me, channels } = await priya.api("client.boot", {}), general = channels.find(({ name }) => name === "general")!;
    await page.goto(`/c/${general.id}/u/${me.user.id}`);
    await expect(button(page, "Message")).toBeVisible(); // notes to herself
    await button(page, "Edit profile").click();
    await expect(field(page, "Name")).toHaveValue("Priya Nair");
    await expect(page.getByRole("main")).toBeFocused();
    expect([...sanne.watch.take(), ...priya.watch.take()]).toEqual([]);
    await priya.close();
    await sanne.close();
  });
});
