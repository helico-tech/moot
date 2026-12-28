/* A day as a field for dates has it: "2026-03-02". Always one of the zone of the browser. */

const DAY = /^([1-9]\d{3})-(\d\d)-(\d\d)$/;

/** Whether it is a whole one. Somebody who types a year has the year 2 first, and then 20. */
export const isDay = (text: string) => DAY.test(text) && !Number.isNaN(Date.parse(text));

/** When it begins, or the one that is so many days `later`. */
export function startOf(day: string, later = 0) {
  const [, year, month, date] = DAY.exec(day)!;
  return new Date(Number(year), Number(month) - 1, Number(date) + later).getTime();
}

/** The day of this moment, or the one that is so many days `later`. */
export function dayAt(at: number, later = 0) {
  const now = new Date(at), day = new Date(now.getFullYear(), now.getMonth(), now.getDate() + later), two = (n: number) => String(n).padStart(2, "0");
  return `${day.getFullYear()}-${two(day.getMonth() + 1)}-${two(day.getDate())}`;
}

/** From the first moment of the one day to the last of the other, whichever comes first. One that is no day leaves its side open. */
export function between(one: string, other: string): { from: number | null; to: number | null } {
  const [first, last] = isDay(one) && isDay(other) && other < one ? [other, one] : [one, other];
  return { from: isDay(first) ? startOf(first) : null, to: isDay(last) ? startOf(last, 1) : null };
}
