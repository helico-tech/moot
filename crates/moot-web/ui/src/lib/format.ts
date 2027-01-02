/* All times, days and counts are written here, and always in the zone of the browser (ui.md, section 6). */

const MINUTE = 60_000, HOUR = 60 * MINUTE, DAY = 24 * HOUR;

/** "31 December", and with the year when it is another one. Every browser shows a date like this (ui.md, section 6), and never on two lines. */
export function date(at: number, now = Date.now()) {
  const day = new Date(at), year = day.getFullYear() === new Date(now).getFullYear() ? undefined : "numeric";
  return day.toLocaleDateString("en-GB", { day: "numeric", month: "long", year }).replaceAll(" ", "\u00a0");
}

const clock = (locale?: string) => new Intl.DateTimeFormat(locale, { timeStyle: "short" });

/** "09:20" or "9:20 AM": in the browser's own form. */
export const time = (at: number, locale?: string) => clock(locale).format(at);

/** The same without AM or PM: "9:20", where there is room for that alone. */
export const shortTime = (at: number, locale?: string) =>
  clock(locale).formatToParts(at).filter(({ type }) => type !== "dayPeriod").map(({ value }) => value).join("").trim();

/** Whether both are on the same day here. */
export const sameDay = (a: number, b: number) => new Date(a).toDateString() === new Date(b).toDateString();

const weekday = (at: number) => new Date(at).toLocaleDateString("en-GB", { weekday: "long" });

/** The line above the first message of a day: "Today", "Yesterday", "Monday, 2 March", and with the year when it is another one. */
export function day(at: number, now = Date.now()) {
  const today = new Date(now);
  if (sameDay(at, now)) return "Today";
  if (sameDay(at, new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1).getTime())) return "Yesterday";
  return `${weekday(at)}, ${date(at, now)}`;
}

/** "Last used today", "Last used 2 March": for a passkey, or where somebody is signed in. */
export function lastUsed(at: number, now = Date.now()) {
  const when = day(at, now);
  return `Last used ${when === "Today" || when === "Yesterday" ? when.toLowerCase() : date(at, now)}`;
}

/** All of it, for whoever wants to know: "Monday, 2 March 2026, 09:20". */
export const moment = (at: number, locale?: string) => `${weekday(at)}, ${date(at, 0)}, ${time(at, locale)}`;

/** For what is of another day, where no line says which: "2 March, 09:20". */
export const shortMoment = (at: number, now = Date.now(), locale?: string) => `${date(at, now)}, ${time(at, locale)}`;

/** Above 99 nobody needs to know how many. */
export const count = (n: number) => (n > 99 ? "99+" : String(n));

/** "999 bytes", "12 KB", "1.4 MB": in thousands, as phones and shops count. */
export function size(bytes: number) {
  if (bytes < 1000) return bytes === 1 ? "1 byte" : `${bytes} bytes`;
  const units = ["KB", "MB", "GB"];
  let n = bytes / 1000, unit = 0;
  for (; n >= 999.5 && unit < units.length - 1; n /= 1000) unit++; // 999.9 KB would read "1000 KB"
  return `${n < 9.95 && unit > 0 ? n.toFixed(1).replace(".0", "") : Math.round(n)} ${units[unit]}`;
}

const all = new Intl.ListFormat("en-GB");
/** "Daan", "Priya and Daan", "Daan, Priya and you" */
export const names = (people: string[]) => all.format(people);

const ahead = new Intl.RelativeTimeFormat("en-GB");

/** "just now", "1 minute ago": for what is minutes old. */
export function ago(at: number, now = Date.now()) {
  const minutes = Math.floor((now - at) / MINUTE);
  return minutes < 1 ? "just now" : ahead.format(-minutes, "minute");
}

/** "in 6 days", "in 23 hours", "in 1 minute": how long it is until then, to the nearest whole one. */
export function until(at: number, now = Date.now()) {
  const left = at - now, whole = (unit: number) => Math.round(left / unit);
  if (whole(HOUR) >= 24) return ahead.format(whole(DAY), "day");
  if (whole(MINUTE) >= 60) return ahead.format(whole(HOUR), "hour");
  return ahead.format(Math.max(whole(MINUTE), 1), "minute");
}
