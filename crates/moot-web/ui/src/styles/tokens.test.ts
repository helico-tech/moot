import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";

const read = (file: string) => readFileSync(new URL(file, import.meta.url), "utf8");
const css = read("./tokens.css").replace(/\/\*.*?\*\//gs, "");
const page = read("../../../../../docs/design/ui.md");

type Colour = [red: number, green: number, blue: number, alpha: number];
type Side = "light" | "dark";
const SIDES: Side[] = ["light", "dark"];

/** Every colour of the first `:root`: all of it but the sizes and the times. */
const root = css.slice(0, css.indexOf("}"));
const tokens = new Map([...root.matchAll(/(--[\w-]+): (.+?);/g)].map((m) => [m[1]!, m[2]!] as const).filter(([, value]) => !/^\d+(px|ms)$/.test(value)));

/** The arguments of `name(…)`, or nothing when the value is something else. */
function args(name: string, value: string): string[] | undefined {
  if (!value.startsWith(`${name}(`)) return undefined;
  const parts = [""];
  let depth = 0;
  for (const c of value.slice(name.length + 1, -1)) {
    if (c === "(") depth++;
    if (c === ")") depth--;
    if (c === "," && depth === 0) parts.push("");
    else parts[parts.length - 1] += c;
  }
  return parts.map((part) => part.trim());
}

/** What a value of tokens.css is on one side. Knows only what that file uses, and fails on anything else. */
function colour(value: string, side: Side): Colour {
  const sides = args("light-dark", value);
  if (sides) return colour(sides[side === "light" ? 0 : 1]!, side);
  const name = args("var", value);
  if (name) return colour(tokens.get(name[0]!) ?? `no token ${name[0]}`, side);
  const mix = args("color-mix", value);
  if (mix?.[0] === "in srgb") {
    const [, from, share] = /^(.+) (\d+)%$/.exec(mix[1]!)!;
    const top = colour(from!, side), part = Number(share) / 100;
    if (mix[2] === "transparent") return [top[0], top[1], top[2], part];
    return over([top[0], top[1], top[2], part], colour(mix[2]!, side));
  }
  const rgba = args("rgba", value);
  if (rgba) return rgba.map(Number) as Colour;
  const hex = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(value);
  if (!hex) throw new Error(`cannot read the colour "${value}"`);
  return [...hex.slice(1).map((part) => parseInt(part, 16)), 1] as Colour;
}

const token = (name: string, side: Side) => colour(`var(${name})`, side);

function over(top: Colour, ground: Colour): Colour {
  const mix = (i: 0 | 1 | 2) => top[i] * top[3] + ground[i] * (1 - top[3]);
  return [mix(0), mix(1), mix(2), 1];
}

/** WCAG 2's contrast of two solid colours. */
function contrast(a: Colour, b: Colour) {
  const light = (c: Colour) => {
    const [r, g, b] = c.slice(0, 3).map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
  };
  const [low, high] = [light(a), light(b)].sort((x, y) => x - y);
  return (high! + 0.05) / (low! + 0.05);
}

/** The rows of the first table after this text in ui.md, as cells. */
function table(after: string): string[][] {
  const lines = page.slice(page.indexOf(after)).split("\n");
  const start = lines.findIndex((line) => line.startsWith("|"));
  const end = lines.findIndex((line, i) => i > start && !line.startsWith("|"));
  return lines.slice(start, end).map((line) => line.slice(1, -1).split("|").map((cell) => cell.trim()));
}

const inTicks = (cell: string) => /`(.+)`/.exec(cell)?.[1] ?? "";

test("tokens.css has the colours of ui.md in both themes, and only those", () => {
  const rows = table("\n### Colour\n").slice(2);
  expect([...tokens.keys()]).toEqual(rows.map((row) => inTicks(row[0]!)));
  for (const [name, ...cells] of rows) {
    for (const [i, side] of SIDES.entries()) {
      const cell = cells[i]!, share = /^accent (\d+)%/.exec(cell);
      const [r, g, b] = token("--accent", side);
      let wanted: Colour = [r, g, b, Number(share?.[1]) / 100];
      if (!share) wanted = colour(cell, side);
      else if (cells[0]!.includes("mixed into `--bg`")) wanted = over(wanted, token("--bg", side));
      expect(token(inTicks(name!), side), `${name}, ${side}`).toEqual(wanted);
    }
  }
});

test("a colour has two sides, and a class takes its colour from a token", () => {
  for (const [name, value] of tokens) expect(args("light-dark", value), name).toHaveLength(2);
  const classes = [...css.slice(css.indexOf("@theme")).matchAll(/(--(?:background-)?color-[\w*-]+): (.+?);/g)].filter(([, name]) => name !== "--color-*");
  expect(classes.length).toBeGreaterThan(30);
  for (const [, name, value] of classes) expect([...tokens.keys()].map((token) => `var(${token})`), name).toContain(value);
});

describe("contrast", () => {
  const selectedRow = (side: Side) => over(token("--selected", side), token("--sidebar", side));
  const [head, , ...rows] = table("\nContrast (light / dark)");

  // The table of ui.md has every pair of text and ground that is allowed, with its two numbers.
  const pairs = rows.flatMap((row) => row.slice(1).flatMap((cell, i) => {
    const numbers = /(\d+\.\d) \/ (\d+\.\d)$/.exec(cell);
    if (!numbers) return [];
    const ground = inTicks(cell) || inTicks(head![i + 1]!) || "selected";
    return [{ text: inTicks(row[0]!), ground, light: Number(numbers[1]), dark: Number(numbers[2]) }];
  }));
  pairs.push(
    { text: "--accent-text", ground: "--accent-fill", light: 4.9, dark: 4.6 },
    { text: "--accent-text", ground: "--danger-fill", light: 5.2, dark: 5.2 },
    { text: "--bg", ground: "--text", light: 16.5, dark: 14.3 },
  );

  test("the table is read whole", () => expect(pairs).toHaveLength(5 + 5 + 4 + 4 + 4 + 4 + 3));

  test.each(pairs)("$text on $ground is 4.5:1 or more, as ui.md says", ({ text, ground, ...said }) => {
    for (const side of SIDES) {
      const got = contrast(token(text, side), ground === "selected" ? selectedRow(side) : token(ground, side));
      expect(got, side).toBeGreaterThanOrEqual(4.5);
      expect(Math.abs(got - said[side]), side).toBeLessThan(0.1);
    }
  });

  // On the grounds that the table leaves out: a menu, a field, a code block, a row under the mouse, a button under the mouse.
  test.each([
    ["--pressed", ["--text", "--text-dim"]],
    ["--surface", ["--text", "--text-dim", "--text-faint", "--link", "--danger"]],
    ["--code", ["--text", "--text-dim", "--text-faint"]],
    ["--row-hover", ["--text", "--text-dim", "--text-faint", "--link"]],
    ["--mark", ["--text"]],
    ["--danger-soft", ["--text"]],
    ["--warn-soft", ["--text"]],
    ["--accent-fill-hover", ["--accent-text"]],
    ["--danger-fill-hover", ["--accent-text"]],
  ])("the text on %s is 4.5:1 or more", (ground, texts) => {
    for (const side of SIDES) for (const text of texts) {
      expect(contrast(token(text, side), token(ground, side)), `${text}, ${side}`).toBeGreaterThanOrEqual(4.5);
    }
  });

  test.each(["--bg", "--surface", "--code", "--accent-soft", "--hover", "--mark"])("text that is selected on %s is 4.5:1 or more", (ground) => {
    for (const side of SIDES) expect(contrast(token("--text", side), over(token("--selected", side), token(ground, side))), side).toBeGreaterThanOrEqual(4.5);
  });

  test.each(["--accent", "--control", "--ok"])("%s is 3:1 or more on the page and the sidebar", (name) => {
    for (const side of SIDES) for (const ground of ["--bg", "--sidebar"]) {
      expect(contrast(token(name, side), token(ground, side)), `${ground}, ${side}`).toBeGreaterThanOrEqual(3);
    }
  });
});

test("the browser's own bar has the colour of the sidebar", () => {
  const html = read("../../index.html");
  for (const side of SIDES) {
    const meta = new RegExp(`name="theme-color" media="\\(prefers-color-scheme: ${side}\\)" content="(.+?)"`).exec(html);
    expect(colour(meta![1]!, side), side).toEqual(token("--sidebar", side));
  }
});
