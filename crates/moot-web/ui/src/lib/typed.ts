import { nameToEmoji } from "gemoji";

/** The start of a name that somebody is writing, behind its sign, and where that stands in the text. */
export type Typed = { sign: "@" | "#" | ":"; name: string; from: number };

const FENCE = /^ {0,3}(?:```|~~~)/gm;
/** A `:` starts a name only with two letters behind it: 10:30, and ":)" are none. What can stand before it is as in `lib/markdown`. */
const NAME = /(?:^|\s)([@#])([^\s@#]*)$|(?<![\p{L}\p{N}_/@#:])(:)([a-z+-][a-z0-9_+-]+)$/iu;

// shortcut: counts the lines that can start or end a block, read it as the server does when somebody nests them
const inBlock = (before: string) => (before.match(FENCE)?.length ?? 0) % 2 === 1;

/** What stands just before the caret, when it can become a name: after a space or at the start, and not in a block of code. */
export function typedAt(text: string, caret: number): Typed | undefined {
  const before = text.slice(0, caret), found = NAME.exec(before);
  if (!found || inBlock(before)) return;
  const sign = (found[1] ?? found[3]) as Typed["sign"], name = found[2] ?? found[4] ?? "";
  return { sign, name, from: caret - name.length - 1 };
}

/** `:tada:` just before the caret, typed in full, and where it starts. Not in code. */
export function wholeNameAt(text: string, caret: number) {
  const before = text.slice(0, caret), [typed, name = ""] = /(?<![\p{L}\p{N}_/@#:]):([a-z0-9_+-]+):$/u.exec(before) ?? [];
  if (!typed || !Object.hasOwn(nameToEmoji, name) || inBlock(before)) return;
  const line = before.slice(before.lastIndexOf("\n") + 1), inCode = line.split("`").length % 2 === 0;
  return inCode ? undefined : { emoji: nameToEmoji[name]!, from: caret - typed.length };
}
