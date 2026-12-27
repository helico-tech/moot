import { type QueryClient, useQuery } from "@tanstack/react-query";

/** Where the cache keeps who is writing. */
export const TYPING = ["typing"] as const;
const HOLDS = 5_000; // ms

/** Somebody writes in a channel. `n`: which sign of life it is, for a later one of theirs takes its place. */
type Sign = { channel_id: number; user_id: number; n: number };
type Who = Pick<Sign, "channel_id" | "user_id">;
const same = (a: Who) => (b: Who) => a.channel_id === b.channel_id && a.user_id === b.user_id;

const read = (qc: QueryClient) => qc.getQueryData<Sign[]>(TYPING) ?? [];
const drop = (qc: QueryClient, gone: (sign: Sign) => boolean) => { if (read(qc).some(gone)) qc.setQueryData<Sign[]>(TYPING, read(qc).filter((sign) => !gone(sign))); };

let count = 0;
/** Holds for 5 seconds. Who is there already keeps their place, or two names would change it every few seconds. */
export function typing(qc: QueryClient, { channel_id, user_id }: Who) {
  const sign = { channel_id, user_id, n: ++count }, all = read(qc), is = same(sign);
  qc.setQueryData<Sign[]>(TYPING, all.some(is) ? all.map((one) => (is(one) ? sign : one)) : [...all, sign]);
  setTimeout(() => drop(qc, ({ n }) => n === sign.n), HOLDS);
}

/** Their message is there. */
export const wrote = (qc: QueryClient, who: Who) => drop(qc, same(who));

/** Who is writing in a channel, by id. */
export const useTyping = (channel: number) => useQuery<Sign[], Error, number[]>({
  queryKey: TYPING,
  enabled: false, // the events bring it
  initialData: [],
  select: (all) => all.filter(({ channel_id }) => channel_id === channel).map(({ user_id }) => user_id),
}).data;
