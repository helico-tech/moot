import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { chromium } from "@playwright/test";
import type { Reporter, TestCase, TestResult } from "@playwright/test/reporter";
import { screens } from "./screens";

/*
 * Makes the folder that people and designers read out of the pictures of a run (docs/design/testing.md, section 6): the
 * manifest, the page with every picture, and the four overviews. A run with a filter replaces its own rows and keeps the rest.
 */

export const FOLDER = path.resolve(import.meta.dirname, "../../../../../target/shots");
/** The attachment in which a test hands over what it took. */
export const PICTURES = "pictures";

export type Theme = "light" | "dark";
/** `middle` is the window of 900 × 900. */
export type Size = "desktop" | "phone" | "middle";
export type Picture = { id: string; size: Size; theme: Theme; file: string; sha256: string; text: string; findings: string[] };

/** `conversation--thread-open--phone-dark.png` */
export const fileName = (id: string, size: Size, theme: Theme | "*") =>
  `${id.replace("/", "--")}--${size === "middle" ? `middle-${theme}` : `${size}-${theme}`}.png`;

const label = ({ size, theme }: Pick<Picture, "size" | "theme">) => `${size}-${theme}`;
const ORDER = ["desktop-light", "desktop-dark", "phone-light", "phone-dark", "middle-light", "middle-dark"];
const escape = (text: string) => text.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);

export default class Report implements Reporter {
  #taken: Picture[] = [];
  #failed: string[] = [];
  #ran = false;

  onTestEnd(test: TestCase, result: TestResult) {
    const body = result.attachments.find(({ name }) => name === PICTURES)?.body;
    if (!/shots\.spec\.ts$/.test(test.location.file)) return;
    this.#ran = true;
    const pictures: Picture[] = body ? JSON.parse(body.toString()) : [];
    this.#taken.push(...pictures);
    // It did not get as far as the scan, or stopped in the middle of it: that is not "nothing found".
    if (result.status !== "passed" && !pictures.some(({ findings }) => findings.length)) {
      this.#failed.push(`- [${test.title}] not scanned: ${(result.error?.message ?? result.status).replace(/\u001b\[\d+m/g, "").split("\n")[0]}; ${result.annotations.find(({ type }) => type === "focus")?.description ?? ""}`);
    }
  }

  async onEnd() {
    if (!this.#ran) return;
    const manifest = path.join(FOLDER, "manifest.json");
    const before: Picture[] = existsSync(manifest) ? JSON.parse(readFileSync(manifest, "utf8")) : [];
    const files = new Set(this.#taken.map(({ file }) => file));
    const place = new Map(screens.map(({ id }, i) => [id, i]));
    const all = [...this.#taken, ...before.filter(({ file }) => !files.has(file))]
      .filter(({ id, file }) => place.has(id) && existsSync(path.join(FOLDER, file)))
      .sort((a, b) => place.get(a.id)! - place.get(b.id)! || ORDER.indexOf(label(a)) - ORDER.indexOf(label(b)));

    // A picture that nobody made: of a screen that is gone.
    const known = new Set(all.map(({ file }) => file));
    for (const file of readdirSync(FOLDER)) if (file.endsWith(".png") && !known.has(file)) rmSync(path.join(FOLDER, file));
    writeFileSync(manifest, `${JSON.stringify(all, null, 2)}\n`);
    writeFileSync(path.join(FOLDER, "index.html"), contactSheet(all));
    await overviews(all);

    const found = this.#taken.flatMap((picture) => picture.findings.map((line) => `- [${picture.id} ${label(picture)}] ${line}`));
    const lines = [...found, ...this.#failed];
    console.log(lines.length ? `\nUX scan: ${lines.length} found.\n${lines.join("\n")}` : "\nUX scan: nothing found.");
    console.log(`${all.length} pictures: ${path.join(FOLDER, "index.html")}`);
  }
}

/** One row for each state with its pictures side by side; the rows with findings first. */
function contactSheet(all: Picture[]) {
  const rows = [...Map.groupBy(all, ({ id }) => id)].map(([id, pictures]) => ({ id, pictures, bad: pictures.some(({ findings }) => findings.length) }));
  const row = ({ id, pictures }: (typeof rows)[number]) => `<section><h2>${escape(id)}</h2>
${pictures.flatMap((p) => p.findings.map((line) => `<p>${label(p)}: ${escape(line)}</p>`)).join("\n")}
<div>${pictures.map((p) => `<a href="${p.file}"><img src="${p.file}" loading="lazy" alt="${escape(id)}, ${label(p)}"><span>${label(p)}</span></a>`).join("")}</div></section>`;
  return `<!doctype html><html lang="en"><meta charset="utf-8"><title>moot: every screen</title><style>
body { font: 13px/18px system-ui; margin: 24px; background: #777; color: #fff }
h2 { font-size: 15px; margin: 32px 0 8px } p { margin: 0 0 4px; padding: 4px 8px; background: #a22 }
div { display: flex; flex-wrap: wrap; gap: 16px; align-items: start } a { color: inherit; text-decoration: none }
img { display: block; height: 360px; max-width: 576px; object-fit: cover; object-position: top } span { display: block; margin-top: 4px }
</style><h1>Every screen</h1>
${[...rows.filter(({ bad }) => bad), ...rows.filter(({ bad }) => !bad)].map(row).join("\n")}
</html>\n`;
}

/** Four pictures, each with every state in one size and theme, to judge the screens as one family. */
async function overviews(all: Picture[]) {
  const browser = await chromium.launch(); // the small one: it closes at once, the full one takes seconds
  try {
    const page = await browser.newPage();
    await page.goto(pathToFileURL(path.join(FOLDER, "index.html")).href); // the pictures are beside it
    for (const [size, width, height] of [["desktop", 432, 270], ["phone", 195, 422]] as const) for (const theme of ["light", "dark"] as const) {
      const pictures = all.filter((p) => p.size === size && p.theme === theme);
      if (!pictures.length) continue;
      const columns = Math.ceil(Math.sqrt((pictures.length * (height + 40)) / (width + 16))); // about as wide as it is high
      await page.setViewportSize({ width: columns * (width + 16) + 16, height: 400 });
      await page.setContent(`<!doctype html><style>
body { display: grid; grid-template-columns: repeat(${columns}, ${width}px); gap: 16px; margin: 16px; background: #777; color: #fff; font: 12px/16px system-ui }
figure { margin: 0 } figcaption { margin-bottom: 4px } img { display: block; width: ${width}px; height: ${height}px; object-fit: cover; object-position: top }
</style>${pictures.map((p) => `<figure><figcaption>${escape(p.id)}</figcaption><img src="${p.file}"></figure>`).join("")}`);
      await page.screenshot({ path: path.join(FOLDER, `sheet-${size}-${theme}.png`), fullPage: true });
    }
  } finally {
    await browser.close();
  }
}
