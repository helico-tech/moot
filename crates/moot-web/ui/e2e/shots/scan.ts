import { readFileSync } from "node:fs";
import AxeBuilder from "@axe-core/playwright";
import type { BrowserContext, Page } from "@playwright/test";

/*
 * The UX scan: what a machine can see is wrong with a screen. The checks, their thresholds and the names (`data-slot`)
 * they look for are in docs/design/testing.md, section 7. It never judges looks, and there is no list of accepted findings.
 */

export const CHECKS = [
  "covered", "overlap", "offscreen", "sideways", "icon", "cut", "unnamed", "twins", "clipped", "stacked", "target", "contrast",
  "small", "zoom", "broken", "blank", "jump", "focus", "edge", "size", "type", "token", "notch", "console",
] as const;
export type Check = (typeof CHECKS)[number];
export type Finding = { check: Check; what: string; detail: string };

/** `cut: "Notify me" — its label is cut off` */
export const inWords = ({ check, what, detail }: Finding) => `${check}: "${what}" — ${detail}`;

/** What may differ from the app's own pages. */
type Options = {
  /** False for the one page that has the system's font (ui.md, 5.14). */
  inter?: boolean;
};

// From tokens.css and not from the page: a page without the app's style sheet has to have the same colours.
const css = readFileSync(new URL("../../src/styles/tokens.css", import.meta.url), "utf8");
const TOKENS = [...css.slice(0, css.indexOf("\n}")).matchAll(/(--[\w-]+): (light-dark\(.*\));/g)].map((m) => [m[1]!, m[2]!] as const);

/** ui.md, section 2, Type: size, line height, weights. A name in bold (unread, an author) is 600, a mention is 500. */
const TYPE = {
  desktop: [[11, 16, 500, 600], [12, 16, 400, 500], [14, 20, 400, 500, 600], [15, 22, 400, 500, 600], [17, 24, 600], [22, 28, 600]],
  phone: [[12, 16, 500, 600], [13, 18, 400, 500], [16, 22, 400, 500, 600], [16, 24, 400, 500, 600], [17, 24, 600], [22, 28, 600]],
};
/** The same for code: these sizes and no others, and no other text has them. */
const CODE = { desktop: [[13, 20, 400]], phone: [[14, 20, 400]] };

/** ui.md, section 2: a face without a picture. Only an avatar has these. */
const AVATARS = ["#6E56B5", "#2F7A5B", "#4A5FA5", "#A8563A", "#8A6420", "#2A7480", "#5A6B7F", "#9A4673"];
/** ui.md, section 9: the mark, drawn in a page. The same in both themes. */
const MARK = ["#2F6BE0", "#FFFFFF", "#C93636"];
const RADII = [0, 4, 6, 8, 12];

/** ui.md, sections 2 and 3. A dialog on a phone is a sheet, as wide as the screen. The image viewer is a dialog to who hears it, and has all of the window. */
const SIZES = [
  { of: "[data-slot=page-header]", side: "height", desktop: [52], phone: [52] },
  { of: "[data-slot=nav-item]", side: "height", desktop: [28], phone: [44] },
  { of: "[data-slot=button], [data-slot=icon-button], [data-slot=input], [data-slot=select]", side: "height", desktop: [28, 32, 40], phone: [44] },
  { of: "[role=dialog]:not([data-slot=popover], [data-slot=image-viewer]), [role=alertdialog]", side: "width", desktop: [400, 480, 560], phone: null },
] as const;

/** What a phone keeps of its screen for the notch and the home bar, upright, in px: an iPhone 16. */
const NOTCH = { top: 59, bottom: 34 };

const RULES = { NOTCH, TOKENS, TYPE, CODE, AVATARS, MARK, RADII, SIZES };
type Rules = typeof RULES & {
  part: "page" | "focus" | "notch";
  /** The theme to look in. Without one: as the page stands. */
  theme?: "light" | "dark";
  inter: boolean;
  /** Selectors of the texts whose contrast axe could not tell. */
  unsure: string[];
};

/** One entry of the browser's layout-shift list; TypeScript does not know it. */
type Shift = PerformanceEntry & { value: number; hadRecentInput: boolean; sources: { node: Node | null }[] };
type WithShifts = { mootShifts?: () => Shift[] };

/** Before the page opens: remembers what moves while it settles, for `jump`. */
export const watchLayout = (context: BrowserContext) => context.addInitScript(() => {
  const all: Shift[] = [];
  const keep = (entries: PerformanceEntry[]) => all.push(...(entries as Shift[]));
  const observer = new PerformanceObserver((list) => keep(list.getEntries()));
  observer.observe({ type: "layout-shift", buffered: true });
  (window as WithShifts).mootShifts = () => { keep(observer.takeRecords()); return all.splice(0); };
});

/** Leaves out of `jump` what has moved until now: for a state that a person makes the page grow into, when the browser cannot tell that it was a person. */
export const forgetShifts = (page: Page) => page.evaluate(async () => {
  for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame); // the last change is on the screen, and in the list
  (window as WithShifts).mootShifts?.();
});

/** Everything that is wrong with the page as it stands. It changes nothing; `focusScan` does. */
export async function uxScan(page: Page, { inter = true }: Options = {}): Promise<Finding[]> {
  const axe = await new AxeBuilder({ page })
    // Without a description of each element that passed: for the 1900 emoji of the picker that took most of the time.
    .options({ preload: false, resultTypes: ["violations", "incomplete"] })
    // Around an open menu or list Base UI has invisible stops. They hand the focus on, so nobody ever stands on one.
    .exclude("[data-base-ui-focus-guard]")
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
    .setLegacyMode() // in the page itself, and not in a second page of the same browser
    .analyze();
  const found = axe.violations.flatMap(({ id, help, nodes }) => nodes.map((node): Finding => {
    const why = [...node.any, ...node.all, ...node.none][0]?.message ?? help;
    return { check: id === "color-contrast" ? "contrast" : "unnamed", what: node.html.slice(0, 100), detail: `${why} (axe: ${id})` };
  }));
  // axe does not judge a text of one character, or one on a gradient or a picture: a count pill is mostly one digit.
  const unsure = axe.incomplete.filter(({ id }) => id === "color-contrast").flatMap(({ nodes }) => nodes.map(({ target }) => String(target.at(-1))));
  return [...found, ...(await page.evaluate(look, { ...RULES, part: "page" as const, inter, unsure }))];
}

/**
 * Tabs through up to 60 stops, and looks at each in the theme that is on and in the other one. The last thing to do with a
 * page: Tab closes a menu.
 */
export async function focusScan(page: Page): Promise<Record<"light" | "dark", Finding[]>> {
  const found = { light: new Map<string, Finding>(), dark: new Map<string, Finding>() };
  await page.evaluate(() => { (window as { mootStops?: Set<Element> }).mootStops = new Set(); });
  let ends = 0;
  for (let stop = 0; stop < 60; stop++) {
    await page.keyboard.press("Tab");
    const at = await page.evaluate(() => {
      const el = document.activeElement, stops = (window as { mootStops?: Set<Element> }).mootStops!;
      if (!el || el === document.body) return "end";
      if (stops.has(el)) return "seen";
      stops.add(el);
      return "new";
    });
    // From the last stop Tab leaves the page, and then starts again at the first one.
    if (at === "end" && ++ends < 2) continue;
    if (at !== "new") break;
    // Each stop starts in the theme that the last one ended in: on a long page the change takes longer than the look.
    // The page changes it itself, as in the settings: Playwright's own way took a third of the time of a long page.
    for (const theme of stop % 2 ? ["dark", "light"] as const : ["light", "dark"] as const) {
      for (const f of await page.evaluate(look, { ...RULES, part: "focus" as const, theme, inter: true, unsure: [] })) found[theme].set(inWords(f), f);
    }
  }
  return { light: [...found.light.values()], dark: [...found.dark.values()] };
}

/** What lies under the notch or the home bar when moot runs from the home screen of a phone. After it the page is as it was. */
export async function notchScan(page: Page): Promise<Finding[]> {
  const cdp = await page.context().newCDPSession(page);
  const keep = async (insets: Partial<typeof NOTCH>) => {
    await cdp.send("Emulation.setSafeAreaInsetsOverride", { insets });
    await page.evaluate(async () => { for (let frame = 0; frame < 3; frame++) await new Promise(requestAnimationFrame); });
  };
  await keep(NOTCH);
  const found = await page.evaluate(look, { ...RULES, part: "notch" as const, inter: true, unsure: [] });
  await keep({});
  await cdp.detach();
  return found;
}

/** Runs in the page, so it can use nothing from outside but its argument. */
function look({ part, theme, inter, unsure, NOTCH, TOKENS, TYPE, CODE, AVATARS, MARK, RADII, SIZES }: Rules): Finding[] {
  const out = new Map<string, Finding>();
  const found = (check: Check, on: Element | string, detail: string) => {
    const what = typeof on === "string" ? on : called(on);
    out.set(`${check} ${what} ${detail}`, { check, what, detail });
  };

  // ---- boxes

  type Box = { left: number; top: number; right: number; bottom: number };
  const root = document.documentElement;
  if (theme) root.dataset.theme = theme;
  const screen: Box = { left: 0, top: 0, right: root.clientWidth, bottom: root.clientHeight };
  const phone = root.clientWidth < 700;
  const size = phone ? "phone" : "desktop";
  const css = (el: Element, part?: string) => getComputedStyle(el, part);
  const box = (el: Element): Box => el.getBoundingClientRect();
  const wide = (b: Box) => Math.max(0, b.right - b.left);
  const high = (b: Box) => Math.max(0, b.bottom - b.top);
  const both = (a: Box, b: Box): Box => ({
    left: Math.max(a.left, b.left), top: Math.max(a.top, b.top), right: Math.min(a.right, b.right), bottom: Math.min(a.bottom, b.bottom),
  });

  const far = 1e6;
  /** The elements that cut off what is inside them, from `from` outwards. `x`, `y`: how. */
  function* edges(from: Element | null, position: string) {
    for (let el = from; el && el !== document.body && el !== root && position !== "fixed"; el = el.parentElement) {
      const s = css(el);
      // An absolute box is held, and cut off, by the first parent that has a position itself.
      if (position === "absolute" && s.position === "static" && s.transform === "none") continue;
      position = s.position;
      if (s.display === "inline" || (s.overflowX === "visible" && s.overflowY === "visible")) continue;
      const r = el.getBoundingClientRect(), left = r.left + el.clientLeft, top = r.top + el.clientTop;
      const x = s.overflowX, y = s.overflowY;
      const inside: Box = {
        left: x === "visible" ? -far : left, right: x === "visible" ? far : left + el.clientWidth,
        top: y === "visible" ? -far : top, bottom: y === "visible" ? far : top + el.clientHeight,
      };
      yield { el, inside, x, y };
    }
  }
  const scrolls = (overflow: string) => overflow === "auto" || overflow === "scroll";
  const around = (el: Element) => edges(el.parentElement, css(el).position);
  /** The part of a box that its parents let through. It may lie outside the window. */
  const through = (b: Box, parents: ReturnType<typeof edges>) => {
    for (const { inside } of parents) b = both(b, inside);
    return b;
  };
  // What <html> says about scrolling holds for the window, or else what <body> says.
  const held = css(css(root).overflowY === "visible" ? document.body : root);
  const scrollsPage = {
    x: !/hidden|clip/.test(held.overflowX) && root.scrollWidth > root.clientWidth,
    y: !/hidden|clip/.test(held.overflowY) && root.scrollHeight > root.clientHeight + 1,
  };
  /** Where the window cuts off what is in `el`: nowhere in a direction in which the page scrolls, and always when `el` stays in its place. */
  const view = (el: Element): Box => {
    let fixed = false;
    for (let up: Element | null = el; up; up = up.parentElement) fixed ||= css(up).position === "fixed";
    const x = scrollsPage.x && !fixed, y = scrollsPage.y && !fixed;
    return { left: x ? -far : 0, right: x ? far : screen.right, top: y ? -far : 0, bottom: y ? far : screen.bottom };
  };
  const visible = (el: Element) => el.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  const shown = (el: Element) => {
    if (!visible(el)) return false;
    const b = through(box(el), around(el));
    return wide(b) * high(b) > 1; // text for screen readers only is one pixel, a line is one pixel high
  };
  const all = (selector: string) => [...document.querySelectorAll(selector)].filter(shown);

  // ---- names

  const axe = (window as unknown as { axe: typeof import("axe-core") }).axe;
  const tidy = (text: string | null | undefined) => (text ?? "").replace(/\s+/g, " ").trim();
  const names = new Map<Element, string>();
  let ready = false;
  const name = (el: Element) => {
    if (!ready) axe.setup(root); // reads the whole page; `focused` runs for every stop, and only a finding needs a name
    ready = true;
    return names.get(el) ?? names.set(el, tidy(axe.commons.text.accessibleText(el))).get(el)!;
  };
  function called(el: Element) {
    const slot = el.getAttribute("data-slot");
    const text = name(el) || tidy(el.textContent) || `<${el.localName}${slot ? ` data-slot="${slot}"` : ""}>`;
    return text.length > 60 ? `${text.slice(0, 59)}…` : text;
  }

  // ---- colours

  type Colour = [red: number, green: number, blue: number, alpha: number];
  const pen = new OffscreenCanvas(1, 1).getContext("2d", { willReadFrequently: true })!;
  const colours = new Map<string, Colour>();
  const colour = (text: string): Colour => {
    let c = colours.get(text);
    if (!c) {
      pen.clearRect(0, 0, 1, 1);
      pen.fillStyle = text;
      pen.fillRect(0, 0, 1, 1);
      const [r, g, b, a] = pen.getImageData(0, 0, 1, 1).data;
      colours.set(text, (c = [r!, g!, b!, a! / 255]));
    }
    return c;
  };
  const over = (top: Colour, ground: Colour): Colour => {
    const under = ground[3] * (1 - top[3]), all = top[3] + under;
    const mix = (i: 0 | 1 | 2) => (all ? (top[i] * top[3] + ground[i] * under) / all : 0);
    return [mix(0), mix(1), mix(2), all];
  };
  /** The colour behind what is in `el`, or with `top` what that colour looks like there. */
  const ground = (el: Element | null, top: Colour = [0, 0, 0, 0]): Colour => {
    if (!el) return over(top, [255, 255, 255, 1]);
    const s = css(el), [r, g, b, a] = over(top, colour(s.backgroundColor));
    return ground(el.parentElement, [r, g, b, a * Number(s.opacity)]);
  };
  /** WCAG 2's contrast of a colour on a solid one. */
  const contrast = (top: Colour, behind: Colour) => {
    const light = (c: Colour) => {
      const [r, g, b] = c.slice(0, 3).map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
      return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
    };
    const [low, high] = [light(over(top, behind)), light(behind)].sort((x, y) => x - y);
    return (high! + 0.05) / (low! + 0.05);
  };

  // ---- what there is

  const POPUP = "[role=dialog], [role=alertdialog], [role=menu], [role=listbox], [role=tooltip], [data-slot=popover]";
  const DIALOG = "[role=dialog]:not([data-slot=popover]), [role=alertdialog]";
  const CONTROL = "a[href], button, input:not([type=hidden]), select, textarea, summary, [contenteditable=true], " +
    ["button", "link", "tab", "menuitem", "menuitemradio", "menuitemcheckbox", "option", "checkbox", "radio", "switch", "combobox", "textbox"]
      .map((role) => `[role=${role}]`).join(", ");

  try {
    return part === "focus" ? focused() : part === "notch" ? notched() : [...page()];
  } finally {
    if (ready) axe.teardown();
  }

  /** The element that has the focus. */
  function focused(): Finding[] {
    const el = document.activeElement!;
    const dialog = all(DIALOG).at(-1);
    if (dialog && !dialog.contains(el) && !el.closest(POPUP)) found("focus", el, "Tab leaves the open dialog");
    const seen = both(through(box(el), around(el)), screen);
    if (!visible(el) || wide(seen) <= 1 || high(seen) <= 1) {
      found("focus", el, "has the focus and cannot be seen");
      return [...out.values()];
    }

    // The composer shows it by its border alone.
    const composer = el.matches("textarea, [contenteditable=true]") && el.closest("[data-slot=composer]");
    if (composer) {
      const line = contrast(colour(css(composer).borderTopColor), ground(composer.parentElement));
      if (parseFloat(css(composer).borderTopWidth) < 1 || line < 3) found("focus", el, `its border has a contrast of ${line.toFixed(1)}:1, 3:1 is needed`);
      return [...out.values()];
    }

    // On the control, or on the frame that is drawn around a field.
    let ring: Element | null = el;
    while (ring && css(ring).outlineStyle === "none") ring = ring.parentElement;
    const s = ring && css(ring), line = s ? parseFloat(s.outlineWidth) : 0;
    if (!ring || !s) found("focus", el, "nothing shows that it has the focus");
    else if (line < 2) found("focus", el, `its ring is ${line} px, 2 px is needed`);
    else {
      const offset = parseFloat(s.outlineOffset), reach = offset + line, b = box(ring);
      const whole: Box = { left: b.left - reach, top: b.top - reach, right: b.right + reach, bottom: b.bottom + reach };
      const left = both(through(whole, around(ring)), view(ring));
      const gone = Math.max(left.left - whole.left, left.top - whole.top, whole.right - left.right, whole.bottom - left.bottom);
      const got = contrast(colour(s.outlineColor), ground(offset < 0 ? ring : ring.parentElement));
      if (gone > 0.5) found("focus", el, "its ring is cut off");
      else if (got < 3) found("focus", el, `its ring has a contrast of ${got.toFixed(1)}:1, 3:1 is needed`);
    }
    return [...out.values()];
  }

  function notched(): Finding[] {
    const top = NOTCH.top - 1, bottom = screen.bottom - NOTCH.bottom + 1;
    for (const el of document.querySelectorAll(`${CONTROL}, h1, h2, h3, h4, h5, h6, p, [role=status], [role=alert]`)) {
      const b = box(el);
      if (!visible(el) || wide(b) <= 1 || high(b) <= 1 || el.closest("[aria-hidden=true], [inert]")) continue;
      // What scrolls passes under both. It has to come out from there at the end of the list, also what is further on now.
      let down = scrollsPage.y ? scrollY : 0, up = scrollsPage.y ? root.scrollHeight - root.clientHeight - scrollY : 0;
      for (const { el: list, y } of around(el)) if (scrolls(y)) { down += list.scrollTop; up += list.scrollHeight - list.clientHeight - list.scrollTop; }
      if (!up && !down && !shown(el)) continue;
      if (b.top + down < top) found("notch", el, `${Math.round(NOTCH.top - b.top - down)} px of it are under the notch`);
      if (b.bottom - up > bottom) found("notch", el, `${Math.round(b.bottom - up - screen.bottom + NOTCH.bottom)} px of it are under the home bar`);
    }
    return [...out.values()];
  }

  function page() {
    const related = (a: Element, b: Element) => a.contains(b) || b.contains(a);
    const labels = (el: Element) => [...((el as HTMLInputElement).labels ?? []), ...(el.closest("label") ? [el.closest("label")!] : [])];
    /** What lies on a control at this point: nothing, a popup or its scrim (on purpose), or something that should not. */
    const lid = (el: Element, x: number, y: number): Element | "popup" | null => {
      const hit = document.elementFromPoint(x, y);
      if (!hit || related(el, hit) || labels(el).some((label) => label.contains(hit))) return null;
      const popup = hit.closest(`${POPUP}, [role=presentation]`);
      return popup && !popup.contains(el) ? "popup" : hit;
    };

    // Behind an open dialog the rest of the page is hidden from screen readers, and nobody can press it.
    const controls = all(CONTROL).filter((el) => {
      const b = both(through(box(el), around(el)), screen);
      return !el.closest("[aria-hidden=true], [inert]") && lid(el, (b.left + b.right) / 2, (b.top + b.bottom) / 2) !== "popup";
    });
    /** A link in running text has a box for each line. */
    const boxes = (el: Element): Box[] => (css(el).display === "inline" ? [...el.getClientRects()] : [box(el)]);
    const inWindow = (el: Element) => boxes(el).map((b) => both(through(b, around(el)), screen)).filter((b) => wide(b) > 1 && high(b) > 1);

    type Words = { text: string; el: Element; boxes: Box[] };
    const texts: Words[] = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const el = node.parentElement!, text = tidy(node.nodeValue);
      if (!text || !visible(el)) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      const lines = [...range.getClientRects()];
      if (lines.some((b) => { const part = through(b, edges(el, "static")); return wide(part) > 1 && high(part) > 1; })) texts.push({ text, el, boxes: lines });
    }
    const fields = all("input, textarea, select").filter((el) => !el.matches("[type=checkbox], [type=radio], [type=range], [type=file]"));
    const radius = (el: Element, corner: string) => {
      const value = css(el).getPropertyValue(corner).split(" ")[0]!, b = box(el), half = Math.min(wide(b), high(b)) / 2;
      return { value: value.endsWith("%") ? (parseFloat(value) / 100) * wide(b) : parseFloat(value), half };
    };

    // ---- covered: a point a little in from each corner. overlap: more than 2 × 2 px
    for (const el of controls) for (const b of inWindow(el)) {
      const { value, half } = radius(el, "border-top-left-radius");
      const inside = Math.max(4, 0.3 * Math.min(value, half) + 1); // that 1 px: the browser looks at whole ones, and 0.3 is only just past the curve
      const dx = Math.min(inside, wide(b) / 2), dy = Math.min(inside, high(b) / 2);
      const points = [[b.left + dx, b.top + dy], [b.right - dx, b.top + dy], [b.left + dx, b.bottom - dy], [b.right - dx, b.bottom - dy]] as const;
      for (const [x, y] of points) {
        const on = lid(el, x, y);
        if (on && on !== "popup") { found("covered", el, `${called(on)} lies on it`); break; }
      }
    }
    controls.forEach((a, i) => controls.slice(i + 1).forEach((b) => {
      if (related(a, b) || a.closest(POPUP) !== b.closest(POPUP) || labels(a).some((label) => label.contains(b))) return;
      for (const x of inWindow(a)) for (const y of inWindow(b)) {
        const same = both(x, y);
        if (wide(same) > 2 && high(same) > 2) found("overlap", a, `lies on "${called(b)}", ${Math.round(wide(same))}×${Math.round(high(same))} px`);
      }
    }));

    /** Whether a dialog lies over it, and holds its page still. What is past the window there is not lost: it can be reached once that is closed. */
    const open = all(DIALOG).at(-1);
    const behind = (el: Element) => !!open && !open.contains(el) && !!el.closest("[aria-hidden=true], [inert]");

    // ---- offscreen, sideways
    for (const el of [...controls, ...all(`h1, h2, h3, h4, h5, h6, [role=heading], ${POPUP}`)]) {
      if (behind(el)) continue;
      const b = box(el), parents = [...around(el)], { top, bottom } = view(el);
      const past = [
        !parents.some((p) => scrolls(p.x)) && Math.max(-b.left, b.right - screen.right),
        !parents.some((p) => scrolls(p.y)) && Math.max(top - b.top, b.bottom - bottom),
      ].map(Number);
      const worst = Math.max(...past);
      if (worst > 1) found("offscreen", el, `${Math.round(worst)} px past the edge of the window`);
    }
    if (root.scrollWidth > root.clientWidth) found("sideways", "the page", `scrolls sideways: ${root.scrollWidth} px in a window of ${root.clientWidth} px`);
    // A page that scrolls in its `main`, as those for signed out people do, is no box for something wide either.
    for (const main of all("main")) if (scrolls(css(main).overflowX) && main.scrollWidth > main.clientWidth) found("sideways", main, `scrolls sideways: ${main.scrollWidth} px in ${main.clientWidth} px`);

    // ---- icon: on a grid of 16 px, so whatever its size is
    const drawing = (svg: Element) => [...svg.querySelectorAll("path, circle, ellipse, line, polyline, polygon, rect, text, use, image")];
    for (const svg of document.querySelectorAll("svg")) {
      if (!visible(svg)) continue;
      const lines = drawing(svg)
        .filter((shape) => { const s = css(shape); return s.fill !== "none" || (s.stroke !== "none" && parseFloat(s.strokeWidth) > 0); })
        .map(box).filter((b) => wide(b) + high(b) > 0);
      const unit = wide(box(svg)) / 16;
      const w = Math.max(...lines.map((b) => b.right)) - Math.min(...lines.map((b) => b.left));
      const h = Math.max(...lines.map((b) => b.bottom)) - Math.min(...lines.map((b) => b.top));
      const holder = svg.closest(CONTROL) ?? svg;
      if (!lines.length || !unit) found("icon", holder, "an icon with no drawing");
      else if (w / unit < 3 && h / unit < 3) found("icon", holder, `an icon that is a speck of ${(w / unit).toFixed(1)}×${(h / unit).toFixed(1)} px on a grid of 16`);
    }

    // ---- cut
    /** What a control says when nothing lies over its page. Behind an open dialog the page is hidden, and axe has no name for it. */
    const nameBelow = (control: Element) => {
      if (!control.parentElement?.closest("[aria-hidden=true], [inert]")) return "";
      const heard = control.cloneNode(true) as Element;
      for (const part of heard.querySelectorAll("[aria-hidden=true]")) part.remove();
      return tidy(control.getAttribute("aria-label") ?? heard.textContent);
    };
    const said = (el: Element, text: string) => {
      const control = el.closest(`${CONTROL}, [aria-label]`);
      return tidy(el.closest("[title]")?.getAttribute("title")).includes(text) || (!!control && (name(control) || nameBelow(control)).includes(text));
    };
    for (const { el, boxes } of texts) {
      const control = el.closest(CONTROL);
      let freeX = false, freeY = false; // from a parent that scrolls outwards one can get to the text
      for (const edge of [...edges(el, "static"), ...(behind(el) ? [] : [{ el: root, inside: view(el), x: "visible", y: "visible" }])]) {
        freeX ||= scrolls(edge.x);
        freeY ||= scrolls(edge.y);
        const { left, right, top, bottom } = edge.inside;
        const lostX = !freeX && Math.max(...boxes.map((b) => Math.max(left - b.left, b.right - right)));
        const lostY = !freeY && Math.max(...boxes.map((b) => Math.max(top - b.top, b.bottom - bottom)));
        if (Math.max(Number(lostX), Number(lostY)) <= 1) continue;
        const s = css(edge.el), dots = Number(lostX) > 1 ? s.textOverflow === "ellipsis" : s.webkitLineClamp !== "none";
        const whole = tidy(edge.el.textContent);
        if (!dots) found("cut", control ?? (edge.el === root ? el : edge.el), control ? "its label is cut off" : "its text is cut off, with no …");
        else if (!said(edge.el, whole)) found("cut", edge.el, "ends in … and its whole text is in no title and no name");
        break;
      }
      if (!control || css(control).display === "inline") continue;
      const b = box(control), past = Math.max(...boxes.flatMap((t) => [b.left - t.left, t.right - b.right, b.top - t.top, t.bottom - b.bottom]));
      if (past > 1 && ![...edges(el, "static")].some((edge) => control.contains(edge.el))) found("cut", control, "its label sticks out of it");
    }
    for (const el of fields as HTMLInputElement[]) {
      if (!el.matches("input") || el.value || !el.placeholder) continue;
      const s = css(el);
      pen.font = `${s.fontWeight} ${s.fontSize} ${s.fontFamily}`;
      const room = el.clientWidth - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight);
      if (pen.measureText(el.placeholder).width - room > 1 && !(s.textOverflow === "ellipsis" && said(el, tidy(el.placeholder)))) {
        found("cut", el, "its placeholder is cut off");
      }
    }

    // ---- twins
    const GROUP = "li, tr, fieldset, article, [role=listitem], [role=row], [role=option], [role=article], [role=group], [role=radiogroup], [data-slot=list-row]";
    const twins = Map.groupBy(controls.filter(name), name);
    for (const [, same] of twins) {
      const groups = same.map((el) => el.parentElement!.closest(GROUP));
      if (same.length > 1 && (groups.includes(null) || new Set(groups).size < same.length)) found("twins", same[0]!, `${same.length} controls have this name`);
    }

    // ---- clipped, stacked
    for (const el of all("[role=menu], [role=listbox], [role=dialog], [role=alertdialog], [data-slot=popover]")) {
      const b = box(el), part = both(through(b, around(el)), screen), share = (wide(part) * high(part)) / (wide(b) * high(b));
      if (share < 0.95) found("clipped", el, `only ${Math.round(share * 100)}% of it can be seen`);
    }
    const dialogs = all(DIALOG).filter((el) => !el.matches("[data-slot=image-viewer]")); // the bin of the viewer asks on top of it
    if (dialogs.length > 1) found("stacked", dialogs[1]!, `${dialogs.length} dialogs are open at once`);

    // ---- target: what a finger or the mouse hits, so a larger ::before and a label count
    const need = phone ? 44 : 24;
    for (const el of controls) {
      if (el.matches("[data-slot=message-text] a")) continue;
      const b = box(el.closest("label") ?? el), part = both(through(b, around(el)), screen);
      if (wide(b) - wide(part) > 1 || high(b) - high(part) > 1) continue; // half scrolled away
      const x = (b.left + b.right) / 2, y = (b.top + b.bottom) / 2, reach = need / 2 - 0.5;
      const hits = (px: number, py: number) => {
        const hit = document.elementFromPoint(px, py);
        return !!hit && (el.contains(hit) || labels(el).some((label) => label.contains(hit)));
      };
      const broad = wide(b) >= need - 0.5 || (hits(x - reach, y) && hits(x + reach, y));
      const tall = high(b) >= need - 0.5 || (hits(x, y - reach) && hits(x, y + reach));
      if (!broad || !tall) found("target", el, `is ${Math.round(wide(b))}×${Math.round(high(b))} px to press, ${need}×${need} is needed`);
    }

    // ---- contrast: what axe leaves open, and placeholders, which it does not read
    const faint = (el: Element, ink: string, what: string) => {
      const s = css(el), px = parseFloat(s.fontSize), least = px >= 24 || (px >= 18.66 && Number(s.fontWeight) >= 700) ? 3 : 4.5;
      let on: Element | null = el;
      while (on && css(on).backgroundImage === "none" && colour(css(on).backgroundColor)[3] < 1) on = on.parentElement;
      const got = contrast(ground(el, colour(ink)), ground(el));
      if (on && css(on).backgroundImage !== "none") found("contrast", el, `${what} stands on a picture or a gradient, where its contrast is not the same everywhere`);
      else if (got < least) found("contrast", el, `${what} has a contrast of ${got.toFixed(1)}:1, ${least}:1 is needed`);
    };
    for (const el of unsure.map((selector) => document.querySelector(selector))) if (el) faint(el, css(el).color, "its text");
    for (const el of fields as HTMLInputElement[]) {
      if (!el.value && el.placeholder && !el.closest(":disabled, [aria-disabled=true]")) faint(el, css(el, "::placeholder").color, "its placeholder");
    }

    // ---- small, type, zoom
    const written = [
      ...texts.map(({ text, el }) => ({ el, on: text.slice(0, 60) as string | Element })),
      ...fields.filter((el) => (el as HTMLInputElement).value || (el as HTMLInputElement).placeholder).map((el) => ({ el, on: el as string | Element })),
    ];
    const loaded = [...document.fonts].some((face) => face.family.replace(/["']/g, "") === "Inter Variable" && face.status === "loaded");
    for (const { el, on } of written) {
      const s = css(el), px = parseFloat(s.fontSize), line = parseFloat(s.lineHeight), weight = Number(s.fontWeight);
      if (px < 11) found("small", on, `is ${px} px, 11 px is the least`);
      const near = (a: number, b: number) => Math.abs(a - b) < 0.1;
      const family = s.fontFamily.split(",")[0]!.replace(/["']/g, ""), code = /mono/i.test(family);
      if (!el.closest("[data-slot=avatar], [data-slot=message-emoji]")
        && !(code ? CODE : TYPE)[size].some(([p, l, ...weights]) => near(p!, px) && near(l!, line) && weights.includes(weight))) {
        found("type", on, `is ${px}/${s.lineHeight.replace("px", "")} in weight ${weight}, which is no size of ui.md${code ? " for code" : ""}`);
      }
      if (!inter) continue;
      if (family !== "Inter Variable" && !code) found("type", on, `is in ${family}, not in Inter`);
      else if (family === "Inter Variable" && !loaded) found("type", "Inter", "is not loaded");
    }
    if (phone) for (const el of fields) {
      const px = parseFloat(css(el).fontSize);
      if (px < 16) found("zoom", el, `has text of ${px} px: a phone zooms in under 16 px`);
    }

    // ---- broken
    for (const img of document.images) {
      if (!visible(img) || (img.loading === "lazy" && !img.complete)) continue;
      if (!img.complete || !img.naturalWidth) found("broken", img.alt || new URL(img.src, location.href).pathname, "an image that did not load");
    }
    const JUNK = /(?<![\w-])(undefined|null|NaN|Invalid Date)(?![\w-])|\[object Object\]/;
    const attributes = [...document.querySelectorAll("[aria-label], [title], [alt], [placeholder]")].filter(visible)
      .flatMap((el) => ["aria-label", "title", "alt", "placeholder"].map((a) => ({ el, text: el.getAttribute(a) ?? "" })));
    for (const { el, text } of [...texts, ...attributes]) {
      const word = JUNK.exec(text)?.[0];
      if (word && !el.closest("[data-slot=message-text]")) found("broken", text.slice(0, 60), `says ${word}`);
    }
    for (const el of fields as HTMLInputElement[]) {
      const word = JUNK.exec(el.matches("select") ? (el as unknown as HTMLSelectElement).selectedOptions[0]?.text ?? "" : el.value)?.[0];
      if (word && !el.closest("[data-slot=composer]")) found("broken", el, `has ${word} in it`); // a draft is a person's own
    }

    // ---- blank. A skeleton is not: it says that it is busy
    for (const el of [document.body, ...all(`main, [role=main], aside, [role=region], section[aria-label], section[aria-labelledby], ${DIALOG}`)]) {
      if (!texts.some((t) => el.contains(t.el)) && !controls.some((c) => el.contains(c)) && !el.closest("[aria-busy=true]") && !el.querySelector("[aria-busy=true]")) {
        found("blank", el === document.body ? "the page" : el, "has no text and no control");
      }
    }

    // ---- jump: since the last look
    const shifts = ((window as WithShifts).mootShifts?.() ?? []).filter((shift) => !shift.hadRecentInput);
    const sum = shifts.reduce((all, shift) => all + shift.value, 0);
    if (sum > 0.02) {
      const node = shifts.flatMap((shift) => shift.sources).find(({ node }) => node)?.node;
      const el = node instanceof Element ? node : node?.parentElement;
      found("jump", el?.isConnected ? el : "the page", `things move while it settles: a layout shift of ${sum.toFixed(3)}, 0.02 is the most`);
    }

    // ---- edge: in each pane, two lines
    const inner = (el: Element) => box(el).left + parseFloat(css(el).borderLeftWidth) + parseFloat(css(el).paddingLeft);
    const LINES: [string, string, (el: Element) => number][][] = [
      [
        ["the header", "[data-slot=page-header]", inner],
        ["a message", "[data-slot=message]", inner],
        ["a divider", "[role=separator]:not([aria-orientation=vertical])", (el) => box(el).left],
        ["the composer", "[data-slot=composer]:not([data-slot=message] *)", (el) => box(el).left],
      ],
      [
        ...["author", "text", "files", "reactions", "thread"].map((part): [string, string, (el: Element) => number] => [`${part} of a message`, `[data-slot=message-${part}]`, (el) => box(el).left]),
        ["the box of an edit", "[data-slot=message] [data-slot=composer]", (el) => box(el).left],
      ],
    ];
    for (const pane of all("main, aside")) for (const line of LINES) {
      const lefts = line.flatMap(([what, of, left]) => all(of).filter((el) => el.closest("main, aside") === pane).map((el) => ({ what, el, left: left(el) })));
      const counts = [...Map.groupBy(lefts, ({ left }) => Math.round(left)).entries()].sort((a, b) => b[1].length - a[1].length);
      const most = counts[0]?.[1][0]!.left ?? 0;
      for (const { what, el, left } of lefts) {
        if (Math.abs(left - most) > 1) found("edge", el, `${what} starts at ${left.toFixed(1)} px, the others at ${most.toFixed(1)} px`);
      }
    }

    // ---- size
    for (const { of, side, ...right } of SIZES) for (const el of all(of)) {
      const px = side === "height" ? high(box(el)) : wide(box(el));
      if (right[size] && !right[size].some((good) => Math.abs(px - good) <= 1)) found("size", el, `is ${px.toFixed(1)} px ${side === "height" ? "high" : "wide"}, not ${right[size].join(" or ")}`);
    }

    // ---- token
    const probe = document.body.appendChild(document.createElement("i"));
    for (const [token, value] of TOKENS) probe.style.setProperty(token, value);
    const good = new Set(TOKENS.map(([token]) => { probe.style.color = `var(${token})`; return colour(css(probe).color).join(); }));
    probe.remove();
    const avatars = new Set(AVATARS.map((c) => colour(c).join())), mark = new Set(MARK.map((c) => colour(c).join()));
    const check = (el: Element, value: string, what: string) => {
      const c = colour(value);
      if (c[3] === 0 || good.has(c.join()) || (avatars.has(c.join()) && el.closest("[data-slot=avatar]")) || (mark.has(c.join()) && el.closest("svg"))) return;
      found("token", el, `${what} ${value} is no colour of tokens.css`);
    };
    for (const { el } of texts) check(el, css(el).color, "its text");
    for (const el of fields as HTMLInputElement[]) {
      if (el.value) check(el, css(el).color, "its text");
      else if (el.placeholder) check(el, css(el, "::placeholder").color, "its placeholder");
    }
    for (const svg of all("svg")) for (const { fill, stroke } of drawing(svg).map((shape) => css(shape))) {
      for (const paint of [fill, stroke]) if (!/^(none|url)/.test(paint)) check(svg, paint, "a line of its drawing");
    }
    for (const el of all("body, body *")) {
      if (el instanceof SVGElement) continue;
      const s = css(el);
      check(el, s.backgroundColor, "its background");
      const sides = ["top", "right", "bottom", "left"].filter((side) => s.getPropertyValue(`border-${side}-style`) !== "none" && parseFloat(s.getPropertyValue(`border-${side}-width`)) > 0);
      for (const side of sides) check(el, s.getPropertyValue(`border-${side}-color`), "its border");
      for (const [shadow] of s.boxShadow.matchAll(/(rgba?|color|oklab|oklch)\(.*?\)/g)) check(el, shadow, "its shadow");

      const drawn = sides.length > 0 || colour(s.backgroundColor)[3] > 0 || s.boxShadow !== "none" || el.matches("img, video");
      if (drawn) for (const corner of ["top-left", "top-right", "bottom-right", "bottom-left"]) {
        const { value, half } = radius(el, `border-${corner}-radius`);
        const own = el.matches("[data-slot=avatar], [data-slot=avatar] *") ? 0.22 * wide(box(el)) : el.matches("[data-slot=composer]") && phone ? 22 : 0;
        if (value < half - 0.5 && ![...RADII, own].some((good) => Math.abs(good - value) < 0.1)) {
          found("token", el, `its corner of ${value} px is no radius of ui.md`);
          break;
        }
      }
    }
    return out.values();
  }
}
