/* What a search looks for, read as the server reads it (contract.md, section 6, "Search queries"): to know when there is something to look for, and to mark what was found. */

/** Letters and digits, with the accents that stand on their own. All else is between words. */
const WORD = /[\p{L}\p{N}\p{Co}][\p{L}\p{N}\p{Co}\u0300-\u036f]*/gu;
/** Neither capitals nor accents count. */
const plain = (word: string) => word.normalize("NFD").replace(/\p{Mn}/gu, "").toLowerCase();

/** Words in a row. `open`: the last one can go on. */
type Part = { words: string[]; open: boolean };

function parts(typed: string): Part[] {
  const pieces = typed.replace(/[“”„]/g, '"').split('"'), balanced = Math.floor((pieces.length - 1) / 2) * 2;
  const all = pieces.flatMap((piece, i) => (i % 2 === 1 && i < balanced ? [{ text: piece, open: false }] : piece.split(/\s+/).map((text) => ({ text, open: true }))));
  return all.map(({ text, open }) => ({ words: (text.match(WORD) ?? []).map(plain), open })).filter(({ words }) => words.length > 0).slice(0, 10);
}

/** Whether there is enough to look for: two letters or digits. */
export const isEnough = (typed: string) => (typed.match(/[\p{L}\p{N}]/gu)?.length ?? 0) >= 2;

export type Piece = { text: string; found: boolean };

/** The text in pieces: what was looked for, and what stands around it. */
export function marked(text: string, typed: string): Piece[] {
  const words = Array.from(text.matchAll(WORD), (match) => ({ at: match.index, end: match.index + match[0].length, word: plain(match[0]) }));
  const spans = parts(typed).flatMap(({ words: wanted, open }) => words.flatMap((first, i) => {
    const fits = wanted.every((want, j) => { const word = words[i + j]?.word; return open && j === wanted.length - 1 ? word?.startsWith(want) : word === want; });
    return fits ? [{ at: first.at, end: words[i + wanted.length - 1]!.end }] : [];
  })).sort((a, b) => a.at - b.at);
  const pieces: Piece[] = [];
  let to = 0;
  const add = (end: number, found: boolean) => { if (end > to) { pieces.push({ text: text.slice(to, end), found }); to = end; } };
  for (const { at, end } of spans) { add(at, false); add(end, true); }
  add(text.length, false);
  return pieces;
}

const BEFORE = 40, FAR = 80, MOST = 600; // characters

/** So much of a text as a result shows. What was found is in the first line or two: a long way in, the text starts shortly before it. */
export function excerpt(text: string, typed: string): Piece[] {
  const line = text.replace(/\s+/g, " ").trim(), before = marked(line, typed)[0];
  if (!before) return [];
  let from = 0;
  if (!before.found && before.text.length > FAR && before.text.length < line.length) {
    const near = before.text.length - BEFORE, space = line.indexOf(" ", near);
    from = space >= 0 && space < before.text.length - 1 ? space + 1 : near;
  }
  return marked((from > 0 ? "…" : "") + line.slice(from, from + MOST), typed);
}
