import { readFileSync } from "node:fs";

const page = readFileSync(new URL("../../../../docs/design/testing.md", import.meta.url), "utf8");
const block = page.slice(page.indexOf("### 9.2")).split("```")[1]!;

/** Text that tries to run: every string of docs/design/testing.md, section 9.2. */
export const HOSTILE = block.split(/\n| {2,}/).filter(Boolean).map((text) => text.replace("\\u202E", "\u202e").replace("\\u0000", "\0"));
if (HOSTILE.length !== 14) throw new Error(`testing.md, section 9.2, has ${HOSTILE.length} strings, not 14`);
