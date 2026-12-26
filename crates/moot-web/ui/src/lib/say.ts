import { useSyncExternalStore } from "react";

type Said = { id: number; text: string; now: boolean };
const STAYS = 5_000; // ms: long enough for every screen reader to have taken it

let all: Said[] = [], count = 0;
const watching = new Set<() => void>();
const set = (next: Said[]) => { all = next; for (const changed of watching) changed(); };
const subscribe = (changed: () => void) => { watching.add(changed); return () => { watching.delete(changed); }; };

/** Tells who hears the page what others see happen. `now`: before anything else, for what went wrong. A toast needs none, it is read out by itself. */
export function say(text: string, { now = false }: { now?: boolean } = {}) {
  const one = { id: ++count, text, now };
  set([...all, one]);
  setTimeout(() => set(all.filter((other) => other !== one)), STAYS);
}

/** What was said last. */
export const useSaid = () => useSyncExternalStore(subscribe, () => all);
