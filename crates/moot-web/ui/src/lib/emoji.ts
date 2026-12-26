import { gemoji } from "gemoji?whole";
import { fit } from "./shortnames";

/** `name`: "party popper". `short`: "tada". */
export type Emoji = { emoji: string; name: string; short: string };

const GROUPS = {
  "Smileys and people": ["Smileys & Emotion", "People & Body"],
  "Animals and nature": ["Animals & Nature"],
  "Food and drink": ["Food & Drink"],
  "Travel and places": ["Travel & Places"],
  Activities: ["Activities"],
  Objects: ["Objects"],
  Symbols: ["Symbols"],
  Flags: ["Flags"],
};

const ALL = gemoji.map(({ emoji, names, tags, description, category }) => ({
  category, names,
  one: { emoji, name: description, short: names[0]! } satisfies Emoji as Emoji,
  // The name that the picker shows is found too.
  keywords: [...tags, description].map((word) => word.toLowerCase().replaceAll(/[\s-]+/g, "_")),
}));

/** All there are, in Unicode's order. */
export const groups = Object.entries(GROUPS).map(([label, of]) => ({ label, items: ALL.filter(({ category }) => of.includes(category)).map(({ one }) => one) }));

/** What `lib/shortnames` leaves out: those that have what was typed in a short name, and then those that have it in a keyword. Best first. */
export function search(typed: string): Emoji[] {
  const text = typed.trim().toLowerCase().replaceAll(/^:|:$/g, "").replaceAll(/\s+/g, "_");
  const best = (names: string[]) => Math.min(...names.map((name) => fit(name, text) ?? Infinity));
  return ALL.map(({ one, names, keywords }) => ({ one, how: Math.min(best(names), 4 + best(keywords)) })).filter(({ how }) => how < Infinity).sort((a, b) => a.how - b.how).map(({ one }) => one);
}

const names = new Map(ALL.map(({ one }) => [one.emoji, one]));
/** The names of one. One that is newer than this list has none. */
export const named = (emoji: string): Emoji => names.get(emoji) ?? { emoji, name: emoji, short: "" };
