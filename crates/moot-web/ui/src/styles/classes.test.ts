import { globSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { compile } from "tailwindcss";
import { expect, test } from "vitest";

const src = path.resolve(import.meta.dirname, "..");
const require = createRequire(import.meta.url);

/** Our own style sheet in Tailwind's hands, without the fonts. */
const tailwind = await compile(readFileSync(`${src}/styles/index.css`, "utf8"), {
  base: `${src}/styles`,
  loadStylesheet: async (id, base) => {
    const file = id.startsWith(".") ? path.resolve(base, id) : id === "tailwindcss" ? require.resolve("tailwindcss/index.css") : null;
    return { path: file ?? id, base: file ? path.dirname(file) : base, content: file ? readFileSync(file, "utf8") : "" };
  },
});

const seen = new Map<string, boolean>();

/** Whether this class makes CSS. Tailwind says nothing about one that does not: its style sheet only stays the same. */
function works(name: string) {
  if (!seen.has(name)) {
    const before = tailwind.build([]);
    seen.set(name, tailwind.build([name]) !== before);
  }
  return seen.get(name)!;
}

/** The classes for a colour, a size of text, a line, a corner or a shadow that make no CSS. */
function nameless(source: string) {
  const words = new Set(source.split(/[\s"'`]+/));
  return [...words].filter((word) => /^(\S+:)?!?(bg|text|border|ring|shadow|rounded)-/.test(word) && !works(word));
}

test("a class that names no token is found", () => {
  const bad = ["bg-red-500", "hover:bg-white", "text-4xl", "border-gray-200", "ring-blue-500", "shadow-xl", "rounded-2xl"];
  const good = ["bg-background", "hover:bg-primary-hover", "text-muted-foreground", "text-center", "border-t", "rounded-full", "bg-primary/50"];
  expect(nameless([...bad, ...good].join(" "))).toEqual(bad);
});

test("text-code is a size, not the colour of a code block", () => {
  expect(works("text-code")).toBe(true);
  expect(tailwind.build([])).toContain("font-size: var(--text-code)");
});

test("every class in the app names a token or a word of Tailwind", () => {
  const files = globSync("**/*.tsx", { cwd: src });
  expect(files).toContain("main.tsx");
  const wrong = files.flatMap((file) => nameless(readFileSync(path.join(src, file), "utf8")).map((word) => `${file}: ${word}`));
  expect(wrong).toEqual([]);
});
