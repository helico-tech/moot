import type { Face } from "@/components/ui/avatar";
import type { Choice } from "@/components/ui/combobox";

/** A drawn face, as the demo has them: no picture of anybody. */
const drawn = (skin: string, hair: string, shirt: string) =>
  `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 72 72"><path fill="#C9D6E8" d="M0 0h72v72H0z"/><path fill="${shirt}" d="M8 72c2-16 14-22 28-22s26 6 28 22z"/><circle cx="36" cy="30" r="15" fill="${skin}"/><path fill="${hair}" d="M20 30c-2-14 7-20 16-20s18 6 16 20c-4-8-10-10-16-10s-12 2-16 10z"/></svg>`)}`;

const face = (id: number, name: string, more: Partial<Face> = {}): Face => ({ id, name, kind: "human", avatar_url: null, ...more });

/** The team of the demo (docs/design/testing.md, section 5). Eight that follow each other have the eight colours. */
export const mia = face(1, "Mia Larsen"), tom = face(2, "Tom Becker"), priya = face(3, "Priya Nair"), jonas = face(4, "Jonas Weber");
export const aiko = face(5, "Aiko Tanaka 田中愛子"), sam = face(6, "Sam O'Neill"), lucia = face(7, "Lucía Fernández"), omar = face(8, "عمر حداد");
export const maximiliane = face(10, "Maximiliane von Hohenberg-Lichtenstein"), lee = face(9, "Lee");
export const bot = face(12, "Workshop bot", { kind: "bot" });
export const pictured = face(1, "Mia Larsen", { avatar_url: drawn("#E8B796", "#6B3F2A", "#2F7A5B") });
export const pictured2 = face(2, "Tom Becker", { avatar_url: drawn("#D9A27C", "#2E2A28", "#8A6420") });
/** Its picture is gone: the initials come back. */
export const broken = face(3, "Priya Nair", { avatar_url: "data:image/png;base64,AAAA" });

export const PEOPLE: Choice[] = [
  { id: 1, name: mia.name, note: "@mia", user: pictured }, { id: 2, name: tom.name, note: "@tom", user: pictured2 },
  { id: 3, name: priya.name, note: "@priya", user: priya }, { id: 4, name: jonas.name, note: "@jonas", user: jonas },
  { id: 10, name: maximiliane.name, note: "@maximiliane-hohenberg", user: maximiliane }, { id: 12, name: bot.name, note: "@workshop-bot", user: bot },
];
/** For a list of these people without those who are picked. */
export function nobody(typed: string) {
  const wanted = typed.trim().toLowerCase(), one = PEOPLE.find(({ name, note }) => name.toLowerCase().includes(wanted) || note?.includes(wanted));
  if (!wanted) return "You picked everyone.";
  return one ? `${one.name} is already picked.` : `Nobody matches “${typed.trim()}”`;
}
