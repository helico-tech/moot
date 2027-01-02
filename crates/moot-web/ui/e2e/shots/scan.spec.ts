import { readFileSync } from "node:fs";
import { expect, test as base } from "@playwright/test";
import { Watch } from "../watch";
import { CHECKS, focusScan, inWords, notchScan, uxScan, watchLayout, type Check, type Finding } from "./scan";

/*
 * For each check of the scan: pages that must be found, and pages that must not. A good page has nothing at all, from any
 * check. When a check turns out to be wrong about a good screen, that screen joins the good pages (testing.md, section 7).
 */

type Sample = { bad: string[]; good: string[]; size?: "phone" };

const button = (label: string, style = "", more = "") => `<button ${more} style="${style}">${label}</button>`;
const icon = (paths: string) => `<svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">${paths}</svg>`;
const dialog = (inside: string, style = "") => `<div role="dialog" aria-label="Channel" style="position:fixed;left:200px;top:100px;width:480px;background:var(--surface);${style}">${inside}</div>`;
const GUARD = '<span aria-hidden="true" tabindex="0" data-base-ui-focus-guard style="position:fixed;top:0;left:0;clip-path:inset(50%);width:1px;height:1px"></span>';
/** An open list as Base UI makes it: a stop before and after it hands the focus on to the list. */
const LIST = `${GUARD}<div role="listbox" aria-label="Role" tabindex="0" style="background:var(--surface)"><div role="option" aria-selected="true" style="padding:6px 12px">Member</div></div>${GUARD}
  <script>for (const stop of document.querySelectorAll("[data-base-ui-focus-guard]")) stop.addEventListener("focus", () => document.querySelector("[role=listbox]").focus());</script>`;
const LONG = "customer-support-and-refund-requests-europe-2026";
/** A page that does not scroll: what is below the window cannot be reached. */
const STILL = "<style>body{height:100vh;overflow:hidden}</style>";
/** What a dialog lies over cannot be reached before that is closed, also what is below the window. */
const BEHIND = `${STILL}<div aria-hidden="true"><h1>Channels</h1><div style="height:1200px"></div><h2>Archived</h2><p>hackathon-2025</p></div>`;
const DOTS = "width:120px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;";
const PIXEL = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
/** A conversation with every part whose left edge counts. `text` moves the text, `line` the day line. */
const conversation = ({ text = 0, line = 0 } = {}) => `
  <header data-slot="page-header" style="box-sizing:border-box;height:52px;padding:0 20px"><h1>general</h1></header>
  <div role="separator" style="margin:0 20px 0 ${20 + line}px;border-top:1px solid var(--border)"></div>
  <article data-slot="message" style="padding:0 20px"><div style="margin-left:48px">
    <b data-slot="message-author" style="display:block">Daan Visser</b>
    <p data-slot="message-text" style="margin-left:${text}px">Version 2.4 is live.</p></div></article>
  <div data-slot="composer" style="margin:0 20px;border:1px solid var(--border-strong);border-radius:8px">Message</div>`;

const SAMPLES: Record<Exclude<Check, "console">, Sample> = {
  covered: {
    bad: [
      `${button("Send", "position:absolute;left:40px;top:80px")}<div style="position:absolute;left:30px;top:70px;width:30px;height:30px;background:var(--hover)"></div>`,
      `${button("Send", "position:absolute;left:40px;top:80px")}<div style="position:absolute;left:0;top:60px;width:300px;height:80px;background:var(--hover)"></div>`,
    ],
    good: [
      // A round button: its corners are empty, and what is behind them shows.
      `<div style="background:var(--hover);padding:20px">${button("+", "width:40px;height:40px;padding:0;border-radius:9999px", 'aria-label="Add"')}</div>`,
      // The same over the messages, with an edge between two pixels, as a button has that stands in the middle of something wider.
      `<div style="height:120px;background:var(--hover)"></div>${button("3 new messages", "position:absolute;left:40px;top:40px;box-sizing:border-box;width:157.3px;height:32px;border-radius:9999px")}`,
      // Under a menu on purpose, with the scrim that Base UI lays behind it.
      `${button("Send", "position:absolute;left:40px;top:80px")}<div role="presentation" style="position:fixed;inset:0"></div>
       <div role="menu" aria-label="More" style="position:absolute;left:50px;top:90px;background:var(--surface)"><div role="menuitem" tabindex="0" style="padding:6px 12px">Copy text</div></div>`,
    ],
  },
  overlap: {
    bad: [`${button("Send")}${button("Cancel", "margin-left:-6px")}`],
    good: [
      `${button("Send")}${button("Cancel", "margin-left:-2px")}`,
      `<label style="display:inline-block;padding:4px"><input type="checkbox" style="width:16px;height:16px"> Show archived</label>`,
    ],
  },
  offscreen: {
    bad: [
      button("Send", "position:fixed;left:-9px;top:80px"),
      button("Send", "position:fixed;left:40px;bottom:-9px"),
      `<h2 style="position:fixed;left:-300px;top:80px">Threads</h2>`,
      BEHIND, // hidden from a screen reader alone: everybody else still looks for it
      `${STILL}<div style="height:1200px"></div>${button("Send")}`,
      `<div style="height:1200px"></div>${button("Send", "position:fixed;left:40px;bottom:-9px")}`,
    ],
    good: [
      `<div style="height:1200px"></div>${button("Send")}`,
      `<p>Rows</p><div tabindex="0" style="height:60px;width:300px;padding:8px;overflow:auto"><div style="height:2000px"></div>${button("Send")}</div>`,
      `${BEHIND}${dialog("New channel")}`,
    ],
  },
  sideways: {
    bad: [`<p style="width:2000px">A wide line</p>`, `<main style="overflow-y:auto"><p style="width:2000px">A wide line</p></main>`],
    good: [`<main style="overflow-y:auto"><p>A line</p></main>`, `<div tabindex="0" style="overflow-x:auto"><p style="width:2000px">A wide line in its own box</p></div>`],
  },
  icon: {
    bad: [
      `<p>${icon("")} Files</p>`,
      `<p>${icon('<path d="M8 8h.01"/>')} Files</p>`,
      `<p>${icon('<path stroke="none" d="M3 3h9v9z"/>')} Files</p>`,
    ],
    good: [`<p>${icon('<path d="M3.5 8h.01M8 8h.01M12.5 8h.01" stroke-width="2"/>')} More ${icon('<path d="M3 8h10"/>')} Less</p>`],
  },
  cut: {
    bad: [
      button("Notify me", "width:60px;overflow:hidden;white-space:nowrap"),
      button("Notify me about everything", "width:80px;white-space:nowrap"),
      `<p style="width:120px;overflow:hidden;white-space:nowrap">${LONG}</p>`,
      `<p style="${DOTS}">${LONG}</p>`,
      `<p style="height:22px;overflow:hidden;width:120px">A line, and one more below it</p>`,
      `<input aria-label="Find" placeholder="${LONG}" style="width:120px">`,
      `${STILL}<div style="height:1200px"></div><p>Below the window</p>`,
      `<p style="position:fixed;left:1400px;top:80px;white-space:nowrap">Past the right edge</p>`,
      BEHIND,
      `${dialog("New channel")}<p style="position:fixed;left:1400px;top:400px;white-space:nowrap">Past the right edge</p>`,
      `<nav aria-hidden="true"><a href="/c/1" tabindex="-1" style="display:block"><span aria-hidden="true" style="display:block;${DOTS}">${LONG}</span></a></nav>${dialog("New channel")}`,
    ],
    good: [
      `<p title="${LONG}" style="${DOTS}">${LONG}</p>`,
      `<a href="/c/1" style="display:block;padding:6px 0;${DOTS}">${LONG}</a>`,
      `${BEHIND}${dialog("New channel")}`,
      // A row of the sidebar while a dialog is open.
      `<nav aria-hidden="true"><a href="/c/1" tabindex="-1" style="display:block"><span style="position:absolute;width:1px;height:1px;overflow:hidden;white-space:nowrap">${LONG}</span><span aria-hidden="true" style="display:block;${DOTS}">${LONG}</span></a></nav>${dialog("New channel")}`,
      `<pre tabindex="0" style="width:120px;overflow-x:auto;font:400 13px/20px ui-monospace,monospace">${LONG}</pre>`,
      `<p>Seen<span style="position:absolute;width:1px;height:1px;overflow:hidden;white-space:nowrap">by everyone in the channel</span></p>`,
      `<input aria-label="Message ${LONG}" placeholder="Message ${LONG}" style="width:120px;text-overflow:ellipsis">`,
      `<div style="height:1200px"></div><p>Further down a page that scrolls</p>`,
      `${STILL}<div tabindex="0" style="height:300px;overflow:auto"><p style="height:1200px">A list</p><p>Further down</p></div>`,
    ],
  },
  unnamed: {
    bad: [
      button(icon('<path d="M3 8h10"/>')),
      `<img src="${PIXEL}" width="40" height="40">`,
      `<input style="width:120px">`,
      `<p>Files</p><div aria-hidden="true">${button("Send")}</div>`,
    ],
    good: [
      `${button(icon('<path d="M3 8h10"/>'), "", 'aria-label="Less"')} <img src="${PIXEL}" width="40" height="40" alt="">`,
      `<p>Role</p>${LIST}`,
    ],
  },
  twins: {
    bad: [
      `${button("More")} ${button("More")}`,
      `<ul><li>${button("More")} ${button("More")}</li></ul>`,
      `${button("More")}<ul><li>${button("More")}</li></ul>`,
    ],
    good: [`<ul><li>Sanne ${button("More")}</li><li>Daan ${button("More")}</li></ul>`],
  },
  clipped: {
    bad: [`<div style="position:relative;height:40px;overflow:hidden"><div role="menu" aria-label="More" style="position:absolute;top:0"><div role="menuitem" tabindex="0" style="padding:6px">Copy</div><div role="menuitem" tabindex="0" style="padding:6px">Edit</div></div></div>`],
    good: [
      // An absolute box is not cut off by a parent without a position.
      `<div style="height:40px;overflow:hidden"><div role="menu" aria-label="More" style="position:absolute;top:80px"><div role="menuitem" tabindex="0" style="padding:6px">Copy</div><div role="menuitem" tabindex="0" style="padding:6px">Edit</div></div></div>`,
    ],
  },
  stacked: {
    bad: [`${dialog("New channel")}${dialog("Delete it?", "top:300px").replace("Channel", "Delete")}`],
    good: [`${dialog("New channel")}<div role="dialog" data-slot="popover" aria-label="Emoji" style="position:fixed;left:200px;top:300px;width:320px;background:var(--surface)">Smileys</div>`, `<div role="dialog" data-slot="image-viewer" aria-label="A picture" style="position:fixed;inset:0;background:var(--surface)">wheel.webp</div>${dialog("Delete it?")}`],
  },
  target: {
    size: "phone",
    bad: [
      button("Send", "min-height:32px;height:32px"),
      button("+", "min-width:20px;width:20px;padding:0", 'aria-label="Add"'),
      button("+", "min-height:43px;height:43px;width:43px;padding:0", 'aria-label="Add"'),
    ],
    good: [
      button("Send"),
      // Drawn small, with a larger place to press around it, or a label that counts.
      `<style>.tap{position:relative}.tap::before{content:"";position:absolute;inset:-8px}</style>${button("Send", "min-height:32px;height:32px;margin:12px", 'class="tap"')}`,
      `<label style="display:flex;align-items:center;min-height:44px"><input type="checkbox" style="width:16px;height:16px"> Show archived</label>`,
      `<p data-slot="message-text">Have a look at <a href="https://example.com" style="color:var(--link)">the new rack</a> today.</p>`,
    ],
  },
  contrast: {
    bad: [
      `<p style="color:var(--border-strong)">Too faint</p>`,
      // These are the ones that axe leaves open.
      `<span style="background:var(--hover);color:var(--border-strong);border-radius:9999px;padding:0 8px">3</span>`,
      `<p style="opacity:.4">3</p>`,
      `<p style="background:linear-gradient(var(--bg), var(--text))">Half of it is faint</p>`,
      `<style>input::placeholder{color:var(--border-strong)}</style><input aria-label="Find" placeholder="Find" style="width:120px">`,
    ],
    good: [
      `<p style="color:var(--text-faint)">Quiet</p>`,
      `<p style="background:var(--hover);color:var(--text-faint)">3</p>`,
      `<button disabled style="opacity:.5">Not now</button>`,
      `<input disabled aria-label="Find" placeholder="Find" style="width:120px;opacity:.5">`,
    ],
  },
  small: { bad: [`<p style="font-size:10px">Tiny</p>`], good: [`<p style="font:500 11px/16px 'Inter Variable'">Bot</p>`] },
  zoom: {
    size: "phone",
    bad: [`<input aria-label="Name" value="Sanne" style="font:400 14px/20px 'Inter Variable';height:44px">`],
    good: [`<input aria-label="Name" value="Sanne" style="height:44px">`],
  },
  broken: {
    bad: [
      `<img src="/gone.png" alt="The new rack">`,
      `<p>Hello undefined</p>`,
      `<p>Last used Invalid Date</p>`,
      button("Send", "", 'title="Send to null"'),
      `<input aria-label="Name" value="undefined">`,
      `<label>Topic <textarea>null</textarea></label>`,
      `<select aria-label="Channel" style="height:32px;font:inherit;color:inherit;background:none"><option value="1">undefined</option></select>`,
    ],
    good: [
      `<p>Daan</p><img src="${PIXEL}" width="40" height="40" alt="The new rack">`,
      `<p>Nullable, undefined-behaviour</p><p data-slot="message-text">It says null and NaN, why?</p>`,
      `<div data-slot="composer" style="border:1px solid var(--control);border-radius:8px"><textarea aria-label="Message" style="border:0;outline:none">Is it null?</textarea></div>`,
    ],
  },
  blank: {
    bad: ["", `<section aria-label="Files" style="height:80px"></section><p>Below</p>`, dialog("", "height:80px")],
    good: [`<section aria-label="Files" aria-busy="true" style="height:80px"></section><p>Below</p>`],
  },
  jump: {
    bad: [`<div id="late"></div><p style="height:300px">It moves</p>`],
    good: [`<div id="late" style="height:200px"></div><p style="height:300px">It stays</p>`],
  },
  focus: {
    bad: [
      `<style>button:focus-visible{outline:none}</style>${button("Send")}`,
      `<style>button:focus-visible{outline-width:1px}</style>${button("Send")}`,
      `<style>button:focus-visible{outline-color:var(--border)}</style>${button("Send")}`,
      `<style>button:focus-visible{outline-color:light-dark(var(--accent),#26272c)}</style>${button("Send")}`,
      `<style>button:focus-visible{outline-color:light-dark(#eeeeee,var(--accent))}</style>${button("Send")}`,
      `<p>Send</p>${button("Send", "position:absolute;opacity:0")}`,
      `<div style="display:inline-block;overflow:hidden">${button("Send", "display:block")}</div>`,
      `<div style="overflow:hidden;padding:0 8px 8px">${button("Send")}</div>`,
      button("Send", "position:fixed;left:0;top:80px"),
      `${button("Behind")}${dialog(button("Create", "margin:8px"))}`,
      `<div data-slot="composer" style="border:1px solid var(--border);border-radius:8px"><textarea aria-label="Message" style="border:0;outline:none"></textarea></div>`,
    ],
    good: [
      `${button("Send")} ${button("Cancel")}`,
      `<style>input:focus-visible{outline:none}label:focus-within{outline:2px solid var(--accent)}</style><label style="display:inline-block">Name <input value="Sanne"></label>`,
      dialog(button("Create", "margin:8px")),
      `<div style="overflow:hidden;padding:4px">${button("Send")}</div>`,
      `<style>button:focus-visible{outline-offset:-2px}</style>${button("Send", "position:fixed;left:0;top:80px")}`,
      `<div data-slot="composer" style="border:1px solid var(--control);border-radius:8px"><textarea aria-label="Message" style="border:0;outline:none"></textarea></div>`,
    ],
  },
  edge: { bad: [conversation({ line: 3 }), conversation({ text: 2 })], good: [conversation(), conversation({ text: 0.5 })] },
  size: {
    bad: [
      `<header data-slot="page-header" style="height:48px">general</header>`,
      `<a data-slot="nav-item" href="/c/1" style="display:block;height:32px">general</a>`,
      button("Send", "height:36px", 'data-slot="button"'),
      dialog("New channel", "width:500px"),
    ],
    good: [
      `<header data-slot="page-header" style="height:52px">general</header><a data-slot="nav-item" href="/c/1" style="display:block;height:28px">general</a>${button("Send", "height:40px", 'data-slot="button"')}`,
      dialog("New channel", "width:400px"),
    ],
  },
  type: {
    bad: [
      `<p style="font-size:16px">One pixel more</p>`,
      `<p style="line-height:24px">Lines too far apart</p>`,
      `<p style="font-weight:700">Too bold</p>`,
      `<p style="font-family:system-ui">The system’s font</p>`,
      `<p style="font:400 13px/20px 'Inter Variable'">The size of code</p>`,
      `<p><code style="font-family:ui-monospace,monospace">Code in the size of text</code></p>`,
      `<style>@font-face{font-family:"Inter Variable";src:url(/gone.woff2)}</style><p>Inter did not come</p>`,
    ],
    good: [
      `<p>Read <b>and unread</b>, <code style="font:400 13px/20px ui-monospace,monospace">moot serve</code></p>`,
      `<span data-slot="avatar" style="font:500 13px/36px 'Inter Variable'">SV</span><p data-slot="message-emoji" style="font-size:28px;line-height:36px">🎉</p>`,
    ],
  },
  token: {
    bad: [
      `<p style="color:#444">A grey of its own</p>`,
      `<p style="background:color-mix(in srgb, var(--accent) 50%, transparent)">Half of a token</p>`,
      `<p style="border:1px solid #ddd">A line</p>`,
      `<p style="background:var(--hover);padding:20px;border-radius:10px">A corner</p>`,
      `<p style="background:#6E56B5;color:#fff">Not a face</p>`,
      `<p>${icon('<path d="M3 8h10" stroke="#f00"/>')} Red</p>`,
      `<style>input::placeholder{color:#777}</style><input aria-label="Find" placeholder="Find" style="width:120px">`,
    ],
    good: [
      `<p style="background:var(--selected);border:1px solid var(--border);border-radius:6px;box-shadow:0 2px 8px var(--shadow-color)">Tokens</p>`,
      `<span data-slot="avatar" style="display:inline-block;width:36px;font-weight:500;background:#6E56B5;color:#fff;border-radius:22%">SV</span>`,
      `<span style="background:var(--accent-fill);color:var(--accent-text);border-radius:9999px;padding:0 8px;font-weight:500">3</span>`,
    ],
  },
  notch: {
    size: "phone",
    bad: [
      `${button("Back", "position:fixed;left:8px;top:4px")}`,
      `${button("Send", "position:fixed;left:8px;bottom:8px")}`,
      `<div tabindex="0" style="position:fixed;inset:60px 0 0;padding:4px;overflow-y:auto"><p>Rows</p><div style="height:2000px"></div>${button("Last")}</div>`,
    ],
    good: [
      `${button("Back", "position:fixed;left:8px;top:calc(4px + env(safe-area-inset-top))")}${button("Send", "position:fixed;left:8px;bottom:calc(4px + env(safe-area-inset-bottom))")}`,
      `<div tabindex="0" style="outline-offset:-2px;position:fixed;inset:60px 0 0;padding:4px 4px calc(4px + env(safe-area-inset-bottom));overflow-y:auto"><p>Rows</p><div style="height:2000px"></div>${button("Last")}</div>`,
      `<div style="position:fixed;inset:0;padding:calc(4px + env(safe-area-inset-top)) 4px 40px;overflow-y:auto">${button("First", "display:block;margin:4px")}<div style="height:2000px"></div></div>`,
    ],
  },
};

const BASE = `<style>
  @font-face { font-family: "Inter Variable"; src: url(/inter.woff2); font-weight: 100 900; }
  ${readFileSync(new URL("../../src/styles/tokens.css", import.meta.url), "utf8").split("@font-face")[0]}
  body { margin: 0; background: var(--bg); color: var(--text); font: 14px/20px "Inter Variable"; }
  h1, h2, p { margin: 0; font: inherit; } b { font-weight: 600; } a { color: inherit; }
  button, input, textarea { box-sizing: border-box; height: 32px; font: inherit; color: inherit; background: none; border: 1px solid var(--border-strong); border-radius: 6px; }
  button { padding: 0 12px; font-weight: 500; } textarea { display: block; height: 60px; }
  ::placeholder { color: var(--text-faint); }
  :focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  @media (width < 700px) { body { font: 16px/22px "Inter Variable"; } button, input { min-height: 44px; } }
</style>`;
const INTER = "node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2";

const test = base.extend<{ notch: boolean; scan: (html: string) => Promise<Finding[]> }>({
  notch: [false, { option: true }],
  scan: async ({ page, context, notch }, use) => {
    await watchLayout(context);
    await use(async (html) => {
      await page.route("http://sample.test/**", (route) => {
        const { pathname } = new URL(route.request().url());
        if (pathname === "/") return route.fulfill({ contentType: "text/html", body: `<!doctype html><html lang="en"><meta charset="utf-8"><title>Sample</title><meta name="viewport" content="width=device-width, viewport-fit=cover">${BASE}<main style="min-height:200px;padding:8px">${html}</main>` });
        return pathname === "/inter.woff2" ? route.fulfill({ path: INTER }) : route.fulfill({ status: 404 });
      });
      await page.goto("http://sample.test/");
      await page.evaluate(async () => {
        await document.fonts.ready;
        const frame = () => new Promise(requestAnimationFrame);
        await frame(); await frame();
        const late = document.getElementById("late");
        if (late) late.innerHTML = '<div style="height:200px"></div>';
        await frame(); await frame();
      });
      const found = [...(await uxScan(page)), ...(notch ? await notchScan(page) : [])];
      const { light, dark } = await focusScan(page);
      return [...found, ...light, ...dark];
    });
  },
});

for (const [check, { bad, good, size }] of Object.entries(SAMPLES)) test.describe(check, () => {
  test.use({ notch: check === "notch" });
  test.use(size === "phone" ? { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true } : { viewport: { width: 1440, height: 900 } });
  bad.forEach((html, i) => test(`${check}: bad page ${i + 1} is found`, async ({ scan }) => {
    expect((await scan(html)).map((f) => f.check)).toContain(check);
  }));
  good.forEach((html, i) => test(`${check}: good page ${i + 1} is not`, async ({ scan }) => {
    expect((await scan(html)).map(inWords)).toEqual([]);
  }));
});

test("type: a size of the desktop is found on a phone", async ({ page, scan }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  expect((await scan(`<p style="font:400 14px/20px 'Inter Variable'">Not enlarged</p>`)).map((f) => f.check)).toContain("type");
});

test("console: a page with an error is found, and one that only talks is not", async ({ page, context }) => {
  const watch = new Watch();
  watch.listen(context);
  await page.setContent("<p>Hello</p>");
  await page.evaluate(() => console.log("just saying"));
  expect(watch.take()).toEqual([]);
  await page.evaluate(() => console.error("a fault"));
  await expect.poll(() => watch.take()).toHaveLength(1);
});

test("every check has its samples", () => {
  expect([...Object.keys(SAMPLES), "console"].sort()).toEqual([...CHECKS].sort());
});
