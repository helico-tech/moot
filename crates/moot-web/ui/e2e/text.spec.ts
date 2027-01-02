import { box, message, send, texts } from "./chat";
import { expect, test } from "./fixtures";
import { HOSTILE } from "./hostile";

// What Markdown makes of a message, and what it never does (ui.md, section 6, "Text"; testing.md, 9.2).

const MARKS: [typed: string, element: string, shows: string][] = [
  ["**bold**", "strong", "bold"], ["*italic*", "em", "italic"], ["~~gone~~", "del", "gone"], ["`code`", "code", "code"],
  ["```\nif a:\n  b\n```", "pre", "if a:\n  b\n"], ["> said", "blockquote p", "said"], ["- one\n- two", "ul li", "one"], ["1. one\n2. two", "ol li", "one"],
  ["# Title", "strong", "Title"], ["|a|b|\n|-|-|\n|1|2|", "table td", "1"],
  ["[rack](https://example.com/r)", "a[href='https://example.com/r'][title='https://example.com/r'][target=_blank][rel='noopener noreferrer']", "rack"],
  ["https://example.com/x", "a[href='https://example.com/x']:not([title])", "https://example.com/x"],
  [":tada: :+1:", "[data-slot=message-emoji]", "🎉 👍"],
];

test("E1-11 Markdown and hostile text @webkit", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/"), field = box(page), last = texts(page).last(), left: string[] = [];
  page.on("request", (request) => { if (!request.url().startsWith(server.url)) left.push(request.url()); });
  await page.evaluate(() => addEventListener("securitypolicyviolation", ({ violatedDirective }) => { (window as { broke?: string }).broke = violatedDirective; }));

  for (const [typed, element, shows] of MARKS) {
    await field.fill(typed);
    await field.press("Enter");
    await expect(last.locator(element).first(), typed).toHaveText(shows, { useInnerText: false });
  }
  await send(page, "one"); // so that what follows is not the last mark

  for (const text of HOSTILE) {
    await field.fill(text);
    await field.press("Enter");
    // A character that nobody sees is no message. A picture is a link to it.
    if (text === "\0") { await expect(field).toHaveValue(text); await field.fill(""); continue; }
    await expect.poll(() => last.evaluate((el) => el.textContent), text).toBe(text.startsWith("![") ? "x" : text);
    expect(await last.evaluate((el) => [...el.querySelectorAll("*")].filter((e) => !e.matches("p, a")).length)).toBe(0);
  }
  // The names that a server takes show as typed too.
  for (const text of HOSTILE.filter((text) => text !== "\0")) {
    await sanne.api("channel.update", { channel: 1, topic: text });
    await sanne.api("workspace.update", { name: text.slice(0, 80) });
    const shown = text.replace("\u202e", "");
    await expect(page.getByRole("banner").or(page.locator("header")).getByText(shown, { exact: true })).toBeVisible();
    await expect(page.getByRole("navigation").getByRole("button").first()).toHaveText(shown.slice(0, 80));
  }
  await page.reload();
  await expect(last).toHaveText(HOSTILE.at(-1)!);
  expect(await page.evaluate(() => [(window as { pwned?: unknown }).pwned, (window as { broke?: string }).broke])).toEqual([undefined, undefined]);
  expect(left).toEqual([]);
});

test("a link opens beside moot, and one to moot in place", async ({ server }) => {
  const sanne = await server.setup(), page = await sanne.open("/c/1");
  await sanne.api("message.send", { channel: 1, text: `first ${server.at("/c/1?m=1")}` });
  await page.context().route("https://example.com/**", (route) => route.fulfill({ body: "elsewhere" }));
  await sanne.api("message.send", { channel: 1, text: "then https://example.com/a" });
  await page.evaluate(() => { (window as { same?: boolean }).same = true; });
  await texts(page).first().getByRole("link").click();
  await expect(page).toHaveURL(server.at("/c/1?m=1"));
  await expect(page.getByRole("article").first()).toHaveCSS("background-color", /rgba|color/);
  expect(await page.evaluate(() => (window as { same?: boolean }).same)).toBe(true);
  const [other] = await Promise.all([page.context().waitForEvent("page"), texts(page).last().getByRole("link").click()]);
  await expect(other).toHaveURL("https://example.com/a");
  expect(await other.evaluate(() => [window.opener, document.referrer])).toEqual([null, ""]);
});

test("what is wide scrolls in itself, and text keeps its measure", async ({ server }) => {
  const sanne = await server.setup(), wide = "word ".repeat(60).trim();
  for (const text of [wide, `\`\`\`\n${wide}\n\`\`\``, `|${"cell|".repeat(20)}\n|${"-|".repeat(20)}\n|${"verylongword|".repeat(20)}`]) await sanne.api("message.send", { channel: 1, text });
  for (const size of ["desktop", "phone"] as const) {
    const page = await sanne.open("/c/1", { size }), [text, code, table] = [texts(page).nth(0).locator("p"), texts(page).nth(1).locator("pre"), texts(page).nth(2).locator("table")];
    await expect(table).toBeVisible();
    for (const [el, most] of [[text, 680], [code, 800], [table, 800]] as const) {
      const [width, whole] = await el.evaluate((el) => [el.getBoundingClientRect().width, el.scrollWidth]);
      expect(width).toBeLessThanOrEqual(size === "desktop" ? most : 390 - 2 * 12 - 36 - 12);
      if (most === 800) await expect(el).toHaveAttribute("tabindex", "0"); // the keys can scroll it
      if (most === 800) expect(whole).toBeGreaterThan(width);
    }
    if (size === "desktop") expect(await code.evaluate((el) => el.getBoundingClientRect().width)).toBe(800);
    expect(await page.getByRole("log").evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  }
});

test("the messages are one stop for Tab, and what is in one comes after it @webkit", async ({ server, browserName }) => {
  const sanne = await server.setup(), tab = browserName === "webkit" ? "Alt+Tab" : "Tab"; // Safari's way to the links
  for (const text of ["old https://example.com/old", "```\nold code\n```", ...Array.from({ length: 12 }, (_, i) => `line ${i}\n\nmore\n\nand more`), `new https://example.com/new ${server.at("/c/1?m=1")} #general`, "last"]) {
    const { id } = await sanne.api("message.send", { channel: 1, text });
    if (/^(old|new) /.test(text)) await sanne.api("message.react", { message_id: id, emoji: "🎉" });
    if (/^(old|new) /.test(text)) await sanne.api("message.send", { channel: 1, text: "a reply", thread_id: id });
  }
  const page = await sanne.open("/c/1"), log = page.getByRole("log"), link = (name: string) => log.getByRole("link", { name });
  const below = () => log.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
  await expect(message(page, "last")).toBeInViewport();
  await expect(link("example.com/old")).toBeAttached(); // in the page, and out of sight, as are the buttons above it

  await page.getByRole("main").getByRole("button", { name: "More", exact: true }).focus();
  await page.keyboard.press(tab);
  await expect(message(page, "last")).toBeFocused();
  expect(await below()).toBeLessThan(2);
  for (const name of [/^React to /, /^Reply in thread to /, /^More about /]) {
    await page.keyboard.press(tab);
    await expect(message(page, "last").getByRole("button", { name })).toBeFocused();
  }
  await page.keyboard.press(tab);
  await expect(box(page)).toBeFocused();
  await page.keyboard.press(`Shift+${tab}`);
  await expect(message(page, "last")).toBeFocused();
  expect(await below()).toBeLessThan(2);

  // The links, the reactions and the thread of a message come after it, and then the page goes on.
  await page.keyboard.press("ArrowUp");
  for (let buttons = 0; buttons < 3; buttons++) await page.keyboard.press(tab);
  await page.keyboard.press(tab);
  await expect(link("example.com/new")).toBeFocused();
  await page.keyboard.press(tab);
  await expect(link("/c/1?m=1")).toBeFocused();
  await page.keyboard.press(`Shift+${tab}`);
  await expect(link("example.com/new")).toBeFocused();
  await page.keyboard.press(tab);
  await page.keyboard.press(tab);
  await expect(link("#general")).toBeFocused();
  for (const name of ["🎉 1, you reacted", "Add a reaction to your message", /^1 reply/]) {
    await page.keyboard.press(tab);
    await expect(log.getByRole("article").filter({ hasText: "#general" }).getByRole("button", { name })).toBeFocused();
  }
  await page.keyboard.press(tab);
  await expect(box(page)).toBeFocused();

  // In sight, the buttons above the first message are reached from it.
  await message(page, "old https://example.com/old").focus();
  await page.keyboard.press("ArrowUp");
  await expect(log.getByRole("button", { name: "Edit channel" })).toBeInViewport();
  await page.keyboard.press(`Shift+${tab}`);
  await expect(log.getByRole("button", { name: "Edit channel" })).toBeFocused();
});
