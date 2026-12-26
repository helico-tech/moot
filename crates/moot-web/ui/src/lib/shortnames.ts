import { nameToEmoji } from "gemoji";

/** How well a name fits what was typed, best first: all of it, its start, the start of a word in it, or somewhere in it. Nothing when it does not. */
export function fit(name: string, typed: string) {
  const at = name.indexOf(typed);
  return at < 0 ? undefined : name === typed ? 0 : at === 0 ? 1 : name.includes(`_${typed}`) ? 2 : 3;
}

export type Short = { name: string; emoji: string };
const ALL: Short[] = Object.entries(nameToEmoji).map(([name, emoji]) => ({ name, emoji }));

/** The emoji whose short name has this in it, best first. Each once, by the name that fits best. */
export function byShortName(typed: string, most: number): Short[] {
  const small = typed.toLowerCase(), found = ALL.flatMap((one) => { const how = fit(one.name, small); return how === undefined ? [] : [{ ...one, how }]; }).sort((a, b) => a.how - b.how);
  const once = new Map<string, Short>();
  for (const { name, emoji } of found) if (!once.has(emoji) && once.size < most) once.set(emoji, { name, emoji });
  return [...once.values()];
}
