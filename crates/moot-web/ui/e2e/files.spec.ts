import { readFileSync } from "node:fs";
import type { Locator, Page } from "@playwright/test";
import { box, message } from "./chat";
import { expect, SIGNED_OUT_ON_RESET, test } from "./fixtures";
import type { Person } from "./person";

// Files in a conversation (ui.md, 5.9, and 6, "Files"). How they get there is in uploads.spec.ts.

/** Pictures of the demo team: a drawing of this size. */
const PICTURES = { "reminder.webp": [1200, 900], "whiteboard.webp": [900, 1200], "week.webp": [4000, 300], "year.webp": [1200, 1200] } as const;
const from = (name: string) => readFileSync(new URL(`../../../moot-server/demo/${name}`, import.meta.url));
const put = async (who: Person, ...names: (keyof typeof PICTURES)[]) => {
  const files = [];
  for (const name of names) files.push((await who.upload(name, "image/webp", from(name), `width=${PICTURES[name][0]}&height=${PICTURES[name][1]}`)).id);
  return files;
};
/** So many seconds of nothing. */
const silence = (seconds: number) => {
  const head = Buffer.alloc(44), rate = 8000;
  head.write("RIFF"); head.writeUInt32LE(36 + rate * seconds, 4); head.write("WAVEfmt ", 8); head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20); head.writeUInt16LE(1, 22); head.writeUInt32LE(rate, 24); head.writeUInt32LE(rate, 28); head.writeUInt16LE(1, 32); head.writeUInt16LE(8, 34);
  head.write("data", 36); head.writeUInt32LE(rate * seconds, 40);
  return Buffer.concat([head, Buffer.alloc(rate * seconds, 128)]);
};
const picture = (on: Page | Locator, name: string) => on.getByRole("button", { name: `Open ${name}` });
const shown = (on: Locator) => expect.poll(() => on.locator("img").evaluate((img: HTMLImageElement) => img.complete && img.naturalWidth > 0)).toBe(true);
const more = (on: Page | Locator, name: string) => on.getByRole("button", { name: `More about ${name}` });
const viewer = (page: Page, name: string) => page.getByRole("dialog", { name });
const item = (page: Page, name: string) => page.getByRole("menuitem", { name });

test("E3-04 what could run is only ever saved", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const script = "<script>document.title = 'ran'; localStorage.setItem('ran', 'yes'); fetch('/api/v1/auth.logout', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' })</script>";
  const files = [];
  for (const [name, type, text] of [
    ["logo.svg", "image/svg+xml", `<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200">${script}<rect width="300" height="200" fill="red"/></svg>`],
    ["page.html", "text/html", `<!doctype html>${script}`],
  ] as const) files.push((await sanne.upload(name, type, text, "width=300&height=200")).id);
  await sanne.api("message.send", { channel: 1, file_ids: files });

  const page = await ben.open("/c/1"), asked: string[] = [];
  page.context().on("page", ({ url }) => asked.push(url()));
  await expect(page.getByRole("link", { name: "logo.svg" })).toBeVisible();
  await expect(page.locator("[data-slot=message-files] img")).toHaveCount(0);
  for (const name of ["logo.svg", "page.html"]) {
    const saved = page.waitForEvent("download");
    await page.getByRole("link", { name }).click();
    expect((await saved).suggestedFilename()).toBe(name);
  }
  // The address alone does no more: nothing opens, and it is saved.
  const address = await page.getByRole("link", { name: "page.html" }).evaluate((link: HTMLAnchorElement) => link.href);
  const saved = page.waitForEvent("download");
  await page.goto(address).catch(() => {}); // the page stays where it is, and Playwright calls that a failure
  await saved;
  expect(asked).toEqual([]);
  await expect(page).toHaveTitle("#general · Test");
  expect(await page.evaluate(() => localStorage.getItem("ran"))).toBeNull();
  await expect(box(page)).toBeVisible();
});

test("E3-05 a file is as private as its channel", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), cara = await server.join("cara", "Cara Lind");
  const { id: channel } = await sanne.api("channel.create", { name: "money", kind: "private" });
  await sanne.api("channel.add_member", { channel, user: "ben" });
  const [file] = await put(sanne, "reminder.webp");
  const { files } = await sanne.api("message.send", { channel, file_ids: [file!] }), address = files[0]!.url;
  for (const one of [ben, cara]) one.expectErrors(/404/, /frame is sandboxed/); // no script runs there, and that is also so for those of Playwright

  const his = await ben.open(`/c/${channel}`), hers = await cara.open("/c/1");
  await shown(picture(his, "reminder.webp"));
  const status = async (page: Page) => (await page.goto(address))!.status(), gone = (page: Page) => page.getByRole("heading", { name: "That file is gone" });
  // What a program is told, which is what the server says about it.
  const words = async (page: Page, url = address) => { const answer = await page.request.get(server.at(url)); return [answer.status(), (await answer.text()).replace(/"request":"\w{8}"/, "")] as const; }; // each answer has a number of its own
  expect(await status(his)).toBe(200);
  expect(await status(hers)).toBe(404);
  await expect(gone(hers)).toBeVisible();
  const never = await words(hers, address.replace(/files\/\d+/, "files/999"));
  expect(never).toEqual([404, expect.stringContaining("That file is gone.")]);
  expect(await words(hers)).toEqual(never);

  await ben.api("channel.leave", { channel });
  // The browser has it from before, and asks all the same.
  expect(await status(his)).toBe(404);
  await expect(gone(his)).toBeVisible();
  expect(await words(his)).toEqual(never);
  await his.getByRole("button", { name: "Go to your messages" }).click();
  await expect(box(his)).toBeVisible();
});

test("E3-08 a file that its owner deletes goes for everybody, live", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor");
  const files = await put(sanne, "reminder.webp", "year.webp");
  await sanne.api("message.send", { channel: 1, text: "The drive and the plan", file_ids: files });
  const [alone] = await put(sanne, "whiteboard.webp");
  const { files: [last] } = await sanne.api("message.send", { channel: 1, file_ids: [alone!] });
  const hers = await sanne.open("/c/1"), his = await ben.open("/c/1");
  ben.expectErrors(/404/);
  for (const page of [hers, his]) for (const name of ["reminder.webp", "year.webp", "whiteboard.webp"]) await expect(picture(page, name)).toBeVisible();

  // He may save it, and no more.
  await picture(his, "reminder.webp").hover();
  await more(his, "reminder.webp").click();
  await expect(his.getByRole("menuitem")).toHaveText(["Download"]);
  const saved = his.waitForEvent("download");
  await item(his, "Download").click();
  expect((await saved).suggestedFilename()).toBe("reminder.webp");

  await picture(his, "reminder.webp").click();
  await expect(viewer(his, "reminder.webp").getByRole("button", { name: "Download" })).toBeVisible();
  await expect(his.getByRole("button", { name: "Delete file" })).toHaveCount(0);
  await his.keyboard.press("Escape");
  await expect(his.getByRole("dialog")).toHaveCount(0);

  // She is asked, and can think better of it.
  const ask = async (name: string, answer: "Cancel" | "Delete") => {
    await picture(hers, name).hover();
    await more(hers, name).click();
    await item(hers, "Delete file").click();
    const question = hers.getByRole("alertdialog", { name: `Delete ${name}?` });
    await expect(question).toContainText("It goes away for everyone.");
    await question.getByRole("button", { name: answer }).click();
    await expect(question).toHaveCount(0);
    await expect(box(hers)).toBeFocused();
  };
  await ask("reminder.webp", "Cancel");
  await expect(picture(his, "reminder.webp")).toBeVisible();
  await ask("reminder.webp", "Delete");
  for (const page of [hers, his]) {
    await expect(picture(page, "reminder.webp")).toHaveCount(0);
    await expect(picture(message(page, "The drive and the plan"), "year.webp")).toBeVisible();
  }

  // With its only file a message without a text goes too.
  await ask("whiteboard.webp", "Delete");
  for (const page of [hers, his]) await expect(page.getByRole("article")).toHaveCount(1);
  expect((await his.goto(last!.url))!.status()).toBe(404);
  await expect(his.getByRole("heading", { name: "That file is gone" })).toBeVisible();
});

test("a message that is only a file has the name of the file for its words, and its text can go while the file stays", async ({ server }) => {
  const sanne = await server.setup(), ben = await server.join("ben", "Ben Okafor"), page = await sanne.open("/c/1"), his = await ben.open("/c/1");
  await expect(box(his)).toBeFocused();
  await sanne.api("message.send", { channel: 1, file_ids: await put(sanne, "reminder.webp") });
  await expect(his.locator("[data-slot=voice][aria-live=polite]")).toHaveText("Sanne de Vries: reminder.webp");
  // There is no text to copy.
  await picture(page, "reminder.webp").hover();
  await page.getByRole("button", { name: "More about your message" }).click();
  await expect(page.getByRole("menuitem")).toHaveText(["Copy link", "Edit", "Delete"]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);

  // Without a file an empty text asks whether the message should go. With one there is nothing to ask.
  await sanne.api("message.send", { channel: 1, text: "The years", file_ids: await put(sanne, "year.webp") });
  await expect(message(page, "The years")).toBeVisible();
  await box(page).press("ArrowUp");
  const editor = page.getByRole("textbox", { name: "Edit message" });
  await expect(editor).toHaveValue("The years");
  await editor.fill("");
  await editor.press("Enter");
  await expect(editor).toHaveCount(0);
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
  for (const on of [page, his]) {
    await expect(on.locator("[data-slot=message-text]")).toHaveText(["(edited)"]);
    for (const name of ["reminder.webp", "year.webp"]) await expect(picture(on, name)).toBeVisible();
  }
});

test("the pictures of a message, one after the other, with the keys and with the mouse", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1"), keys = page.keyboard;
  await sanne.api("message.send", { channel: 1, text: "Three", file_ids: await put(sanne, "reminder.webp", "whiteboard.webp", "year.webp") });
  await expect(page.getByRole("list", { name: "Pictures" }).getByRole("button", { name: /^Open/ })).toHaveCount(3);

  // From the message with Tab: its face and its toolbar come first.
  await message(page, "Three").focus();
  await expect(async () => { await keys.press("Tab"); await expect(picture(page, "reminder.webp")).toBeFocused({ timeout: 50 }); }).toPass({ intervals: [0] });
  await keys.press("Enter");
  await expect(viewer(page, "reminder.webp")).toBeVisible();
  await expect(viewer(page, "reminder.webp")).toContainText("Sanne de Vries · ");
  await expect(page.getByRole("button", { name: "Picture before" })).toBeDisabled();
  await expect(viewer(page, "reminder.webp")).toBeFocused(); // a moment after it shows
  await keys.press("ArrowLeft");
  await keys.press("ArrowRight");
  await expect(viewer(page, "whiteboard.webp")).toBeVisible();
  await expect(viewer(page, "whiteboard.webp")).toContainText("2 of 3");
  await page.getByRole("button", { name: "Next picture" }).click();
  await expect(viewer(page, "year.webp")).toBeVisible();
  await expect(page.getByRole("button", { name: "Next picture" })).toBeDisabled();
  const saved = page.waitForEvent("download");
  await page.getByRole("button", { name: "Download" }).click();
  expect((await saved).suggestedFilename()).toBe("year.webp");
  // Never larger than it is, and never larger than the window.
  const { width, height } = (await page.getByRole("img", { name: "year.webp" }).boundingBox())!;
  expect(width).toBeLessThanOrEqual(1200);
  expect(height).toBeLessThanOrEqual(840);
  expect(Math.abs(width - height)).toBeLessThan(2);
  await keys.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(picture(page, "reminder.webp")).toBeFocused();

  // Who uses the mouse goes on writing. A press beside the picture closes it, and so does Back.
  await picture(page, "whiteboard.webp").click();
  await expect(viewer(page, "whiteboard.webp")).toBeVisible();
  await page.mouse.click(200, 700);
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  await picture(page, "whiteboard.webp").click();
  await expect(viewer(page, "whiteboard.webp")).toBeVisible();
  await page.evaluate(() => history.back());
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page).toHaveTitle("#general · Test");

  // It is deleted from here too, and one that goes meanwhile makes room for the next.
  const { items } = await sanne.api("message.list", { channel: 1 }), [first, second] = items.at(-1)!.files;
  await picture(page, "reminder.webp").click();
  await sanne.api("file.delete", { file_id: first!.id });
  await expect(viewer(page, "whiteboard.webp")).toBeVisible();
  await page.getByRole("button", { name: "Delete file" }).click();
  await page.getByRole("alertdialog", { name: "Delete whiteboard.webp?" }).getByRole("button", { name: "Delete" }).click();
  await expect(viewer(page, "year.webp")).toBeVisible();
  await keys.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(picture(page, "whiteboard.webp")).toHaveCount(0);
  await expect(sanne.api("file.show", { file_id: second!.id })).rejects.toThrow("not_found");
  await expect(picture(page, "year.webp")).toBeVisible();
});

test("a picture stands in the middle of the viewer at its own size, alone in its message and among others", async ({ server }) => {
  const sanne = await server.setup(), dot = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAABgAAAAQCAIAAACDRijCAAAAGklEQVR42mP4n8ZAFcQwatCoQaMGjRpEGQIAZrkXn02Hgx0AAAAASUVORK5CYII=", "base64");
  const { id } = await sanne.upload("dot.png", "image/png", dot, "width=24&height=16");
  await sanne.api("message.send", { channel: 1, file_ids: [id] });
  for (const name of ["reminder.webp", "whiteboard.webp", "week.webp"] as const) await sanne.api("message.send", { channel: 1, file_ids: await put(sanne, name) });
  await sanne.api("message.send", { channel: 1, file_ids: await put(sanne, "year.webp", "whiteboard.webp") });
  const page = await sanne.open("/c/1"), size = page.viewportSize()!;
  const look = async (name: string, own: readonly [number, number], nth = 0) => {
    await picture(page, name).nth(nth).click();
    await shown(viewer(page, name));
    for (const width of [size.width, 700, 390]) {
      await page.setViewportSize({ ...size, width });
      const img = viewer(page, name).getByRole("img", { name });
      // The header is 60 px high and there are 16 below it, or 8 on a phone. Beside it is the room of the arrows, which on a phone are below it.
      const room = width < 700 ? { width, height: size.height - 68 - (nth ? 52 : 0) } : { width: width - 128, height: size.height - 76 };
      const scale = Math.min(1, room.width / own[0], room.height / own[1]);
      await expect(async () => {
        const at = (await img.boundingBox())!;
        expect(Math.abs(at.width - own[0] * scale), `${name} at ${width}: ${at.width} wide`).toBeLessThan(2);
        expect(Math.abs(at.height - own[1] * scale), `${name} at ${width}: ${at.height} high`).toBeLessThan(2);
        expect(Math.abs(at.x + at.width / 2 - width / 2), `${name} at ${width}: starts at ${at.x}`).toBeLessThan(2);
      }).toPass({ timeout: 2_000 });
    }
    await page.setViewportSize(size);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
  };
  await look("dot.png", [24, 16]);
  for (const name of ["reminder.webp", "whiteboard.webp", "week.webp"] as const) await look(name, PICTURES[name]);
  await look("whiteboard.webp", PICTURES["whiteboard.webp"], 1);
});

test("the bin of the viewer asks on top of the picture, and the next one takes its place", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1"), keys = page.keyboard;
  await sanne.api("message.send", { channel: 1, text: "Before", file_ids: await put(sanne, "week.webp") });
  await sanne.api("message.send", { channel: 1, text: "Two", file_ids: await put(sanne, "reminder.webp", "whiteboard.webp") });
  const bin = page.getByRole("button", { name: "Delete file" }), under = page.locator("[data-slot=image-viewer]");
  const question = (name: string) => page.getByRole("alertdialog", { name: `Delete ${name}?` });
  await picture(page, "reminder.webp").click();
  // Whoever thinks better of it is back at the picture. The arrows are for the question while it is there.
  for (const no of [() => question("reminder.webp").getByRole("button", { name: "Cancel" }).click(), () => keys.press("Escape"), () => page.evaluate(() => history.back())]) {
    await bin.click();
    await expect(question("reminder.webp").getByRole("button", { name: "Cancel" })).toBeFocused();
    await expect(under.locator("img")).toBeVisible();
    await keys.press("ArrowRight");
    await no();
    await expect(question("reminder.webp")).toHaveCount(0);
    await expect(viewer(page, "reminder.webp")).toContainText("1 of 2");
    await expect(bin).toBeFocused();
  }
  await bin.click();
  await question("reminder.webp").getByRole("button", { name: "Delete" }).click();
  await expect(question("reminder.webp")).toHaveCount(0);
  await expect(viewer(page, "whiteboard.webp")).toBeVisible();
  await expect(bin).toBeFocused();
  // Somebody else is faster, and it was the last one: once the question is answered there is nothing to go back to.
  const { items } = await sanne.api("message.list", { channel: 1 });
  await bin.click();
  await expect(question("whiteboard.webp").getByRole("button", { name: "Cancel" })).toBeFocused();
  await sanne.api("file.delete", { file_id: items.at(-1)!.files[0]!.id });
  await expect(under.locator("img")).toHaveCount(0);
  await expect(question("whiteboard.webp").getByRole("button", { name: "Cancel" })).toBeFocused();
  await keys.press("Enter");
  await expect(page.locator("[role=alertdialog], [data-slot=image-viewer]")).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  await expect(message(page, "Two")).toBeVisible();

  // With the keys: the message has the focus when its last picture is gone, and the picture that had it with it.
  await picture(page, "week.webp").focus();
  await keys.press("Enter");
  await expect(viewer(page, "week.webp")).toBeFocused();
  await keys.press("Tab");
  await expect(bin).toBeFocused();
  await keys.press("Enter");
  await expect(question("week.webp").getByRole("button", { name: "Cancel" })).toBeFocused();
  await keys.press("Tab");
  await keys.press("Enter");
  await expect(page.locator("[role=alertdialog], [data-slot=image-viewer]")).toHaveCount(0);
  await expect(message(page, "Before")).toBeFocused();
});

test("a picture has its room before it comes, and nothing moves", async ({ server }) => {
  const sanne = await server.setup();
  for (const [i, name] of (["reminder.webp", "week.webp", "whiteboard.webp"] as const).entries()) await sanne.api("message.send", { channel: 1, text: `Picture ${i}`, file_ids: await put(sanne, name) });
  await sanne.api("message.send", { channel: 1, text: "And that is all" });
  const page = await sanne.open("/settings");
  let free = () => {};
  const held = new Promise<void>((go) => { free = go; });
  await page.route("**/files/**", async (route) => { await held; await route.continue(); });
  await page.goto("/c/1");
  const places = () => page.getByRole("article").evaluateAll((all) => all.map((el) => el.getBoundingClientRect().toJSON() as DOMRect));
  await expect(picture(page, "whiteboard.webp")).toBeVisible();
  const before = await places(), sizes = async () => Promise.all(["reminder.webp", "week.webp", "whiteboard.webp"].map(async (name) => { const b = (await picture(page, name).boundingBox())!; return [Math.round(b.width), Math.round(b.height)]; }));
  expect(await sizes()).toEqual([[400, 300], [400, 80], [240, 320]]);
  free();
  await shown(picture(page, "whiteboard.webp"));
  expect(await places()).toEqual(before);
});

test("a file that is gone from the server says so in its place, and a film and a sound play", async ({ server, page: maker }) => {
  const sanne = await server.setup();
  sanne.expectErrors(/404/);
  // A film that no camera made: a second of a canvas.
  await maker.goto(`${server.url}/login`);
  const film = await maker.evaluate(async () => {
    const canvas = Object.assign(document.createElement("canvas"), { width: 320, height: 180 }), pen = canvas.getContext("2d")!, parts: Blob[] = [];
    const recorder = new MediaRecorder(canvas.captureStream(20), { mimeType: "video/webm" });
    recorder.ondataavailable = ({ data }) => parts.push(data);
    const done = new Promise((end) => { recorder.onstop = end; });
    recorder.start();
    for (let i = 0; i < 20; i++) { pen.fillStyle = `hsl(${i * 18} 50% 50%)`; pen.fillRect(0, 0, 320, 180); await new Promise(requestAnimationFrame); }
    recorder.stop();
    await done;
    return [...new Uint8Array(await new Blob(parts).arrayBuffer())];
  });
  const files = [(await sanne.upload("ride.webm", "video/webm", new Uint8Array(film))).id, (await sanne.upload("bell.wav", "audio/wav", from("paid.wav"))).id];
  await sanne.api("message.send", { channel: 1, text: "Moving", file_ids: files });
  await sanne.api("message.send", { channel: 1, text: "Gone", file_ids: await put(sanne, "reminder.webp") });
  const page = await sanne.open("/settings");
  await page.route("**/reminder.webp", (route) => route.fulfill({ status: 404 }));
  await page.goto("/c/1");
  const ready = (tag: "video" | "audio") => page.locator(tag).evaluate((el: HTMLMediaElement) => el.readyState >= 1 && el.error === null);
  await expect.poll(() => ready("video")).toBe(true);
  await expect.poll(() => ready("audio")).toBe(true);
  const gone = message(page, "Gone");
  await expect(gone.getByText("Can’t show this file")).toBeVisible();
  await expect(gone.getByText("reminder")).toBeVisible();
  await expect(picture(gone, "reminder.webp")).toHaveCount(0);
  await expect(message(page, "Moving").getByText("Can’t show this file")).toHaveCount(0);
});

test("a picture that did not come is asked for once more when the connection is back", async ({ server }) => {
  const sanne = await server.setup();
  sanne.expectErrors(/ERR_/, /WebSocket/);
  await sanne.api("message.send", { channel: 1, text: "Look", file_ids: await put(sanne, "reminder.webp") });
  const page = await sanne.open("/settings");
  await page.route("**/reminder.webp", (route) => route.abort());
  await page.goto("/c/1");
  await expect(page.getByText("Can’t show this file")).toBeVisible();
  await page.unroute("**/reminder.webp");
  await page.context().setOffline(true);
  await page.context().setOffline(false);
  await shown(picture(page, "reminder.webp"));
  await expect(page.getByText("Can’t show this file")).toHaveCount(0);
});

test("a sound that plays goes on while one scrolls away from it @webkit", async ({ server }) => {
  const sanne = await server.setup();
  const files = [];
  for (const name of ["bell.wav", "horn.wav"]) files.push((await sanne.upload(name, "audio/wav", silence(60))).id);
  await sanne.api("message.send", { channel: 1, text: "Listen", file_ids: files });
  for (let i = 1; i <= 25; i++) await sanne.api("message.send", { channel: 1, text: `number ${i}` });
  const page = await sanne.open("/c/1"), sound = page.getByLabel("bell.wav").and(page.locator("audio")), other = page.getByLabel("horn.wav").and(page.locator("audio")), log = page.getByRole("log");
  await expect(message(page, "number 25")).toBeInViewport();
  // Until the list hears the scroll it still follows new messages at the bottom.
  await log.evaluate((el) => new Promise<void>((done) => {
    el.addEventListener("scroll", () => done(), { once: true });
    el.scrollTop = 0;
  }));
  await expect(message(page, "Listen")).toBeInViewport();
  for (const one of [sound, other]) await one.evaluate((el: HTMLAudioElement) => { el.muted = true; return el.play(); });
  await other.evaluate((el: HTMLAudioElement) => el.pause()); // the first one of the message plays all the same
  for (let i = 26; i <= 45; i++) await sanne.api("message.send", { channel: 1, text: `number ${i}` });
  await page.getByRole("button", { name: /new messages|Jump to latest/ }).click();
  await expect(message(page, "number 45")).toBeInViewport();
  await expect(message(page, "number 1")).toHaveCount(0);
  expect(await sound.evaluate((el: HTMLAudioElement) => el.paused)).toBe(false);
  // Once it is quiet the list lets go of it.
  await sound.evaluate((el: HTMLAudioElement) => el.pause());
  await expect(sound).toHaveCount(0);
});

test("on a phone a finger opens a picture, and one that stays on it opens the message", async ({ server }) => {
  const sanne = await server.setup();
  await sanne.api("message.send", { channel: 1, file_ids: await put(sanne, "reminder.webp", "whiteboard.webp") });
  const id = (await sanne.upload("frame plan.pdf", "application/pdf", from("invoices.pdf"))).id;
  await sanne.api("message.send", { channel: 1, text: "And the plan", file_ids: [id] });
  const page = await sanne.open("/c/1", { size: "phone" });
  await expect(more(page, "reminder.webp")).toBeHidden();
  await picture(page, "reminder.webp").tap();
  await expect(viewer(page, "reminder.webp")).toContainText("1 of 2");
  await page.getByRole("button", { name: "Next picture" }).tap();
  await expect(viewer(page, "whiteboard.webp")).toBeVisible();
  await page.getByRole("button", { name: "Close" }).tap();
  await expect(page.getByRole("dialog")).toHaveCount(0);

  const { x, y } = (await picture(page, "reminder.webp").boundingBox())!, touch = await page.context().newCDPSession(page);
  await touch.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: x + 40, y: y + 40 }] });
  await expect(page.getByRole("menuitem", { name: "Reply in thread" })).toBeVisible();
  await touch.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await expect(page.getByRole("menu")).toContainText("reminder.webp, whiteboard.webp");
  await expect(item(page, "Copy text")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);

  // A card has its menu in sight, and a PDF opens beside moot.
  await more(page, "frame plan.pdf").tap();
  await expect(page.getByRole("menuitem")).toHaveText(["Download", "Delete file"]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("link", { name: "frame plan.pdf" })).toHaveAttribute("target", "_blank");
});

test("signing out takes the files out of the browser's cache", async ({ server }) => {
  const sanne = await server.setup(), [id] = await put(sanne, "reminder.webp");
  await sanne.api("message.send", { channel: 1, file_ids: [id!] });
  const page = await sanne.open("/c/1");
  await shown(picture(page, "reminder.webp"));
  const address = await picture(page, "reminder.webp").locator("img").evaluate((img: HTMLImageElement) => img.src);
  /** Without asking the server. A file that is not there is a failure on the console. */
  const isKept = () => page.evaluate((url) => fetch(url, { cache: "only-if-cached", mode: "same-origin" }).then(({ ok }) => ok, () => false), address);
  expect(await isKept()).toBe(true);
  sanne.expectErrors(/ERR_CACHE_MISS/, SIGNED_OUT_ON_RESET);
  await page.keyboard.press("ControlOrMeta+k");
  await page.getByRole("combobox").fill("Sign out");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "Sign in to moot" })).toBeVisible();
  await expect.poll(isKept).toBe(false); // it goes on while the next page is there
});
