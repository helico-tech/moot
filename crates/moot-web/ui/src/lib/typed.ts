/** The start of a name that somebody is writing, behind its sign, and where that stands in the text. */
export type Typed = { sign: "@" | "#"; name: string; from: number };

const FENCE = /^ {0,3}(?:```|~~~)/gm;

/** What stands just before the caret, when it can become a name: after a space or at the start, and not in a block of code. */
export function typedAt(text: string, caret: number): Typed | undefined {
  const before = text.slice(0, caret), found = /(?:^|\s)([@#])([^\s@#]*)$/.exec(before);
  // shortcut: counts the lines that can start or end a block, read it as the server does when somebody nests them
  if (!found || (before.match(FENCE)?.length ?? 0) % 2 === 1) return;
  const [, sign, name] = found as unknown as [string, Typed["sign"], string];
  return { sign, name, from: caret - name.length - 1 };
}
